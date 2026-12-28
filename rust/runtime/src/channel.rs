//! The PC uses in-process messages. Linux uses a private Unix-domain socket
//! with OS-provided peer credentials. There is no TCP listener.
#[cfg(target_os = "linux")]
use crate::MAX_OUT;
use crate::{app::Assistant, lock, Result, MAX_IN};
use serde_json::{json, Value};
#[cfg(any(target_os = "linux", test))]
use std::io::{BufRead, Read};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

const BAD: &str = "기기 요청을 확인해 주세요.";
const LOST: &str = "비서 서비스에 다시 연결하고 있어요.";

#[derive(Clone)]
pub enum Target {
    Local(Arc<Assistant>),
    #[cfg(target_os = "linux")]
    Panel,
}

impl Target {
    pub fn call(&self, op: &str, body: Option<Value>) -> Result<Value> {
        let mut request = json!({"op":op});
        if let Some(body) = body {
            request["body"] = body
        }
        if serde_json::to_vec(&request).map_err(|_| BAD)?.len() + 1 > MAX_IN {
            return Err("요청이 너무 길어요.".into());
        }
        match self {
            Self::Local(app) => dispatch(app, request, true),
            #[cfg(target_os = "linux")]
            Self::Panel => unix::send(request),
        }
    }
    pub fn listen(&self, stop: &AtomicBool, mut callback: impl FnMut(Value) -> bool) -> Result<()> {
        match self {
            Self::Local(a) => {
                let slot = a.listen()?;
                if !callback(json!({"type":"refresh"})) {
                    return Ok(());
                }
                while !stop.load(Ordering::Acquire) && !a.stopping() {
                    match slot.queue.recv_timeout(Duration::from_millis(230)) {
                        Ok(v) => {
                            if !callback(v) {
                                break;
                            }
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                            return Err(LOST.into())
                        }
                        Err(_) => {}
                    }
                }
                Ok(())
            }
            #[cfg(target_os = "linux")]
            Self::Panel => unix::listen(stop, callback),
        }
    }
}

pub fn dispatch(app: &Arc<Assistant>, mut request: Value, display: bool) -> Result<Value> {
    let size = request.as_object().ok_or(BAD)?.len();
    match (request["op"].as_str(), size) {
        (Some("action"), 2) if request["body"].is_object() => {
            let mut answer = app.action(request["body"].take())?;
            answer["ok"] = json!(true);
            Ok(answer)
        }
        (Some("health"), 1) => Ok(app.status()),
        (Some("display_config"), 1) if display => Ok(app.display_config()),
        (Some("display_info"), 2) if display && request["body"].is_object() => {
            app.display_notice(&request["body"])?;
            Ok(json!({"ok":true}))
        }
        (Some("navigated"), 2) if display && request["body"].is_object() => {
            app.finish_navigation(&request["body"])?;
            Ok(json!({"ok":true}))
        }
        (Some("state"), 1) => {
            if display {
                let mut last = lock(&app.display_ready);
                if last.is_some() {
                    *last = Some(Instant::now())
                }
            }
            Ok(app.state())
        }
        (Some("ready"), 1) if display => {
            *lock(&app.display_ready) = Some(Instant::now());
            Ok(json!({"ok":true}))
        }
        _ => Err(BAD.into()),
    }
}

