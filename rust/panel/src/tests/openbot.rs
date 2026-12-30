//! These tests use only in-memory, synthetic requests. No engine process exists.
use super::*;
use crate::connection::openbot::{HEADER, LOCAL};
use crate::model::{Dialog, Json};

fn active(simulator: bool, saved: bool) -> Rig {
    let mut s = Rig::new(simulator, true);
    let mut state = demo::scene("ai-openbot", simulator).unwrap().state;
    state["config"]["ai"]["key_set"] = json!(saved);
    state["config"]["profiles"][6]["key_set"] = json!(saved);
    s.e.model.state = state;
    s.e.model.reset_ai();
    s.e.model.show(Page::Settings);
    s.e.model.tab = "voice";
    s.step(350);
    s
}

fn idle(s: &Rig) {
    assert!(!s.e.model.outgoing.iter().any(|q| q["op"] == "action"));
}

fn has(s: &Rig, act: Action) -> bool {
    s.e.layout.hits.iter().any(|h| h.act == act)
}

#[test]
fn openbot_seventh_profile_has_fixed_authentication_and_no_automatic_request() {
    let mut s = Rig::new(true, true);
    s.capture("openbot-selection");
    s.tap("설정");
    s.fire(Do("ai-provider"));
    s.shot("providers");
    let Some(Dialog::Choice { items, .. }) = &s.e.model.dialog else {
        panic!("profiles")
    };
    assert_eq!(
        items.iter().map(|i| i.0.as_str()).collect::<Vec<_>>(),
        ["openai", "claude", "gemini", "gateway", "lmstudio", "ollama", "openbot"]
    );
    s.fire(S("ai-select", "openbot".into()));
    s.shot("selected");
    let profile = &s.e.model.ai.profile;
    assert_eq!(profile["provider"], "openbot");
    assert_eq!(profile["model"], "auto");
    assert_eq!(profile["base_url"], LOCAL);
    assert_eq!(profile["auth"], "api_key");
    assert_eq!(profile["header"], HEADER);
    assert_eq!(s.e.model.active_ai(), "openai");
    assert!(!s.e.model.ai.local_pair);
    for act in [
        "ai-header",
        "ai-auth",
        "ai-add-header",
        "ai-sign-in",
        "ai-eye",
    ] {
        assert!(!has(&s, Do(act)));
        s.e.model.dispatch(Do(act));
        assert!(s.e.model.dialog.is_none());
    }
    s.e.model.dispatch(S("ai-header-set", "bearer".into()));
    s.e.model.dispatch(S("ai-auth-set", "oauth".into()));
    for key in ["client_id", "scope", "token_url", "device_url"] {
        assert!(s.e.model.ai_edit(Target::Ai(key)).is_none());
        s.e.model.write_ai_field(Target::Ai(key), "unused".into());
        assert_eq!(s.e.model.ai.profile[key], "");
    }
    assert_eq!(s.e.model.ai.profile["header"], HEADER);
    assert_eq!(s.e.model.ai.profile["auth"], "api_key");
    assert!(s.e.model.ai.headers.is_empty());
    for act in ["ai-test", "ai-models", "ai-apply"] {
        s.fire(Do(act));
        assert_eq!(
            s.e.model.toast.as_ref().unwrap().text,
            "엔진 토큰을 입력해 주세요."
        );
        idle(&s);
    }
    assert!(s.e.model.ai.secret.is_empty());
    s.step(3000);
    s.fire(Do("ai-local-pair"));
    s.shot("local-pair");
    assert!(s.e.model.toast.is_none());
    assert!(s.e.model.ai.local_pair);
    idle(&s);
    s.fire(Do("ai-provider"));
    s.fire(S("ai-select", "claude".into()));
    s.step(300);
    s.fire(Do("accept"));
    assert!(!s.e.model.ai.local_pair);
    assert!(s.e.model.ai.secret.is_empty());
    assert_eq!(s.e.model.ai.profile["provider"], "claude");
    idle(&s);
}

