//! The real local assistant and request/event threads, a memory-only Rust display,
//! and mock audio. No host clipboard, window, physical devices or billable endpoint.
mod common;
use common::*;
use deskpet_panel::Offscreen;
use momo::{channel::Target, panel::Bridge};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

struct Screen {
    bridge: Bridge,
    panel: Offscreen,
    start: Instant,
    incoming: Vec<Value>,
    acknowledgements: Vec<Value>,
    actions: Vec<String>,
    hold_receipts: bool,
    events: Vec<String>,
}
impl Screen {
    fn attach(f: &Fixture) -> Self {
        let bridge = Bridge::start(Target::Local(f.app.clone()), true);
        let mut link = Self {
            bridge,
            panel: Offscreen::new(true).unwrap(),
            start: Instant::now(),
            incoming: Vec::new(),
            acknowledgements: Vec::new(),
            events: Vec::new(),
            actions: Vec::new(),
            hold_receipts: false,
        };
        link.until(|p| p.panel.page() == "dock" && f.app.status()["display"] == true);
        link
    }
    fn pump(&mut self) {
        while let Ok(msg) = self.bridge.messages.try_recv() {
            if msg["type"] == "navigate" {
                self.incoming.push(msg.clone())
            }
            if msg["type"] == "error" || msg["type"] == "done" {
                self.events.push(msg["type"].as_str().unwrap().to_owned());
            }
            self.panel.receive(msg);
        }
        self.panel.step(self.start.elapsed().as_millis() as u64);
        self.panel.present();
        while let Some(msg) = self.panel.take_output() {
            if msg["op"] == "navigated" {
                self.acknowledgements.push(msg.clone());
                if self.hold_receipts {
                    continue;
                }
            }
            if msg["op"] == "action" {
                self.actions
                    .push(msg["body"]["action"].as_str().unwrap().to_owned());
            }
            self.bridge.commands.send(msg).unwrap();
        }
    }
    #[track_caller]
    fn until(&mut self, mut condition: impl FnMut(&Self) -> bool) {
        let start = Instant::now();
        loop {
            self.pump();
            if condition(self) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(14),
                "panel timed out: page {}, incoming {}, replies {}, events {:?}, actions {:?}",
                self.panel.page(),
                self.incoming.len(),
                self.acknowledgements.len(),
                self.events,
                self.actions
            );
            std::thread::sleep(Duration::from_millis(12));
        }
    }
    fn click(&mut self, x: i32, y: i32) {
        self.panel.tap(x, y);
        self.pump()
    }
    fn approve(&mut self, f: &Fixture) {
        self.until(|s| s.panel.page() == "confirmation" && f.app.state()["pending"].is_object());
        let guard = Instant::now();
        self.until(|s| {
            s.panel.page() == "confirmation" && guard.elapsed() > Duration::from_millis(440)
        });
        assert!(self.acknowledgements.is_empty());
        self.click(652, 388);
    }
    fn completed(&mut self, f: &Fixture, expected: &str, ok: bool) {
        self.until(|s| !s.acknowledgements.is_empty() && f.app.state()["busy"] == false);
        assert_eq!(self.acknowledgements.len(), 1);
        assert_eq!(self.incoming.len(), 1);
        let applied = &self.acknowledgements[0];
        let incoming = &self.incoming[0];
        assert_eq!(applied["destination"], expected);
        assert_eq!(incoming["destination"], expected);
        assert_eq!(applied["ok"], ok);
        assert!(!incoming["nav_id"].as_str().unwrap().is_empty());
        assert_eq!(incoming["nav_id"], applied["nav_id"]);
        assert!(applied["draft"].is_null() && applied["ssid"].is_null());
        let state = f.app.state();
        assert_eq!(state["voice"], false);
        assert_eq!(state["cameraActive"], false);
        for protected in ["mic", "camera", "share", "openai"] {
            assert_eq!(state["config"][protected], false)
        }
        assert!(state["pending"].is_null());
        if ok {
            assert_eq!(
                state["history"].as_array().unwrap().last().unwrap()["role"],
                "assistant"
            );
            assert!(
                !last(&state).contains("확인할 수 없어요"),
                "missing service readback for {expected}"
            );
        }
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        self.bridge.close()
    }
}

