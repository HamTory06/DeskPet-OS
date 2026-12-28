//! ALSA subprocesses are spawned exclusively by the non-privileged panel.
use super::{Endpoint, BLOCK};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    os::fd::AsRawFd,
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn alsa_card() -> Option<String> {
    card_in(Path::new("/proc/asound"))
}

fn card_in(path: &Path) -> Option<String> {
    let cards = fs::read_to_string(path.join("cards")).ok()?;
    let mut options = Vec::new();
    let mut current = None;
    let mut desc = String::new();
    let matches = |n: &str, ident: &str, description: &str| {
        let usbid = fs::read_to_string(path.join(format!("card{n}/usbid"))).unwrap_or_default();
        let plain = format!("{ident}{description}")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        plain.contains("respeakerlite")
            || (usbid.trim().eq_ignore_ascii_case("2886:0019")
                && ["respeaker", "seeed", "xmos"]
                    .iter()
                    .any(|s| plain.contains(s)))
    };
    for line in cards.lines().chain(std::iter::once("0 [end]:")) {
        if let Some((number, rest)) = line.trim().split_once('[') {
            if let Some((name, description)) = rest.split_once(']') {
                if let Some((num, id)) = current.take() {
                    if matches(num, id, &desc) {
                        options.push(format!("plughw:CARD={id},DEV=0"));
                    }
                }
                let (num, id) = (number.trim(), name.trim());
                desc.clear();
                desc.push_str(description);
                if num.parse::<u16>().is_ok()
                    && !id.is_empty()
                    && id.len() <= 24
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                {
                    current = Some((num, id));
                }
                continue;
            }
        }
        desc.push_str(line);
    }
    if options.len() == 1 {
        options.pop()
    } else {
        None
    }
}

pub struct Alsa {
    child: Child,
    capture: bool,
}
impl Alsa {
    pub fn open(capture: bool) -> Result<Box<dyn Endpoint>, String> {
        let device = alsa_card().ok_or("reSpeaker Lite USB 오디오 한 대를 연결해 주세요.")?;
        Self::device(capture, &device, None)
    }
    fn device(
        capture: bool,
        device: &str,
        config: Option<&Path>,
    ) -> Result<Box<dyn Endpoint>, String> {
        let mut cmd = Command::new(if capture {
            "/usr/bin/arecord"
        } else {
            "/usr/bin/aplay"
        });
        cmd.args([
            "-q",
            "-D",
            device,
            "-t",
            "raw",
            "-f",
            "S16_LE",
            "-r",
            "24000",
            "-c",
            "1",
            "--period-time=20000",
            "--buffer-time=80000",
        ])
        .stdin(if capture {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(if capture {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null())
        .env("LC_ALL", "C.UTF-8");
        if let Some(path) = config {
            cmd.env("ALSA_CONFIG_PATH", path);
        }
        let connection = Self {
            child: cmd
                .spawn()
                .map_err(|_| "ALSA 오디오를 시작하지 못했어요.")?,
            capture,
        };
        let fd = if capture {
            connection.child.stdout.as_ref().unwrap().as_raw_fd()
        } else {
            connection.child.stdin.as_ref().unwrap().as_raw_fd()
        };
        if unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
            return Err("오디오 송수신 모드를 설정하지 못했어요.".into());
        }
        Ok(Box::new(connection))
    }
    fn ready(&mut self) -> Result<(), String> {
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            _ => Err("USB 오디오 연결을 확인해 주세요.".into()),
        }
    }
}
impl Endpoint for Alsa {
    fn read(&mut self) -> Result<Vec<u8>, String> {
        self.ready()?;
        let mut b = vec![0; BLOCK];
        match self
            .child
            .stdout
            .as_mut()
            .ok_or("마이크 입력을 열지 못했어요.")?
            .read(&mut b)
        {
            Ok(n) if n > 0 => {
                b.truncate(n);
                Ok(b)
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                Ok(Vec::new())
            }
            _ => Err("마이크 연결이 끊겼어요.".into()),
        }
    }
    fn write(&mut self, block: &[u8]) -> Result<bool, String> {
        self.ready()?;
        match self
            .child
            .stdin
            .as_mut()
            .ok_or("스피커 출력을 열지 못했어요.")?
            .write(block)
        {
            Ok(BLOCK) => Ok(true),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                Ok(false)
            }
            _ => Err("스피커 연결이 끊겼어요.".into()),
        }
    }
}
impl Drop for Alsa {
    fn drop(&mut self) {
        // Close the writer first. Normal EOF lets aplay drain without ever
        // touching the global mixer. A capture or interrupted stream stops now.
        self.child.stdin.take();
        self.child.stdout.take();
        let pid = self.child.id();
        if self.child.try_wait().is_ok_and(|s| s.is_some()) {
            return;
        }
        if self.capture && pid > 1 {
            unsafe {
                libc::kill(pid as i32, libc::SIGTERM);
            }
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(if self.capture { 45 } else { 115 }) {
            if self.child.try_wait().is_ok_and(|s| s.is_some()) {
                return;
            }
            thread::sleep(Duration::from_millis(4));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_respeaker_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let cards = p.join("cards");
        fs::write(
            &cards,
            " 0 [HDMI ]: HDA - HDMI\n 1 [USB ]: USB-Audio - regular USB\n",
        )
        .unwrap();
        assert!(card_in(p).is_none());
        fs::write(
            &cards,
            " 0 [HDMI ]: HDA - HDMI\n 2 [ReSpeakerLite ]: USB-Audio - reSpeaker Lite\n",
        )
        .unwrap();
        assert_eq!(
            card_in(p).as_deref(),
            Some("plughw:CARD=ReSpeakerLite,DEV=0")
        );
        fs::write(
            &cards,
            "0 [One ]: reSpeaker Lite\n1 [Two ]: ReSpeaker Lite USB\n",
        )
        .unwrap();
        assert!(card_in(p).is_none());
        fs::write(&cards, "3 [Seeed ]: USB-Audio - XMOS\n").unwrap();
        fs::create_dir(p.join("card3")).unwrap();
        fs::write(p.join("card3/usbid"), "2886:0019\n").unwrap();
        assert_eq!(card_in(p).as_deref(), Some("plughw:CARD=Seeed,DEV=0"));
    }
    #[test]
    fn alsa_file_pcm_without_hardware() {
        // This explicit file/null configuration cannot open a real card.
        if !Path::new("/usr/bin/aplay").is_file() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let cfg = p.join("file.conf");
        let out = p.join("out.raw");
        fs::write(
            &cfg,
            format!(
                r#"pcm.check {{ type file slave.pcm {{ type null }} format "raw" file "{}" }}"#,
                out.display()
            ),
        )
        .unwrap();
        let mut sink = Alsa::device(false, "check", Some(&cfg)).unwrap();
        let data = [15u8; BLOCK];
        for _ in 0..16 {
            let start = Instant::now();
            while !sink.write(&data).unwrap() {
                assert!(start.elapsed() < Duration::from_secs(3));
                thread::sleep(Duration::from_millis(8))
            }
        }
        thread::sleep(Duration::from_millis(90));
        drop(sink);
        let bytes = fs::read(out).unwrap();
        assert!(bytes.len() >= 16 * BLOCK && bytes[..16 * BLOCK].iter().all(|v| *v == 15))
    }
}
