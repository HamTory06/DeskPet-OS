//! Dedicated, unprivileged Wayland session for the Pi. Never display a desktop.
use serde_json::Value;
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::UnixStream,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const MOMO: &str = "/opt/deskpet/current/momo";
pub const SOCKET: &str = "/run/deskpet-session/momo.sock";

fn status() -> Option<(String, u64, bool)> {
    let mut socket = UnixStream::connect(SOCKET).ok()?;
    socket
        .set_read_timeout(Some(Duration::from_millis(2400)))
        .ok()?;
    socket
        .set_write_timeout(Some(Duration::from_millis(2400)))
        .ok()?;
    socket.write_all(b"{\"op\":\"health\"}\n").ok()?;
    let mut raw = String::new();
    BufReader::new(socket).take(4097).read_line(&mut raw).ok()?;
    if raw.len() > 4096 || !raw.ends_with('\n') {
        return None;
    }
    let state: Value = serde_json::from_str(&raw).ok()?;
    let degrees = state["rotation"].as_u64()?;
    if state["ok"] != true || !matches!(degrees, 90 | 270) {
        return None;
    }
    Some((
        state["instance"].as_str()?.to_owned(),
        degrees,
        state["display"].as_bool()?,
    ))
}

pub fn matrix(degrees: u64) -> Result<&'static str> {
    match degrees {
        90 => Ok("0 -1 1 1 0 0"),
        270 => Ok("0 1 0 -1 0 1"),
        _ => Err("화면 회전 설정을 확인하세요.".into()),
    }
}

pub fn configuration(angle: u64) -> Result<String> {
    Ok(format!(
        r#"<?xml version="1.0"?>
<labwc_config>
  <core><decoration>client</decoration><gap>0</gap></core>
  <theme><dropShadows>no</dropShadows></theme>
  <keyboard><keybind key="W-F12"><action name="None"/></keybind></keyboard>
  <mouse><context name="Root"><mousebind button="Right" action="Press"><action name="None"/></mousebind></context></mouse>
  <touch deviceName="" mapToOutput="" mouseEmulation="no"/>
  <libinput><device category="touch"><calibrationMatrix>{}</calibrationMatrix></device></libinput>
</labwc_config>
"#,
        matrix(angle)?
    ))
}

fn private_seat() -> Result<PathBuf> {
    let uid = unsafe { libc::geteuid() };
    if uid == 0 || Some(uid) != crate::control::uid("deskpet-display") {
        return Err("화면 계정을 확인하세요.".into());
    }
    let rt = PathBuf::from(format!("/run/user/{uid}"));
    let m = fs::symlink_metadata(&rt).map_err(|_| "전용 화면 세션이 없어요.")?;
    if m.uid() != uid || !m.is_dir() || m.mode() & 0o077 != 0 {
        return Err("세션 권한을 확인하세요.".into());
    }
    Ok(rt)
}

pub fn compositor() -> Result<()> {
    let rt = private_seat()?;
    let (id, angle, _) = (0..80)
        .find_map(|_| {
            let h = status();
            if h.is_none() {
                thread::sleep(Duration::from_millis(450))
            }
            h
        })
        .ok_or("비서 서비스를 기다리고 있어요.")?;
    let folder = rt.join("deskpet-labwc");
    super::settings::private_dir(&folder)?;
    let config = configuration(angle)?;
    for (name, text) in [
        ("rc.xml", config.as_str()),
        ("autostart", "# DeskPet\n"),
        ("environment", "# DeskPet\n"),
        ("shutdown", "# DeskPet\n"),
        ("menu.xml", "<openbox_menu/>\n"),
    ] {
        let f = folder.join(name);
        if f.is_symlink() {
            return Err("세션 파일을 확인하세요.".into());
        }
        fs::write(&f, text).map_err(|_| "화면 설정 파일을 쓸 수 없어요.")?;
        fs::set_permissions(f, fs::Permissions::from_mode(0o600))
            .map_err(|_| "화면 권한을 확인하세요.")?;
    }
    let problem = Command::new("/usr/bin/labwc")
        .arg("-C")
        .arg(&folder)
        .arg("-S")
        .arg(format!("{MOMO} --present"))
        .env("XDG_RUNTIME_DIR", &rt)
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}/bus", rt.display()),
        )
        .env("XDG_CONFIG_HOME", rt.join("deskpet-config"))
        .env("XDG_SESSION_TYPE", "wayland")
        .env("XDG_CURRENT_DESKTOP", "labwc")
        .env("XKB_DEFAULT_LAYOUT", "us")
        .env("DESKPET_TRANSFORM", angle.to_string())
        .env("DESKPET_INSTANCE", id)
        .exec();
    Err(format!("labwc를 시작하지 못했어요. {}", problem.kind()))
}

