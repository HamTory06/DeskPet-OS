//! Full native assistant checks. All profiles and database rows are disposable.
mod common;
use common::*;
use momo::{
    channel::{dispatch, Target},
    panel::Bridge,
};
use serde_json::json;
use std::{fs, thread, time::Duration};

#[test]
fn no_estimates_no_accounting_no_browser() {
    let f = Fixture::new();
    let s = f.app.state();
    assert!(s.get("budget").is_none() && s["config"].get("usage").is_none());
    assert_eq!(s["native"], "rust");
    assert_eq!(s["config"]["profiles"].as_array().unwrap().len(), 6);
    assert_eq!(s["config"]["ai"]["provider"], "openai");
    assert_eq!(s["config"]["share"], false);
    assert_eq!(s["config"]["mic"], false);
    assert!(!f.dir.path().join("usage.sqlite3").exists());
    assert!(f.app.action(json!({"action":"voice_start"})).is_err());
    let legacy = f.dir.path().join("usage.sqlite3");
    fs::write(&legacy, b"preserve non-ledger bytes").unwrap();
    let restored = persisted(f.dir.path());
    assert!(restored.state().get("budget").is_none());
    assert_eq!(fs::read(legacy).unwrap(), b"preserve non-ledger bytes");
}

#[test]
fn korean_conversation_and_alert_survive_restart() {
    let f = Fixture::new();
    f.setup();
    let initial = f.chat("내일 오후 3시에 거래처 미팅 등록해줘.");
    assert_eq!(initial["items"][0]["title"], "거래처 미팅");
    let changed = f.chat("그거 30분 전에 알려줘.");
    assert_eq!(changed["items"].as_array().unwrap().len(), 1);
    let row = &changed["items"][0];
    assert_eq!(row["rev"], 2);
    assert_eq!(row["lead"], 30);
    assert!(row["notify_at"].as_str().unwrap().contains("14:30"));
    assert!(last(&changed).contains("30분"));
    f.action(
        json!({"action":"planner","name":"timer","arguments":{"title":"빠른 알림","seconds":1}}),
    );
    let due = f.wait(|v| v["alerts"].as_array().unwrap().len() == 1);
    let id = due["alerts"][0]["id"].clone();
    let second = persisted(f.dir.path());
    let s = second.state();
    assert_eq!(s["alerts"][0]["id"], id);
    assert_eq!(s["setup"], true);
    second.action(json!({"action":"ack","id":id})).unwrap();
    assert!(f.app.state()["alerts"].as_array().unwrap().is_empty());
    assert!(second.action(json!({"action":"ack","id":id})).is_err());
    assert!(f.dir.path().join("notebook.sqlite3").is_file());
}

#[test]
fn delete_is_single_use_and_bound_to_change() {
    let f = Fixture::new();
    f.setup();
    let item=f.action(json!({"action":"planner","name":"desk_add","arguments":{"kind":"note","title":"삭제 시험"}}));
    let id = &item["item"]["id"];
    let request =
        json!({"action":"planner","name":"desk_action","arguments":{"id":id,"action":"delete"}});
    let p = f.action(request.clone());
    let token = proposal(&p);
    assert!(f
        .app
        .action(json!({"action":"confirm","id":token,"allow":1}))
        .is_err());
    assert!(f
        .app
        .action(json!({"action":"confirm","id":"wrong","allow":true}))
        .is_err());
    f.choose(token, false);
    assert_eq!(f.app.state()["items"].as_array().unwrap().len(), 1);
    let p = f.action(request.clone());
    let other = persisted(f.dir.path());
    other.action(json!({"action":"planner","name":"desk_edit","arguments":{"id":id,"title":"다른 창에서 수정","rev":1}})).unwrap();
    assert!(f
        .app
        .action(json!({"action":"confirm","id":proposal(&p),"allow":true}))
        .is_err());
    assert_eq!(f.app.state()["items"][0]["title"], "다른 창에서 수정");
    let p = f.action(request);
    let t = proposal(&p).to_owned();
    let mut tasks = vec![];
    for _ in 0..8 {
        let a = f.app.clone();
        let t = t.clone();
        tasks.push(thread::spawn(move || {
            a.action(json!({"action":"confirm","id":t,"allow":true}))
                .is_ok()
        }))
    }
    assert_eq!(
        tasks
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|b| *b)
            .count(),
        1
    );
    assert!(f.app.state()["items"].as_array().unwrap().is_empty());
}
#[test]
fn disconnected_panel_invalidates_pending() {
    let f = Fixture::new();
    f.setup();
    let r = f.action(json!({"action":"power","mode":"poweroff"}));
    f.app.disconnect();
    assert!(f
        .app
        .action(json!({"action":"confirm","id":proposal(&r),"allow":true}))
        .is_err());
    assert_eq!(f.app.hardware.simulated_power.read().unwrap().as_str(), "");
    assert!(dispatch(&f.app, json!({"op":"ready"}), false).is_err());
    assert!(dispatch(&f.app, json!({"op":"state","extra":true}), true).is_err());
    assert!(dispatch(&f.app, json!({"op":"ready"}), true).is_ok());
    assert_eq!(f.app.status()["display"], true);
    assert!(f.app.action(json!({"action":"photo"})).is_err());
    let p = f.action(json!({"action":"power","mode":"reboot"}));
    f.choose(proposal(&p), true);
    assert_eq!(
        f.app.hardware.simulated_power.read().unwrap().as_str(),
        "reboot"
    )
}

