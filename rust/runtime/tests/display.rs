//! The current screen is measured by the panel, never inferred from a request.
mod common;
use common::*;
use deskpet_agent::Host;
use momo::{
    channel::{dispatch, Target},
    panel::Bridge,
};
use serde_json::{json, Value};
#[cfg(target_os = "linux")]
use std::time::Duration;

fn window(w: u32, h: u32) -> Value {
    json!({"kind":"window","width":w,"height":h,"output":"Window",
         "fallback":false,"modes":["800x480","1024x600","1280x720","1920x1080"]})
}
fn announce(f: &Fixture, body: Value) {
    let reply = dispatch(&f.app, json!({"op":"display_info","body":body}), true).unwrap();
    assert_eq!(reply["ok"], true);
}
fn request(f: &Fixture, q: &str, allow: bool) -> Value {
    f.action(json!({"action":"chat","text":q}));
    let waiting = f.wait(|s| s["pending"].is_object() || s["busy"] == false);
    assert!(
        waiting["pending"].is_object(),
        "No proposal for {q}: {}",
        last(&waiting)
    );
    f.choose(proposal(&waiting), allow);
    f.wait(|s| s["busy"] == false)
}
#[test]
fn display_report_is_trusted_only_from_panel_and_only_current_while_connected() {
    let f = Fixture::new();
    f.setup();
    assert_eq!(f.app.state()["displayInfo"], Value::Null);
    let mut w = window(1366, 768);
    w["raw_edid"] = json!("private-number");
    let frame = json!({"op":"display_info","body":w});
    assert!(dispatch(&f.app, frame.clone(), false).is_err());
    assert!(dispatch(&f.app, json!({"op":"display_config"}), false).is_err());
    assert!(f
        .app
        .action(json!({"action":"display_info","body":w}))
        .is_err());
    assert!(f.app.system("display_info", &w).is_err());
    dispatch(&f.app, frame, true).unwrap();
    let s = f.app.state();
    assert_eq!(s["displayInfo"]["width"], 1366);
    assert_eq!(s["displayInfo"]["height"], 768);
    assert!(!s.to_string().contains("private-number"));
    let v = f
        .app
        .system("os_status", &json!({"section":"display"}))
        .unwrap();
    assert!(v["message"].as_str().unwrap().contains("1366 × 768"));
    assert_eq!(v["data"]["supportedModes"][2], "1280x720");
    assert!(!v.to_string().contains("private-number"));
    assert_eq!(v["data"]["requestedMode"], "auto");
    f.app.disconnect();
    assert!(f.app.state()["displayInfo"].is_null());
}
#[test]
fn native_sizes_are_received_through_the_real_bridge() {
    let f = Fixture::new();
    f.setup();
    let bridge = Bridge::start(Target::Local(f.app.clone()), true);
    bridge.commands.send(json!({"op":"ready"})).unwrap();
    for (w, h) in [
        (800, 480),
        (1280, 720),
        (1920, 1080),
        (1366, 768),
        (1080, 1920),
        (3840, 2160),
        (5120, 1440),
        (1440, 5120),
    ] {
        bridge
            .commands
            .send(json!({"op":"display_info","body":window(w,h)}))
            .unwrap();
        let state = f.wait(|s| s["displayInfo"]["width"] == w && s["displayInfo"]["height"] == h);
        assert_eq!(state["config"]["displayMode"], "auto");
    }
    bridge.close();
}
#[test]
fn only_advertised_preferences_persist_and_unsupported_values_cannot_overwrite_them() {
    let f = Fixture::new();
    f.setup();
    announce(&f, window(800, 480));
    for mode in [
        "1920x1200",
        "99999x99999",
        "1920x1080;",
        "1280x720@120",
        "../test",
        "800X480",
    ] {
        assert!(f
            .app
            .action(json!({"action":"settings","values":{"displayMode":mode}}))
            .is_err());
    }
    assert!(f
        .app
        .action(json!({"action":"settings","values":{"displayOutput":"hdmi"}}))
        .is_err());
    assert_eq!(f.app.config()["displayMode"], "auto");
    let q = "화면 해상도를 1280×720으로 설정해줘";
    let no = request(&f, q, false);
    assert_eq!(no["config"]["displayMode"], "auto");
    let yes = request(&f, q, true);
    assert_eq!(yes["config"]["displayMode"], "1280x720");
    assert_eq!(yes["displayInfo"]["width"], 800);
    assert_eq!(persisted(f.dir.path()).config()["displayMode"], "1280x720");
    announce(&f, window(1280, 720));
    let current = f.chat("현재 해상도 알려줘");
    assert!(last(&current).contains("1280 × 720"));
    let cached = f.action(json!({"action":"backup"}))["backup"].clone();
    assert_eq!(cached["display"]["displayMode"], "1280x720");
    let mut replacement = window(800, 480);
    replacement["modes"] = json!(["800x480"]);
    announce(&f, replacement);
    let pending = f.action(json!({"action":"restore","backup":cached}));
    f.choose(proposal(&pending), true);
    assert_eq!(persisted(f.dir.path()).config()["displayMode"], "auto");
    assert_eq!(
        dispatch(&f.app, json!({"op":"display_config"}), true).unwrap(),
        json!({"ok":true,"displayMode":"auto","displayOutput":"auto","rotation":90})
    );
}
#[test]
fn choosing_the_same_window_preset_after_a_drag_is_an_explicit_request() {
    let f = Fixture::new();
    f.setup();
    announce(&f, window(800, 480));
    let choose = || f.action(json!({"action":"settings","values":{"displayMode":"1280x720"}}));
    assert_eq!(f.app.state()["displayRevision"], 0);
    choose();
    announce(&f, window(1280, 720));
    announce(&f, window(1127, 677));
    assert_eq!(f.app.state()["displayRevision"], 1);
    choose();
    let state = f.app.state();
    assert_eq!(state["displayRevision"], 2);
    assert_eq!(state["displayInfo"]["width"], 1127);
    assert_eq!(state["config"]["displayMode"], "1280x720");
    let bad = json!({"action":"settings","values":{"displayMode":"990x555"}});
    assert!(f.app.action(bad).is_err());
    assert_eq!(f.app.state()["displayRevision"], 2);
}