#[test]
fn openbot_token_entry_is_masked_and_never_follows_an_address_change() {
    let mut s = active(false, false);
    s.capture("openbot-token");
    let temporary = "X".repeat(32);
    s.fire(Do("ai-local-pair"));
    s.fire(Entry(Target::Ai("secret")));
    s.e.model.enter_text(&temporary);
    s.e.model.key(K::All);
    s.shot("keyboard");
    let editor = s.e.model.keyboard.as_ref().unwrap();
    assert!(editor.secret && editor.copied().is_none());
    assert!(editor.displayed().chars().all(|c| c == '•'));
    s.fire(Key(K::Done));
    s.e.model.dispatch(Do("ai-eye"));
    s.shot("masked");
    assert!(!has(&s, Do("ai-eye")));
    assert_eq!(s.e.model.ai.reveal_until, 0);
    assert!(!s.e.model.ai.local_pair);
    assert!(!s.e.canvas.labels.iter().any(|v| v.contains(&temporary)));
    idle(&s);
    s.fire(Do("ai-test"));
    let q = s.request("ai_test");
    let a = &q["body"]["ai"];
    assert_eq!(a["header"], HEADER);
    assert_eq!(a["headers"], json!([]));
    assert_eq!(a["local_pair"], false);
    assert!(a["secret"] == temporary);
    s.reply(&q, json!({"ok":false,"message":format!("bad {temporary}")}));
    assert!(!s.e.model.toast.as_ref().unwrap().text.contains(&temporary));
    s.fire(Do("ai-models"));
    let q = s.request("ai_models");
    s.reply(&q, json!({"ok":true,"models":["auto",temporary]}));
    assert!(s.e.model.dialog.is_none());
    s.edit(Target::Ai("base_url"), "https://remote.example/agent");
    assert!(s.e.model.ai.secret.is_empty());
    assert!(!has(&s, Do("ai-local-pair")));
    assert!(!s.e.model.ai.profile.yes("key_set"));
    s.e.model.dispatch(Do("ai-local-pair"));
    assert!(!s.e.model.ai.local_pair);
    s.fire(Do("ai-apply"));
    idle(&s);
    s.edit(Target::Ai("secret"), "short");
    s.fire(Do("ai-test"));
    assert_eq!(
        s.e.model.toast.as_ref().unwrap().text,
        "엔진 토큰 형식을 확인해 주세요."
    );
    idle(&s);
    s.edit(Target::Ai("secret"), &temporary);
    s.edit(Target::Ai("base_url"), "http://remote.example/engine");
    assert!(s.e.model.ai.secret.is_empty());
    s.edit(Target::Ai("secret"), &temporary);
    s.fire(Do("ai-test"));
    idle(&s);
    s.edit(Target::Ai("base_url"), "https://remote.example/engine");
    s.edit(Target::Ai("secret"), &temporary);
    s.edit(Target::Ai("model"), "org/engine-model:v2");
    s.fire(Do("ai-apply"));
    let req = s.request("ai_apply");
    let ai = &req["body"]["ai"];
    assert_eq!(ai["base_url"], "https://remote.example/engine");
    assert_eq!(ai["model"], "org/engine-model:v2");
    assert!(ai["secret"] == temporary && !ai.yes("local_pair"));
    assert!(!s.e.model.state.to_string().contains(&temporary));
}

