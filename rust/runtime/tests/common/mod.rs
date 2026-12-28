//! All integration tests use disposable, isolated simulator accounts.
#![allow(dead_code)]
use momo::app::Assistant;
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub app: Arc<Assistant>,
}
impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let app = Assistant::open(dir.path(), true).unwrap();
        app.start();
        Self { dir, app }
    }
    pub fn action(&self, body: Value) -> Value {
        self.app.action(body).unwrap()
    }
    pub fn chat(&self, text: &str) -> Value {
        self.action(json!({"action":"chat","text":text}));
        self.wait(|v| v["busy"] == false)
    }
    pub fn wait(&self, check: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let s = self.app.state();
            if check(&s) {
                return s;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "timeout");
            thread::sleep(Duration::from_millis(20))
        }
    }
    pub fn choose(&self, id: &str, allow: bool) -> Value {
        self.action(json!({"action":"confirm","id":id,"allow":allow}))
    }
    pub fn setup(&self) {
        self.action(json!({"action":"setup"}));
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.app.shutdown();
        thread::sleep(Duration::from_millis(130))
    }
}
pub fn proposal(v: &Value) -> &str {
    v["pending"]["id"].as_str().unwrap()
}
pub fn last(v: &Value) -> &str {
    v["history"].as_array().unwrap().last().unwrap()["text"]
        .as_str()
        .unwrap()
}
pub fn persisted(path: &Path) -> Arc<Assistant> {
    Assistant::open(path, true).unwrap()
}