#[test]
fn monitor_unplug_during_approval_preserves_the_last_safe_setting() {
    let f = Fixture::new();
    f.setup();
    announce(&f, window(800, 480));
    f.action(json!({"action":"chat","text":"화면 해상도를 1920×1080으로 바꿔줘"}));
    let pending = f.wait(|s| s["pending"].is_object());
    let mut changed = window(1024, 600);
    changed["modes"] = json!(["1024x600"]);
    announce(&f, changed);
    f.choose(proposal(&pending), true);
    let stable = f.wait(|s| s["busy"] == false);
    assert_eq!(stable["config"]["displayMode"], "auto");
    assert_eq!(stable["displayInfo"]["height"], 600);
    assert!(!last(&stable).contains("저장했어요"));
}
#[test]
fn native_display_requests_are_localized_and_voice_controls_reject_other_changes() {
    let f = Fixture::new();
    f.setup();
    announce(&f, window(1280, 720));
    for (tag, q) in [
        ("ko", "화면 해상도를 1280×720으로 설정해줘"),
        ("en", "Set screen resolution to 1280×720"),
        ("ja", "画面の解像度を1280×720に設定して"),
        ("zh-CN", "把屏幕分辨率设置为1280×720"),
    ] {
        f.action(json!({"action":"settings","values":{"language":tag,"displayMode":"auto"}}));
        let yes = request(&f, q, true);
        assert_eq!(yes["config"]["displayMode"], "1280x720");
        assert!(last(&yes).contains("1280 × 720"));
        let mut wrong = window(1024, 600);
        wrong["modes"] = json!([{"title":"unsafe"}]);
        assert!(dispatch(&f.app, json!({"op":"display_info","body":wrong}), true).is_err());
        assert_eq!(f.app.state()["displayInfo"]["width"], 1280);
    }
    assert!(f
        .app
        .system(
            "os_control",
            &json!({"action":"displayMode","value":"1234x1111"})
        )
        .is_err());
    assert!(f.app.state()["pending"].is_null());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_hdmi_switch_starts_in_auto_and_response_contains_only_public_fields() {
    use momo::app::Assistant;
    use std::thread;
    let d = tempfile::tempdir().unwrap();
    let app = Assistant::open(d.path(), false).unwrap();
    // No worker start, system command or real screen. Only the service protocol.
    let data = json!({"width":1920,"height":1080,"output":"HDMI-A-1","kind":"hdmi","modes":["1920x1080","1280x720"],
        "outputs":["hdmi","dsi"],"rotation":0,"fallback":false});
    dispatch(&app, json!({"op":"display_info","body":data}), true).unwrap();
    app.action(json!({"action":"settings","values":{"displayMode":"1280x720"}}))
        .unwrap();
    let host = app.clone();
    let result = thread::spawn(move || {
        host.system(
            "os_control",
            &json!({"action":"displayOutput","value":"dsi"}),
        )
    });
    for _ in 0..100 {
        if app.state()["pending"].is_object() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let p = app.state()["pending"].clone();
    assert!(p["id"].is_string());
    app.action(json!({"action":"confirm","id":p["id"],"allow":true}))
        .unwrap();
    assert_eq!(result.join().unwrap().unwrap()["ok"], true);
    assert_eq!(app.config()["displayMode"], "auto");
    assert_eq!(app.config()["displayOutput"], "dsi");
    let report = app
        .system("os_status", &json!({"section":"display"}))
        .unwrap();
    assert_eq!(report["data"]["kind"], "hdmi");
    assert_eq!(report["data"]["width"], 1920);
    assert_eq!(report["data"]["actualRotation"], 0);
    app.shutdown();
}

#[test]
fn ratio_selects_supported_nearest_mode_and_reports_only_live_geometry() {
    let f = Fixture::new();
    f.setup();
    let mut display = window(800, 480);
    display["modes"] = json!([
        "800x480",
        "1920x1080",
        "1280x720",
        "1024x768",
        "800x600",
        "640x480",
        "480x800"
    ]);
    announce(&f, display.clone());
    let check = f
        .app
        .system("os_status", &json!({"section":"display"}))
        .unwrap();
    assert_eq!(check["data"]["aspectRatio"], "5:3");
    assert_eq!(
        check["data"]["supportedRatios"],
        json!(["5:3", "16:9", "4:3", "3:5"])
    );
    let denied = request(&f, "화면 비율을 16:9로 바꿔줘", false);
    assert_eq!(denied["config"]["displayMode"], "auto");
    let yes = request(&f, "화면 비율을 16대9로 설정해줘", true);
    assert!(last(&yes).contains("16:9") && last(&yes).contains("1280 × 720"));
    assert_eq!(yes["config"]["displayMode"], "1280x720");
    assert_eq!(yes["displayInfo"]["aspectRatio"], "5:3");
    assert_eq!(persisted(f.dir.path()).config()["displayMode"], "1280x720");
    display["width"] = json!(1280);
    display["height"] = json!(720);
    announce(&f, display);
    let now = f.chat("현재 화면 비율 알려줘");
    assert!(
        last(&now).contains("16:9") && last(&now).contains("1280 × 720"),
        "{}",
        last(&now)
    );
    assert_eq!(now["displayInfo"]["aspectRatio"], "16:9");
    let reset = request(&f, "화면 비율을 자동으로 바꿔줘", true);
    assert_eq!(reset["config"]["displayMode"], "auto");
}

#[test]
fn approved_ratio_cannot_be_retargeted_by_a_hotplug_or_a_resize() {
    let f = Fixture::new();
    f.setup();
    announce(&f, window(800, 480));
    f.action(json!({"action":"chat","text":"화면 비율을 16:9로 바꿔줘"}));
    let state = f.wait(|s| s["pending"].is_object() || s["busy"] == false);
    assert!(state["pending"]["detail"]
        .as_str()
        .unwrap()
        .contains("1280 × 720"));
    announce(&f, window(1920, 1080));
    f.choose(proposal(&state), true);
    let state = f.wait(|s| s["busy"] == false);
    assert_eq!(state["config"]["displayMode"], "auto");
    assert_eq!(state["displayRevision"], 0);
    let denied = f.chat("화면 비율을 9:16으로 바꿔줘");
    assert_eq!(denied["config"]["displayMode"], "auto");
    assert_eq!(denied["displayRevision"], 0);
    assert!(denied["pending"].is_null());
}

#[test]
fn choose_superwide_or_rotated_aspect_only_from_the_live_list() {
    for (w, h, ratio, target) in [
        (3840, 2160, "32:9", "5120x1440"),
        (2160, 3840, "9:32", "1440x5120"),
    ] {
        let f = Fixture::new();
        f.setup();
        let mut display = window(w, h);
        display["modes"] = json!([format!("{w}x{h}"), "3840x1080", target]);
        announce(&f, display);
        let text = format!("화면 비율을 {ratio}로 바꿔줘");
        let denied = request(&f, &text, false);
        assert_eq!(denied["config"]["displayMode"], "auto");
        let saved = request(&f, &text, true);
        assert_eq!(saved["config"]["displayMode"], target);
        assert_eq!(saved["displayInfo"]["width"], w);
        assert_eq!(persisted(f.dir.path()).config()["displayMode"], target);
    }
}
