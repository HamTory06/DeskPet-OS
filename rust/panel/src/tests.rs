//! Headless event tests. All received service data is synthetic and never reaches the network.
use crate::{
    demo,
    draw::*,
    engine::Engine,
    input::{Key as K, Target},
    model::{Action, Action::*, Layout, Page},
    view::View,
    viewport::Viewport,
};
use serde_json::{json, Value};
use std::path::PathBuf;

mod navigation;
mod openbot;

struct Rig {
    e: Engine,
    shots: Option<PathBuf>,
}
impl Rig {
    fn new(simulator: bool, setup: bool) -> Self {
        let mut e = Engine::new(simulator).unwrap();
        let mut state = demo::scene("face", simulator).unwrap().state;
        state["setup"] = json!(setup);
        state["items"] = json!([]);
        state["history"] = json!([]);
        e.receive(json!({"type":"state","state":state}));
        e.model.outgoing.clear();
        let mut s = Self { e, shots: None };
        s.step(400);
        s
    }
    fn capture(&mut self, name: &str) {
        if let Some(root) = std::env::var_os("DESKPET_PANEL_SHOTS") {
            let dir = PathBuf::from(root).join(name);
            std::fs::create_dir(&dir).expect("capture directory must be new");
            self.shots = Some(dir)
        }
    }
    fn shot(&mut self, name: &str) {
        self.step(380);
        if let Some(path) = &self.shots {
            self.e
                .canvas
                .image
                .save_png(path.join(format!("{name}.png")))
                .unwrap()
        }
    }
    fn step(&mut self, ms: u64) {
        self.e.tick(self.e.model.now + ms);
        self.e.draw()
    }
    fn clicked(&mut self, x: i32, y: i32) {
        self.e.pointer_down(x, y);
        self.e.pointer_end(Some((x as f32, y as f32)));
        self.step(30)
    }
    fn tap(&mut self, name: &str) {
        let hit = self
            .e
            .layout
            .find(name)
            .unwrap_or_else(|| panic!("missing {name} at {:?}", self.e.model.page));
        self.clicked(hit.area.cx(), hit.area.cy())
    }
    fn fire(&mut self, action: Action) {
        let hit = self
            .e
            .layout
            .hits
            .iter()
            .find(|h| h.act == action)
            .unwrap_or_else(|| panic!("target not found {action:?}"));
        self.clicked(hit.area.cx(), hit.area.cy())
    }
    fn request(&mut self, name: &str) -> Value {
        let out = &mut self.e.model.outgoing;
        let n = out
            .iter()
            .position(|op| op["body"]["action"] == name)
            .unwrap_or_else(|| panic!("request missing {name}"));
        out.remove(n).unwrap()
    }
    fn reply(&mut self, req: &Value, payload: Value) {
        self.e
            .receive(json!({"type":"reply","id":req["id"],"result":payload}));
        self.step(50)
    }
    fn state(&mut self) {
        let snapshot = self.e.model.state.clone();
        self.e.receive(json!({"type":"state","state":snapshot}));
        self.step(45)
    }
    fn acknowledge(&mut self) {
        let cmd = self.request("settings");
        self.reply(&cmd, json!({"ok":true}));
    }
    fn no_action(&self, name: &str) {
        assert!(
            !self
                .e
                .model
                .outgoing
                .iter()
                .any(|req| req["body"]["action"] == name),
            "unwanted {name}"
        )
    }
    fn pending(&self, id: &str, kind: &str, title: &str, detail: &str) -> Value {
        json!({"id":id,"kind":kind,"title":title,"detail":detail,"expires":self.e.model.time.timestamp()+90})
    }
    fn activate(&mut self, name: &str) {
        self.e.model.show(Page::Settings);
        self.e.model.tab = "voice";
        self.e.model.scroll.remove("ai");
        self.step(300);
        self.fire(Do("ai-provider"));
        self.step(260);
        self.fire(S("ai-select", name.into()));
        self.step(260);
    }
    fn edit(&mut self, target: Target, value: &str) {
        self.e.model.begin_edit(target);
        self.step(20);
        self.e.model.key(K::All);
        self.e.model.enter_text(value);
        self.e.model.key(K::Done);
        self.step(25)
    }
}

#[test]
fn first_boot_dock_shortcuts_and_notebook_roundtrip() {
    let mut s = Rig::new(false, false);
    s.capture("journey");
    s.e.ready();
    s.e.ready();
    assert_eq!(
        s.e.model
            .outgoing
            .iter()
            .filter(|v| v["op"] == "ready")
            .count(),
        1
    );
    s.shot("01-welcome");
    assert_eq!(s.e.model.page, Page::Welcome);
    s.clicked(566, 280);
    let scan = s.request("wifi_scan");
    s.reply(&scan, json!({"ok":true,"networks":[]}));
    assert_eq!(s.e.model.page, Page::Wifi);
    s.shot("02-wifi");
    s.clicked(721, 57);
    assert_eq!(s.e.model.page, Page::Api);
    s.shot("03-api");
    s.clicked(700, 57);
    let offline = s.request("setup");
    s.reply(&offline, json!({"ok":true}));
    assert!(s.e.model.dock());
    s.shot("04-dock");
    s.clicked(396, 408);
    assert_eq!(s.e.model.page, Page::Book);
    s.shot("05-book");
    s.clicked(80, 291);
    assert_eq!(s.e.model.book.filter, "note");
    s.clicked(154, 40);
    assert!(s.e.model.zoom());
    s.shot("05a-zoom");
    s.clicked(144, 30);
    assert!(!s.e.model.zoom());
    s.clicked(104, 40);
    assert!(s.e.model.minimised[1]);
    s.shot("05b-minimised");
    s.clicked(396, 408);
    assert_eq!(s.e.model.book.filter, "note");
    s.shot("05c-return");
    s.clicked(706, 40);
    assert_eq!(s.e.model.book.draft.as_ref().unwrap().kind, "note");
    s.shot("05d-editor");
    s.clicked(457, 102);
    assert!(s.e.model.keyboard.is_some());
    s.shot("06-keyboard");
    for (x, y) in [(59, 299), (485, 297), (59, 299), (485, 297)] {
        s.clicked(x, y)
    }
    assert_eq!(s.e.model.keyboard.as_ref().unwrap().value, "모모");
    s.clicked(731, 42);
    assert_eq!(s.e.model.book.draft.as_ref().unwrap().title, "모모");
    s.shot("07-note");
    s.clicked(699, 435);
    let cmd = s.request("planner");
    assert_eq!(cmd["body"]["name"], "desk_add");
    let mut item = cmd["body"]["arguments"].clone();
    assert_eq!(item["kind"], "note");
    assert_eq!(item["title"], "모모");
    item["id"] = json!(123);
    item["rev"] = json!(1);
    item["done"] = json!(false);
    assert!(
        s.e.model.book.draft.is_some(),
        "do not claim save before reply"
    );
    s.reply(&cmd, json!({"ok":true,"item":item}));
    s.e.model.state["items"] = json!([item]);
    s.state();
    s.step(2600);
    s.shot("08-saved");
    s.clicked(54, 40);
    assert!(s.e.model.dock());
    s.clicked(605, 406);
    assert_eq!(s.e.model.tab, "voice");
    s.shot("09-settings");
    s.clicked(75, 438);
    assert_eq!(s.e.model.tab, "system");
    s.shot("10-system");
    s.clicked(645, 345);
    let q = s.request("power");
    assert_eq!(q["body"]["mode"], "poweroff");
    let proposal = s.pending(
        "halt-01",
        "power",
        "모모를 종료할까요?",
        "열려 있는 대화는 종료돼요.",
    );
    s.reply(&q, json!({"ok":true,"pending":proposal}));
    s.clicked(652, 387);
    s.no_action("confirm");
    s.shot("11-confirm");
    s.clicked(517, 389);
    let decline = s.request("confirm");
    assert_eq!(decline["body"]["allow"], false);
    s.reply(&decline, json!({"ok":true}));
    assert!(s.e.model.pending.is_none());
    s.clicked(350, 345);
    let q = s.request("power");
    assert_eq!(q["body"]["mode"], "reboot");
    let reboot = s.pending(
        "boot-01",
        "power",
        "다시 시작할까요?",
        "열려 있는 대화는 종료돼요.",
    );
    s.reply(&q, json!({"ok":true,"pending":reboot}));
    s.step(400);
    s.clicked(652, 387);
    let confirm = s.request("confirm");
    assert_eq!(confirm["body"]["allow"], true);
    s.e.model.vote("boot-01", true);
    s.no_action("confirm");
    s.reply(&confirm, json!({"ok":true}));
    s.e.receive(json!({"type":"confirm","pending":reboot}));
    assert!(
        s.e.model.pending.is_none(),
        "a consumed approval cannot be replayed"
    );
    assert!(!s.e.model.minimised[1]);
}

