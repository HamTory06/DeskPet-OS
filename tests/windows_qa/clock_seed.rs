//! A test-only client for the same local Rust API used by the panel. No audio or external models.
use chrono::{Duration as Span, FixedOffset, Timelike, Utc};
use momo::app::Assistant;
use serde_json::{json, Value};
use std::{
    env, fs,
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

fn chat(app: &Arc<Assistant>, text: &str) -> Value {
    app.action(json!({"action":"chat","text":text})).unwrap();
    let started = Instant::now();
    loop {
        let s = app.state();
        assert!(s["pending"].is_null());
        if s["busy"] == false {
            assert_eq!(s["items"].as_array().unwrap().len(), 1);
            return s["items"][0].clone();
        }
        assert!(started.elapsed() < Duration::from_secs(25));
        thread::sleep(Duration::from_millis(80));
    }
}

fn main() {
    let now = Utc::now().with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap());
    let at = now
        .with_hour(15)
        .unwrap()
        .with_minute(0)
        .unwrap()
        .with_second(0)
        .unwrap();
    let due = at - Span::minutes(30);
    assert!(now + Span::minutes(2) < due, "Run before 14:28 KST");
    let dir = PathBuf::from(env::args_os().nth(1).expect("test profile"));
    assert!(dir.is_absolute() && !dir.exists() && dir.ends_with("private-profile"));
    fs::create_dir(&dir).unwrap();
    let app = Assistant::open(&dir, true).unwrap();
    app.start();
    app.action(json!({"action":"settings","values":{"audio":false}}))
        .unwrap();
    app.action(json!({"action":"setup"})).unwrap();
    let first = chat(&app, "오늘 오후 3시에 거래처 미팅 등록해줘.");
    assert_eq!(first["title"], "거래처 미팅");
    assert_eq!(first["at"], at.format("%Y-%m-%dT%H:%M").to_string());
    assert_eq!(first["rev"], 1);
    let saved = chat(&app, "그거 30분 전에 알려줘.");
    assert_eq!(saved["id"], first["id"]);
    assert_eq!(saved["rev"], 2);
    assert_eq!(saved["lead"], 30);
    assert_eq!(
        saved["notify_at"],
        due.format("%Y-%m-%dT%H:%M:%S").to_string()
    );
    let state = app.state();
    assert_eq!(state["version"], "1.0.4");
    for option in ["mic", "camera", "share", "audio"] {
        assert_eq!(state["config"][option], false);
    }
    app.shutdown();
    thread::sleep(Duration::from_millis(250));
    println!("NATIVE_APPOINTMENT_OK");
}