#[test]
fn correlated_all_open_destinations_change_the_display() {
    let catalog = deskpet_system::catalog("ko");
    let rows = catalog.as_array().unwrap();
    let mut count = 0;
    for row in rows {
        let id = row["id"].as_str().unwrap();
        let Some(destination) = id.strip_prefix("os_control.open.") else {
            continue;
        };
        if row["permission"] == "local_only" {
            assert!(!deskpet_system::agent_screen(destination));
            continue;
        }
        if destination == "notifications" {
            continue;
        } // Tested with an actual alarm.
        let text = row["example"].as_str().unwrap();
        let planned = deskpet_system::parse(text, "ko").unwrap();
        assert_eq!(
            planned,
            vec![(
                "os_control".to_owned(),
                json!({"action":"open","value":destination})
            )],
            "Expected a local command for {id}"
        );
        let f = Fixture::new();
        f.setup();
        f.action(json!({"action":"simulate_network","offline":true}));
        let mut screen = Screen::attach(&f);
        f.action(json!({"action":"chat","text":text}));
        screen.completed(&f, destination, true);
        let page = screen.panel.page();
        let target = match destination {
            "search_chat" => "chat",
            "book_search" => "keyboard",
            "today" | "events" | "done" | "timers" | "briefings" => "planner",
            other => other,
        };
        assert_eq!(page, target, "Unexpected page for {id}");
        println!("PASS {id} -> {page} acknowledged");
        count += 1;
    }
    assert_eq!(count, 21);
    println!("PASS {count} local screen commands through real Bridge");
}

#[test]
fn editing_state_rejects_real_navigation_without_destroying_input() {
    let f = Fixture::new();
    f.setup();
    f.action(json!({"action":"simulate_network","offline":true}));
    let mut screen = Screen::attach(&f);
    screen.click(396, 407);
    screen.click(706, 40);
    screen.click(457, 102);
    assert_eq!(screen.panel.page(), "keyboard");
    f.action(json!({"action":"chat","text":"할 일 목록 열어줘"}));
    screen.completed(&f, "tasks", false);
    assert_eq!(screen.panel.page(), "keyboard");
    assert_eq!(f.app.state()["items"].as_array().unwrap().len(), 0);
}

#[test]
fn control_center_command_is_a_draft_until_the_user_selects_send() {
    let f = Fixture::new();
    f.setup();
    f.action(json!({"action":"simulate_network","offline":true}));
    let mut screen = Screen::attach(&f);
    screen.click(744, 33);
    assert_eq!(screen.panel.page(), "control_center");
    screen.click(281, 309);
    assert_eq!(screen.panel.page(), "capabilities");
    screen.click(544, 123);
    assert_eq!(screen.panel.page(), "chat");
    assert!(f.app.state()["history"].as_array().unwrap().is_empty());
    assert!(f.app.state()["pending"].is_null());
    assert!(screen.actions.is_empty());
    screen.click(700, 427);
    screen.completed(&f, "notes", true);
    assert_eq!(screen.panel.page(), "notes");
    assert_eq!(screen.actions, ["chat"]);
}