#[test]
fn switch_language_through_first_run_and_back() {
    let mut s = Rig::new(true, false);
    s.capture("languages");
    for (tag, name) in crate::locale::LANGUAGES {
        s.clicked(636, 85);
        s.shot(&format!("selector-{tag}"));
        s.fire(S("set-language", tag.into()));
        let cmd = s.request("settings");
        assert_eq!(cmd["body"]["values"]["language"], tag);
        s.reply(&cmd, json!({"ok":true}));
        s.shot(&format!("start-{tag}"));
        assert_eq!(s.e.model.locale().name(), name);
        assert_eq!(s.e.model.page, Page::Welcome);
        assert!(s.e.layout.find(name).is_some());
        assert!(!s
            .e
            .canvas
            .labels
            .iter()
            .any(|v| v.contains("Raspberry Pi") || v.contains("PC ")));
    }
    s.tap("오프라인으로 시작");
    let q = s.request("setup");
    s.reply(&q, json!({"ok":true}));
    s.tap("설정");
    s.fire(Do("language"));
    s.fire(S("set-language", "ko".into()));
    s.acknowledge();
    s.shot("back-ko");
    assert_eq!(s.e.model.locale().tag(), "ko");
}

#[test]
fn all_shipped_scenes_have_localized_labels() {
    let mut c = Canvas::new().unwrap();
    let mut layout = Layout::default();
    let mut missed = std::collections::BTreeSet::new();
    for lang in ["en", "ja", "zh-CN"] {
        for name in [
            "welcome",
            "wifi",
            "api",
            "dock",
            "control",
            "abilities",
            "settings",
            "privacy",
            "system",
            "search",
            "health",
            "book",
            "editor",
            "calendar",
            "chat",
            "permissions",
            "alert",
            "touch",
            "housing",
            "gateway",
            "claude",
            "gemini",
            "lmstudio",
            "ollama",
            "ai-openbot",
            "oauth",
        ] {
            let mut m = demo::scene(&format!("{name}-{lang}"), false).unwrap();
            if name == "touch" {
                m.touches = crate::settings::MARKS
                    .iter()
                    .map(|&(x, y)| (x as f32, y as f32))
                    .collect()
            }
            View {
                c: &mut c,
                m: &m,
                l: &mut layout,
            }
            .paint();
            for label in &c.labels {
                if label.chars().any(|ch| matches!(ch, '가'..='힣')) {
                    missed.insert(format!("{lang} {name} - {label}"));
                }
            }
        }
    }
    assert!(missed.is_empty(), "{missed:?}");
}

#[test]
fn gestures_offsets_and_rounded_panel_coordinates() {
    let mut s = Rig::new(true, true);
    s.tap("설정");
    s.tap("화면과 소리");
    s.step(400);
    s.e.wheel(448, 353, -240);
    s.step(35);
    assert_eq!(s.e.model.position("settings"), 240);
    let b = s.e.layout.find("음량").unwrap().area;
    let start = b.x + 14 + ((b.w - 28) as f32 * 0.28).round() as i32 + 8;
    s.e.pointer_down(start, b.cy());
    assert_eq!(s.e.model.setting("volume"), 28);
    for dx in [13, 42, 80, 41, 97] {
        s.e.pointer_move(start + dx, b.cy(), false);
        let expected = 28. + 100. * (dx as f32) / (b.w - 28) as f32;
        assert!((s.e.model.setting("volume") as f32 - expected).abs() <= 1.);
        s.no_action("settings");
    }
    s.e.pointer_end(Some(((start + 97) as f32, b.cy() as f32)));
    let q = s.request("settings");
    assert_eq!(q["body"]["values"]["volume"], 78);
    s.reply(&q, json!({"ok":true}));
    s.e.wheel(448, 353, 240);
    s.step(35);
    let b = s.e.layout.find("밝기").unwrap().area;
    s.e.pointer_down(b.cx(), b.cy());
    s.e.pointer_move(b.cx(), b.cy() - 55, false);
    s.e.pointer_end(Some((b.cx() as f32, (b.cy() - 55) as f32)));
    s.no_action("settings");
    assert_eq!(s.e.model.setting("brightness"), 80);
    assert_eq!(s.e.model.position("settings"), 55);
    s.e.model.scroll.insert("settings", 0);
    s.step(50);
    s.clicked(b.x + 1, b.cy());
    s.acknowledge();
    assert_eq!(s.e.model.setting("brightness"), 10);
    s.tap("검사");
    assert_eq!(s.e.model.page, Page::Check);
    for (x, y) in [
        (56.668, 57.602),
        (741.668, 57.602),
        (398.332, 239.398),
        (56.668, 421.801),
        (741.668, 421.801),
    ] {
        s.e.pointer_down(x as i32, y as i32);
        s.e.pointer_end(Some((x, y)));
        s.step(50)
    }
    assert_eq!(s.e.model.touches.len(), 5);
    let p = s.e.model.touches[2];
    let err = (p.0 - 400.).hypot(p.1 - 240.);
    assert!(err < 1.78 && err > 1.76);
    assert_eq!(Viewport::fit(1600, 960).point(190., 124.), (95., 62.));
    assert_eq!(Viewport::fit(1280, 720).point(640., 360.), (400., 240.));
    assert!(Viewport::fit(1280, 720).point(1., 1.).0 < 0.);
}

#[test]
fn disconnected_approval_and_camera_privacy() {
    let mut s = Rig::new(false, true);
    let p = s.pending("test-1", "photo", "사진 한 장을 촬영할까요?", "설정");
    s.e.receive(json!({"type":"confirm","pending":p}));
    s.step(400);
    s.e.pointer_down(652, 387);
    let newer = s.pending(
        "test-2",
        "power",
        "다시 시작할까요?",
        "열려 있는 대화는 종료돼요.",
    );
    s.e.receive(json!({"type":"confirm","pending":newer}));
    s.step(390);
    s.e.pointer_end(Some((652., 387.)));
    s.no_action("confirm");
    s.e.receive(json!({"type":"disconnected"}));
    s.step(10);
    assert!(s.e.model.pending.is_none());
    assert_eq!(s.request("voice_stop")["op"], "action");
    s.e.receive(json!({"type":"photo","jpeg":"invalid"}));
    assert!(s.e.model.photo.is_none());
    assert!(!s.e.model.sent_ready);
}