fn outputs(raw: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(raw)
        .lines()
        .filter_map(|line| {
            if line.starts_with(char::is_whitespace) {
                return None;
            }
            let token = line.split_ascii_whitespace().next()?;
            if token.len() > 100
                || token.starts_with('-')
                || !token
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
            {
                return None;
            }
            Some(token.to_owned())
        })
        .collect()
}

fn configure(angle: &str) -> bool {
    if !matches!(angle, "90" | "270") {
        return false;
    }
    let virtual_board = fs::read("/sys/firmware/devicetree/base/compatible")
        .ok()
        .is_some_and(|b| b.split(|v| *v == 0).any(|p| p == b"linux,dummy-virt"));
    let virtual_viewer = virtual_board && env::var("DESKPET_VIRTUAL_OUTPUT").as_deref() == Ok("1");
    let headless = virtual_board && env::var("WLR_BACKENDS").as_deref() == Ok("headless");
    for _ in 0..18 {
        if let Some(out) = crate::hardware::run("/usr/bin/wlr-randr", &[], 5, 65536, false) {
            let names = outputs(&out);
            let choice = names.iter().find(|n| {
                n.starts_with("DSI-")
                    || (headless && n.starts_with("HEADLESS-"))
                    || (virtual_viewer && (n.starts_with("Virtual-") || n.starts_with("Unknown-")))
            });
            if let Some(name) = choice {
                let transform = if virtual_viewer { "normal" } else { angle };
                let mut args = vec![
                    "--output",
                    name.as_str(),
                    "--on",
                    "--scale",
                    "1",
                    "--transform",
                    transform,
                ];
                if headless {
                    args.extend(["--custom-mode", "480x800"])
                }
                if virtual_viewer {
                    args.extend(["--mode", "800x480"])
                }
                for n in &names {
                    if n != name && !n.starts_with("NOOP-") {
                        args.extend(["--output", n, "--off"])
                    }
                }
                if crate::hardware::run("/usr/bin/wlr-randr", &args, 6, 65536, false).is_some() {
                    eprintln!("DeskPet output configured ({transform})");
                    return true;
                }
            }
        }
        thread::sleep(Duration::from_millis(440));
    }
    false
}

pub fn present() -> Result<()> {
    let _seat = private_seat()?;
    let expected = env::var("DESKPET_INSTANCE").map_err(|_| "전용 세션이 필요해요.")?;
    let angle = env::var("DESKPET_TRANSFORM").map_err(|_| "회전 설정이 없어요.")?;
    if !configure(&angle) {
        return Err("DSI 연결을 기다리고 있어요.".into());
    }
    let mut child = Command::new(MOMO)
        .arg("--panel")
        .current_dir(Path::new(MOMO).parent().unwrap())
        .stdin(Stdio::null())
        .env("WINIT_UNIX_BACKEND", "wayland")
        .spawn()
        .map_err(|_| "화면을 시작할 수 없어요.")?;
    let started = Instant::now();
    let mut failures = 0;
    let mut ready = false;
    loop {
        if child
            .try_wait()
            .map_err(|_| "화면을 확인할 수 없어요.")?
            .is_some()
        {
            return Ok(());
        }
        thread::sleep(Duration::from_secs(3));
        match status() {
            None => {
                failures += 1;
                if failures >= 5 {
                    break;
                }
            }
            Some((id, _, painted)) => {
                if id != expected {
                    break;
                }
                failures = 0;
                if painted {
                    ready = true
                } else if ready || started.elapsed() > Duration::from_secs(150) {
                    break;
                }
            }
        }
    }
    if child.try_wait().ok().flatten().is_none() {
        unsafe {
            libc::kill(child.id() as i32, libc::SIGTERM);
        }
        for _ in 0..20 {
            if child.try_wait().ok().flatten().is_some() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(80))
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn display_list_and_matrix() {
        let r = outputs(b"DSI-2 \"Waveshare\"\n   Enabled: true\nHDMI-A-1 \"TV\"\n");
        assert_eq!(r, ["DSI-2", "HDMI-A-1"]);
        assert!(matrix(180).is_err());
        assert!(configuration(90).unwrap().contains("0 -1 1 1 0 0"));
        assert!(configuration(270).unwrap().contains("0 1 0 -1 0 1"));
    }
}
