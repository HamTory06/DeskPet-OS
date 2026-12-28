//! One restricted request per systemd-accepted AF_UNIX connection.
use crate::hardware::valid_network;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    ffi::CString,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::net::UnixStream,
    },
    path::Path,
    process::{Command, Stdio},
    sync::OnceLock,
    thread,
    time::Duration,
};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value as Arg},
};

pub fn peer(stream: &UnixStream) -> io::Result<u32> {
    let mut cred = std::mem::MaybeUninit::<libc::ucred>::uninit();
    let mut n = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            cred.as_mut_ptr().cast(),
            &mut n,
        )
    };
    if rc != 0 || n as usize != std::mem::size_of::<libc::ucred>() {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { cred.assume_init() }.uid)
}

pub fn uid(name: &str) -> Option<u32> {
    let name = CString::new(name).ok()?;
    let mut memory = vec![0u8; 32768];
    let mut user = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut out = std::ptr::null_mut();
    let rc = unsafe {
        libc::getpwnam_r(
            name.as_ptr(),
            user.as_mut_ptr(),
            memory.as_mut_ptr().cast(),
            memory.len(),
            &mut out,
        )
    };
    if rc == 0 && !out.is_null() {
        Some(unsafe { user.assume_init() }.pw_uid)
    } else {
        None
    }
}

fn nm_connect(ssid: &str, password: &str) -> Result<bool, Box<dyn std::error::Error>> {
    if !valid_network(ssid, password) {
        return Ok(false);
    }
    const SERVICE: &str = "org.freedesktop.NetworkManager";
    const NM: &str = "/org/freedesktop/NetworkManager";
    let bus = Connection::system()?;
    let nm = Proxy::new(&bus, SERVICE, NM, SERVICE)?;
    let paths: Vec<OwnedObjectPath> = nm.call("GetDevices", &())?;
    let mut wireless = None;
    for path in paths {
        let obj = Proxy::new(
            &bus,
            SERVICE,
            path.clone(),
            "org.freedesktop.NetworkManager.Device",
        )?;
        if obj.get_property::<u32>("DeviceType")? == 2 {
            wireless = Some(path);
            break;
        }
    }
    let Some(device) = wireless else {
        return Ok(false);
    };
    let id = format!(
        "DeskPet-{}",
        crate::settings::nonce()?
            .chars()
            .take(8)
            .collect::<String>()
    );
    let mut cfg = HashMap::from([
        (
            "connection",
            HashMap::from([
                ("id", Arg::from(id.as_str())),
                ("type", Arg::from("802-11-wireless")),
                ("autoconnect", Arg::from(true)),
            ]),
        ),
        (
            "802-11-wireless",
            HashMap::from([
                ("ssid", Arg::from(ssid.as_bytes().to_vec())),
                ("mode", Arg::from("infrastructure")),
                ("hidden", Arg::from(true)),
            ]),
        ),
        ("ipv4", HashMap::from([("method", Arg::from("auto"))])),
        ("ipv6", HashMap::from([("method", Arg::from("auto"))])),
    ]);
    if !password.is_empty() {
        cfg.insert(
            "802-11-wireless-security",
            HashMap::from([
                ("key-mgmt", Arg::from("wpa-psk")),
                ("psk", Arg::from(password)),
            ]),
        );
    }
    let opts = HashMap::from([("persist", Arg::from("memory"))]);
    let (profile, running, _): (
        OwnedObjectPath,
        OwnedObjectPath,
        HashMap<String, OwnedValue>,
    ) = nm.call(
        "AddAndActivateConnection2",
        &(cfg, device, ObjectPath::try_from("/")?, opts),
    )?;
    let entry = Proxy::new(
        &bus,
        SERVICE,
        profile,
        "org.freedesktop.NetworkManager.Settings.Connection",
    )?;
    let activated = (|| -> Result<bool, zbus::Error> {
        let connection = Proxy::new(
            &bus,
            SERVICE,
            running,
            "org.freedesktop.NetworkManager.Connection.Active",
        )?;
        for _ in 0..54 {
            match connection.get_property::<u32>("State")? {
                2 => {
                    let _: () = entry.call("Save", &())?;
                    return Ok(true);
                }
                3.. => break,
                _ => thread::sleep(Duration::from_millis(500)),
            }
        }
        Ok(false)
    })()
    .unwrap_or(false);
    if !activated {
        let _: Result<(), _> = entry.call("Delete", &());
    }
    Ok(activated)
}

