//! Device state and narrowly-scoped operations. The simulator never changes the host.
#[cfg(target_os = "linux")]
use base64::Engine;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    net::UdpSocket,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        RwLock,
    },
    time::Instant,
};
#[cfg(target_os = "linux")]
use std::{
    fs,
    io::Read,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

#[derive(Default, Clone)]
pub struct Link {
    pub address: String,
    pub wifi: String,
    pub audio: bool,
    pub camera: bool,
}

pub struct Hardware {
    home: PathBuf,
    pub simulator: bool,
    start: Instant,
    link: RwLock<Link>,
    pub gpio: AtomicBool,
    pub offline: AtomicBool,
    pub simulated_power: RwLock<String>,
}

pub fn valid_network(ssid: &str, pass: &str) -> bool {
    (1..=32).contains(&ssid.len())
        && (pass.is_empty() || (8..=63).contains(&pass.len()))
        && !ssid
            .chars()
            .chain(pass.chars())
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

pub fn networks(raw: &str) -> Vec<Value> {
    let mut names = BTreeMap::<String, (usize, bool)>::new();
    for row in raw.lines() {
        let mut fields = row.rsplitn(3, ':');
        let security = fields.next().unwrap_or_default();
        let Ok(signal) = fields.next().unwrap_or_default().parse::<usize>() else {
            continue;
        };
        let Some(wire) = fields.next() else { continue };
        let mut escape = false;
        let mut ssid = String::new();
        for c in wire.chars() {
            if escape {
                if !matches!(c, '\\' | ':') {
                    ssid.push('\\')
                }
                escape = false;
            } else if c == '\\' {
                escape = true;
                continue;
            }
            ssid.push(c);
        }
        if escape {
            ssid.push('\\')
        }
        if !valid_network(&ssid, "") || signal > 100 {
            continue;
        }
        let secure = !matches!(security, "" | "--");
        names
            .entry(ssid)
            .and_modify(|v| {
                if signal > v.0 {
                    *v = (signal, secure)
                }
            })
            .or_insert((signal, secure));
    }
    let mut all: Vec<_> = names.into_iter().collect();
    all.sort_by_key(|(_, x)| std::cmp::Reverse(x.0));
    all.into_iter()
        .take(40)
        .map(|(k, (signal, secure))| json!({"ssid":k,"signal":signal,"secure":secure}))
        .collect()
}

#[cfg(target_os = "linux")]
pub(crate) fn run(
    exe: &str,
    args: &[&str],
    timeout: u64,
    limit: usize,
    include_error: bool,
) -> Option<Vec<u8>> {
    use std::os::fd::AsRawFd;
    let mut child = Command::new(exe)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(if include_error {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let mut stderr = child.stderr.take();
    let mut output = Vec::new();
    let mut buff = [0u8; 16384];
    let start = Instant::now();
    let read = (|| -> Option<()> {
        for fd in std::iter::once(stdout.as_raw_fd()).chain(stderr.as_ref().map(AsRawFd::as_raw_fd))
        {
            if unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
                return None;
            }
        }
        loop {
            if start.elapsed() > Duration::from_secs(timeout) {
                return None;
            }
            let status = child.try_wait().ok()?;
            let mut activity = false;
            for stream in std::iter::once(&mut stdout as &mut dyn Read)
                .chain(stderr.as_mut().map(|s| s as &mut dyn Read))
            {
                loop {
                    match stream.read(&mut buff) {
                        Ok(0) => break,
                        Ok(n) if output.len() + n <= limit => {
                            output.extend_from_slice(&buff[..n]);
                            activity = true;
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        _ => return None,
                    }
                }
            }
            if let Some(code) = status {
                return code.success().then_some(());
            }
            if !activity {
                thread::sleep(Duration::from_millis(8))
            }
        }
    })();
    if read.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    Some(output)
}

#[cfg(target_os = "linux")]
fn control_answer(d: &Value) -> Option<Value> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    let attempt = (|| -> Option<Value> {
        let mut sock = UnixStream::connect("/run/deskpet-control.sock").ok()?;
        sock.set_write_timeout(Some(Duration::from_secs(3))).ok()?;
        sock.set_read_timeout(Some(Duration::from_secs(if d["op"] == "wifi" {
            42
        } else {
            16
        })))
        .ok()?;
        let encoded = d.to_string();
        if encoded.len() >= 2048 {
            return None;
        }
        sock.write_all(encoded.as_bytes()).ok()?;
        sock.write_all(b"\n").ok()?;
        let mut result = String::new();
        BufReader::new(sock)
            .take(1025)
            .read_line(&mut result)
            .ok()?;
        if result.len() > 1024 || !result.ends_with('\n') {
            return None;
        }
        serde_json::from_str::<Value>(&result).ok()
    })();
    attempt
}
#[cfg(target_os = "linux")]
fn control(d: &Value) -> bool {
    control_answer(d).is_some_and(|r| r["ok"] == true)
}

#[cfg(not(target_os = "linux"))]
fn control(_: &Value) -> bool {
    false
}

fn default_route() -> String {
    // connect() on this unbound UDP socket performs a route lookup, not a send.
    let addr = (|| {
        let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
        sock.connect("192.0.2.1:9").ok()?;
        Some(sock.local_addr().ok()?.ip().to_string())
    })();
    addr.unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn host_usage(home: &Path) -> (Option<u64>, Option<u64>) {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let memory = (|| {
        let info = fs::read_to_string("/proc/meminfo").ok()?;
        let get = |name: &str| {
            info.lines()
                .find(|l| l.starts_with(name))
                .and_then(|l| l.split_whitespace().nth(1))?
                .parse::<u64>()
                .ok()
        };
        let total = get("MemTotal:")?;
        let free = get("MemAvailable:")?;
        total
            .saturating_sub(free)
            .saturating_mul(100)
            .checked_div(total)
    })();
    let disk = (|| {
        let path = CString::new(home.as_os_str().as_bytes()).ok()?;
        let mut st = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        if unsafe { libc::statvfs(path.as_ptr(), st.as_mut_ptr()) } != 0 {
            return None;
        }
        let st = unsafe { st.assume_init() };
        st.f_blocks
            .saturating_sub(st.f_bfree)
            .saturating_mul(100)
            .checked_div(st.f_blocks)
    })();
    (memory, disk)
}
#[cfg(windows)]
fn host_usage(home: &Path) -> (Option<u64>, Option<u64>) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    };
    let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    let memory =
        (unsafe { GlobalMemoryStatusEx(&mut mem) } != 0).then_some(u64::from(mem.dwMemoryLoad));
    let path: Vec<_> = home.as_os_str().encode_wide().chain(Some(0)).collect();
    let (mut total, mut free) = (0u64, 0u64);
    let disk = if unsafe {
        GetDiskFreeSpaceExW(path.as_ptr(), std::ptr::null_mut(), &mut total, &mut free)
    } != 0
    {
        total
            .saturating_sub(free)
            .saturating_mul(100)
            .checked_div(total)
    } else {
        None
    };
    (memory, disk)
}

#[cfg(target_os = "linux")]
fn temperature_and_fan() -> (Option<f64>, Option<u64>) {
    let temp = fs::read_to_string("/sys/class/thermal/thermal_zone0/temp")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(|v| (v as f64 / 100.).round() / 10.);
    let fan = fs::read_dir("/sys/class/hwmon").ok().and_then(|entries| {
        entries.flatten().find_map(|e| {
            fs::read_to_string(e.path().join("fan1_input"))
                .ok()?
                .trim()
                .parse::<u64>()
                .ok()
        })
    });
    (temp, fan)
}

impl Hardware {
    pub fn new(home: &Path, simulator: bool) -> Self {
        Self {
            home: home.to_owned(),
            simulator: simulator || !cfg!(target_os = "linux"),
            start: Instant::now(),
            link: RwLock::new(Link::default()),
            gpio: AtomicBool::new(false),
            offline: AtomicBool::new(false),
            simulated_power: RwLock::new(String::new()),
        }
    }
    pub fn link(&self) -> Link {
        self.link.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn refresh(&self, _probe_camera: bool) -> bool {
        let mut next = self.link();
        let old = (
            next.address.clone(),
            next.wifi.clone(),
            next.audio,
            next.camera,
        );
        if self.offline.load(Ordering::Relaxed) {
            next.address.clear();
            next.wifi.clear()
        } else {
            next.address = default_route()
        }
        #[cfg(target_os = "linux")]
        if !self.simulator {
            next.wifi = run(
                "/usr/bin/nmcli",
                &[
                    "-t",
                    "-e",
                    "no",
                    "-g",
                    "IN-USE,SSID",
                    "dev",
                    "wifi",
                    "list",
                    "--rescan",
                    "no",
                ],
                4,
                65536,
                false,
            )
            .and_then(|r| {
                String::from_utf8_lossy(&r)
                    .lines()
                    .find_map(|l| l.strip_prefix("*:").map(str::to_string))
            })
            .unwrap_or_default();
            next.audio = crate::audio::alsa_card().is_some();
            if _probe_camera {
                next.camera = run("/usr/bin/rpicam-hello", &["--list-cameras"], 8, 65536, true)
                    .is_some_and(|b| {
                        String::from_utf8_lossy(&b)
                            .to_ascii_lowercase()
                            .contains("imx708")
                    });
            }
        }
        let changed = old
            != (
                next.address.clone(),
                next.wifi.clone(),
                next.audio,
                next.camera,
            );
        *self.link.write().unwrap_or_else(|e| e.into_inner()) = next;
        changed
    }
    pub fn health(&self) -> Value {
        let (memory, storage) = host_usage(&self.home);
        #[cfg(target_os = "linux")]
        let thermal = if self.simulator {
            (None, None)
        } else {
            temperature_and_fan()
        };
        #[cfg(windows)]
        let thermal: (Option<f64>, Option<u64>) = (None, None);
        let link = self.link();
        let synced =
            (!self.simulator).then(|| Path::new("/run/systemd/timesync/synchronized").exists());
        json!({"temp":thermal.0,"fan":thermal.1,"memory":memory,"storage":storage,"clockSynced":synced,
               "camera":link.camera,"audio":link.audio,"gpio":self.gpio.load(Ordering::Relaxed),
               "uptime":self.start.elapsed().as_secs()})
    }
    pub fn scan(&self) -> Vec<Value> {
        if self.simulator {
            return vec![json!({"ssid":"DeskPet Demo","signal":88,"secure":false})];
        }
        #[cfg(target_os = "linux")]
        for attempt in 0..2 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(1850))
            }
            let Some(raw) = run(
                "/usr/bin/nmcli",
                &[
                    "-t",
                    "-e",
                    "yes",
                    "-g",
                    "SSID,SIGNAL,SECURITY",
                    "device",
                    "wifi",
                    "list",
                    "--rescan",
                    "yes",
                ],
                8,
                131072,
                false,
            ) else {
                continue;
            };
            let list = networks(&String::from_utf8_lossy(&raw));
            if !list.is_empty() {
                return list;
            }
        }
        vec![]
    }

    pub fn connect(&self, ssid: &str, password: &str) -> Result<(), String> {
        if !valid_network(ssid, password) {
            return Err("Wi-Fi 이름과 암호 길이를 확인해 주세요.".into());
        }
        if self.simulator {
            if ssid != "DeskPet Demo" || !password.is_empty() {
                return Err(
                    "모의 연결에서는 DeskPet Demo를 사용하세요. PC 설정은 유지됩니다.".into(),
                );
            }
            self.offline.store(false, Ordering::Relaxed);
            self.link.write().unwrap_or_else(|e| e.into_inner()).wifi = ssid.into();
        } else if !control(&json!({"op":"wifi","ssid":ssid,"password":password})) {
            return Err("Wi-Fi에 연결할 수 없어요. 신호와 암호를 확인해 주세요.".into());
        }
        self.refresh(false);
        Ok(())
    }
    pub fn photo(&self) -> Result<String, String> {
        if self.simulator {
            return Err("시뮬레이터는 카메라를 촬영하지 않아요.".into());
        }
        #[cfg(target_os = "linux")]
        if let Some(image) = run(
            "/usr/bin/rpicam-still",
            &[
                "--nopreview",
                "--timeout",
                "1200",
                "--width",
                "800",
                "--height",
                "480",
                "--encoding",
                "jpg",
                "--output",
                "-",
            ],
            11,
            1_500_000,
            false,
        ) {
            if image.starts_with(b"\xff\xd8") && image.ends_with(b"\xff\xd9") {
                return Ok(base64::engine::general_purpose::STANDARD.encode(image));
            }
        }
        Err("카메라 연결을 확인해 주세요.".into())
    }
    pub fn brightness(&self, value: u64) -> bool {
        (10..=100).contains(&value)
            && (self.simulator || control(&json!({"op":"brightness","value":value})))
    }
    pub fn update_info(&self) -> Value {
        #[cfg(target_os = "linux")]
        if !self.simulator {
            if let Some(reply) = control_answer(&json!({"op":"update_info"})) {
                if reply["ok"] == true {
                    return reply;
                }
            }
        }
        json!({"ok":false,"available":false,"previous":null,"candidate":null})
    }
    pub fn request_update(&self, kind: &str, expected: &str) -> bool {
        !self.simulator
            && matches!(kind, "apply_update" | "rollback")
            && control(&json!({"op":kind,"expected":expected}))
    }
    pub fn services(&self) -> Value {
        if self.simulator {
            return json!({"assistant":"active","display":"simulator"});
        }
        #[cfg(windows)]
        let statuses = serde_json::Map::new();
        #[cfg(target_os = "linux")]
        let mut statuses = serde_json::Map::new();
        #[cfg(target_os = "linux")]
        for (name, unit) in [
            ("assistant", "deskpet.service"),
            ("display", "deskpet-kiosk.service"),
            ("network", "NetworkManager.service"),
            ("recovery", "deskpet-recover.service"),
            ("control", "deskpet-control.socket"),
        ] {
            let result = run(
                "/usr/bin/systemctl",
                &["show", unit, "-p", "ActiveState", "--value"],
                2,
                256,
                false,
            );
            let state = result
                .and_then(|s| String::from_utf8(s).ok())
                .unwrap_or_default();
            statuses.insert(name.into(), json!(state.trim()));
        }
        Value::Object(statuses)
    }
    pub fn power(&self, mode: &str) -> Result<(), String> {
        if !matches!(mode, "reboot" | "poweroff") {
            return Err("지원하지 않는 전원 요청이에요.".into());
        }
        if self.simulator {
            *self
                .simulated_power
                .write()
                .unwrap_or_else(|e| e.into_inner()) = mode.into();
        } else if !control(&json!({"op":mode})) {
            return Err("전원 동작을 요청할 수 없어요.".into());
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub fn watch_gpio(device: &Hardware, stop: &AtomicBool, touched: impl Fn()) {
    use gpiocdev::{
        chip::Chip,
        line::{Bias, EdgeDetection},
        Request,
    };
    if device.simulator {
        return;
    }
    let mut last = None;
    while !stop.load(Ordering::Relaxed) {
        let req = fs::read_dir("/dev").ok().and_then(|dir| {
            dir.flatten().find_map(|e| {
                let path = e.path();
                let suffix = path.file_name()?.to_str()?.strip_prefix("gpiochip")?;
                if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let chip = Chip::from_path(&path).ok()?;
                if !chip.info().ok()?.label.to_ascii_lowercase().contains("rp1") {
                    return None;
                }
                let info = chip.line_info(17).ok()?;
                if info.used || !matches!(info.name.as_str(), "GPIO17" | "") {
                    return None;
                }
                Request::builder()
                    .on_chip(path)
                    .with_consumer("deskpet-touch")
                    .with_line(17)
                    .as_input()
                    .with_bias(Bias::PullDown)
                    .with_edge_detection(EdgeDetection::RisingEdge)
                    .request()
                    .ok()
            })
        });
        if let Some(req) = req {
            device.gpio.store(true, Ordering::Relaxed);
            while !stop.load(Ordering::Relaxed) {
                match req.wait_edge_event(Duration::from_millis(350)) {
                    Ok(true) => {
                        if let Ok(event) = req.read_edge_event() {
                            if permit_edge(&mut last, event.timestamp_ns) {
                                touched();
                            }
                        } else {
                            break;
                        }
                    }
                    Ok(false) => {}
                    Err(_) => break,
                }
            }
            device.gpio.store(false, Ordering::Relaxed);
        }
        for _ in 0..60 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(250))
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn permit_edge(previous: &mut Option<u64>, ns: u64) -> bool {
    if previous.is_some_and(|old| ns >= old && ns - old < 160_000_000) {
        return false;
    }
    *previous = Some(ns);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaped_ssid_and_repeat() {
        let networks =
            networks("demo\\:5G:66:WPA2\ndemo\\:5G:76:WPA2\nhome\\\\2:89:--\n:53:WPA\nbad:233:--");
        assert_eq!(networks,json!([{"ssid":"home\\2","signal":89,"secure":false},{"ssid":"demo:5G","signal":76,"secure":true}]).as_array().unwrap().clone());
        assert!(!valid_network("가나다라마바사아자차카", ""));
        assert!(!valid_network("abc", "bad"));
        assert!(valid_network("집", ""));
    }
    #[test]
    fn sensor_debounce() {
        let mut p = None;
        assert!(permit_edge(&mut p, 1));
        assert!(!permit_edge(&mut p, 159_000_000));
        assert!(permit_edge(&mut p, 160_000_001));
    }
    #[test]
    fn simulation_no_host_controls() {
        let t = tempfile::tempdir().unwrap();
        let d = Hardware::new(t.path(), true);
        assert!(d.photo().is_err());
        assert!(d.connect("real", "").is_err());
        assert!(d.power("off").is_err());
        d.power("poweroff").unwrap();
        assert_eq!(*d.simulated_power.read().unwrap(), "poweroff");
        assert!(!d.brightness(0));
        assert!(d.brightness(50));
    }
}
