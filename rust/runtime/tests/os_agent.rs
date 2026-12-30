//! Integration of explicit local intents, model tools, permissions and display acknowledgements.
//! Temporary homes, no real model, passwords, power control, camera, or network access.
mod common;
use common::*;
use deskpet_agent::Host;
use momo::channel::dispatch;
use serde_json::{json, Value};
use std::{collections::HashSet, thread, time::Duration};

fn confirm_chat(f: &Fixture, text: &str, allow: bool) -> Value {
    f.action(json!({"action":"chat","text":text}));
    let p = f.wait(|v| v["pending"].is_object() || v["busy"] == false);
    assert!(p["pending"].is_object(), "expected confirmation for {text}");
    f.choose(proposal(&p), allow);
    f.wait(|v| v["busy"] == false)
}

fn system_call(f: &Fixture, args: Value, allow: bool) -> momo::Result<Value> {
    let app = f.app.clone();
    let run = thread::spawn(move || app.system("os_control", &args));
    let pending = f.wait(|s| s["pending"].is_object() || run.is_finished());
    if pending["pending"].is_object() {
        let id = proposal(&pending);
        f.choose(id, allow);
        assert!(f
            .app
            .action(json!({"action":"confirm","id":id,"allow":true}))
            .is_err());
    } else if allow {
        panic!(
            "Command completed without approval: {:?}",
            run.join().unwrap()
        )
    }
    run.join().unwrap()
}