#[cfg(any(target_os = "linux", test))]
fn read_frame(input: &mut impl BufRead, limit: usize) -> Result<Value> {
    use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
    struct Node(Value);
    struct Parse;
    impl<'de> Deserialize<'de> for Node {
        fn deserialize<D: Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
            input.deserialize_any(Parse)
        }
    }
    impl<'de> Visitor<'de> for Parse {
        type Value = Node;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("bounded device message")
        }
        fn visit_unit<E>(self) -> std::result::Result<Node, E> {
            Ok(Node(Value::Null))
        }
        fn visit_bool<E>(self, v: bool) -> std::result::Result<Node, E> {
            Ok(Node(Value::Bool(v)))
        }
        fn visit_u64<E>(self, v: u64) -> std::result::Result<Node, E> {
            Ok(Node(Value::from(v)))
        }
        fn visit_i64<E>(self, v: i64) -> std::result::Result<Node, E> {
            Ok(Node(Value::from(v)))
        }
        fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<Node, E> {
            if !v.is_finite() {
                return Err(E::custom("non-finite number"));
            }
            Ok(Node(Value::from(v)))
        }
        fn visit_str<E>(self, v: &str) -> std::result::Result<Node, E> {
            Ok(Node(Value::String(v.to_string())))
        }
        fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> std::result::Result<Node, S::Error> {
            let mut values = vec![];
            while let Some(item) = seq.next_element::<Node>()? {
                values.push(item.0)
            }
            Ok(Node(Value::Array(values)))
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<Node, M::Error> {
            let mut values = serde_json::Map::new();
            while let Some(key) = map.next_key::<String>()? {
                if values.contains_key(&key) {
                    return Err(de::Error::custom("duplicate key"));
                }
                values.insert(key, map.next_value::<Node>()?.0);
            }
            Ok(Node(Value::Object(values)))
        }
    }
    let mut line = Vec::new();
    let n = input
        .take((limit + 1) as u64)
        .read_until(b'\n', &mut line)
        .map_err(|_| LOST)?;
    if n == 0 {
        return Err(LOST.into());
    }
    if n > limit || line.last() != Some(&b'\n') {
        return Err(BAD.into());
    }
    let Node(decoded) = serde_json::from_slice(&line).map_err(|_| BAD)?;
    if !decoded.is_object() {
        return Err(BAD.into());
    }
    Ok(decoded)
}

