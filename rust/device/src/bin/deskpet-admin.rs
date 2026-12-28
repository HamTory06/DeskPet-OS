//! Image integration, restoration of the previous boot path, and read-only diagnostics.
#[cfg(not(target_os = "linux"))]
fn main() {
    std::process::exit(2)
}
#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = linux::run() {
        eprintln!("DeskPet admin: {e}");
        std::process::exit(1)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    use std::{
        collections::{BTreeMap, BTreeSet},
        env,
        fs::{self, File, OpenOptions},
        io::{self, BufRead, BufReader, Read, Write},
        os::unix::{
            fs::{symlink, DirBuilderExt, MetadataExt, OpenOptionsExt},
            net::UnixStream,
        },
        path::{Path, PathBuf},
        process::{Command, Stdio},
        time::Duration,
    };
    const BEGIN: &str = "# >>> DeskPet OS 1.0 >>>";
    const END: &str = "# <<< DeskPet OS 1.0 <<<";
    const BASE: &str = "/var/backups/deskpet-pre-install";
    const BOOT: &str = "/boot/firmware";
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    fn need(test: bool, what: &str) -> Result<()> {
        if !test {
            Err(what.into())
        } else {
            Ok(())
        }
    }
    fn command(bin: &str, args: &[&str]) -> String {
        Command::new("/usr/bin/timeout")
            .arg("8")
            .arg(bin)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|r| r.status.success())
            .map(|r| String::from_utf8_lossy(&r.stdout).trim().to_string())
            .unwrap_or_default()
    }
    fn read(path: impl AsRef<Path>) -> String {
        fs::read_to_string(path)
            .unwrap_or_default()
            .trim_end_matches(['\n', '\0', ' '])
            .to_owned()
    }
    fn diagnostic() -> Value {
        let mut state = Value::Null;
        if let Ok(mut c) = UnixStream::connect(deskpet_device::session::SOCKET) {
            let mut buf = String::new();
            let _ = c.set_read_timeout(Some(Duration::from_secs(4)));
            if c.write_all(b"{\"op\":\"health\"}\n").is_ok()
                && BufReader::new(c).take(4096).read_line(&mut buf).is_ok()
            {
                state = serde_json::from_str(&buf).unwrap_or_default();
            }
        }
        let mut services = BTreeMap::new();
        for name in [
            "deskpet",
            "deskpet-kiosk",
            "deskpet-control.socket",
            "NetworkManager",
            "ssh",
            "ssh.socket",
            "lightdm",
        ] {
            services.insert(
                name,
                command(
                    "/usr/bin/systemctl",
                    &["show", name, "-p", "ActiveState", "--value"],
                ),
            );
        }
        let mut displays = BTreeMap::new();
        for d in fs::read_dir("/sys/class/drm")
            .into_iter()
            .flatten()
            .flatten()
        {
            let connector = d.file_name();
            let label = connector.to_string_lossy();
            if ["-DSI-", "-HDMI-A-", "-DP-", "-eDP-"]
                .iter()
                .any(|prefix| label.contains(prefix))
                && read(d.path().join("status")) == "connected"
            {
                displays.insert(
                    d.file_name().to_string_lossy().into_owned(),
                    read(d.path().join("modes")),
                );
            }
        }
        let health = deskpet_device::hardware::Hardware::new(Path::new("/"), false).health();
        let devices = read("/proc/bus/input/devices").to_lowercase();
        let camera = Command::new("/usr/bin/timeout")
            .args(["8", "/usr/bin/rpicam-hello", "--list-cameras"])
            .output()
            .is_ok_and(|v| {
                [v.stdout, v.stderr]
                    .concat()
                    .windows(6)
                    .any(|s| s.eq_ignore_ascii_case(b"imx708"))
            });
        json!({"server":state["ok"]==true,"panel_ready":state["display"]==true,"native":state["native"],
          "version":state["version"],"model":read("/proc/device-tree/model"),"configured_degrees":state["rotation"],
          "cpu_c":health["temp"],"memory_percent":health["memory"],"storage_percent":health["storage"],"fan_rpm":health["fan"],
          "throttled_flags":command("/usr/bin/vcgencmd",&["get_throttled"]),
          "clock_synchronised":health["clockSynced"],"display_native":displays,"services":services,
          "backlight":fs::read_dir("/sys/class/backlight").is_ok_and(|mut d|d.next().is_some()),
          "touch_driver":devices.contains("goodix")||devices.contains("touchscreen"),
          "rp1_gpio":command("/usr/bin/gpiodetect",&[]).to_lowercase().contains("rp1"),
          "bcm17_in_use":command("/usr/bin/gpioinfo",&[]).contains("deskpet-touch"),
          "usb_audio":deskpet_device::audio::alsa_card().is_some(),"imx708":camera})
    }

    fn boot(config: &str, cmdline: &str) -> Result<(String, String)> {
        let mut originals = String::new();
        let mut section = false;
        let mut done = false;
        let mut kms = false;
        for line in config.lines() {
            let row = line.trim();
            if row == BEGIN {
                need(!section && !done, "Unexpected boot section")?;
                section = true;
                continue;
            }
            if row == END {
                need(section, "Unbalanced boot section")?;
                section = false;
                done = true;
                continue;
            }
            if section {
                continue;
            }
            let setting = row
                .split('#')
                .next()
                .unwrap_or("")
                .trim()
                .replace([' ', '\t'], "");
            need(
                ![
                    "dtoverlay=vc4-fkms",
                    "dtoverlay=vc4-kms-dsi",
                    "dtoverlay=WS_",
                ]
                .iter()
                .any(|key| setting.starts_with(key)),
                "Conflicting DSI overlay",
            )?;
            if setting.split(',').next() == Some("dtoverlay=vc4-kms-v3d") {
                kms = true
            }
            if setting == "display_auto_detect=1" {
                originals.push_str("# ")
            }
            originals.push_str(line);
            originals.push('\n');
        }
        need(!section, "Missing boot section terminator")?;
        let mut output=format!("{}\n\n{BEGIN}\n[all]\ndisable_splash=1\ndisplay_auto_detect=0\ncamera_auto_detect=1\narm_64bit=1\nauto_initramfs=1\ndisable_overscan=1\n",originals.trim_end());
        if !kms {
            output.push_str("dtoverlay=vc4-kms-v3d\n")
        }
        output.push_str(&format!(
            "[pi5]\ndtoverlay=vc4-kms-dsi-waveshare-panel,4_0_inch\n[all]\n{END}\n"
        ));
        need(
            cmdline.trim().lines().count() == 1
                && cmdline
                    .split_ascii_whitespace()
                    .filter(|s| s.starts_with("root="))
                    .count()
                    == 1,
            "Unexpected root partition",
        )?;
        let mut args: Vec<_> = cmdline
            .split_ascii_whitespace()
            .filter(|v| {
                !matches!(
                    *v,
                    "quiet" | "splash" | "logo.nologo" | "plymouth.ignore-serial-consoles"
                ) && ![
                    "loglevel=",
                    "systemd.unit=",
                    "vt.global_cursor_default=",
                    "systemd.show_status=",
                    "cfg80211.ieee80211_regdom=",
                ]
                .iter()
                .any(|s| v.starts_with(s))
            })
            .collect();
        args.extend([
            "quiet",
            "splash",
            "plymouth.ignore-serial-consoles",
            "logo.nologo",
            "loglevel=3",
            "vt.global_cursor_default=0",
            "systemd.show_status=false",
            "cfg80211.ieee80211_regdom=KR",
            "systemd.unit=deskpet.target",
        ]);
        Ok((output, args.join(" ") + "\n"))
    }

    fn atomic(path: &Path, data: &[u8], mode: u32) -> Result<()> {
        let parent = path.parent().ok_or("missing parent")?;
        let p = parent.join(format!(".momo-new-{}", deskpet_device::settings::nonce()?));
        let mut f = OpenOptions::new()
            .mode(mode & 0o777)
            .create_new(true)
            .write(true)
            .open(&p)?;
        let result = (|| -> io::Result<()> {
            f.write_all(data)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&p, path)?;
            File::open(parent)?.sync_all()
        })();
        if result.is_err() {
            let _ = fs::remove_file(&p);
        }
        Ok(result?)
    }
    fn integration(apply: bool) -> Result<()> {
        let base = Path::new(BOOT);
        need(
            base.join("overlays/vc4-kms-dsi-waveshare-panel.dtbo")
                .is_file(),
            "Missing display overlay",
        )?;
        let cfg = base.join("config.txt");
        let line = base.join("cmdline.txt");
        let (a, b) = boot(&fs::read_to_string(&cfg)?, &fs::read_to_string(&line)?)?;
        if apply {
            atomic(&cfg, a.as_bytes(), 0o644)?;
            atomic(&line, b.as_bytes(), 0o644)?;
        }
        Ok(())
    }
    fn brand() -> Result<()> {
        let path = Path::new("/etc/os-release");
        let mut text=String::from("PRETTY_NAME=\"DeskPet OS 1.0\"\nNAME=\"DeskPet OS\"\nVARIANT=\"Momo for Raspberry Pi 5\"\nVARIANT_ID=deskpet\nIMAGE_ID=deskpet\nIMAGE_VERSION=\"1.0.2\"\n");
        for s in fs::read_to_string(path)?.lines() {
            let name = s.split('=').next().unwrap_or("");
            if !matches!(
                name,
                "PRETTY_NAME" | "NAME" | "VARIANT" | "VARIANT_ID" | "IMAGE_ID" | "IMAGE_VERSION"
            ) {
                text.push_str(s);
                text.push('\n');
            }
        }
        atomic(path, text.as_bytes(), 0o644)
    }

    fn list_paths() -> Result<BTreeSet<String>> {
        let mut paths: BTreeSet<_> = [
            "/boot/firmware/config.txt",
            "/boot/firmware/cmdline.txt",
            "/boot/firmware/initramfs_2712",
            "/etc/locale.conf",
            "/etc/localtime",
            "/etc/locale.gen",
            "/etc/timezone",
            "/etc/plymouth/plymouthd.conf",
            "/etc/initramfs-tools/modules",
            "/etc/initramfs-tools/conf.d/deskpet",
            "/etc/pam.d/deskpet",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for path in [
            "default.target",
            "deskpet.target",
            "userconfig.service",
            "lightdm.service",
            "getty@tty1.service",
            "getty@tty1.service.d/90-deskpet.conf",
            "deskpet-control.socket",
            "deskpet-control@.service",
            "sockets.target.wants/deskpet-control.socket",
            "deskpet-openbot.socket",
            "deskpet-openbot.service",
            "deskpet-model.service",
            "sockets.target.wants/deskpet-openbot.socket",
            "deskpet-recover.service",
            "deskpet-apply@.service",
            "deskpet-rollback@.service",
            "deskpet.service",
            "deskpet-kiosk.service",
            "deskpet-radio.service",
            "deskpet.target.wants/deskpet.service",
            "deskpet.target.wants/deskpet-kiosk.service",
            "deskpet.target.wants/deskpet-radio.service",
        ] {
            paths.insert(format!("/etc/systemd/system/{path}"));
        }
        for entry in fs::read_dir("/boot")? {
            let path = entry?.path();
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("invalid name")?;
            if name.starts_with("initrd.img-") && name.ends_with("-rpi-2712") {
                paths.insert(format!("/boot/{name}"));
            }
        }
        Ok(paths)
    }
    fn write_backup() -> Result<()> {
        let folder = Path::new(BASE);
        fs::DirBuilder::new().mode(0o700).create(folder)?;
        let mut table = BTreeMap::new();
        for name in list_paths()? {
            let path = Path::new(&name);
            let row = match fs::symlink_metadata(path) {
                Ok(m) if m.is_symlink() => json!(["link", fs::read_link(path)?]),
                Ok(m) if m.is_file() => {
                    let target = folder.join(&name[1..]);
                    fs::create_dir_all(target.parent().unwrap())?;
                    let data = fs::read(path)?;
                    atomic(&target, &data, 0o600)?;
                    json!([
                        "file",
                        format!("{:x}", Sha256::digest(&data)),
                        m.mode() & 0o777
                    ])
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => json!(["absent"]),
                _ => return Err("The boot backup requires regular files and links.".into()),
            };
            table.insert(name, row);
        }
        atomic(
            &folder.join("index.json"),
            &serde_json::to_vec(&table)?,
            0o600,
        )?;
        unsafe { libc::sync() };
        Ok(())
    }
    fn restore() -> Result<()> {
        let folder = Path::new(BASE);
        let m = fs::symlink_metadata(folder)?;
        need(
            m.is_dir() && m.uid() == 0 && m.mode() & 0o077 == 0,
            "A private backup is required",
        )?;
        let table: BTreeMap<String, Value> =
            serde_json::from_slice(&fs::read(folder.join("index.json"))?)?;
        need(
            table.keys().cloned().collect::<BTreeSet<_>>() == list_paths()?,
            "Boot files or kernel version changed",
        )?;
        // Verify the entire backup before replacing the first file.
        for (name, meta) in &table {
            let dest = Path::new(name);
            need(
                !dest.is_dir() || dest.is_symlink(),
                "Refusing to overwrite a directory",
            )?;
            match meta[0].as_str() {
                Some("absent") => {}
                Some("link") => need(meta[1].is_string(), "Invalid backup link")?,
                Some("file") => {
                    let src = folder.join(&name[1..]);
                    need(
                        fs::symlink_metadata(&src)?.is_file()
                            && meta[2].is_u64()
                            && meta[1] == format!("{:x}", Sha256::digest(fs::read(&src)?)),
                        "Backup integrity failed",
                    )?
                }
                _ => return Err("Invalid backup record".into()),
            }
        }
        for (name, meta) in &table {
            let dest = PathBuf::from(name);
            match meta[0].as_str() {
                Some("absent") => {
                    if let Err(e) = fs::remove_file(&dest) {
                        if e.kind() != io::ErrorKind::NotFound {
                            return Err(e.into());
                        }
                    }
                }
                Some("link") => {
                    let part =
                        dest.with_extension(format!("tmp-{}", deskpet_device::settings::nonce()?));
                    symlink(meta[1].as_str().unwrap(), &part)?;
                    fs::rename(part, dest)?;
                }
                Some("file") => atomic(
                    &dest,
                    &fs::read(folder.join(&name[1..]))?,
                    meta[2].as_u64().unwrap() as u32,
                )?,
                _ => unreachable!(),
            }
        }
        unsafe { libc::sync() };
        need(
            Command::new("/usr/bin/systemctl")
                .arg("daemon-reload")
                .status()?
                .success(),
            "Reload failed",
        )?;
        println!("Original boot configuration restored. User data retained.");
        Ok(())
    }

    pub fn run() -> Result<()> {
        let args: Vec<_> = env::args().skip(1).collect();
        need(args.len() == 1, "Expected one action")?;
        if args[0] == "diagnose" {
            println!("{}", serde_json::to_string_pretty(&diagnostic())?);
            return Ok(());
        }
        need(
            unsafe { libc::geteuid() } == 0
                && cfg!(target_arch = "aarch64")
                && Path::new("/boot/firmware/bcm2712-rpi-5-b.dtb").is_file(),
            "Only a dedicated ARM64 Pi 5 installation is supported",
        )?;
        match args[0].as_str() {
            "check-boot" => integration(false),
            "install-boot" => integration(true),
            "save" => write_backup(),
            "restore-boot" => restore(),
            "image-brand"
                if read("/proc/cmdline")
                    .split_ascii_whitespace()
                    .any(|a| a == "deskpet.mode=install") =>
            {
                brand()
            }
            _ => Err("Unknown installation action".into()),
        }
    }
    #[test]
    fn boot_conserves_root_and_rejects_conflicts() {
        let cmd = "root=PARTUUID=22d631a0-02 rootwait resize";
        let once = boot("display_auto_detect=1\n", cmd).unwrap();
        let twice = boot(&once.0, &once.1).unwrap();
        assert_eq!(once, twice);
        assert!(once.1.starts_with(cmd));
        assert!(boot("dtoverlay=vc4-kms-dsi-7inch", cmd).is_err());
        assert!(boot("", "root=x\nquiet").is_err());
        assert!(boot("# >>> DeskPet OS 1.0 >>>", "root=x").is_err());
    }
}