fn brightness(value: u64) -> bool {
    if !(10..=100).contains(&value) {
        return false;
    }
    let Ok(entries) = fs::read_dir("/sys/class/backlight") else {
        return false;
    };
    for e in entries.flatten() {
        let Ok(dir) = e.path().canonicalize() else {
            continue;
        };
        if !dir.starts_with(Path::new("/sys/devices")) {
            continue;
        }
        let Some(max) = fs::read_to_string(dir.join("max_brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
        else {
            continue;
        };
        if (1..=65535).contains(&max) {
            let target = ((max * value + 50) / 100).max(1);
            let entry = dir.join("brightness");
            return fs::write(&entry, target.to_string()).is_ok()
                && fs::read_to_string(&entry).is_ok_and(|s| s.trim() == target.to_string());
        }
    }
    false
}

const STAGED: &str = "/var/lib/deskpet-updates/next.zip";
const UPDATER: &str = "/usr/local/lib/deskpet/deskpet-update";
fn update_result(args: &[&str]) -> Option<Value> {
    let data = crate::hardware::run(UPDATER, args, 6, 2048, false)?;
    let v: Value = serde_json::from_slice(&data).ok()?;
    (v["ok"] == true).then_some(v)
}
fn safe_stage() -> bool {
    use std::os::unix::fs::MetadataExt;
    let paths = [
        "/var/lib/deskpet-updates",
        STAGED,
        "/var/lib/deskpet-updates/next.zip.sig",
    ];
    paths.iter().enumerate().all(|(i, p)| {
        fs::symlink_metadata(p).is_ok_and(|m| {
            m.uid() == 0
                && m.mode() & 0o022 == 0
                && if i == 0 {
                    m.is_dir()
                } else {
                    m.is_file() && m.nlink() == 1
                }
        })
    })
}
fn update_info() -> Value {
    let state = update_result(&["status"]).unwrap_or(Value::Null);
    let signed = if safe_stage() {
        update_result(&["verify", STAGED])
    } else {
        None
    };
    let candidate = signed.unwrap_or(Value::Null);
    json!({"ok":state["ok"]==true,"active":state["active"],"previous":state["previous"],"pending":state["pending"],
       "available":candidate["valid"]==true,"candidate":candidate["version"],"sha256":candidate["sha256"]})
}
/// A template instance binds the locked approval to the update command.
/// Neither file names nor an arbitrary service name can be supplied over IPC.
fn approved_unit(op: &str, token: &str, info: &Value) -> Option<String> {
    if info["ok"] != true || !info["pending"].is_null() {
        return None;
    }
    match op {
        "apply_update"
            if info["available"] == true
                && info["sha256"] == token
                && token.len() == 64
                && token.bytes().all(|b| matches!(b, b'0'..=b'9'|b'a'..=b'f')) =>
        {
            Some(format!("deskpet-apply@{token}.service"))
        }
        "rollback"
            if info["previous"] == token
                && token.len() <= 32
                && token.split('.').count() == 3
                && token
                    .split('.')
                    .all(|s| s.parse::<u32>().is_ok_and(|n| n.to_string() == s)) =>
        {
            Some(format!("deskpet-rollback@{token}.service"))
        }
        _ => None,
    }
}
fn transition(op: &str, token: &str) -> bool {
    let Some(unit) = approved_unit(op, token, &update_info()) else {
        return false;
    };
    Command::new("/usr/bin/systemctl")
        .args(["--no-block", "start", &unit])
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn apply(v: &Value) -> bool {
    let Some(map) = v.as_object() else {
        return false;
    };
    match (map.len(), v["op"].as_str()) {
        (1, Some(op @ ("reboot" | "poweroff"))) => Command::new("/usr/bin/systemctl")
            .args(["--no-block", op])
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success()),
        (2, Some(op @ ("apply_update" | "rollback"))) => v["expected"]
            .as_str()
            .is_some_and(|token| transition(op, token)),
        (2, Some("brightness")) => v["value"].as_u64().is_some_and(brightness),
        (3, Some("wifi")) => match (v["ssid"].as_str(), v["password"].as_str()) {
            (Some(ssid), Some(psk)) => nm_connect(ssid, psk).unwrap_or(false),
            _ => false,
        },
        _ => false,
    }
}

/// fd 0 is an already accepted systemd socket, not a command line API.
pub fn main_control() -> io::Result<()> {
    if unsafe { libc::geteuid() } != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let fd = unsafe { libc::dup(0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut conn = unsafe { UnixStream::from_raw_fd(fd) };
    conn.set_read_timeout(Some(Duration::from_secs(5)))?;
    conn.set_write_timeout(Some(Duration::from_secs(2)))?;
    let user = peer(&conn)?;
    static SERVICE: OnceLock<Option<u32>> = OnceLock::new();
    let mut line = Vec::new();
    let authorized = Some(user) == *SERVICE.get_or_init(|| uid("deskpet"));
    let received = authorized
        && matches!(
            BufReader::new(&conn)
                .take(2049)
                .read_until(b'\n', &mut line),
            Ok(1..=2048)
        )
        && line.last() == Some(&b'\n');
    let response = if received {
        match serde_json::from_slice::<Value>(&line) {
            Ok(v) if v == json!({"op":"update_info"}) => update_info(),
            Ok(v) => json!({"ok":apply(&v)}),
            _ => json!({"ok":false}),
        }
    } else {
        json!({"ok":false})
    };
    writeln!(conn, "{}", response)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_free_form_control() {
        for bad in [
            r#"{"op":"other"}"#,
            r#"{"op":"brightness","value":101}"#,
            r#"{"op":"reboot","unknown":1}"#,
            r#"{"op":"wifi","ssid":"","password":""}"#,
            r#"{"op":"wifi","ssid":"fake","password":"bad"}"#,
        ] {
            assert!(!apply(&serde_json::from_str(bad).unwrap()));
        }
    }
    #[test]
    fn admin_unit_is_bound_to_a_canonical_checked_target() {
        let digest = "5d".repeat(32);
        let mut v =
            json!({"ok":true,"available":true,"sha256":digest,"previous":"1.0.1","pending":null});
        assert_eq!(
            approved_unit("rollback", "1.0.1", &v).unwrap(),
            "deskpet-rollback@1.0.1.service"
        );
        assert_eq!(
            approved_unit("apply_update", &digest, &v).unwrap(),
            format!("deskpet-apply@{digest}.service")
        );
        assert!(approved_unit("rollback", "1.0.2", &v).is_none());
        assert!(approved_unit("apply_update", &"5e".repeat(32), &v).is_none());
        v["pending"] = json!("1.0.2");
        assert!(approved_unit("apply_update", &digest, &v).is_none());
        v["pending"] = Value::Null;
        for invalid in [
            "",
            "aa",
            "A.A.A",
            "01.0.1",
            "1.0.2.service",
            "v1.2.3",
            "1.0.0@bad",
            "../1.0.1",
        ] {
            v["sha256"] = json!(invalid);
            v["previous"] = json!(invalid);
            assert!(approved_unit("apply_update", invalid, &v).is_none());
            assert!(approved_unit("rollback", invalid, &v).is_none());
        }
    }
    #[test]
    fn real_socket_uid() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(peer(&a).unwrap(), unsafe { libc::geteuid() });
        assert_eq!(uid("root"), Some(0));
    }
}