#[test]
fn providers_lock_domains_require_intent_and_keep_credentials_private() {
    let mut s = Rig::new(true, true);
    s.capture("ai");
    for (name, _) in crate::connection::PROFILES {
        s.activate(name);
        let custom = matches!(name, "gateway" | "lmstudio" | "ollama" | "openbot");
        assert_eq!(s.e.model.ai.profile["provider"], name);
        assert_eq!(s.e.model.ai_edit(Target::Ai("base_url")).is_some(), custom);
        assert_eq!(
            s.e.model.ai_edit(Target::Ai("model")).is_some(),
            name != "openai"
        );
        assert!(s.e.layout.find("연결 테스트").is_some());
        assert!(s.e.layout.find("변경 사항 적용").is_some());
        assert!(!s.e.canvas.labels.iter().any(|v| v.contains('$')
            || v.contains("요금")
            || (name != "openbot" && v.contains("토큰"))));
        s.shot(name);
    }
    s.activate("gateway");
    s.fire(Entry(Target::Ai("base_url")));
    s.e.model.enter_text("https://gateway.example/v1");
    s.e.model.key(K::Done);
    s.step(30);
    s.edit(Target::Ai("model"), "test-only");
    s.fire(Do("ai-header"));
    s.fire(S("ai-header-set", "x-api-key".into()));
    s.fire(Entry(Target::Ai("secret")));
    assert!(s.e.model.keyboard.as_ref().unwrap().secret);
    let temporary = "fixture-secret-never-shared";
    s.e.model.enter_text(temporary);
    s.e.model.key(K::All);
    s.step(55);
    assert!(s.e.model.keyboard.as_ref().unwrap().copied().is_none());
    assert!(s
        .e
        .model
        .keyboard
        .as_ref()
        .unwrap()
        .displayed()
        .chars()
        .all(|ch| ch == '•'));
    s.e.model.key(K::Done);
    s.step(330);
    let hidden = s.e.canvas.image.data().to_vec();
    s.fire(Do("ai-eye"));
    s.step(200);
    assert_ne!(
        s.e.canvas.image.data(),
        hidden.as_slice(),
        "explicit reveal failed"
    );
    s.step(8001);
    assert!(
        s.e.canvas.image.data() == hidden.as_slice(),
        "automatic remasking failed"
    );
    s.no_action("ai_apply");
    s.no_action("ai_test");
    s.e.wheel(490, 290, -340);
    s.step(40);
    s.fire(Do("ai-add-header"));
    assert_eq!(
        s.e.model.keyboard.as_ref().unwrap().target,
        Target::Header(0, false)
    );
    s.e.model.enter_text("X-Assistant");
    s.e.model.key(K::Done);
    s.edit(Target::Header(0, true), "demo-value");
    s.fire(Do("ai-test"));
    let q = s.request("ai_test");
    let body = &q["body"]["ai"];
    assert_eq!(body["header"], "x-api-key");
    assert_eq!(body["secret"], temporary);
    assert_eq!(body["headers"][0]["name"], "X-Assistant");
    assert_eq!(body["headers"][0]["value"], "demo-value");
    s.reply(&q, json!({"ok":true,"message":"연결됨"}));
    s.e.model.back();
    s.step(20);
    s.e.wheel(400, 261, 2000);
    s.step(30);
    s.fire(Do("ai-models"));
    let list = s.request("ai_models");
    s.reply(&list, json!({"ok":true,"models":["new-model","second"]}));
    s.fire(S("ai-model-set", "new-model".into()));
    s.fire(Do("ai-apply"));
    let apply = s.request("ai_apply");
    assert_eq!(apply["body"]["ai"]["model"], "new-model");
    let consent = s.pending(
        "ai-01",
        "ai",
        "AI 연결을 적용할까요?",
        "Gateway · new-model",
    );
    s.reply(&apply, json!({"ok":true,"pending":consent}));
    assert_eq!(s.e.model.active_ai(), "openai");
    s.e.model.vote("ai-01", true);
    s.no_action("confirm");
    s.step(380);
    s.fire(Vote("ai-01".into(), true));
    let yes = s.request("confirm");
    s.reply(&yes, json!({"ok":true}));
    assert!(s.e.model.ai.secret.is_empty());
    let mut actual = body.clone();
    actual.as_object_mut().unwrap().remove("secret");
    actual["headers"] = json!([]);
    actual["model"] = json!("new-model");
    actual["key_set"] = json!(true);
    s.e.model.state["config"]["ai"] = actual.clone();
    s.e.model.state["config"]["profiles"][3] = actual;
    s.state();
    assert_eq!(s.e.model.active_ai(), "gateway");
    assert!(s.e.model.ai.secret.is_empty());
    assert!(!s.e.model.ai.dirty);
    s.edit(Target::Ai("secret"), "ephemeral-example");
    s.edit(Target::Ai("base_url"), "https://new-gateway.example/v1");
    assert!(
        s.e.model.ai.secret.is_empty(),
        "typed secret cannot follow an endpoint change"
    );
    assert_eq!(s.e.model.ai.profile["key_set"], false);
    s.e.model.home(true);
    s.step(270);
    assert!(!s.e.layout.hits.iter().any(|h| h.act == Do("voice")));
}

#[test]
fn optional_device_login_observes_poll_timing_and_stale_replies() {
    let mut s = Rig::new(false, true);
    s.activate("gateway");
    s.edit(Target::Ai("base_url"), "https://assistant.example/v1");
    s.fire(Do("ai-auth"));
    s.fire(S("ai-auth-set", "oauth".into()));
    s.edit(Target::Ai("client_id"), "deskpet-test-client");
    s.edit(Target::Ai("device_url"), "https://sign-in.example/device");
    s.edit(Target::Ai("token_url"), "https://sign-in.example/token");
    s.edit(Target::Ai("scope"), "profile");
    s.e.wheel(450, 305, -1200);
    s.step(140);
    s.fire(Do("ai-sign-in"));
    let cmd = s.request("ai_oauth_start");
    assert_eq!(cmd["body"]["ai"]["header"], "bearer");
    assert_eq!(cmd["body"]["ai"]["secret"], "");
    let challenge = json!({"ok":true,"oauth":{"id":"login-demo","user_code":"DEMO-123",
        "verification_uri":"https://sign-in.example/verify","interval":4,"expires_in":120}});
    s.reply(&cmd, challenge.clone());
    assert!(s.e.model.ai.login.is_some());
    s.step(3800);
    s.no_action("ai_oauth_poll");
    s.step(175);
    let first = s.request("ai_oauth_poll");
    assert_eq!(first["body"]["id"], "login-demo");
    s.step(4500);
    s.no_action("ai_oauth_poll");
    s.reply(&first, json!({"ok":true,"status":"pending","interval":8}));
    s.step(7850);
    s.no_action("ai_oauth_poll");
    s.step(160);
    let second = s.request("ai_oauth_poll");
    s.fire(Do("oauth-cancel"));
    let cancel = s.request("ai_oauth_cancel");
    assert_eq!(cancel["body"]["id"], "login-demo");
    s.reply(&cancel, json!({"ok":true}));
    s.reply(&second, json!({"ok":true,"status":"authorized"}));
    assert!(!s.e.model.ai.login.is_some());
    assert_ne!(s.e.model.ai.profile["oauth_connected"], true);
    s.fire(Do("ai-sign-in"));
    let begin = s.request("ai_oauth_start");
    s.reply(&begin, challenge);
    s.step(4001);
    let ok = s.request("ai_oauth_poll");
    s.reply(&ok, json!({"ok":true,"status":"authorized"}));
    assert!(s.e.model.ai.login.is_none() && s.e.model.ai.profile["oauth_connected"] == true);
    s.no_action("ai_apply");
    assert_eq!(s.e.model.active_ai(), "openai");
}