#[test]
fn restricted_screens_and_missing_voice_permission_do_not_prompt_for_access() {
    let f = Fixture::new();
    f.setup();
    f.action(json!({"action":"simulate_network","offline":true}));
    let mut screen = Screen::attach(&f);
    let before = f.app.config();
    for q in [
        "와이파이 “Demo-Test”에 연결해줘",
        "설정 열어줘",
        "로그인 화면 열어줘",
        "카메라 켜줘",
        "음성 대화를 시작해줘",
        "AI 제공자를 오픈봇으로 바꿔줘",
        "AI 제공자를 클로드로 바꿔줘",
        "AI 제공자를 Gemini로 바꿔줘",
        "AI 제공자를 LM Studio로 바꿔줘",
        "AI 제공자를 Ollama로 바꿔줘",
    ] {
        let result = f.chat(q);
        screen.pump();
        assert!(result["pending"].is_null(), "{q}");
        assert_eq!(result["config"], before);
        assert!(screen.incoming.is_empty() && screen.acknowledgements.is_empty());
        assert!(screen.actions.is_empty());
    }
}
#[test]
fn sleep_waits_for_approval_without_submitting_other_inputs() {
    let f = Fixture::new();
    f.setup();
    let mut screen = Screen::attach(&f);
    f.action(json!({"action":"chat","text":"잠들어줘"}));
    screen.approve(&f);
    screen.completed(&f, "sleep", true);
    assert_eq!(screen.panel.page(), "sleep");
    assert_eq!(screen.actions, ["confirm"]);
}
#[test]
fn expression_and_wake_shortcuts_only_change_the_view() {
    for (prompt, destination, field, value, page) in [
        ("행복한 표정 지어줘", "mood", "mood", "happy", "mood"),
        ("잠자기 해제해줘", "wake", "", "", "dock"),
    ] {
        let f = Fixture::new();
        f.setup();
        f.action(json!({"action":"simulate_network","offline":true}));
        let mut screen = Screen::attach(&f);
        assert_eq!(deskpet_system::parse(prompt, "ko").unwrap().len(), 1);
        f.action(json!({"action":"chat","text":prompt}));
        screen.completed(&f, destination, true);
        if !field.is_empty() {
            assert_eq!(screen.incoming[0][field], value)
        }
        if destination == "wake" {
            // The face appears first. Dock visibility follows the asynchronous
            // 'done' event after the service receives the navigation receipt.
            screen.until(|s| s.panel.page() == "dock");
        }
        assert!(screen.actions.is_empty());
        assert_eq!(screen.panel.page(), page);
        assert_eq!(f.app.state()["config"]["ai"]["provider"], "openai");
    }
}

#[test]
fn secret_field_and_draft_keep_their_focus_on_real_navigation_requests() {
    for edit_credential in [true, false] {
        let f = Fixture::new();
        f.setup();
        f.action(json!({"action":"simulate_network","offline":true}));
        let mut screen = Screen::attach(&f);
        let editing = if edit_credential {
            screen.click(603, 410);
            assert_eq!(screen.panel.page(), "ai");
            screen.click(457, 315);
            "keyboard"
        } else {
            screen.click(744, 33);
            screen.click(281, 309);
            screen.click(112, 123);
            "chat"
        };
        assert_eq!(screen.panel.page(), editing);
        f.action(json!({"action":"chat","text":"할 일 목록 열어줘"}));
        screen.completed(&f, "tasks", false);
        assert_eq!(screen.panel.page(), editing);
        assert!(screen.actions.is_empty());
        assert_eq!(f.app.state()["config"]["brightness"], 80);
    }
}

#[test]
fn stale_or_mismatched_receipts_cannot_finish_a_pending_navigation() {
    let f = Fixture::new();
    f.setup();
    f.action(json!({"action":"simulate_network","offline":true}));
    let mut screen = Screen::attach(&f);
    screen.hold_receipts = true;
    f.action(json!({"action":"chat","text":"할 일 목록 열어줘"}));
    screen.until(|s| !s.acknowledgements.is_empty());
    let receipt = screen.acknowledgements[0].clone();
    let target = Target::Local(f.app.clone());
    for (key, bad) in [("nav_id", "expired"), ("destination", "dock")] {
        let mut other = receipt.clone();
        other[key] = json!(bad);
        assert!(target.call("navigated", Some(other)).is_err());
        assert_eq!(f.app.state()["busy"], true);
    }
    screen.bridge.commands.send(receipt.clone()).unwrap();
    screen.completed(&f, "tasks", true);
    assert!(target.call("navigated", Some(receipt)).is_err());
}

