//! Dedicated, unprivileged Wayland seat. A single verified connector owns the
//! application, and hotplug never relaunches the underlying assistant service.
mod outputs;
use outputs::{Inventory, Preferences, Route, SessionKind};
use serde_json::Value;
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        net::UnixStream,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const MOMO: &str = "/opt/deskpet/current/momo";
pub const SOCKET: &str = "/run/deskpet-session/momo.sock";
const CONFIG_STABLE: Duration = Duration::from_millis(1600);

fn request(op: &str) -> Option<Value> {
    let mut socket = UnixStream::connect(SOCKET).ok()?;
    if crate::control::peer(&socket).ok()? != crate::control::uid("deskpet")? {
        return None;
    }
    socket
        .set_read_timeout(Some(Duration::from_millis(2400)))
        .ok()?;
    socket
        .set_write_timeout(Some(Duration::from_millis(2400)))
        .ok()?;
    let frame = match op {
        "health" => b"{\"op\":\"health\"}\n".as_slice(),
        "display_config" => b"{\"op\":\"display_config\"}\n".as_slice(),
        _ => return None,
    };
    socket.write_all(frame).ok()?;
    let mut raw = String::new();
    BufReader::new(socket).take(4097).read_line(&mut raw).ok()?;
    if raw.len() > 4096 || !raw.ends_with('\n') {
        return None;
    }
    let v: Value = serde_json::from_str(&raw).ok()?;
    (v["ok"] == true).then_some(v)
}
fn status() -> Option<(String, u64, bool)> {
    let v = request("health")?;
    let rotation = v["rotation"].as_u64()?;
    if !matches!(rotation, 90 | 270) {
        return None;
    }
    Some((
        v["instance"].as_str()?.to_owned(),
        rotation,
        v["display"].as_bool()?,
    ))
}
fn preferences() -> Option<Preferences> {
    Preferences::parse(&request("display_config")?)
}

pub fn matrix(degrees: u64) -> Result<&'static str> {
    match degrees {
        0 => Ok("1 0 0 0 1 0"),
        90 => Ok("0 -1 1 1 0 0"),
        270 => Ok("0 1 0 -1 0 1"),
        _ => Err("화면 회전 설정을 확인하세요.".into()),
    }
}
pub fn configuration(angle: u64) -> Result<String> {
    seat_xml(angle, "", &[])
}