#[test]
fn voice_requires_permissions_and_close_sends_stop() {
    let mut s = Rig::new(true, true);
    s.e.model.state["config"]["openai"] = json!(true);
    s.state();
    s.tap("음성 대화");
    s.no_action("voice_start");
    s.step(260);
    s.tap("전송 허용");
    s.acknowledge();
    s.step(260);
    s.no_action("voice_start");
    s.tap("마이크 허용");
    s.acknowledge();
    let request = s.request("voice_start");
    s.reply(&request, json!({"ok":true}));
    s.e.receive(json!({"type":"voice","active":true}));
    s.e.receive(json!({"type":"device_audio","active":true,"capturing":true,
        "input_level":0.6,"playing":false}));
    s.step(110);
    assert_eq!(s.e.model.motion.mode, "listening");
    s.e.receive(json!({"type":"device_audio","active":true,"capturing":true,
        "output_level":0.0,"playing":true}));
    s.step(300);
    s.step(130);
    let closed = s.e.canvas.image.data().to_vec();
    s.e.receive(json!({"type":"device_audio","active":true,"capturing":true,
        "output_level":0.9,"playing":true}));
    s.step(120);
    assert_eq!(s.e.model.motion.mode, "speaking");
    assert!(s.e.model.motion.amp > 0.7);
    let output = s.e.canvas.image.data();
    let changed = (280..365)
        .flat_map(|y| (344..456).map(move |x| (y * 800 + x) * 4))
        .filter(|&i| closed[i + 1].abs_diff(output[i + 1]) > 100)
        .count();
    assert!(changed > 900);
    s.e.model.set_visible(false);
    s.request("voice_stop");
    assert!(!s.e.model.visible && !s.e.model.mic());
    s.e.model.set_visible(true);
    assert!(!s.e.model.mic());
}

#[test]
fn a_pending_alert_cannot_replace_a_privacy_decision() {
    let mut s = Rig::new(false, true);
    let p = s.pending("permit", "share", "조회 결과를 전송할까요?", "수첩 1건");
    s.e.receive(json!({"type":"confirm","pending":p}));
    let alarm = json!({"id":89,"title":"오전 브리핑","at":"2026-12-29T08:00"});
    s.e.receive(json!({"type":"alert","alert":alarm}));
    s.step(400);
    s.no_action("ack");
    assert!(s.e.model.alert.is_none());
    s.fire(Vote("permit".into(), false));
    let req = s.request("confirm");
    assert_eq!(req["body"]["allow"], false);
    s.reply(&req, json!({"ok":true}));
    s.step(400);
    assert!(s.e.model.alert.is_some());
    assert_eq!(
        s.e.model
            .outgoing
            .iter()
            .filter(|v| v["op"] == "bell")
            .count(),
        1
    );
    s.e.receive(json!({"type":"alert","alert":alarm}));
    s.step(20);
    s.tap("알림 확인");
    let ok = s.request("ack");
    s.reply(&ok, json!({"ok":true}));
    assert!(s.e.model.alert.is_none());
    assert_eq!(
        s.e.model
            .outgoing
            .iter()
            .filter(|v| v["op"] == "bell")
            .count(),
        1
    );
}

#[test]
fn hidden_and_unapproved_photo_data_is_dropped() {
    let mut s = Rig::new(false, true);
    s.e.model.state["config"]["camera"] = json!(true);
    // A single neutral 1×1 grayscale JPEG. The fixture is generated in memory.
    let mut bytes = vec![0xff, 0xd8, 0xff, 0xdb, 0, 67, 0];
    bytes.extend([1u8; 64]);
    bytes.extend([0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0]);
    for table in [0, 0x10] {
        bytes.extend([0xff, 0xc4, 0, 20, table, 1]);
        bytes.extend([0u8; 16]);
    }
    bytes.extend([0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 0x3f, 0xff, 0xd9]);
    use base64::Engine as _;
    let payload =
        json!({"type":"photo","jpeg":base64::engine::general_purpose::STANDARD.encode(bytes)});
    s.e.receive(payload.clone());
    assert!(s.e.model.photo.is_none());
    let p = s.pending("one", "photo", "한 장 촬영", "기기 미리 보기");
    s.e.receive(json!({"type":"confirm","pending":p}));
    s.step(500);
    s.fire(Vote("one".into(), true));
    let req = s.request("confirm");
    s.reply(&req, json!({"ok":true}));
    s.e.receive(payload.clone());
    assert!(s.e.model.photo.is_some());
    s.step(30_001);
    assert!(s.e.model.photo.is_none());
    s.e.receive(payload);
    assert!(s.e.model.photo.is_none());
}

#[test]
fn backup_filters_reject_secrets_and_abnormal_fields() {
    let settings = json!({"format":"deskpet-prefs-1","config":{
        "volume":17,"brightness":85,"rotation":270,"audio":true,"alerts":false,
        "reduceMotion":true,"reduceTransparency":true,"language":"ja"}});
    assert!(crate::platform::valid_preferences(&settings));
    for key in [
        "openai", "mic", "camera", "share", "api_key", "headers", "url", "secret",
    ] {
        let mut copy = settings.clone();
        copy["config"][key] = json!("fixture");
        assert!(!crate::platform::valid_preferences(&copy));
    }
}

#[test]
fn large_notebook_and_leap_day_have_bounded_interaction_areas() {
    let mut s = Rig::new(false, true);
    s.e.model.state["items"]=Value::Array((0..5000).map(|i|json!({
        "id":i+1,"rev":2,"kind":"task","title":format!("개인 일정 {i:04}"),"done":false,"repeat":"none",
        "at":"2028-02-29T15:00","lead":30
    })).collect());
    s.e.model.book.filter = "all";
    s.e.model.show(Page::Book);
    s.step(300);
    assert!(s.e.layout.hits.len() < 32);
    s.e.wheel(433, 205, -700000);
    s.step(50);
    s.e.model.book.query = "개인일정４９９９".into();
    s.step(25);
    s.tap("개인 일정 4999");
    assert_eq!(s.e.model.book.draft.as_ref().unwrap().id, Some((5000, 2)));
    s.tap("날짜");
    s.fire(N(
        "day",
        chrono::Datelike::num_days_from_ce(&chrono::NaiveDate::from_ymd_opt(2028, 2, 29).unwrap())
            as i64,
    ));
    s.tap("수정 저장");
    let command = s.request("planner");
    assert_eq!(command["body"]["arguments"]["at"], "2028-02-29T15:00");
    assert_eq!(command["body"]["arguments"]["rev"], 2);
    assert_eq!(command["body"]["name"], "desk_edit");
}

#[test]
fn touch_keyboards_commit_text_in_all_four_locales() {
    let mut s = Rig::new(false, true);
    s.capture("ime");
    for (lang, keys, expected) in [
        ("ja", "もも", "もも"),
        ("zh-CN", "nihao", "你好"),
        ("en", "momo", "momo"),
        ("ko", "ㅁㅗㅁㅗ", "모모"),
    ] {
        s.e.model.state["config"]["language"] = json!(lang);
        s.e.model.chat.clear();
        s.e.model.show(Page::Chat);
        s.step(270);
        s.fire(Entry(Target::Chat));
        for ch in keys.chars() {
            s.fire(Key(K::Char(ch)))
        }
        s.shot(&format!("keyboard-{lang}"));
        assert!(s.e.model.chat.is_empty(), "text not committed until Done");
        if lang == "zh-CN" {
            s.fire(Key(K::Candidate(0)));
            assert_eq!(s.e.model.keyboard.as_ref().unwrap().value, "你好");
        }
        s.fire(Key(K::Done));
        assert_eq!(s.e.model.chat, expected);
        s.fire(Do("send"));
        let request = s.request("chat");
        assert_eq!(request["body"]["text"], expected);
        s.reply(&request, json!({"ok":true}));
    }
}