#[test]
fn all_status_tools_use_public_state_only() {
    let f = Fixture::new();
    f.setup();
    let p=f.action(json!({"action":"ai_apply","ai":{"provider":"gateway","model":"safe-model","base_url":"https://local.invalid/hidden-team/v1","auth":"api_key","secret":"forbidden-marker-762","headers":[{"name":"X-Test","value":"local-secret-of-test"}]}}));
    f.choose(proposal(&p), true);
    f.action(json!({"action":"planner","name":"desk_add","arguments":{"kind":"note","title":"private-notebook-marker"}}));
    let state = f.app.state();
    let catalog = state["capabilities"].as_array().unwrap();
    let mut names = HashSet::new();
    let mut n = 0;
    for r in catalog {
        let id = r["id"].as_str().unwrap();
        assert!(names.insert(id), "{id}");
        if r["permission"] == "local_only" {
            assert_eq!(r["available"], false);
        }
        if let Some(section) = id.strip_prefix("os_status.") {
            let reply = f
                .app
                .system("os_status", &json!({"section":section}))
                .unwrap();
            assert_eq!(reply["ok"], true);
            assert_eq!(reply["changed"], false);
            let serialized = reply.to_string();
            for private in [
                "forbidden-marker-762",
                "local-secret-of-test",
                "private-notebook-marker",
                "hidden-team",
                "local.invalid",
                "DeskPet Demo",
                "127.0.0.1",
                "usage.sqlite3",
            ] {
                assert!(
                    !serialized.contains(private),
                    "private value leaked to {section}"
                );
            }
            n += 1;
        }
    }
    assert_eq!(n, 15);
    let tools = f.app.tools();
    let tools = tools.as_array().unwrap();
    for t in [
        "desk_list",
        "desk_add",
        "desk_action",
        "desk_edit",
        "timer",
        "briefing",
        "os_status",
        "os_control",
    ] {
        assert!(tools.iter().any(|row| row["name"] == t), "{t}");
    }
    let control = tools
        .iter()
        .find(|row| row["name"] == "os_control")
        .unwrap();
    for action in control["parameters"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap()
    {
        let id = format!("os_control.{}", action.as_str().unwrap());
        let row = catalog.iter().find(|r| r["id"] == id).unwrap();
        assert_eq!(
            row["permission"],
            deskpet_system::permission(action.as_str().unwrap())
        );
    }
}

#[test]
fn offline_requests_are_verified_in_all_languages() {
    let f = Fixture::new();
    f.setup();
    f.action(json!({"action":"simulate_network","offline":true}));
    for (lang, query, level) in [
        ("ko", "음량 30%로 설정해줘", 30),
        ("en", "Set volume to 31%", 31),
        ("ja", "音量を32%に設定して", 32),
        ("zh-CN", "把音量设置为33%", 33),
    ] {
        f.action(json!({"action":"settings","values":{"language":lang}}));
        let prior = f.app.config()["volume"].clone();
        let blocked = f.chat(query);
        assert_eq!(last(&blocked), deskpet_system::settings_notice(lang));
        assert!(blocked["pending"].is_null());
        assert_eq!(persisted(f.dir.path()).config()["volume"], prior);
        f.action(json!({"action":"settings","values":{"volume":level}}));
        let read = match lang {
            "ko" => "현재 음량 알려줘",
            "en" => "Show the current volume",
            "ja" => "今の音量を教えて",
            _ => "查看当前音量",
        };
        let result = f.chat(read);
        assert_eq!(result["config"]["volume"], level);
        assert!(last(&result).contains(&format!("{level}%")));
        assert_eq!(persisted(f.dir.path()).config()["volume"], level);
    }
    f.action(json!({"action":"settings","values":{"language":"ko"}}));
    let health = f.chat("기기 상태 알려줘");
    assert!(last(&health).contains("CPU"));
    let initial = f.app.config()["brightness"].clone();
    let denied = f.chat("화면 밝기 60%로 바꿔줘");
    assert_eq!(denied["config"]["brightness"], initial);
    assert_eq!(last(&denied), deskpet_system::settings_notice("ko"));
    f.action(json!({"action":"settings","values":{"brightness":60}}));
    let saved = f.chat("현재 화면 밝기 알려줘");
    assert!(last(&saved).contains("60%"));
    assert_eq!(saved["config"]["brightness"], 60);
    assert_eq!(persisted(f.dir.path()).config()["brightness"], 60);
}

#[test]
fn only_manual_settings_can_change_preferences_and_restore_backups() {
    let f = Fixture::new();
    f.setup();
    for (setting, value) in [
        ("volume", json!(62)),
        ("brightness", json!(44)),
        ("audio", json!(false)),
        ("alerts", json!(false)),
        ("rotation", json!(270)),
        ("reduceMotion", json!(true)),
        ("reduceTransparency", json!(true)),
        ("language", json!("ja")),
        ("provider", json!("auto")),
        ("camera", json!(true)),
        ("mic", json!(true)),
        ("share", json!(true)),
    ] {
        let before = f.app.config()[setting].clone();
        let request = json!({"action":setting,"value":value});
        assert!(system_call(&f, request.clone(), false).is_err());
        assert_eq!(f.app.config()[setting], before);
        assert!(f.app.system("os_control", &request).is_err());
        assert!(f.app.state()["pending"].is_null());
        f.action(json!({"action":"settings","values":{(setting):value}}));
        assert_eq!(persisted(f.dir.path()).config()[setting], value);
    }
    assert!(f
        .app
        .system("os_control", &json!({"action":"backup"}))
        .is_err());
    let backup = f.action(json!({"action":"backup"}))["backup"].clone();
    f.action(json!({"action":"settings","values":{"volume":5}}));
    assert!(f
        .app
        .system("os_control", &json!({"action":"restore"}))
        .is_err());
    assert_eq!(f.app.config()["volume"], 5);
    let decision = f.action(json!({"action":"restore","backup":backup}));
    f.choose(proposal(&decision), true);
    let v = persisted(f.dir.path()).config();
    assert_eq!(v["volume"], 62);
    assert_eq!(v["mic"], false);
    assert_eq!(v["share"], false);
    assert_eq!(v["camera"], false);
}
#[test]
fn real_panel_correlation_required_for_navigation() {
    let f = Fixture::new();
    f.setup();
    let socket = f.app.listen().unwrap();
    for accept in [false, true] {
        f.action(json!({"action":"chat","text":"할 일 목록 열어줘"}));
        let request = loop {
            let event = socket.queue.recv_timeout(Duration::from_secs(8)).unwrap();
            if event["type"] == "navigate" {
                break event;
            }
        };
        assert_eq!(request["destination"], "tasks");
        assert_eq!(f.app.state()["busy"], true);
        let response = json!({"op":"navigated","body":{"destination":"tasks","nav_id":request["nav_id"],"ok":accept}});
        assert!(dispatch(&f.app, response.clone(), false).is_err());
        for (key, value) in [
            ("nav_id", json!("expired")),
            ("destination", json!("home")),
            ("ok", json!(1)),
        ] {
            let mut bad = response.clone();
            bad["body"][key] = value;
            assert!(dispatch(&f.app, bad, true).is_err());
        }
        assert_eq!(
            dispatch(&f.app, response.clone(), true).unwrap()["ok"],
            true
        );
        assert!(dispatch(&f.app, response, true).is_err());
        let result = f.wait(|v| v["busy"] == false);
        assert_eq!(last(&result).contains("화면 표시 확인"), accept);
    }
}

#[test]
fn no_unrestricted_runtime_or_private_input_channel() {
    let f = Fixture::new();
    f.setup();
    let cfg = f.app.config();
    for body in [
        json!({"action":"poweroff","allow":true}),
        json!({"action":"mic","value":"yes"}),
        json!({"action":"volume","value":-1}),
        json!({"action":"open","value":"shell"}),
        json!({"action":"wifi_connect","password":"not_permitted"}),
        json!({"action":"ai_provider","value":"https://local.invalid/"}),
        json!({"action":"apply_update","value":"not-allowed.zip"}),
        json!({"action":"keys"}),
        json!({"action":"confirm","value":true}),
        json!({"action":"camera","value":1}),
    ] {
        assert!(f.app.system("os_control", &body).is_err());
    }
    for key in [
        "ip", "wifi", "headers", "config", "history", "user", "private",
    ] {
        assert!(f.app.system("os_status", &json!({"section":key})).is_err());
    }
    for op in ["command", "write", "action", "os_control", "local.api_key"] {
        assert!(dispatch(
            &f.app,
            json!({"op":op,"body":{"action":"os_control","value":"reboot"}}),
            true
        )
        .is_err());
    }
    assert!(f.app.state()["pending"].is_null());
    assert_eq!(f.app.config(), cfg);
    assert_eq!(f.app.hardware.simulated_power.read().unwrap().as_str(), "");
    let s = f.chat("비밀번호는 sample-secret-789");
    assert!(!s.to_string().contains("sample-secret-789"));
}

#[test]
fn simulator_power_and_updates_are_explicit() {
    let f = Fixture::new();
    f.setup();
    for action in ["apply_update", "check_update", "rollback", "photo"] {
        assert!(f
            .app
            .system("os_control", &json!({"action":action}))
            .is_err());
        let public = f.app.state();
        let row = public["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == format!("os_control.{action}"))
            .unwrap();
        assert_eq!(row["available"], false);
    }
    for act in ["reboot", "poweroff"] {
        let prev = f.app.hardware.simulated_power.read().unwrap().clone();
        assert!(system_call(&f, json!({"action":act}), false).is_err());
        assert_eq!(*f.app.hardware.simulated_power.read().unwrap(), prev);
        let result = system_call(&f, json!({"action":act}), true).unwrap();
        assert_eq!(result["data"]["simulated"], true);
        assert_eq!(result["changed"], false);
        assert_eq!(f.app.hardware.simulated_power.read().unwrap().as_str(), act);
    }
}

#[test]
fn pending_alert_ids_do_not_disclose_contents_and_ack_is_confirmed() {
    let f = Fixture::new();
    f.setup();
    f.action(json!({"action":"planner","name":"timer","arguments":{"seconds":1,"title":"private-alarm-2026"}}));
    let s = f.wait(|v| !v["alerts"].as_array().unwrap().is_empty());
    let id = s["alerts"][0]["id"].clone();
    let info = f
        .app
        .system("os_status", &json!({"section":"alerts"}))
        .unwrap();
    assert_eq!(info["data"]["ids"][0], id);
    assert!(!info.to_string().contains("private-alarm-2026"));
    let request = json!({"action":"ack","value":id});
    assert!(system_call(&f, request.clone(), false).is_err());
    assert_eq!(f.app.state()["alerts"][0]["id"], id);
    system_call(&f, request.clone(), true).unwrap();
    assert!(f.app.state()["alerts"].as_array().unwrap().is_empty());
    assert!(f.app.system("os_control", &request).is_err());
}

#[test]
fn disconnect_revokes_confirmation_before_apply() {
    let f = Fixture::new();
    f.setup();
    let device = f.app.clone();
    let task = thread::spawn(move || device.system("os_control", &json!({"action":"reboot"})));
    let p = f.wait(|s| s["pending"].is_object());
    f.app.disconnect();
    assert!(task.join().unwrap().is_err());
    assert!(f
        .app
        .action(json!({"action":"confirm","id":proposal(&p),"allow":true}))
        .is_err());
    assert_eq!(f.app.hardware.simulated_power.read().unwrap().as_str(), "");
}

#[test]
fn localized_permissions_and_errors_do_not_translate_user_text() {
    let f = Fixture::new();
    f.setup();
    f.action(json!({"action":"planner","name":"desk_add","arguments":{"kind":"note","title":"모모를 종료할까요?"}}));
    for (lang, title) in [
        ("en", "Restart now?"),
        ("zh-CN", "重新启动？"),
        ("ja", "再起動しますか？"),
    ] {
        f.action(json!({"action":"settings","values":{"language":lang}}));
        let failure = f.app.action(json!({"action":"voice_start"})).unwrap_err();
        assert!(
            !failure.chars().any(|c| matches!(c, '가'..='힣')),
            "{failure}"
        );
        let pending = f.action(json!({"action":"power","mode":"reboot"}));
        assert_eq!(pending["pending"]["title"], title);
        f.choose(proposal(&pending), false);
        assert_eq!(f.app.state()["items"][0]["title"], "모모를 종료할까요?");
    }
}

#[test]
fn loopback_model_reaches_service_with_exact_user_approval() {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        time::Instant,
    };
    for (allow, action) in [
        (false, "ack_current"),
        (true, "ack_current"),
        (true, "ack_all"),
        (true, "volume"),
    ] {
        let f = Fixture::new();
        f.setup();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let r=f.action(json!({"action":"ai_apply","ai":{"provider":"lmstudio","model":"fixture-momo","base_url":url,"auth":"none"}}));
        f.choose(proposal(&r), true);
        f.action(json!({"action":"settings","values":{"share":true,"language":"en"}}));
        f.action(json!({"action":"planner","name":"timer","arguments":{"seconds":1,"title":"sample alarm"}}));
        f.wait(|s| !s["alerts"].as_array().unwrap().is_empty());
        let before = f.app.config();
        let query = "For this device please acknowledge the current alert now";
        assert!(deskpet_system::parse(query, "en").unwrap().is_empty());
        let api = thread::spawn(move || {
            let start = Instant::now();
            let mut peer = loop {
                if let Ok((stream, _)) = listener.accept() {
                    break stream;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(12),
                    "loopback model did not receive request"
                );
                thread::sleep(Duration::from_millis(30));
            };
            peer.set_read_timeout(Some(Duration::from_secs(7))).unwrap();
            let mut reader = BufReader::new(&mut peer);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("POST /v1/chat/completions "));
            let mut size = 0;
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                let field = line.to_lowercase();
                assert!(!field.starts_with("authorization:"));
                if let Some(n) = field.strip_prefix("content-length:") {
                    size = n.trim().parse().unwrap();
                }
            }
            assert!((1..500_000).contains(&size));
            let mut data = vec![0; size];
            reader.read_exact(&mut data).unwrap();
            let request: Value = serde_json::from_slice(&data).unwrap();
            assert_eq!(request["model"], "fixture-momo");
            assert!(request["messages"].to_string().contains(query));
            let functions = request["tools"].as_array().unwrap();
            assert_eq!(functions.len(), 1);
            assert_eq!(functions[0]["function"]["name"], "os_control");
            let menu = functions[0]["function"]["parameters"]["properties"]["action"]["enum"]
                .as_array()
                .unwrap();
            assert!(!menu.contains(&json!("volume")) && menu.contains(&json!("ack_current")));
            let args = if action == "volume" {
                json!({"action":"volume","value":77})
            } else {
                json!({"action":action})
            }
            .to_string();
            let response=json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"local_call","type":"function","function":{"name":"os_control","arguments":args}}
            ]}}]}).to_string();
            write!(peer,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{}",response.len(),response).unwrap();
        });
        f.action(json!({"action":"chat","text":query}));
        api.join().unwrap();
        let p = f.wait(|v| v["pending"].is_object() || v["busy"] == false);
        assert_eq!(p["config"], before);
        if action == "ack_current" {
            assert!(
                p["pending"]["detail"]
                    .as_str()
                    .is_some_and(|s| s.contains("sample alarm")),
                "{}",
                last(&p)
            );
            f.choose(proposal(&p), allow);
        } else {
            assert!(p["pending"].is_null());
        }
        let result = f.wait(|v| v["busy"] == false);
        let changed = action == "ack_current" && allow;
        assert_eq!(result["alerts"].as_array().unwrap().is_empty(), changed);
        assert_eq!(last(&result).contains("Alert acknowledged."), changed);
        assert_eq!(result["config"], before);
        assert_eq!(persisted(f.dir.path()).config()["volume"], before["volume"]);
    }
}