#[test]
fn openbot_pairing_is_explicit_and_uses_only_the_on_device_engine() {
    let mut s = active(true, false);
    for endpoint in [
        "http://localhost:4215",
        "http://[::1]:4215",
        "http://127.0.0.1:4216",
        "http://127.0.0.1:4215/prefix",
        "http://127.0.0.1:4215//",
        "https://127.0.0.1:4215",
        "https://example.invalid",
    ] {
        s.e.model
            .write_ai_field(Target::Ai("base_url"), endpoint.to_owned());
        s.step(35);
        assert!(!has(&s, Do("ai-local-pair")));
        s.e.model.dispatch(Do("ai-local-pair"));
        assert!(!s.e.model.ai.local_pair);
    }
    idle(&s);
    s.edit(Target::Ai("base_url"), "http://127.0.0.1:4215/");
    s.edit(Target::Ai("secret"), &"Z".repeat(24));
    s.fire(Do("ai-local-pair"));
    idle(&s);
    assert!(s.e.model.ai.local_pair && s.e.model.ai.secret.is_empty());
    for (action, op) in [
        ("ai-test", "ai_test"),
        ("ai-models", "ai_models"),
        ("ai-apply", "ai_apply"),
    ] {
        s.fire(Do(action));
        let req = s.request(op);
        let profile = &req["body"]["ai"];
        assert_eq!(profile["secret"], "");
        assert_eq!(profile["header"], HEADER);
        assert_eq!(profile["local_pair"], true);
        assert_eq!(profile["forget"], false);
        assert_eq!(profile["base_url"], "http://127.0.0.1:4215/");
        assert!(s.e.model.ai.secret.is_empty());
        s.reply(
            &req,
            json!({"ok":false,"message":"이 기기의 OpenBot 엔진을 먼저 시작해 주세요."}),
        );
        assert!(s.e.model.toast.as_ref().unwrap().error);
    }
    s.edit(Target::Ai("base_url"), LOCAL);
    assert!(!s.e.model.ai.local_pair);
    s.fire(Do("ai-local-pair"));
    s.fire(Do("ai-local-pair"));
    s.fire(Do("ai-test"));
    idle(&s);
}

#[test]
fn openbot_live_models_keep_explicit_consent_and_apply_separate() {
    let mut s = active(false, false);
    s.capture("openbot-models");
    s.fire(Do("ai-local-pair"));
    s.fire(Do("ai-models"));
    let req = s.request("ai_models");
    assert_eq!(req["body"]["ai"]["secret"], "");
    assert_eq!(req["body"]["ai"]["local_pair"], true);
    let prompt = s.pending(
        "engine-lookup",
        "ai",
        "모델 목록",
        "OpenBot · /capabilities",
    );
    s.reply(&req, json!({"ok":true,"pending":prompt}));
    s.shot("approval");
    idle(&s);
    s.fire(Vote("engine-lookup".into(), true));
    let consent = s.request("confirm");
    s.reply(
        &consent,
        json!({"ok":true,"models":["auto","server/model:demo"]}),
    );
    s.shot("choices");
    let Some(Dialog::Choice {
        items, selected, ..
    }) = &s.e.model.dialog
    else {
        panic!("model selector")
    };
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].0, "auto");
    assert_eq!(items[0].1, "auto · 서버 모델");
    assert_eq!(selected, "auto");
    s.fire(S("ai-model-set", "server/model:demo".into()));
    s.shot("draft");
    idle(&s);
    assert_eq!(s.e.model.state["config"]["ai"]["model"], "auto");
    s.fire(Do("ai-apply"));
    let req = s.request("ai_apply");
    let profile = &req["body"]["ai"];
    assert_eq!(profile["model"], "server/model:demo");
    assert_eq!(profile["secret"], "");
    assert_eq!(profile["local_pair"], true);
    s.reply(&req, json!({"ok":true}));
    assert!(!s.e.model.ai.local_pair);
    let mut saved = profile.clone();
    let map = saved.as_object_mut().unwrap();
    for key in ["secret", "forget", "local_pair"] {
        map.remove(key);
    }
    saved["key_set"] = json!(true);
    s.e.model.state["config"]["ai"] = saved.clone();
    s.e.model.state["config"]["profiles"][6] = saved;
    s.state();
    assert!(!s.e.model.ai.local_pair && s.e.model.ai.secret.is_empty());
    assert!(s.e.model.ai.profile.yes("key_set"));
    s.step(3000);
    s.shot("saved");
    s.fire(Do("ai-test"));
    let req = s.request("ai_test");
    assert_eq!(req["body"]["ai"]["secret"], "");
    assert_eq!(req["body"]["ai"]["local_pair"], false);
    assert!(req["body"]["ai"].yes("key_set"));
    s.reply(&req, json!({"ok":true}));
    s.fire(Do("back"));
    s.edit(Target::Ai("base_url"), "https://engine.example/prefix");
    assert!(!s.e.model.ai.profile.yes("key_set"));
    s.fire(Do("ai-test"));
    idle(&s);
}