#[test]
fn revisions_prevent_stale_row_events_and_approval_does_not_skip_reload() {
    let mut s = Rig::new(false, true);
    s.e.model.state["items"] =
        json!([{"id":12,"kind":"note","title":"변경 전","rev":3,"repeat":"none"}]);
    s.e.model.book.filter = "note";
    s.e.model.show(Page::Book);
    s.step(260);
    let b = s.e.layout.find("변경 전").unwrap().area;
    s.e.pointer_down(b.cx(), b.cy());
    s.e.model.state["items"][0]["rev"] = json!(4);
    s.e.model.state["items"][0]["title"] = json!("변경 후");
    s.state();
    s.e.pointer_end(Some((b.cx() as f32, b.cy() as f32)));
    assert!(s.e.model.book.draft.is_none());
    s.tap("변경 후");
    s.tap("삭제");
    let cmd = s.request("planner");
    assert_eq!(
        cmd["body"]["arguments"],
        json!({"id":12,"rev":4,"action":"delete"})
    );
    let pending = s.pending("first", "delete", "수첩에서 삭제할까요?", "변경 후");
    s.reply(&cmd, json!({"ok":true,"pending":pending}));
    s.fire(Vote("first".into(), false));
    let decline = s.request("confirm");
    s.reply(&decline, json!({"ok":true}));
    assert!(s.e.model.book.draft.is_some());
    s.tap("삭제");
    let cmd = s.request("planner");
    let pending = s.pending("second", "delete", "수첩에서 삭제할까요?", "변경 후");
    s.reply(&cmd, json!({"ok":true,"pending":pending}));
    s.step(380);
    s.fire(Vote("second".into(), true));
    assert!(s.e.model.book.draft.is_some());
    let approved = s.request("confirm");
    s.reply(&approved, json!({"ok":true}));
    assert!(s.e.model.book.draft.is_none());
}

#[test]
fn notebook_pickers_emit_exact_date_repeat_lead_and_seconds() {
    let mut s = Rig::new(false, true);
    s.e.model.show(Page::Book);
    s.step(270);
    s.fire(Do("new-record"));
    s.edit(Target::Title, "거래처 미팅");
    s.fire(Do("pick-date"));
    s.fire(N("relative-day", 1));
    s.fire(Do("pick-time"));
    s.fire(N("clock", 900));
    s.fire(Do("set-time"));
    s.fire(Do("pick-repeat"));
    s.fire(S("repeat", "weekly".into()));
    s.fire(Do("pick-lead"));
    s.fire(S("lead", "30".into()));
    s.fire(Do("save-record"));
    let add = s.request("planner");
    let item = &add["body"]["arguments"];
    let tomorrow = s.e.model.time.date_naive().succ_opt().unwrap();
    assert_eq!(item["at"], format!("{tomorrow}T15:00"));
    assert_eq!(item["lead"], 30);
    assert_eq!(item["repeat"], "weekly");
    s.reply(&add, json!({"ok":true,"item":item}));
    s.fire(Do("new-record"));
    s.fire(Do("choose-kind"));
    s.fire(S("kind", "timer".into()));
    s.fire(Do("pick-duration"));
    s.fire(Do("duration-type"));
    s.e.model.enter_text("90");
    s.e.model.key(K::Done);
    s.step(50);
    s.fire(Do("set-duration"));
    s.fire(Do("save-record"));
    let timer = s.request("planner");
    assert_eq!(timer["body"]["name"], "timer");
    assert_eq!(timer["body"]["arguments"]["seconds"], 90);
}

#[test]
fn malformed_user_links_are_never_activated_and_user_strings_are_preserved() {
    let mut s = Rig::new(true, true);
    s.e.model.state["config"]["language"] = json!("en");
    s.e.model.state["history"] = json!([
        {"role":"user","text":"설정"},
        {"role":"assistant","text":"선택한 자료","sources":[
          {"url":"https://user:name@example.org","title":"Blocked"},
          {"url":"file:///tmp/private","title":"Blocked"},
          {"url":"https://public.example/topic","published":"2026-12-28","freshness":"today",
           "title":"Report","text":"<b>Only plain text</b>","domain_type":"web"}
        ]}
    ]);
    s.e.model.show(Page::Chat);
    s.step(300);
    assert!(!s
        .e
        .layout
        .hits
        .iter()
        .any(|h| matches!(h.act, Source(1, 0) | Source(1, 1))));
    s.fire(Source(1, 2));
    let Some(crate::model::Dialog::Info { body, copy, .. }) = &s.e.model.dialog else {
        panic!("source details missing")
    };
    assert!(body.contains("<b>Only plain text</b>"));
    assert_eq!(copy.as_deref(), Some("https://public.example/topic"));
    assert!(body.contains("2026-12-28"));
    assert_eq!(s.e.model.state["history"][0]["text"], "설정");
    s.no_action("search");
}

#[test]
fn cached_eye_motion_is_bounded_and_keeps_the_reflection() {
    let mut c = Canvas::new().unwrap();
    let mut m = crate::art::Motion::default();
    m.mode = "idle".into();
    m.next_blink = u64::MAX;
    m.next_glance = u64::MAX;
    m.started = 1;
    m.last = 80_000;
    let mut sums = Vec::new();
    for i in 0..97 {
        m.look = ((i % 8) as f32 * 0.125, (i / 8) as f32 * 0.125);
        c.begin(BLACK);
        crate::art::face(&mut c, &m, false, tiny_skia::Transform::identity());
        assert!(c.face_parts.len() <= 128);
        let mut mint = 0;
        let mut white = 0;
        for rgb in c.image.data().as_chunks::<4>().0 {
            if rgb[1] > 180 && rgb[2] > 150 && rgb[0] < 160 {
                mint += 1
            }
            if rgb[..3] == [255, 255, 255] {
                white += 1
            }
        }
        assert!((26_700..27_150).contains(&mint));
        assert!((190..285).contains(&white));
        sums.push(mint);
    }
    assert!(sums.windows(2).any(|s| s[0] != s[1]));
}

#[test]
fn invalid_header_or_changed_destination_cannot_reuse_an_old_value() {
    let mut s = Rig::new(true, true);
    s.activate("lmstudio");
    s.e.model.dispatch(Do("ai-add-header"));
    s.e.model.key(K::All);
    s.e.model.enter_text("Invalid Header");
    s.e.model.key(K::Done);
    s.edit(Target::Header(0, true), "opaque-placeholder");
    s.fire(Do("ai-test"));
    s.no_action("ai_test");
    s.edit(Target::Header(0, false), "X-Client");
    assert!(s.e.model.ai.headers[0].value.is_empty());
    s.edit(Target::Header(0, true), "opaque-placeholder");
    s.edit(Target::Ai("base_url"), "https://second.example/v1");
    assert!(s.e.model.ai.headers[0].value.is_empty());
    s.fire(Do("ai-test"));
    s.no_action("ai_test");
}

fn nav(dest: &str, id: &str) -> Value {
    json!({"type":"navigate","destination":dest,"nav_id":id})
}
fn take_ack(m: &mut crate::model::Model) -> Value {
    let n = m
        .outgoing
        .iter()
        .position(|v| v["op"] == "navigated")
        .expect("navigation confirmation");
    m.outgoing.remove(n).unwrap()
}