#[test]
fn approved_model_lookup_never_opens_settings_or_changes_the_model() {
    use std::{
        io::{BufRead, BufReader, ErrorKind, Write},
        net::TcpListener,
    };
    let f = Fixture::new();
    f.setup();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let preset = json!({"provider":"lmstudio","model":"fixture-momo","auth":"none","base_url":url});
    let apply = f.action(json!({"action":"ai_apply","ai":preset}));
    f.choose(proposal(&apply), true);
    let mut screen = Screen::attach(&f);
    f.action(json!({"action":"chat","text":"모델 목록 불러와줘"}));
    screen.until(|s| s.panel.page() == "confirmation");
    assert_eq!(server.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    screen.approve(&f);
    let mut peer = None;
    screen.until(|_| match server.accept() {
        Ok((stream, addr)) => {
            assert!(addr.ip().is_loopback());
            peer = Some(stream);
            true
        }
        Err(e) if e.kind() == ErrorKind::WouldBlock => false,
        Err(e) => panic!("local model fixture: {e}"),
    });
    let mut peer = peer.unwrap();
    peer.set_nonblocking(false).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    let mut input = BufReader::new(&peer);
    let mut line = String::new();
    input.read_line(&mut line).unwrap();
    assert!(line.starts_with("GET /v1/models HTTP/"));
    loop {
        line.clear();
        assert!(input.read_line(&mut line).unwrap() > 0);
        if line.trim().is_empty() {
            break;
        }
        let lower = line.to_lowercase();
        assert!(!lower.starts_with("authorization:") && !lower.starts_with("x-api-key:"));
    }
    let body =
        json!({"data":[{"id":"fixture-momo"},{"id":"compact:2b"},{"id":"compact:2b"}]}).to_string();
    write!(peer,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
    drop(peer);
    screen.until(|_| f.app.state()["busy"] == false);
    assert!(screen.incoming.is_empty() && screen.acknowledgements.is_empty());
    assert_ne!(screen.panel.page(), "ai");
    assert_ne!(screen.panel.page(), "dialog");
    assert!(last(&f.app.state()).contains("compact:2b"));
    assert_eq!(screen.actions, ["confirm"]);
    assert_eq!(f.app.state()["config"]["ai"]["model"], "fixture-momo");
    assert_eq!(server.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[test]
fn actual_local_commands_acknowledge_painted_views_and_never_write_the_notebook() {
    for (text, dest, value) in [
        ("메모 작성 창 열어줘", "new_entry", json!("note")),
        ("수첩 1번 편집 창 열어줘", "view_entry", json!(1)),
        ("수첩에서 우유 찾아줘", "find_entries", json!("우유")),
        (
            "달력에서 2027-03-01 열어줘",
            "view_day",
            json!("2027-03-01"),
        ),
        (
            "모모 기능에서 타이머 찾아줘",
            "find_capability",
            json!("타이머"),
        ),
        ("수첩 창 크게 해줘", "maximize", json!("planner")),
        ("대화 창 복원해줘", "restore_window", json!("chat")),
        ("모모야 인사해줘", "greet", Value::Null),
    ] {
        let f = Fixture::new();
        f.setup();
        f.action(json!({"action":"simulate_network","offline":true}));
        f.action(json!({"action":"planner","name":"desk_add","arguments":{"kind":"note","title":"우유 사기"}}));
        let before = f.app.state();
        let mut screen = Screen::attach(&f);
        f.action(json!({"action":"chat","text":text}));
        screen.completed(&f, dest, true);
        let request = &screen.incoming[0];
        assert_eq!(request["value"], value, "{text}");
        if dest == "view_entry" {
            assert_eq!(request["rev"], 1);
        }
        if matches!(dest, "view_entry" | "new_entry") {
            assert_eq!(screen.panel.page(), "editor");
        }
        assert_eq!(before["config"], f.app.config());
        assert_eq!(before["items"], f.app.state()["items"]);
    }
}

#[test]
fn sources_are_bound_to_the_actual_latest_result_and_copy_is_confirmed() {
    use deskpet_agent::Host;
    let f = Fixture::new();
    f.setup();
    let mut screen = Screen::attach(&f);
    let url = "https://example.org/current";
    let source = json!({"url":url,"title":"Fixture source","text":"Example only"});
    f.app
        .emit(json!({"type":"done","text":"source result","sources":[source]}));
    f.action(json!({"action":"chat","text":"검색 출처 1번 열어줘"}));
    screen.completed(&f, "show_source", true);
    assert_eq!(screen.incoming[0]["url"], url);
    assert_eq!(screen.panel.page(), "dialog");
    screen.panel.back();
    screen.pump();
    assert!(f
        .app
        .system("os_control", &json!({"action":"copy_source","value":2}))
        .is_err());
    f.action(json!({"action":"chat","text":"검색 출처 1번 주소 복사해줘"}));
    let proposal = f.wait(|s| s["pending"].is_object());
    let pending = &proposal["pending"];
    assert_eq!(pending["kind"], "copy_source");
    assert_eq!(pending["url"], url);
    assert!(pending["detail"].as_str().unwrap().ends_with(url));
    f.choose(pending["id"].as_str().unwrap(), false);
    screen.until(|_| f.app.state()["busy"] == false);
    assert_eq!(screen.incoming.len(), 1);
}