#[test]
fn openbot_forget_is_explicit_and_excludes_pairing_or_use() {
    let mut s = active(true, true);
    s.capture("openbot-clear");
    s.fire(Do("ai-local-pair"));
    s.fire(Do("ai-forget"));
    s.shot("confirm");
    idle(&s);
    s.fire(Do("accept"));
    s.shot("deleting");
    assert!(s.e.model.ai.forget && !s.e.model.ai.local_pair && s.e.model.ai.secret.is_empty());
    s.fire(Do("ai-test"));
    s.fire(Do("ai-models"));
    idle(&s);
    s.fire(Do("ai-local-pair"));
    assert!(!s.e.model.ai.forget && s.e.model.ai.local_pair);
    s.fire(Do("ai-forget"));
    s.step(300);
    s.fire(Do("accept"));
    s.fire(Do("ai-apply"));
    let req = s.request("ai_apply");
    assert_eq!(req["body"]["ai"]["secret"], "");
    assert_eq!(req["body"]["ai"]["local_pair"], false);
    assert_eq!(req["body"]["ai"]["forget"], true);
}

#[test]
fn openbot_prefetch_is_read_only_and_rejects_foreign_auth_or_unverified_lists() {
    let mut s = active(true, true);
    for (destination, models) in [
        ("oauth", json!([])),
        ("models", json!(["other"])),
        ("models", json!(["auto", "auto"])),
        ("models", json!(["auto", "model1", "model2"])),
        ("models", json!(["auto", "bad id"])),
        ("models", json!(["auto", "x".repeat(129)])),
        ("models", json!(["auto", "https://engine.example"])),
    ] {
        s.e.receive(
            json!({"type":"navigate","nav_id":"blocked","destination":destination,
            "provider":"openbot","models":models}),
        );
        s.step(330);
        s.e.ready();
        assert_eq!(take_ack(&mut s.e.model)["ok"], false);
        assert!(s.e.model.dialog.is_none() && !s.e.model.ai.local_pair);
        idle(&s);
    }
    s.e.receive(
        json!({"type":"navigate","nav_id":"models","destination":"models","provider":"openbot",
        "models":["auto","team/demo"],"local_pair":true,"secret":"ignored"}),
    );
    s.step(330);
    s.e.ready();
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    assert!(s.e.model.dialog.is_none());
    assert!(s.e.model.ai.secret.is_empty() && !s.e.model.ai.local_pair);
    s.e.model.ai_reply(
        "ai_models",
        s.e.model.ai.changed,
        &json!({"models":["auto","team/demo"]}),
    );
    s.step(330);
    s.fire(S("ai-model-set", "team/demo".into()));
    assert!(s.e.model.ai.secret.is_empty() && !s.e.model.ai.local_pair);
    assert_eq!(s.e.model.ai.profile["model"], "team/demo");
    assert_eq!(s.e.model.state["config"]["ai"]["model"], "auto");
    idle(&s);
}