#[cfg(target_os = "linux")]
pub mod unix {
    use super::*;
    use crate::MAX_EVENT;
    use deskpet_device::{
        control::{peer, uid},
        session::SOCKET,
    };
    use std::{
        fs,
        io::{self, BufReader, Write},
        os::unix::{
            fs::{FileTypeExt, MetadataExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
        path::Path,
        sync::atomic::AtomicUsize,
        thread,
    };

    fn write(s: &mut UnixStream, payload: &Value, max: usize) -> Result<()> {
        let mut raw = serde_json::to_vec(payload).map_err(|_| BAD)?;
        if raw.len() >= max {
            return Err(BAD.into());
        }
        raw.push(b'\n');
        s.write_all(&raw).map_err(|_| LOST.into())
    }

    fn open(timeout: u64) -> Result<UnixStream> {
        let c = UnixStream::connect(SOCKET).map_err(|_| LOST)?;
        c.set_read_timeout(Some(Duration::from_secs(timeout)))
            .map_err(|_| LOST)?;
        c.set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(|_| LOST)?;
        let owner = peer(&c).map_err(|_| BAD)?;
        if uid("deskpet") != Some(owner) {
            return Err(BAD.into());
        }
        Ok(c)
    }
    pub fn send(request: Value) -> Result<Value> {
        let timeout = match request["op"].as_str() {
            Some("health") => 3,
            Some("state") => 14,
            _ => 76,
        };
        let mut c = open(timeout)?;
        write(&mut c, &request, MAX_IN)?;
        let result = read_frame(&mut BufReader::new(c), MAX_OUT)?;
        if result["ok"] == false {
            return Err(result["message"].as_str().unwrap_or(BAD).to_owned());
        }
        Ok(result)
    }
    pub fn listen(stop: &AtomicBool, mut callback: impl FnMut(Value) -> bool) -> Result<()> {
        let mut c = open(9)?;
        write(&mut c, &json!({"op":"events"}), MAX_IN)?;
        let mut f = BufReader::new(c);
        while !stop.load(Ordering::Acquire) {
            let event = read_frame(&mut f, MAX_EVENT)?;
            if event["type"] != "ping" && !callback(event) {
                break;
            }
        }
        Ok(())
    }
    struct Watcher(Arc<Assistant>, bool);
    impl Drop for Watcher {
        fn drop(&mut self) {
            if self.1 {
                let mut n = lock(&self.0.display_count);
                *n = n.saturating_sub(1);
                if *n == 0 {
                    self.0.disconnect()
                }
            }
        }
    }
    fn handle(a: Arc<Assistant>, mut c: UnixStream, user: u32, display_uid: u32) -> Result<()> {
        let client = peer(&c).map_err(|_| BAD)?;
        if client != user && client != display_uid && client != 0 {
            return Err(BAD.into());
        }
        let display = client == display_uid;
        c.set_read_timeout(Some(Duration::from_secs(7)))
            .map_err(|_| BAD)?;
        c.set_write_timeout(Some(Duration::from_secs(6)))
            .map_err(|_| BAD)?;
        let request = read_frame(&mut BufReader::new(&c), MAX_IN);
        if request.as_ref().is_ok_and(|r| r == &json!({"op":"events"})) {
            let sub = a.listen()?;
            if display {
                *lock(&a.display_count) += 1;
            }
            let _watch = Watcher(a.clone(), display);
            write(&mut c, &json!({"type":"refresh"}), MAX_EVENT)?;
            while !a.stopping() {
                let event = match sub.queue.recv_timeout(Duration::from_secs(1)) {
                    Ok(msg) => msg,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => json!({"type":"ping"}),
                };
                write(&mut c, &event, MAX_EVENT)?;
            }
            return Ok(());
        }
        let answer = request
            .and_then(|r| dispatch(&a, r, display))
            .unwrap_or_else(|problem| json!({"ok":false,"message":problem}));
        write(&mut c, &answer, MAX_OUT)
    }
    use std::sync::mpsc;
    struct Slot(Arc<AtomicUsize>);
    impl Drop for Slot {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::AcqRel);
        }
    }
    pub fn serve(app: &Arc<Assistant>) -> Result<()> {
        let user = unsafe { libc::geteuid() };
        if user == 0 || Some(user) != uid("deskpet") {
            return Err("비서 전용 계정으로 실행해야 합니다.".into());
        }
        let panel = uid("deskpet-display").ok_or(BAD)?;
        let path = Path::new(SOCKET);
        if let Ok(m) = fs::symlink_metadata(path) {
            if !m.file_type().is_socket() || m.uid() != user {
                return Err(BAD.into());
            }
            fs::remove_file(path).map_err(|_| BAD)?;
        }
        let listener = UnixListener::bind(path).map_err(|_| BAD)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o660)).map_err(|_| BAD)?;
        listener.set_nonblocking(true).map_err(|_| BAD)?;
        let slots = Arc::new(AtomicUsize::new(0));
        while !app.stopping() {
            let mut poll = libc::pollfd {
                fd: std::os::fd::AsRawFd::as_raw_fd(&listener),
                events: libc::POLLIN,
                revents: 0,
            };
            if unsafe { libc::poll(&mut poll, 1, 300) } <= 0 {
                continue;
            }
            match listener.accept() {
                Ok((socket, _)) => {
                    if slots.fetch_add(1, Ordering::AcqRel) >= 16 {
                        slots.fetch_sub(1, Ordering::AcqRel);
                        continue;
                    }
                    let slot = Slot(slots.clone());
                    let app = app.clone();
                    let _ = thread::Builder::new()
                        .name("momo-request".into())
                        .spawn(move || {
                            let _slot = slot;
                            let _ = handle(app, socket, user, panel);
                        });
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                Err(_) => return Err("로컬 연결을 열지 못했어요.".into()),
            }
        }
        drop(listener);
        let _ = fs::remove_file(path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_and_limit() {
        for payload in [
            r#"{"op":"a","op":"b"}"#,
            r#"{"v":{"t":true,"t":false}}"#,
            r#"{"x":1e99999}"#,
            r#"{"s":"\ud800"}"#,
            "[]",
            "1",
            "true",
            "null",
        ] {
            assert!(
                read_frame(&mut format!("{}\n", payload).as_bytes(), 100).is_err(),
                "{payload}"
            )
        }
        let mut data = "{\"v\":\"모모\"}\n{}\n".as_bytes();
        assert_eq!(read_frame(&mut data, 50).unwrap()["v"], "모모");
        assert_eq!(read_frame(&mut data, 3).unwrap(), json!({}));
        assert!(read_frame(&mut "{}\n".as_bytes(), 2).is_err());
        assert!(read_frame(&mut "{}".as_bytes(), 4).is_err());
    }
}