#[test]
fn profile_switch_needs_approval_and_does_not_share() {
    let f = Fixture::new();
    f.setup();
    let cfg = json!({"provider":"lmstudio","base_url":"http://127.0.0.1:1234/v1","model":"fixture","auth":"none"});
    let apply = json!({"action":"ai_apply","ai":cfg});
    let p = f.action(apply.clone());
    f.choose(proposal(&p), false);
    assert_eq!(f.app.config()["ai"]["provider"], "openai");
    f.action(json!({"action":"settings","values":{"share":true,"mic":true}}));
    let p = f.action(apply);
    f.choose(proposal(&p), true);
    let config = f.app.config();
    assert_eq!(config["ai"]["provider"], "lmstudio");
    assert_eq!(config["share"], false);
    assert_eq!(config["mic"], false);
    assert!(f.app.action(json!({"action":"voice_start"})).is_err());
    assert_eq!(persisted(f.dir.path()).config()["ai"]["model"], "fixture");
    let p=f.action(json!({"action":"ai_apply","ai":{"provider":"gateway","model":"inside","base_url":"https://unused.example/v1",
        "auth":"api_key","secret":"safe-test-marker","headers":[{"name":"X-Test","value":"fake-header-example"}]}}));
    assert!(!p.to_string().contains("safe-test-marker"));
    f.choose(proposal(&p), true);
    let public = f.app.state().to_string();
    assert!(!public.contains("safe-test-marker") && !public.contains("fake-header-example"));
    assert!(f
        .app
        .action(json!({"action":"chat","text":"safe-test-marker"}))
        .is_err());
    assert_eq!(f.app.config()["ai"]["headers"][0]["saved"], true);
}
#[test]
fn backup_restores_only_safe_fields() {
    let f = Fixture::new();
    f.setup();
    let b = f.action(json!({"action":"backup"}));
    assert_eq!(b["backup"]["config"].as_object().unwrap().len(), 7);
    f.action(json!({"action":"settings","values":{"language":"en","rotation":270,"camera":true,"mic":true,"share":true,"reduceMotion":true}}));
    let r = f.action(json!({"action":"restore","backup":b["backup"]}));
    f.choose(proposal(&r), true);
    let cfg = f.app.config();
    assert_eq!(cfg["rotation"], 90);
    assert_eq!(cfg["language"], "en");
    assert_eq!(cfg["mic"], false);
    assert_eq!(cfg["share"], false);
    assert_eq!(cfg["camera"], false);
    assert!(f
        .app
        .action(json!({"action":"settings","values":{"language":"unsupported"}}))
        .is_err());
    for l in ["ja", "zh-CN", "en", "ko"] {
        f.action(json!({"action":"settings","values":{"language":l}}));
        assert_eq!(persisted(f.dir.path()).config()["language"], l)
    }
}

#[test]
fn damaged_database_is_preserved() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("notebook.sqlite3");
    let bytes = [7u8; 990];
    fs::write(&file, bytes).unwrap();
    let app = persisted(temp.path());
    assert_eq!(app.state()["notebookAvailable"], false);
    assert_eq!(fs::read(file).unwrap(), bytes);
}

#[test]
fn actual_bridge_offscreen_session() {
    let f = Fixture::new();
    let bridge = Bridge::start(Target::Local(f.app.clone()), true);
    let wait = |key: &str, id: u64| {
        for _ in 0..40 {
            let v = bridge
                .messages
                .recv_timeout(Duration::from_secs(4))
                .unwrap();
            if v["type"] == key && (id == 0 || v["id"] == id) {
                return v;
            }
        }
        panic!("Message not delivered")
    };
    wait("state", 0);
    bridge.commands.send(json!({"id":1,"op":"ready"})).unwrap();
    bridge
        .commands
        .send(json!({"id":2,"op":"action","body":{"action":"setup"}}))
        .unwrap();
    assert_eq!(wait("reply", 2)["result"]["ok"], true);
    assert_eq!(wait("state", 0)["state"]["setup"], true);
    assert_eq!(f.app.status()["display"], true);
    bridge.close()
}