#[test]
fn openbot_real_coordinates_and_scroll_localize_without_a_key_or_charge_prompt() {
    let mut s = active(true, true);
    s.capture("openbot-languages");
    for (tag, width, height) in [
        ("ko", 800, 480),
        ("en", 1280, 720),
        ("ja", 1024, 768),
        ("zh-CN", 480, 800),
    ] {
        s.e.model.state["config"]["language"] = json!(tag);
        s.e.canvas.resize(width, height).unwrap();
        s.e.model.scroll.remove("ai");
        s.shot(&format!("profile-{tag}"));
        let labels = s.e.canvas.labels.join(" ");
        assert!(labels.contains("OpenBot") && labels.contains(HEADER));
        for forbidden in [
            "OAuth",
            "API 키",
            "API key",
            "APIキー",
            "API 密钥",
            "Bearer",
            "요금",
            "$",
        ] {
            assert!(!labels.contains(forbidden), "{tag} / {forbidden}");
        }
        assert_eq!(
            (s.e.canvas.image.width(), s.e.canvas.image.height()),
            (width, height)
        );
        let view = Viewport::fit(width, height);
        // Probe the same input fields relative to the window's live edges.
        // An upright display uses the bottom tab bar instead of the left rail.
        let stage = view.desktop();
        let top = stage.y + 70;
        let left = stage.x + 24 + if view.upright() { 0 } else { 184 };
        let right = stage.right() - 30;
        let bottom = stage.bottom() - 10 - if view.upright() { 126 } else { 0 };
        for (x, y, action) in [
            (left + 240, top + 36, Do("ai-provider")),
            (left + 240, top + 140, Entry(Target::Ai("base_url"))),
            (left + 240, top + 192, Entry(Target::Ai("model"))),
            (right - 39, top + 191, Do("ai-models")),
            (left + 210, top + 244, Entry(Target::Ai("secret"))),
            (right - 122, top + 244, Do("ai-local-pair")),
            (right - 38, top + 244, Do("ai-forget")),
            (left + 110, bottom - 37, Do("ai-test")),
            (right - 136, bottom - 37, Do("ai-apply")),
        ] {
            let px = (view.left + x as f32 * view.scale).round();
            let py = (view.top + y as f32 * view.scale).round();
            let (tx, ty) = view.point(px as f64, py as f64);
            assert_eq!(
                s.e.layout.at(tx as i32, ty as i32).map(|h| &h.act),
                Some(&action),
                "{tag}"
            );
        }
        let before = s.e.layout.scroller(475, 270).unwrap().maximum;
        s.e.wheel(475, 270, -950);
        s.shot(&format!("share-{tag}"));
        assert_eq!(s.e.model.position("ai"), before);
        assert!(has(&s, S("toggle", "share".into())));
        for action in ["ai-test", "ai-apply"] {
            assert!(has(&s, Do(action)))
        }
        s.fire(S("toggle", "share".into()));
        s.shot(&format!("permission-{tag}"));
        let Some(Dialog::Confirm { body, .. }) = &s.e.model.dialog else {
            panic!("consent")
        };
        assert!(body.contains("OpenBot") && body.contains(LOCAL));
        assert!(!body.contains("요금") && !body.contains("charges"));
        if tag != "ko" {
            for key in [
                "엔진 토큰을 입력해 주세요.",
                "엔진 토큰 형식을 확인해 주세요.",
                "이 기기의 OpenBot 엔진을 먼저 시작해 주세요.",
                "삭제",
                "이 기기",
                "엔진 토큰",
                "auto · 서버 모델",
                "토큰 삭제 예정",
                "저장된 토큰 유지",
                "기기 토큰 사용",
                "엔진 주소",
            ] {
                assert_ne!(s.e.model.tr(key), key, "{tag} - {key}");
            }
            assert!(!body.chars().any(|ch| matches!(ch, '가'..='힣')));
        }
        s.e.model.back();
        idle(&s);
    }
}

#[test]
fn bundled_model_setup_stays_local_and_waits_for_apply_and_share() {
    let mut s = active(false, false);
    s.e.model.state["config"]["embeddedAssistant"] = json!(true);
    s.step(100);
    assert!(has(&s, Do("ai-local-pair")));
    assert!(!has(&s, Entry(Target::Ai("secret"))));
    s.fire(Do("ai-local-pair"));
    idle(&s);
    s.fire(Do("ai-apply"));
    let data = s.request("ai_apply");
    let ai = &data["body"]["ai"];
    assert_eq!(ai["provider"], "openbot");
    assert_eq!(ai["local_pair"], true);
    assert_eq!(ai["secret"], "");
    assert_eq!(s.e.model.config()["share"], false);
    let mut s = active(false, true);
    s.e.model.state["config"]["embeddedAssistant"] = json!(true);
    s.e.model.state["config"]["ai"]["on_device"] = json!(true);
    s.e.model.state["config"]["profiles"][6]["on_device"] = json!(true);
    s.e.model.reset_ai();
    s.step(350);
    s.fire(S("toggle", "share".into()));
    assert!(s.e.model.dialog.is_some());
    idle(&s);
}