fn xml_name(v: &str) -> String {
    v.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&apos;")
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct TouchDevice {
    name: String,
    internal: bool,
}
fn touch_devices(kind: SessionKind) -> Vec<TouchDevice> {
    let mut found = Vec::new();
    if kind != SessionKind::Physical {
        return found;
    }
    let Ok(entries) = fs::read_dir("/sys/class/input") else {
        return found;
    };
    for entry in entries.flatten().take(128) {
        if !entry.file_name().to_string_lossy().starts_with("event") {
            continue;
        }
        let path = entry.path().join("device");
        let read = |file: &str| {
            fs::read_to_string(path.join(file))
                .ok()
                .map(|v| v.trim().to_owned())
        };
        let Some(name) = read("name") else {
            continue;
        };
        let Some(bus) = read("id/bustype") else {
            continue;
        };
        let Some(props) = read("properties").and_then(|value| {
            value
                .split_ascii_whitespace()
                .last()
                .and_then(|v| u64::from_str_radix(v, 16).ok())
        }) else {
            continue;
        };
        // INPUT_PROP_DIRECT. Never change the mouse, a touchpad, or a keyboard.
        if props & 2 == 0
            || name.is_empty()
            || name.len() > 160
            || name.chars().any(char::is_control)
            || matches!(
                name.as_str(),
                "default" | "touch" | "non-touch" | "touchpad"
            )
        {
            continue;
        }
        if !matches!(bus.as_str(), "0018" | "0003") {
            continue;
        }
        found.push(TouchDevice {
            name,
            internal: bus == "0018",
        });
    }
    found.sort_by(|a, b| a.name.cmp(&b.name).then(a.internal.cmp(&b.internal)));
    found.dedup();
    found
}

fn seat_xml(angle: u64, output: &str, devices: &[TouchDevice]) -> Result<String> {
    if !output.is_empty() && !outputs::safe_name(output) {
        return Err("잘못된 화면 이름입니다.".into());
    }
    let cal = matrix(angle)?;
    let mut profiles = String::new();
    if !output.is_empty() {
        let dsi = output.starts_with("DSI-");
        for device in devices {
            // If two direct devices have the same name, a name-only rule must
            // not choose one arbitrarily. Leave that pair to the compositor.
            if devices
                .iter()
                .any(|x| x.name == device.name && x.internal != device.internal)
            {
                continue;
            }
            let enable = if device.internal == dsi { "yes" } else { "no" };
            profiles.push_str(&format!(r#"<device category="{}"><sendEventsMode>{enable}</sendEventsMode><calibrationMatrix>{cal}</calibrationMatrix></device>"#,xml_name(&device.name)));
        }
    }
    Ok(format!(
        r#"<?xml version="1.0"?>
<labwc_config>
  <core><decoration>client</decoration><gap>0</gap></core>
  <theme><dropShadows>no</dropShadows></theme>
  <keyboard><keybind key="W-F12"><action name="None"/></keybind></keyboard>
  <mouse><context name="Root"><mousebind button="Right" action="Press"><action name="None"/></mousebind></context></mouse>
  <touch deviceName="" mapToOutput="{output}" mouseEmulation="no"/>
  <libinput><device category="touch"><calibrationMatrix>{cal}</calibrationMatrix></device>{profiles}</libinput>
</labwc_config>
"#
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

fn store_file(folder: &Path, name: &str, body: &str) -> Result<()> {
    let target = folder.join(name);
    if target.is_symlink() {
        return Err("세션 파일을 확인하세요.".into());
    }
    let staged = folder.join(format!(".{name}.{}", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .mode(0o600)
        .create_new(true)
        .write(true)
        .open(&staged)
        .map_err(|_| "임시 화면 설정을 만들 수 없어요.")?;
    if out
        .write_all(body.as_bytes())
        .and_then(|_| fs::rename(&staged, &target))
        .is_err()
    {
        let _ = fs::remove_file(staged);
        return Err("화면 설정을 적용할 수 없어요.".into());
    }
    Ok(())
}

pub fn compositor() -> Result<()> {
    let rt = private_seat()?;
    let (id, angle, _) = (0..80)
        .find_map(|_| {
            let h = status();
            if h.is_none() {
                thread::sleep(Duration::from_millis(450));
            }
            h
        })
        .ok_or("비서 서비스를 기다리고 있어요.")?;
    let folder = rt.join("deskpet-labwc");
    super::settings::private_dir(&folder)?;
    let initial = match SessionKind::detect() {
        SessionKind::Headless(_) => angle,
        SessionKind::Physical if preferences().is_some_and(|p| p.output == "dsi") => angle,
        _ => 0,
    };
    let config = configuration(initial)?;
    for (name, text) in [
        ("rc.xml", config.as_str()),
        ("autostart", "# DeskPet\n"),
        ("environment", "# DeskPet\n"),
        ("shutdown", "# DeskPet\n"),
        ("menu.xml", "<openbox_menu/>\n"),
    ] {
        store_file(&folder, name, text)?;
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
        .env("DESKPET_COMPOSITOR_PID", std::process::id().to_string())
        .env("DESKPET_INSTANCE", id)
        .exec();
    Err(format!("labwc를 시작하지 못했어요. {}", problem.kind()))
}

/// Apply a fresh calibration to this seat only, including on an HDMI → DSI
/// return. No global udev rule or host display settings are touched.
fn reload_input(folder: &Path, xml: &str) -> Result<()> {
    if fs::read_to_string(folder.join("rc.xml")).is_ok_and(|s| s == xml) {
        return Ok(());
    }
    let expected = env::var("DESKPET_COMPOSITOR_PID")
        .ok()
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|p| *p > 1)
        .ok_or("화면 세션 번호를 확인할 수 없어요.")?;
    let exe =
        fs::read_link(format!("/proc/{expected}/exe")).map_err(|_| "화면 세션이 종료됐어요.")?;
    if exe != Path::new("/usr/bin/labwc") {
        return Err("전용 화면 세션을 확인하세요.".into());
    }
    store_file(folder, "rc.xml", xml)?;
    // labwc -r sends SIGHUP. Here the target is the PID of the exact labwc
    // instance created by our own exec, rather than any ambient desktop session.
    if unsafe { libc::kill(expected, libc::SIGHUP) } != 0 {
        return Err("터치 보정을 적용할 수 없어요.".into());
    }
    thread::sleep(Duration::from_millis(110));
    Ok(())
}

fn set_route(route: &Route, all: &Inventory, kind: SessionKind) -> Option<Inventory> {
    if route.matches(all) {
        return Some(all.clone());
    }
    let command = route.command(all);
    let args: Vec<&str> = command.iter().map(String::as_str).collect();
    crate::hardware::run("/usr/bin/wlr-randr", &args, 6, 65536, false)?;
    for _ in 0..6 {
        if let Some(actual) = outputs::inventory(kind).filter(|a| route.matches(a)) {
            return Some(actual);
        }
        thread::sleep(Duration::from_millis(80));
    }
    None
}

struct Panel {
    child: Child,
    info: Value,
    rotation: u64,
    ready: bool,
    started: Instant,
}
impl Panel {
    fn start(route: &Route, info: Value) -> Result<Self> {
        let child = Command::new(MOMO)
            .arg("--panel")
            .current_dir(Path::new(MOMO).parent().unwrap())
            .stdin(Stdio::null())
            .env("WINIT_UNIX_BACKEND", "wayland")
            .env("DESKPET_TRANSFORM", route.angle.to_string())
            .env("DESKPET_DISPLAY_INFO", info.to_string())
            .spawn()
            .map_err(|_| "화면을 시작할 수 없어요.")?;
        eprintln!(
            "DeskPet output configured {} {} transform={} fallback={}",
            route.name, route.size, route.angle, route.fallback
        );
        Ok(Self {
            child,
            info,
            rotation: route.angle,
            ready: false,
            started: Instant::now(),
        })
    }
    fn alive(&mut self, painted: bool) -> Result<bool> {
        if self
            .child
            .try_wait()
            .map_err(|_| "화면을 확인할 수 없어요.")?
            .is_some()
        {
            return Ok(false);
        }
        self.ready |= painted;
        Ok(painted
            || (self.started.elapsed() < Duration::from_secs(150)
                && (!self.ready || self.started.elapsed() < Duration::from_secs(8))))
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_some() {
            return;
        }
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        for _ in 0..20 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(80));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Pending {
    selected: Preferences,
    next: Option<(Preferences, Instant)>,
}
impl Pending {
    fn update(&mut self, new: Preferences, now: Instant) -> bool {
        if self.selected == new {
            self.next = None;
            return false;
        }
        if let Some((previous, since)) = &self.next {
            if new == *previous {
                if now.saturating_duration_since(*since) >= CONFIG_STABLE {
                    self.selected = new;
                    self.next = None;
                    return true;
                }
                return false;
            }
        }
        self.next = Some((new, now));
        false
    }
}

pub fn present() -> Result<()> {
    let folder = private_seat()?.join("deskpet-labwc");
    let expected = env::var("DESKPET_INSTANCE").map_err(|_| "전용 세션이 필요해요.")?;
    let (_, angle, _) = status().ok_or("비서 서비스를 기다리고 있어요.")?;
    let kind = SessionKind::detect();
    let mut pending = Pending {
        selected: preferences().unwrap_or_else(|| Preferences::defaults(angle)),
        next: None,
    };
    let mut last: Option<Inventory> = None;
    let mut devices = Vec::new();
    let mut panel: Option<Panel> = None;
    let mut failures = 0;
    let mut probes = 0;
    let mut first = true;
    loop {
        if !first {
            thread::sleep(Duration::from_millis(1700));
        }
        first = false;
        let Some((id, _, painted)) = status() else {
            failures += 1;
            if failures >= 5 {
                return Err("비서 서비스가 응답하지 않아요.".into());
            }
            continue;
        };
        if id != expected {
            return Ok(());
        }
        failures = 0;
        if let Some(child) = panel.as_mut() {
            if !child.alive(painted)? {
                return Ok(());
            }
        }
        let changed = preferences().is_some_and(|v| pending.update(v, Instant::now()));
        // Keep a committed preference dirty across a failed transient probe.
        if changed {
            last = None;
        }
        let Some(mut all) = outputs::inventory(kind) else {
            probes += 1;
            if probes >= 6 {
                return Err("화면 연결을 확인할 수 없어요.".into());
            }
            continue;
        };
        probes = 0;
        let touches = touch_devices(kind);
        if last.as_ref() == Some(&all) {
            if let Some(current) = panel.as_ref() {
                // A USB touch event alone must never retry a rejected video mode.
                if touches != devices {
                    let name = current.info["output"]
                        .as_str()
                        .ok_or("화면을 확인하세요.")?;
                    reload_input(&folder, &seat_xml(current.rotation, name, &touches)?)?;
                    devices = touches;
                }
                continue;
            }
        }
        let routes = outputs::routes(&all, &pending.selected, kind);
        // A setting irrelevant to the current connector (e.g. DSI orientation
        // while viewing HDMI) must not interrupt an existing session.
        if let (Some(current), Some(first_choice)) = (&panel, routes.first()) {
            if first_choice.matches(&all)
                && first_choice.angle == current.rotation
                && first_choice.metadata(&all) == current.info
            {
                reload_input(
                    &folder,
                    &seat_xml(first_choice.angle, &first_choice.name, &touches)?,
                )?;
                last = Some(all);
                devices = touches;
                continue;
            }
        }
        drop(panel.take());
        last = None;
        for (attempt, route) in routes.into_iter().enumerate() {
            if attempt > 0 {
                // A rejected or partially applied modeset can already have changed
                // the active heads. Never decide a retry from the stale snapshot.
                let Some(fresh) = outputs::inventory(kind) else {
                    break;
                };
                all = fresh;
                if !outputs::routes(&all, &pending.selected, kind).contains(&route) {
                    continue;
                }
            }
            let Some(actual) = set_route(&route, &all, kind) else {
                continue;
            };
            reload_input(&folder, &seat_xml(route.angle, &route.name, &touches)?)?;
            let Some(verified) = outputs::inventory(kind).filter(|a| route.matches(a)) else {
                continue;
            };
            if actual != verified && route.metadata(&actual) != route.metadata(&verified) {
                continue;
            }
            let info = route.metadata(&verified);
            panel = Some(Panel::start(&route, info)?);
            last = Some(verified);
            devices = touches;
            break;
        }
    }
}

#[cfg(test)]
mod tests;
