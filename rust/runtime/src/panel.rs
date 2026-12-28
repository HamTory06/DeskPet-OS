//! Keep rendering, device audio, requests and asynchronous events independent.
use crate::{channel::Target, Result};
use base64::Engine;
use deskpet_device::audio::{Audio, Command, Feedback};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

struct Link {
    tx: Sender<Value>,
    endpoint: Target,
    audio: Audio,
    stop: Arc<AtomicBool>,
    want_state: AtomicBool,
    muted: AtomicBool,
}
impl Link {
    fn push(&self, v: Value) {
        if self.tx.send(v).is_err() {
            self.stop.store(true, Ordering::Release);
        }
    }
    fn refresh(&self) {
        self.want_state.store(true, Ordering::Release)
    }
    fn sound(&self, data: Command) {
        if let Err(e) = self.audio.send(data) {
            self.push(json!({"type":"error","message":e}));
            let _ = self
                .endpoint
                .call("action", Some(json!({"action":"voice_stop"})));
        }
    }
    fn deactivate(&self) {
        self.muted.store(true, Ordering::Release);
        self.sound(Command::Disconnect);
    }
    fn receive(&self, event: Value) {
        match event["type"].as_str() {
            Some("refresh") => {
                self.refresh();
                return;
            }
            Some("input_hold") => {
                let held = event["active"] == true;
                self.muted.store(held, Ordering::Release);
                self.sound(Command::Hold(held));
                return;
            }
            Some("voice") => {
                let active = event["active"] == true;
                self.muted.store(!active, Ordering::Release);
                self.sound(Command::Voice(active))
            }
            Some("audio") => {
                let s = event["pcm"].as_str().unwrap_or_default();
                if s.len() <= 2_000_000 {
                    if let Ok(pcm) = base64::engine::general_purpose::STANDARD.decode(s) {
                        self.sound(Command::Audio(pcm));
                    }
                }
                return;
            }
            Some("confirm") => {
                self.muted.store(true, Ordering::Release);
                self.sound(Command::Confirm(true));
            }
            Some("done") => {
                self.sound(Command::Finished);
                self.refresh()
            }
            Some("interrupt") => {
                self.sound(Command::Interrupt);
                return;
            }
            Some("disconnect" | "disconnected" | "error") => self.deactivate(),
            _ => {}
        }
        self.push(event);
    }
    fn snapshot(&self) -> bool {
        if let Ok(s) = self.endpoint.call("state", None) {
            let cfg = &s["config"];
            let permitted = cfg["mic"] == true
                && cfg["share"] == true
                && cfg["openai"] == true
                && cfg["ai"]["provider"] == "openai";
            let voice = permitted && s["voice"] == true;
            let confirm = s["pending"].is_object();
            let hold = s["input_hold"] == true;
            self.muted
                .store(!voice || hold || confirm, Ordering::Release);
            self.sound(Command::Permissions {
                enabled: permitted,
                volume: cfg["volume"].as_u64().unwrap_or(28).min(100) as u8,
                sound: cfg["audio"] == true,
            });
            self.sound(Command::Confirm(confirm));
            self.sound(Command::Hold(hold));
            self.sound(Command::Voice(voice));
            self.push(json!({"type":"state","state":s}));
            return true;
        }
        self.receive(json!({"type":"disconnected"}));
        false
    }
    fn work(&self, requests: Receiver<Value>) {
        let mut next = Instant::now();
        let mut ready = false;
        let mut connected = false;
        while !self.stop.load(Ordering::Acquire) {
            if self.want_state.swap(false, Ordering::AcqRel) || Instant::now() >= next {
                let ok = self.snapshot();
                if ready && ok && !connected {
                    let _ = self.endpoint.call("ready", None);
                }
                connected = ok;
                next = Instant::now() + Duration::from_secs(if ok { 20 } else { 1 });
            }
            let mut item = match requests.recv_timeout(Duration::from_millis(20)) {
                Ok(v) => v,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            match item["op"].as_str() {
                Some("action") => {
                    let body = item["body"].take();
                    let action = body["action"].as_str().unwrap_or("").to_owned();
                    if matches!(action.as_str(), "voice_stop" | "stop") {
                        if action == "voice_stop" {
                            self.deactivate();
                        } else {
                            self.sound(Command::Interrupt)
                        }
                    }
                    let outcome = self
                        .endpoint
                        .call("action", Some(body))
                        .unwrap_or_else(|e| json!({"ok":false,"message":e}));
                    self.push(json!({"type":"reply","id":item["id"],"result":outcome}));
                    if !matches!(
                        action.as_str(),
                        "wifi_scan"
                            | "discover"
                            | "test_api"
                            | "ai_test"
                            | "ai_models"
                            | "ai_oauth_start"
                            | "ai_oauth_poll"
                    ) {
                        self.refresh()
                    }
                }
                Some("navigated") => {
                    let data = json!({"nav_id":item["nav_id"],"ok":item["ok"],"destination":item["destination"]});
                    let _ = self.endpoint.call("navigated", Some(data));
                }
                Some("state") => self.refresh(),
                Some("bell") => self.sound(Command::Bell),
                Some("ready") => {
                    ready = true;
                    if self.endpoint.call("ready", None).is_err() {
                        connected = false;
                        self.refresh();
                    }
                }
                Some("close") => break,
                _ => {}
            }
        }
        self.deactivate();
        let _ = self
            .endpoint
            .call("action", Some(json!({"action":"voice_stop"})));
        self.stop.store(true, Ordering::Release);
    }
}

pub struct Bridge {
    pub commands: Sender<Value>,
    pub messages: Receiver<Value>,
    runtime: Arc<Link>,
}

impl Bridge {
    pub fn start(endpoint: Target, mock: bool) -> Self {
        let (ui, events) = mpsc::channel();
        let (queue, requests) = mpsc::channel();
        let (voice, talk) = mpsc::sync_channel::<Feedback>(24);
        let sink = ui.clone();
        let audio = Audio::start(mock, move |ev| match ev {
            Feedback::State(v) => {
                let _ = sink.send(v);
            }
            data => {
                if let Err(mpsc::TrySendError::Full(_)) = voice.try_send(data) {
                    let _ = sink
                        .send(json!({"type":"error","message":"오디오 전송이 지연되고 있어요."}));
                }
            }
        });
        let runtime = Arc::new(Link {
            endpoint,
            audio,
            tx: ui,
            muted: AtomicBool::new(true),
            stop: Arc::new(AtomicBool::new(false)),
            want_state: AtomicBool::new(true),
        });
        let sender = runtime.clone();
        thread::spawn(move || {
            while !sender.stop.load(Ordering::Acquire) {
                let data = match talk.recv_timeout(Duration::from_millis(250)) {
                    Ok(Feedback::Capture(data)) => {
                        if sender.muted.load(Ordering::Acquire) {
                            continue;
                        }
                        json!({"action":"pcm","pcm":base64::engine::general_purpose::STANDARD.encode(data)})
                    }
                    Ok(Feedback::Played(ms)) => json!({"action":"played","ms":ms}),
                    Ok(Feedback::Failure(desc)) => {
                        sender.push(json!({"type":"error","message":desc}));
                        json!({"action":"voice_stop"})
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    _ => continue,
                };
                if let Err(problem) = sender.endpoint.call("action", Some(data)) {
                    sender.deactivate();
                    let _ = sender
                        .endpoint
                        .call("action", Some(json!({"action":"voice_stop"})));
                    sender.push(json!({"type":"error","message":problem}));
                }
            }
        });
        let caller = runtime.clone();
        thread::spawn(move || caller.work(requests));
        let listener = runtime.clone();
        thread::spawn(move || {
            while !listener.stop.load(Ordering::Acquire) {
                let _ = listener.endpoint.listen(&listener.stop, |event| {
                    listener.receive(event);
                    !listener.stop.load(Ordering::Acquire)
                });
                if !listener.stop.load(Ordering::Acquire) {
                    listener.receive(json!({"type":"disconnected"}));
                    thread::sleep(Duration::from_millis(750))
                }
            }
        });
        Self {
            commands: queue,
            messages: events,
            runtime,
        }
    }
    pub fn into_ui(self, simulator: bool) -> Result<()> {
        let result = deskpet_panel::run(simulator, self.messages, self.commands);
        self.runtime.stop.store(true, Ordering::Release);
        self.runtime.deactivate();
        let _ = self
            .runtime
            .endpoint
            .call("action", Some(json!({"action":"voice_stop"})));
        result
    }
    pub fn close(&self) {
        self.runtime.deactivate();
        self.runtime.stop.store(true, Ordering::Release);
    }
}
