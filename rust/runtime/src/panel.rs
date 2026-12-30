//! Keep rendering, device audio, requests and asynchronous events independent.
use crate::{channel::Target, Result};
use base64::Engine;
use deskpet_device::audio::{Audio, Command, Feedback};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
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
    approval_epoch: Mutex<u64>,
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
            Some("navigate")
                if matches!(
                    event["destination"].as_str(),
                    Some(
                        "show_source"
                            | "copy_source"
                            | "view_entry"
                            | "notifications"
                            | "find_entries"
                            | "view_day"
                    )
                ) =>
            {
                // A just-completed search or edit may still be queued as a
                // coalesced refresh. Invalidate older in-flight snapshots and
                // supply the local panel with current data before navigation.
                // The destination rechecks the exact URL or entry revision.
                {
                    let mut generation = crate::lock(&self.approval_epoch);
                    *generation = generation.wrapping_add(1);
                }
                self.snapshot();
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
                // The event and state response arrive on different threads.
                // A snapshot fetched before this confirmation must neither
                // unmute the mic nor replace the question with an idle screen.
                let mut generation = crate::lock(&self.approval_epoch);
                *generation = generation.wrapping_add(1);
                self.muted.store(true, Ordering::Release);
                self.sound(Command::Confirm(true));
                self.push(event);
                self.refresh();
                return;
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
        let before = *crate::lock(&self.approval_epoch);
        if let Ok(s) = self.endpoint.call("state", None) {
            self.apply_snapshot(before, s);
            return true;
        }
        self.receive(json!({"type":"disconnected"}));
        false
    }
    fn apply_snapshot(&self, before: u64, s: Value) {
        let generation = crate::lock(&self.approval_epoch);
        if before != *generation {
            self.refresh();
            return;
        }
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
    }
    fn work(&self, requests: Receiver<Value>) {
        let mut next = Instant::now();
        let mut ready = false;
        let mut connected = false;
        let mut last_screen: Option<Value> = None;
        while !self.stop.load(Ordering::Acquire) {
            if self.want_state.swap(false, Ordering::AcqRel) || Instant::now() >= next {
                let ok = self.snapshot();
                if ready && ok && !connected {
                    if let Some(body) = last_screen.as_ref() {
                        let _ = self.endpoint.call("display_info", Some(body.clone()));
                    }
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
                Some("display_info") if item["body"].is_object() => {
                    let body = item["body"].take();
                    if last_screen.as_ref() != Some(&body) || !connected {
                        let changed = self
                            .endpoint
                            .call("display_info", Some(body.clone()))
                            .is_ok();
                        last_screen = Some(body);
                        if !changed {
                            connected = false;
                        }
                        self.refresh();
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
            approval_epoch: Mutex::new(0),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Assistant;

    #[test]
    fn stale_snapshot_cannot_hide_approval_or_resume_input() {
        let home = tempfile::tempdir().unwrap();
        let app = Assistant::open(home.path(), true).unwrap();
        let (tx, rx) = mpsc::channel();
        let link = Link {
            tx,
            endpoint: Target::Local(app),
            audio: Audio::start(true, |_| {}),
            stop: Arc::new(AtomicBool::new(false)),
            want_state: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            approval_epoch: Mutex::new(0),
        };
        let previous = json!({"config":{"mic":true,"share":true,"openai":true,"ai":{"provider":"openai"}},"voice":true,"pending":null});
        let id = *crate::lock(&link.approval_epoch);
        let question = json!({"type":"confirm","pending":{"id":"request-1"}});
        link.receive(question.clone());
        link.apply_snapshot(id, previous.clone());
        assert!(link.muted.load(Ordering::Acquire));
        assert!(link.want_state.load(Ordering::Acquire));
        assert_eq!(rx.try_recv().unwrap(), question);
        assert!(rx.try_recv().is_err());
        let current = *crate::lock(&link.approval_epoch);
        link.apply_snapshot(current, previous);
        assert!(!link.muted.load(Ordering::Acquire));
        assert_eq!(rx.try_recv().unwrap()["type"], "state");
    }
}