fn model_listing(f: &Fixture) -> std::net::TcpListener {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let p=f.action(json!({"action":"ai_apply","ai":{"provider":"lmstudio","base_url":url,"auth":"none","model":"base-1"}}));
    f.choose(proposal(&p), true);
    f.action(json!({"action":"settings","values":{"mic":true,"share":true}}));
    server
}

fn receive_model_query(listener: &std::net::TcpListener, available: &[&str]) {
    use std::{
        io::{BufRead, BufReader, Write},
        time::Instant,
    };
    let start = Instant::now();
    let mut peer = loop {
        if let Ok((stream, _)) = listener.accept() {
            break stream;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(10));
    };
    peer.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    let mut reader = BufReader::new(&mut peer);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with("GET /v1/models "));
    loop {
        line.clear();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        assert!(!line.to_ascii_lowercase().starts_with("authorization:"));
    }
    let data = available
        .iter()
        .map(|m| json!({"id":m}))
        .collect::<Vec<_>>();
    let body = json!({"data":data}).to_string();
    write!(peer,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
}
#[test]
fn only_manual_ai_apply_can_change_the_model_and_revoke_sharing() {
    let f = Fixture::new();
    f.setup();
    let server = model_listing(&f);
    let cmd = "AI 모델을 Team/Qwen3:8B로 바꿔줘";
    let before = f.app.config();
    for request in [cmd, "AI 모델 선택 창 열어줘", "AI 제공자를 Claude로 바꿔줘"] {
        let s = f.chat(request);
        assert_eq!(s["config"], before);
        assert!(s["pending"].is_null());
        assert_eq!(
            server.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    for action in [
        json!({"action":"model","value":"Team/Qwen3:8B"}),
        json!({"action":"ai_provider","value":"claude"}),
        json!({"action":"open","value":"models"}),
    ] {
        assert!(f.app.system("os_control", &action).is_err());
        assert_eq!(f.app.config(), before);
    }
    let request = json!({"action":"ai_apply","ai":{"provider":"lmstudio","base_url":format!("http://{}/v1",server.local_addr().unwrap()),"auth":"none","model":"Team/Qwen3:8B"}});
    for allowed in [false, true] {
        let pending = f.action(request.clone());
        f.choose(proposal(&pending), allowed);
        let cfg = persisted(f.dir.path()).config();
        if allowed {
            assert_eq!(cfg["ai"]["model"], "Team/Qwen3:8B");
            assert_eq!(cfg["share"], false);
            assert_eq!(cfg["mic"], false);
        } else {
            assert_eq!(cfg["ai"]["model"], "base-1");
            assert_eq!(cfg["share"], true);
            assert_eq!(cfg["mic"], true);
        }
    }
}
#[test]
fn model_discovery_reports_safe_names_and_never_opens_settings() {
    let f = Fixture::new();
    f.setup();
    let server = model_listing(&f);
    let sub = f.app.listen().unwrap();
    f.action(json!({"action":"chat","text":"모델 목록 새로고침해줘"}));
    let state = f.wait(|s| s["pending"].is_object());
    assert!(server.accept().is_err());
    f.choose(proposal(&state), true);
    receive_model_query(
        &server,
        &[
            "base-1",
            "Team/Qwen3:8B",
            "base-1",
            "https://bad.example",
            "something\nelse",
        ],
    );
    let done = f.wait(|s| s["busy"] == false);
    assert!(sub.queue.try_iter().all(|ev| ev["type"] != "navigate"));
    assert_eq!(done["config"]["ai"]["model"], "base-1");
    assert!(last(&done).contains("Team/Qwen3:8B"));
    assert!(!last(&done).contains("bad.example") && !last(&done).contains("something"));
    assert_eq!(
        server.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
#[test]
fn current_model_test_does_not_accept_an_unlisted_configuration() {
    let f = Fixture::new();
    f.setup();
    let server = model_listing(&f);
    f.action(json!({"action":"chat","text":"AI 연결 테스트해줘"}));
    let p = f.wait(|v| v["pending"].is_object());
    assert!(server.accept().is_err());
    f.choose(proposal(&p), true);
    receive_model_query(&server, &["alternate-model"]);
    let done = f.wait(|v| v["busy"] == false);
    assert!(last(&done).contains("목록"));
    assert_eq!(done["config"]["ai"]["model"], "base-1");
}
#[test]
fn idle_after_blocking_setting_is_identical_to_manual_value() {
    let f = Fixture::new();
    f.setup();
    for v in 40..72 {
        f.action(json!({"action":"settings","values":{"volume":v}}));
        let result = f.chat(&format!("음량 {}%로 설정해줘", v + 1));
        assert_eq!(result["config"]["volume"], v);
        assert_eq!(last(&result), deskpet_system::settings_notice("ko"));
        assert!(last(&f.chat("현재 음량 알려줘")).contains(&format!("{v}%")));
    }
}
#[test]
fn alert_confirmation_cannot_include_a_late_arrival_or_clear_an_unrelated_one() {
    let f = Fixture::new();
    f.setup();
    let add = |name: &str| {
        f.action(json!({"action":"planner","name":"timer","arguments":{"seconds":1,"title":name}}));
    };
    add("first");
    add("second");
    f.wait(|s| s["alerts"].as_array().unwrap().len() == 2);
    assert!(f
        .app
        .system("os_control", &json!({"action":"ack_current"}))
        .is_err());
    assert!(f.app.state()["pending"].is_null());
    let stay = confirm_chat(&f, "알림 모두 확인 처리해줘", false);
    assert_eq!(stay["alerts"].as_array().unwrap().len(), 2);
    add("third");
    f.action(json!({"action":"chat","text":"알림 모두 확인 처리해줘"}));
    let approval = f.wait(|s| s["pending"].is_object());
    assert!(approval["pending"]["detail"]
        .as_str()
        .unwrap()
        .contains("first"));
    f.wait(|s| s["alerts"].as_array().unwrap().len() == 3);
    f.choose(proposal(&approval), true);
    let changed = f.wait(|s| s["busy"] == false);
    assert_eq!(changed["alerts"].as_array().unwrap().len(), 3);
    assert!(!last(&changed).contains("알림을 확인했어요."));
    let done = confirm_chat(&f, "알림 모두 확인 처리해줘", true);
    assert_eq!(done["alerts"].as_array().unwrap().len(), 0);
    assert!(last(&done).contains("3"));
}

#[test]
fn no_manual_agent_screen_or_state_can_be_rescoped_by_a_provider() {
    let f = Fixture::new();
    f.setup();
    let sub = f.app.listen().unwrap();
    let baseline = f.app.config();
    for screen in [
        "settings", "ai", "privacy", "wifi", "display", "search", "health", "system", "language",
        "models", "oauth",
    ] {
        assert!(f
            .app
            .system("os_control", &json!({"action":"open","value":screen}))
            .is_err());
        for verb in [
            "maximize",
            "close_window",
            "minimize",
            "restore_window",
            "scroll_down",
            "scroll_up",
        ] {
            assert!(f
                .app
                .system("os_control", &json!({"action":verb,"value":screen}))
                .is_err());
        }
    }
    assert!(sub
        .queue
        .try_iter()
        .all(|ev| ev["type"] != "navigate" && ev["type"] != "confirm"));
    assert_eq!(baseline, f.app.config());
}

#[test]
fn public_search_from_chat_waits_for_approval_without_model_credentials() {
    let f = Fixture::new();
    f.setup();
    let start = f.app.config();
    let text = "웹에서 내일 성남 날씨 검색해줘";
    f.action(json!({"action":"chat","text":text}));
    let state = f.wait(|s| s["pending"].is_object() || s["busy"] == false);
    assert_eq!(state["pending"]["kind"], "search", "{:?}", state["history"]);
    let detail = state["pending"]["detail"].as_str().unwrap();
    assert!(detail.contains("내일 성남 날씨") && !detail.contains("검색해줘"));
    f.choose(proposal(&state), false);
    let done = f.wait(|s| s["busy"] == false);
    assert_eq!(done["config"], start);
    assert_eq!(done["history"].as_array().unwrap().len(), 1);
    assert_eq!(done["history"][0]["role"], "assistant");
    assert!(!done["history"].to_string().contains("성남"));
}