#[test]
fn agent_navigation_confirms_only_after_visible_frame_and_refuses_private_edit() {
    let mut s = Rig::new(true, true);
    s.e.receive(nav("tasks", "nav-1"));
    assert_eq!(s.e.model.page, Page::Book);
    s.e.ready();
    assert!(!s.e.model.outgoing.iter().any(|v| v["op"] == "navigated"));
    s.step(213);
    s.e.ready();
    s.e.ready();
    assert_eq!(
        take_ack(&mut s.e.model),
        json!({"op":"navigated","nav_id":"nav-1","ok":true,"destination":"tasks"})
    );
    assert!(!s.e.model.outgoing.iter().any(|v| v["op"] == "navigated"));
    s.e.model.dispatch(Do("settings"));
    s.step(230);
    s.fire(Entry(Target::Ai("secret")));
    s.e.model.enter_text("temporary-input-not-a-credential");
    let mut request = nav("chat", "nav-2");
    request["draft"] = json!("ignore");
    s.e.receive(request);
    s.step(10);
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    assert!(s.e.model.keyboard.as_ref().unwrap().secret);
    s.no_action("chat");
    s.no_action("ai_apply");
    s.e.model.back();
    s.step(50);
    s.e.receive(nav("mystery", "nav-3"));
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    s.e.receive(nav("control_center", "nav-4"));
    s.e.model.set_visible(false);
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    s.e.model.set_visible(true);
    s.e.receive(nav("voice_start", "not-permitted"));
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    for key in ["openai", "mic", "share"] {
        s.e.model.state["config"][key] = json!(true);
    }
    s.e.receive(nav("voice_start", "nav-5"));
    s.step(300);
    s.e.ready();
    assert_eq!(take_ack(&mut s.e.model)["ok"], true);
    assert!(s.e.model.dialog.is_some());
    s.no_action("voice_start");
    s.e.model.state["config"]["mic"] = json!(false);
    s.e.model.dispatch(Do("accept"));
    s.no_action("voice_start");
    s.no_action("settings");
    assert!(s.e.model.dialog.is_none());
    s.e.receive(nav("touch_check", "nav-6"));
    s.step(160);
    s.e.ready();
    assert_eq!(take_ack(&mut s.e.model)["ok"], true);
    assert!(s.e.model.touches.is_empty());
    s.e.receive(json!({"type":"navigate","destination":"wifi","focus":"connect","nav_id":"nav-7","ssid":"Test-network"}));
    s.step(310);
    s.e.ready();
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    assert!(s.e.model.form.is_none());
    s.e.model.dispatch(Do("settings"));
    s.e.model.dispatch(Do("manual-wifi"));
    let form = s.e.model.form.as_ref().unwrap();
    assert_eq!(form.fields[0].value, "");
    assert!(form.fields[1].value.is_empty() && form.fields[1].secret);
    s.no_action("wifi");
}

#[test]
fn agent_rejects_provider_navigation_and_shows_diagnostics_without_submitting() {
    for (name, provider) in [
        ("ai", "claude"),
        ("ai", "gemini"),
        ("ai", "openbot"),
        ("models", "lmstudio"),
        ("oauth", "gateway"),
    ] {
        let mut s = Rig::new(true, true);
        let profile = s.e.model.ai.profile.clone();
        s.e.receive(json!({"type":"navigate","nav_id":"x","destination":name,"provider":provider}));
        assert_eq!(take_ack(&mut s.e.model)["ok"], false, "{name}");
        assert_eq!(s.e.model.page, Page::Face);
        assert_eq!(s.e.model.ai.profile, profile);
        s.no_action("ai_apply");
        s.no_action("ai_oauth_start")
    }
    for (name, page) in [
        ("mood", Page::Preview),
        ("sleep", Page::Face),
        ("wake", Page::Face),
        ("voice_stop", Page::Face),
    ] {
        let mut s = Rig::new(true, true);
        let mut msg = nav(name, "x");
        if name == "mood" {
            msg["mood"] = json!("happy");
        }
        s.e.receive(msg);
        s.step(300);
        s.e.ready();
        assert_eq!(take_ack(&mut s.e.model)["ok"], true, "{name}");
        assert_eq!(s.e.model.page, page);
        if name == "mood" {
            assert_eq!(s.e.model.current_mood(), "happy")
        }
        if name == "sleep" {
            assert!(s.e.model.sleep_at.is_some())
        }
        if name == "wake" {
            assert!(s.e.model.sleep_at.is_none())
        }
        for op in [
            "ai_apply",
            "ai_test",
            "ai_oauth_start",
            "voice_start",
            "chat",
            "photo",
            "power",
            "confirm",
        ] {
            s.no_action(op)
        }
    }
}

#[test]
fn only_a_manual_models_reply_can_open_the_picker_and_selection_is_a_draft() {
    use crate::model::Dialog;
    for provider in ["lmstudio", "ollama", "gateway", "claude", "gemini"] {
        let mut s = Rig::new(true, true);
        s.e.model.state["config"] = demo::scene(provider, true).unwrap().state["config"].clone();
        let saved = s.e.model.state["config"]["ai"].clone();
        s.state();
        let msg = json!({"type":"navigate","nav_id":"prefetch","destination":"models",
            "provider":provider,"models":["team/model:latest","second-4b"],
            "pending":{"id":"not-a-consent"}});
        s.e.receive(msg.clone());
        s.step(325);
        s.e.ready();
        assert_eq!(take_ack(&mut s.e.model)["ok"], false);
        assert_eq!(s.e.model.page, Page::Face);
        assert!(s.e.model.dialog.is_none());
        s.e.model.dispatch(Do("settings"));
        s.step(370);
        s.fire(Do("ai-provider"));
        s.step(260);
        s.fire(S("ai-select", provider.into()));
        s.e.model.ai_reply(
            "ai_models",
            s.e.model.ai.changed,
            &json!({"models":msg["models"]}),
        );
        s.step(320);
        let Some(Dialog::Choice {
            items,
            key,
            selected,
            ..
        }) = &s.e.model.dialog
        else {
            panic!("model picker missing")
        };
        assert_eq!(*key, "ai-model-set");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].1, "team/model:latest");
        assert_eq!(selected, saved["model"].as_str().unwrap());
        assert!(s.e.model.ai.consent.is_none());
        if provider == "lmstudio" {
            s.capture("model-selector");
            s.shot("model-list");
        }
        s.fire(S("ai-model-set", "second-4b".into()));
        assert_eq!(s.e.model.ai.profile["model"], "second-4b");
        assert!(s.e.model.ai.edited);
        assert_eq!(s.e.model.state["config"]["ai"], saved);
        if provider == "lmstudio" {
            s.shot("model-draft");
        }
        s.e.receive(msg);
        s.step(300);
        s.e.ready();
        assert_eq!(take_ack(&mut s.e.model)["ok"], false);
        assert_eq!(s.e.model.ai.profile["model"], "second-4b");
        assert!(s.e.model.dialog.is_none());
        assert!(!s.e.model.outgoing.iter().any(|v| v["op"] == "action"));
    }
}

#[test]
fn agent_models_reject_unmatched_invalid_or_interrupted_picker_requests() {
    let mut s = Rig::new(true, true);
    s.e.model.state["config"] = demo::scene("lmstudio", true).unwrap().state["config"].clone();
    s.state();
    for (provider, models) in [
        ("ollama", json!(["test"])),
        ("", json!(["test"])),
        ("lmstudio", json!([])),
        ("lmstudio", json!([1])),
        ("lmstudio", json!("bad")),
        ("lmstudio", json!([null])),
        ("lmstudio", json!(["mixed", "a\nb"])),
        ("lmstudio", json!(["\u{202e}"])),
        ("lmstudio", json!(["x".repeat(197)])),
        ("lmstudio", json!(vec!["test"; 257])),
    ] {
        s.e.receive(
            json!({"type":"navigate","nav_id":"decline","destination":"models",
            "provider":provider,"models":models}),
        );
        assert_eq!(take_ack(&mut s.e.model)["ok"], false);
        assert_eq!(s.e.model.page, Page::Face);
        assert!(s.e.model.dialog.is_none());
    }
    s.e.model.begin_edit(Target::Chat);
    s.e.model.enter_text("keep");
    s.e.receive(
        json!({"type":"navigate","nav_id":"decline","destination":"models",
        "provider":"lmstudio","models":["test"]}),
    );
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    assert_eq!(s.e.model.keyboard.as_ref().unwrap().value, "keep");
    assert!(!s.e.model.outgoing.iter().any(|v| v["op"] == "action"));
}