#[test]
fn onboard_shortcut_only_prepares_a_local_draft() {
    let mut s = Rig::new(false, false);
    let mut state = demo::scene("voice", false).unwrap().state;
    state["config"]["embeddedAssistant"] = json!(true);
    state["setup"] = json!(false);
    s.e.model.state = state;
    s.e.model.reset_ai();
    s.e.model.show(Page::Api);
    s.step(500);
    s.fire(Do("ai-embedded"));
    idle(&s);
    assert_eq!(s.e.model.ai.profile.txt("provider"), "openbot");
    assert!(s.e.model.ai.local_pair && s.e.model.ai.dirty);
    assert!(has(&s, Do("ai-details")));
    s.fire(Do("ai-details"));
    assert!(has(&s, Entry(Target::Ai("secret"))));
    idle(&s);
}

#[test]
fn offline_face_requires_a_saved_active_on_device_permission() {
    let mut m = demo::scene("local-home", false).unwrap();
    assert!(m.embedded_chat());
    assert_eq!(m.current_mood(), "idle");
    for (field, bad) in [
        ("provider", json!("gateway")),
        ("key_set", json!(false)),
        ("on_device", json!(false)),
        ("base_url", json!("https://relay.invalid")),
        ("model", json!("external-model")),
    ] {
        let saved = m.state["config"]["ai"][field].take();
        m.state["config"]["ai"][field] = bad;
        assert!(!m.embedded_chat(), "{field}");
        assert_eq!(m.current_mood(), "offline");
        m.state["config"]["ai"][field] = saved;
    }
    m.state["config"]["share"] = json!(false);
    assert!(!m.embedded_chat());
    assert_eq!(m.current_mood(), "offline");
    m.state["config"]["share"] = json!(true);
    m.connected = false;
    assert!(!m.embedded_chat());
    assert_eq!(m.current_mood(), "offline");
    m.connected = true;
    m.alert = Some(json!({"title":"timer"}));
    assert_eq!(m.current_mood(), "alert");
}

#[test]
fn privacy_labels_distinguish_embedded_chat_from_a_portable_or_remote_engine() {
    for tag in ["ko", "en", "ja", "zh-CN"] {
        let mut r = Rig::new(false, true);
        for scene in ["local-chat", "local-wait"] {
            r.e.model = demo::scene(&format!("{scene}-{tag}"), false).unwrap();
            r.step(500);
            let expected = r.e.model.tr(if scene == "local-wait" {
                "내장 AI · 처음 답할 때는 모델을 불러오는 시간이 필요해요."
            } else {
                "내장 AI · 이 기기에서 대화해요. 외부 검색은 따로 확인해요."
            });
            assert!(
                r.e.canvas.labels.iter().any(|s| s == expected),
                "{scene}-{tag}"
            );
        }
        let mut m = demo::scene(&format!("local-home-{tag}"), false).unwrap();
        m.state["config"]["share"] = json!(false);
        m.dispatch(S("toggle", "share".into()));
        let Some(Dialog::Confirm { body, .. }) = &m.dialog else {
            panic!("missing consent")
        };
        assert!(body.contains("Qwen3 0.6B") && !body.contains(" · auto"));
        assert!(body.contains(m.tr("이 기기에서만 실행")));
        let mut p = demo::scene(&format!("ai-openbot-{tag}"), true).unwrap();
        p.state["config"]["ai"]["key_set"] = json!(true);
        p.dispatch(S("toggle", "share".into()));
        let Some(Dialog::Confirm { body, .. }) = &p.dialog else {
            panic!("missing engine prompt")
        };
        assert!(body.contains(LOCAL) && !body.contains("Qwen3 0.6B"));
    }
}

#[test]
fn embedded_mode_is_based_on_the_applied_profile_and_not_a_picker_draft() {
    let mut s = Rig::new(false, true);
    s.e.model = demo::scene("local-home", false).unwrap();
    s.e.model.state["config"]["embeddedAssistant"] = json!(false);
    assert!(!s.e.model.embedded_profile());
    s.e.model.state["config"]["embeddedAssistant"] = json!(true);
    assert!(s.e.model.embedded_profile());
    s.e.model.ai.profile["provider"] = json!("openai");
    assert!(s.e.model.embedded_chat());
    s.e.model.state["config"]["ai"]["provider"] = json!("openai");
    s.e.model.ai.profile["provider"] = json!("openbot");
    assert!(!s.e.model.embedded_chat());
    idle(&s);
}
