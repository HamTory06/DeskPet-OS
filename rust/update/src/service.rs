//! Restart only the installed unit. The updater does not invoke a candidate executable.
pub trait Service {
    fn restart(&mut self, expected: &str, restoring: bool) -> bool;
}

pub struct Host;
#[cfg(any(target_os = "linux", test))]
mod frame {
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Health {
        ok: bool,
        version: String,
        native: String,
        display: bool,
        instance: String,
        rotation: u16,
    }

    pub fn inspect(data: &[u8], version: Option<&str>) -> Option<String> {
        if data.len() > 4096 || !data.ends_with(b"\n") || data[..data.len() - 1].contains(&b'\n') {
            return None;
        }
        let h: Health = serde_json::from_slice(data).ok()?;
        if h.instance.is_empty() || h.instance.len() > 128 || h.native != "rust" {
            return None;
        }
        if let Some(v) = version {
            if !h.ok || !h.display || h.version != v || !matches!(h.rotation, 90 | 270) {
                return None;
            }
        }
        Some(h.instance)
    }
}

#[cfg(test)]
pub(crate) use frame::inspect;

#[cfg(target_os = "linux")]
mod linux {
    use super::{frame::inspect, Host, Service};
    use socket2::{Domain, SockAddr, Socket, Type};
    use std::{
        fs,
        io::{Read, Write},
        os::{
            fd::OwnedFd,
            unix::{
                fs::{FileTypeExt, MetadataExt},
                net::UnixStream,
            },
        },
        process::Command,
        thread,
        time::{Duration, Instant},
    };

    const SOCKET: &str = "/run/deskpet-session/momo.sock";
    const SYSTEMCTL: &str = "/usr/bin/systemctl";

    fn probe(expected: Option<&str>) -> Option<String> {
        let info = fs::symlink_metadata(SOCKET).ok()?;
        if !info.file_type().is_socket() || info.uid() == 0 || info.mode() & 0o007 != 0 {
            return None;
        }
        let timeout = Duration::from_millis(2500);
        let deadline = Instant::now() + timeout;
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None).ok()?;
        socket
            .connect_timeout(&SockAddr::unix(SOCKET).ok()?, timeout)
            .ok()?;
        let mut stream = UnixStream::from(OwnedFd::from(socket));
        let peer = rustix::net::sockopt::socket_peercred(&stream).ok()?;
        if peer.uid.as_raw() != info.uid() {
            return None;
        }
        stream.set_write_timeout(Some(timeout)).ok()?;
        stream.write_all(b"{\"op\":\"health\"}\n").ok()?;
        let mut bytes = [0u8; 4097];
        let mut end = 0;
        while end < bytes.len() {
            stream
                .set_read_timeout(Some(deadline.checked_duration_since(Instant::now())?))
                .ok()?;
            let n = stream.read(&mut bytes[end..]).ok()?;
            if n == 0 {
                return None;
            }
            end += n;
            if bytes[..end].contains(&b'\n') {
                return inspect(&bytes[..end], expected);
            }
        }
        None
    }

    impl Service for Host {
        fn restart(&mut self, expected: &str, restoring: bool) -> bool {
            let previous = probe(None);
            if restoring {
                let _ = crate::files::run(
                    Command::new(SYSTEMCTL).args(["reset-failed", "deskpet.service"]),
                    Duration::from_secs(60),
                );
            }
            if !matches!(
                crate::files::run(
                    Command::new(SYSTEMCTL).args(["restart", "deskpet.service"]),
                    Duration::from_secs(60)
                ),
                Ok(true)
            ) {
                return false;
            }
            let until = Instant::now() + Duration::from_secs(120);
            while Instant::now() < until {
                if let Some(instance) = probe(Some(expected)) {
                    if Some(instance) != previous {
                        return true;
                    }
                }
                thread::sleep(Duration::from_millis(500));
            }
            false
        }
    }
}

#[cfg(not(target_os = "linux"))]
impl Service for Host {
    fn restart(&mut self, _: &str, _: bool) -> bool {
        false
    }
}