#[test]
fn catalog_local_only_links_never_start_login_send_a_secret_or_change_devices() {
    for (id, tab) in [
        ("api_key", "voice"),
        ("oauth_signin", "voice"),
        ("wifi_password", "wifi"),
        ("ai_endpoint", "voice"),
        ("mcp_registration", "search"),
    ] {
        let mut s = Rig::new(true, true);
        s.e.model.state["capabilities"] = deskpet_system::catalog("ko");
        s.e.model.show(Page::Abilities);
        let key = format!("local.{id}");
        s.e.model.dispatch(S("capability", key.clone()));
        s.step(400);
        assert!(s.e.layout.find("대화에 넣기").is_none());
        s.fire(S("cap-open", key));
        assert_eq!(s.e.model.page, Page::Settings);
        assert_eq!(s.e.model.tab, tab);
        if id == "wifi_password" || id == "mcp_registration" {
            assert!(s.e.model.form.is_some())
        }
        if id == "oauth_signin" {
            assert_eq!(s.e.model.ai.profile["auth"], "oauth")
        }
        assert!(
            !s.e.model.outgoing.iter().any(|v| v["op"] == "action"),
            "unexpected action for {id}"
        );
    }
}

#[test]
fn catalog_search_and_group_scroll_work_for_all_languages_and_full_live_catalog() {
    for language in ["ko", "en", "ja", "zh-CN"] {
        let mut s = Rig::new(true, true);
        s.e.model.state["config"]["language"] = json!(language);
        s.e.model.state["capabilities"] = deskpet_system::catalog(language);
        s.e.model.show(Page::Abilities);
        s.step(240);
        let total = s.e.model.ability_rows().len();
        assert_eq!(
            total,
            s.e.model.state["capabilities"].as_array().unwrap().len()
        );
        assert!(total >= 100);
        assert!(s
            .e
            .model
            .ability_rows()
            .iter()
            .any(|row| row["id"] == "os_control.model"));
        let mut categories = 0;
        for group in 1..=5 {
            s.fire(N("cap-group", group));
            let count = s.e.model.ability_rows().len();
            assert!(count > 0);
            categories += count;
        }
        assert_eq!(total, categories);
        s.fire(N("cap-group", 0));
        s.e.wheel(313, 361, -268);
        s.step(33);
        assert_eq!(s.e.model.position("apps-all"), 268);
        s.fire(N("cap-group", 1));
        s.fire(N("cap-group", 0));
        assert_eq!(s.e.model.position("apps-all"), 268);
        s.fire(Entry(Target::Capability));
        s.e.model.enter_text("wifi_password");
        s.fire(Key(K::Done));
        assert_eq!(s.e.model.ability_rows().len(), 1);
        s.fire(Do("abilities-clear"));
        let mut width_issues = Vec::new();
        for row in s.e.model.ability_rows() {
            let title = row["title"].as_str().unwrap();
            let phrase = row["example"].as_str().unwrap_or_default();
            if s.e.canvas.width(title, 13, true) > 432 || s.e.canvas.width(phrase, 12, false) >= 590
            {
                width_issues.push(row["id"].as_str().unwrap().to_owned());
            }
        }
        assert!(width_issues.is_empty(), "{language} {width_issues:?}");
        let exemplar = s.e.model.state["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "os_control.open.tasks")
            .unwrap()["example"]
            .as_str()
            .unwrap()
            .to_owned();
        s.edit(Target::Capability, &exemplar);
        assert!(s
            .e
            .model
            .ability_rows()
            .iter()
            .any(|v| v["id"] == "os_control.open.tasks"));
        s.fire(S("capability", "os_control.open.tasks".into()));
        s.fire(S("cap-draft", "os_control.open.tasks".into()));
        assert_eq!(s.e.model.chat, exemplar);
        assert_eq!(s.e.model.page, Page::Chat);
        s.no_action("chat");
        s.no_action("settings");
    }
}

#[test]
fn control_center_live_sliders_and_five_language_shortcuts_are_drafts_only() {
    let mut s = Rig::new(true, true);
    s.e.model.state["capabilities"] = deskpet_system::catalog("ko");
    s.capture("controls");
    s.fire(Do("control-center"));
    s.shot("control");
    let bar = s.e.layout.find("밝기").unwrap().area;
    let x = bar.x + 14 + (bar.w - 28) * 5 / 9;
    s.clicked(x, bar.cy());
    assert_eq!(s.request("settings")["body"]["values"]["brightness"], 60);
    let bar = s.e.layout.find("음량").unwrap().area;
    s.clicked(bar.x + 14 + (bar.w - 28) / 2, bar.cy());
    assert_eq!(s.request("settings")["body"]["values"]["volume"], 50);
    s.fire(Do("abilities"));
    s.shot("capabilities");
    s.fire(N("cap-group", 3));
    s.e.wheel(473, 330, -10000);
    s.shot("protected");
    s.fire(S("capability", "local.mcp_registration".into()));
    s.shot("local-only-info");
    s.e.model.back();
    for language in ["ko", "en", "ja", "zh-CN"] {
        s.e.model.state["config"]["language"] = json!(language);
        s.e.model.state["capabilities"] = deskpet_system::catalog(language);
        for i in 0..5 {
            s.e.model.chat.clear();
            s.e.model.show(Page::Abilities);
            s.step(300);
            s.clicked(110 + i * 144, 128);
            assert_eq!(s.e.model.page, Page::Chat);
            let proposals = deskpet_system::parse(&s.e.model.chat, language).unwrap();
            assert_eq!(proposals.len(), 1, "{language} {}", s.e.model.chat);
            s.no_action("chat");
        }
    }
}

#[test]
fn every_voice_destination_has_a_stop_control_and_secret_entry_stops_capture() {
    for destination in [
        "chat",
        "planner",
        "calendar",
        "keyboard",
        "control_center",
        "capabilities",
        "today",
        "events",
        "done",
        "timers",
        "briefings",
        "search_chat",
        "book_search",
        "mood",
        "housing",
        "touch_check",
    ] {
        let mut s = Rig::new(true, true);
        s.e.receive(json!({"type":"device_audio","active":true,"capturing":true}));
        s.e.receive(nav(destination, "mic-test"));
        s.step(300);
        s.e.ready();
        assert_eq!(take_ack(&mut s.e.model)["ok"], true, "{destination}");
        assert!(s.e.model.mic(), "{destination}");
        let stop =
            s.e.layout
                .find("마이크 끄기")
                .unwrap_or_else(|| panic!("Missing visible stop on {destination}"));
        assert!(stop.area.w >= 44 && stop.area.h >= 44, "{destination}");
        s.tap("마이크 끄기");
        s.request("voice_stop");
        assert!(!s.e.model.mic(), "{destination}");
        s.no_action("voice_start");
        s.no_action("ai_apply");
        s.no_action("wifi");
    }
    let mut s = Rig::new(true, true);
    s.e.receive(json!({"type":"device_audio","active":true,"capturing":true}));
    s.e.receive(nav("settings", "mic-secret"));
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    s.e.model.dispatch(Do("settings"));
    s.step(300);
    s.e.ready();
    s.fire(Entry(Target::Ai("secret")));
    assert!(s.e.model.keyboard.as_ref().unwrap().secret);
    s.request("voice_stop");
    assert!(!s.e.model.mic());
    s.no_action("ai_apply");
}

fn monitor_rig(simulator: bool) -> Rig {
    let mut s = Rig::new(simulator, true);
    s.e.model.state["displayInfo"] = json!({
        "kind": if simulator {"window"} else {"dsi"},
        "output": if simulator {"Window"} else {"DSI-1"},
        "width":800,"height":480,"rotation":90,"fallback":false,
        "modes":["800x480","1366x768","1920x1080"],
        "outputs":["dsi","hdmi"]
    });
    s.e.model.state["config"]["displayMode"] = json!("auto");
    s.e.model.state["config"]["displayOutput"] = json!("auto");
    s.e.model.dispatch(S("control-tab", "display".into()));
    s.step(480);
    s
}

#[test]
fn monitor_picker_rechecks_hotplug_and_resets_resolution_in_one_request() {
    let mut s = monitor_rig(false);
    s.e.model.state["displayInfo"]["modes"] = json!([
        "800x480",
        "1366x768",
        "1920x1080",
        "800x480",
        "auto",
        "1366X768",
        42,
        null,
        {},
        "4096x2161",
        "0192x1080",
        "1280x720@60Hz"
    ]);
    s.e.model.state["displayInfo"]["outputs"] = json!(["dsi", "hdmi", "hdmi", "other", "HDMI-A-1"]);
    let ids = |key| {
        s.e.model
            .display_options(key)
            .into_iter()
            .map(|row| row.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids("displayMode"),
        ["auto", "800x480", "1366x768", "1920x1080"]
    );
    assert_eq!(ids("displayOutput"), ["auto", "dsi", "hdmi"]);
    s.fire(Do("displayMode"));
    s.fire(S("displayMode", "1366x768".into()));
    let mode = s.request("settings");
    assert_eq!(mode["body"]["values"], json!({"displayMode":"1366x768"}));
    assert_eq!(s.e.model.display_choice("displayMode"), "auto");
    s.reply(&mode, json!({"ok":true}));
    assert_eq!(s.e.model.display_choice("displayMode"), "1366x768");
    assert_eq!(s.e.model.state["displayInfo"]["width"], 800);
    s.fire(Do("displayOutput"));
    s.fire(S("displayOutput", "hdmi".into()));
    let output = s.request("settings");
    assert_eq!(
        output["body"]["values"],
        json!({"displayOutput":"hdmi","displayMode":"auto"})
    );
    s.no_action("settings");
    assert_eq!(s.e.model.display_choice("displayMode"), "1366x768");
    s.reply(&output, json!({"ok":true}));
    assert_eq!(s.e.model.display_choice("displayOutput"), "hdmi");
    assert_eq!(s.e.model.display_choice("displayMode"), "auto");

    // An option previously shown by the open dialog is no longer available.
    s.fire(Do("displayOutput"));
    s.e.model.state["displayInfo"]["outputs"] = json!(["hdmi"]);
    s.state();
    s.fire(S("displayOutput", "dsi".into()));
    s.no_action("settings");
    assert!(s.e.model.toast.as_ref().unwrap().error);
    s.fire(Do("displayMode"));
    s.e.model.state["displayInfo"]["modes"] = json!(["800x480"]);
    s.state();
    s.fire(S("displayMode", "1920x1080".into()));
    s.no_action("settings");
    assert!(s.e.model.toast.as_ref().unwrap().error);
    s.e.model.state["displayInfo"] = Value::Null;
    s.state();
    s.fire(Do("displayOutput"));
    s.fire(S("displayOutput", "auto".into()));
    let reset = s.request("settings");
    assert_eq!(
        reset["body"]["values"],
        json!({"displayOutput":"auto","displayMode":"auto"})
    );
    s.reply(
        &reset,
        json!({"ok":false,"message":"화면 연결 정보가 올바르지 않아요."}),
    );
    assert_eq!(s.e.model.display_choice("displayOutput"), "hdmi");
}

#[test]
fn monitor_layout_matches_touch_and_locales_without_external_dsi_controls() {
    let mut s = monitor_rig(false);
    s.capture("display");
    for lang in ["ko", "en", "ja", "zh-CN"] {
        s.e.model.state["config"]["language"] = json!(lang);
        s.e.model.state["displayInfo"] = json!({
            "output":"DSI-1","kind":"dsi","width":800,"height":480,"rotation":270,
            "outputs":["dsi","hdmi"],"modes":["800x480","1024x600","1280x720"],
            "fallback":false
        });
        s.e.model.state["config"]["rotation"] = json!(270);
        s.e.model.state["config"]["displayOutput"] = json!("auto");
        s.e.model.state["config"]["displayMode"] = json!("auto");
        s.e.model.dispatch(S("control-tab", "display".into()));
        s.shot(&format!("dsi-{lang}"));
        for (x, y, act) in [
            (694, 170, Do("displayMode")),
            (694, 233, Do("displayOutput")),
            (694, 427, Do("calibrate")),
        ] {
            assert_eq!(s.e.layout.at(x, y).map(|hit| &hit.act), Some(&act));
        }
        assert!(s.e.layout.hits.iter().any(|h| h.act == Slide("brightness")));
        s.e.model.state["displayInfo"] = json!({
            "output":"HDMI-A-1","kind":"hdmi","width":1920,"height":1080,"rotation":0,
            "outputs":["dsi","hdmi"],"modes":["1920x1080","1280x720","800x480"],
            "fallback":false
        });
        s.e.model.state["config"]["displayOutput"] = json!("hdmi");
        s.e.model.state["config"]["displayMode"] = json!("1920x1080");
        s.shot(&format!("hdmi-{lang}"));
        assert!(!s
            .e
            .layout
            .hits
            .iter()
            .any(|h| matches!(h.act, Slide("brightness") | Do("rotate"))));
        s.e.model.change("brightness", json!(60));
        s.e.model.dispatch(S("rotation", "90".into()));
        s.no_action("settings");
        s.e.model.state["displayInfo"]["fallback"] = json!(true);
        s.e.model.state["displayInfo"]["width"] = json!(1280);
        s.e.model.state["displayInfo"]["height"] = json!(720);
        s.shot(&format!("fallback-{lang}"));
        if lang != "ko" {
            for label in &s.e.canvas.labels {
                assert!(
                    !label.chars().any(|ch| matches!(ch, '가'..='힣')),
                    "{lang} {label}"
                );
            }
            for message in [
                "화면 연결 정보가 올바르지 않아요.",
                "현재 화면에서 지원하는 해상도를 선택해 주세요.",
                "연결된 화면을 선택하거나 자동을 사용하세요.",
                "화면 연결 정보를 확인할 수 없어 자동 설정을 사용해요.",
            ] {
                assert_ne!(s.e.model.tr(message), message);
            }
        }
        s.e.model.show(Page::Control);
        s.shot(&format!("control-external-{lang}"));
        assert!(!s.e.layout.hits.iter().any(|h| h.act == Slide("brightness")));
        assert!(s.e.layout.hits.iter().any(|h| h.act == Slide("volume")));
    }
}

#[test]
fn monitor_window_picker_has_no_connector_and_scrolls_real_mode_list() {
    let mut s = monitor_rig(true);
    s.capture("window-resize");
    let values = (0..64)
        .map(|i| format!("{}x720", 1200 + i))
        .collect::<Vec<_>>();
    s.e.model.state["displayInfo"]["modes"] = json!(values);
    for lang in ["ko", "en", "ja", "zh-CN"] {
        s.e.model.state["config"]["language"] = json!(lang);
        s.shot(&format!("window-{lang}"));
        assert!(!s.e.layout.hits.iter().any(|h| h.act == Do("displayOutput")));
        assert!(s.e.model.display_options("displayOutput").is_empty());
    }
    s.e.model.dispatch(S("displayOutput", "hdmi".into()));
    s.no_action("settings");
    s.fire(Do("displayMode"));
    s.shot("choice");
    s.e.wheel(350, 340, -3000);
    s.shot("choice-bottom");
    s.fire(S("displayMode", "1263x720".into()));
    let q = s.request("settings");
    assert_eq!(q["body"]["values"], json!({"displayMode":"1263x720"}));
    s.reply(&q, json!({"ok":true}));
    assert_eq!(s.e.model.display_choice("displayMode"), "1263x720");
    s.e.model.state["displayInfo"]["width"] = json!(1263);
    s.e.model.state["displayInfo"]["height"] = json!(720);
    s.state();
    s.shot("window-after");
}
