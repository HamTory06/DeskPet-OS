//! Native navigation tests on a synthetic profile. Never access the system clipboard.
use super::*;
use crate::model::{Dialog, Json};

fn message(dest: &str, value: Value) -> Value {
    let mut msg = nav(dest, "test");
    msg["value"] = value;
    msg
}

fn apply(s: &mut Rig, msg: Value) {
    let dest = msg["destination"].clone();
    s.e.receive(msg);
    s.e.ready();
    assert!(
        !s.e.model.outgoing.iter().any(|op| op["op"] == "navigated"),
        "{dest}"
    );
    s.step(310);
    s.e.ready();
    let ack = take_ack(&mut s.e.model);
    assert_eq!(ack["destination"], dest);
    assert_eq!(ack["ok"], true, "no receipt for {dest}");
}

fn reject(s: &mut Rig, msg: Value) {
    let dest = msg["destination"].clone();
    s.e.receive(msg);
    assert_eq!(take_ack(&mut s.e.model)["ok"], false, "{dest}");
}

fn unchanged(s: &Rig) {
    assert!(
        !s.e.model.outgoing.iter().any(|req| req["op"] == "action"),
        "unexpected service call"
    );
}

#[test]
fn settings_are_manual_in_all_languages_even_when_a_command_is_forged() {
    let mut s = Rig::new(true, true);
    for locale in ["ko", "en", "ja", "zh-CN"] {
        s.e.model.state["config"]["language"] = json!(locale);
        s.e.model.state["capabilities"] = deskpet_system::catalog(locale);
        s.e.model.show(Page::Abilities);
        s.e.model.capability_group = 3;
        let cfg = s.e.model.config().clone();
        let rows =
            s.e.model
                .ability_rows()
                .into_iter()
                .cloned()
                .collect::<Vec<_>>();
        assert!(rows.len() >= 36);
        for row in rows {
            assert_eq!(row["permission"], "local_only");
            assert_eq!(row["example"], "");
            let id = row.txt("id");
            s.e.model.dispatch(S("capability", id.into()));
            s.e.model.dispatch(S("cap-draft", id.into()));
            assert!(
                s.e.model.chat.is_empty() && s.e.model.dialog.is_some(),
                "{id}"
            );
            s.e.model.back();
            reject(&mut s, nav(id.rsplit('.').next().unwrap(), "manual"));
            assert_eq!(s.e.model.config(), &cfg);
            assert_eq!(s.e.model.page, Page::Abilities);
        }
        for target in [
            "settings", "ai", "models", "oauth", "privacy", "wifi", "display", "search", "health",
            "system", "language",
        ] {
            reject(&mut s, nav(target, "blocked"));
            for verb in [
                "maximize",
                "minimize",
                "restore_window",
                "close_window",
                "scroll_up",
                "scroll_down",
            ] {
                reject(&mut s, message(verb, json!(target)));
            }
        }
    }
    for field in [
        "draft", "provider", "focus", "ssid", "settings", "models", "allow", "action", "button",
        "url", "value",
    ] {
        let mut msg = nav("chat", "injected");
        msg[field] = json!("settings");
        reject(&mut s, msg);
    }
    unchanged(&s);
}

#[test]
fn manual_display_and_login_shortcuts_do_not_open_an_agent_chat() {
    for (key, tab) in [
        ("os_control.displayAspect", "display"),
        ("os_control.volume", "display"),
        ("os_control.open.privacy", "privacy"),
        ("os_control.ai_provider", "voice"),
        ("os_control.provider", "search"),
        ("os_control.open.wifi", "wifi"),
    ] {
        let mut s = Rig::new(true, true);
        s.e.model.state["capabilities"] = deskpet_system::catalog("ko");
        s.e.model.show(Page::Abilities);
        s.e.model.dispatch(S("capability", key.into()));
        s.step(370);
        assert!(s.e.layout.find("대화에 넣기").is_none());
        s.fire(S("cap-open", key.into()));
        assert_eq!(s.e.model.page, Page::Settings, "{key}");
        assert_eq!(s.e.model.tab, tab);
        assert!(s.e.model.chat.is_empty());
        s.no_action("settings");
        s.no_action("chat");
    }
}

#[test]
fn command_driven_previews_never_fall_back_to_settings() {
    let mut s = Rig::new(true, true);
    for dest in ["mood", "housing", "touch_check"] {
        apply(&mut s, nav(dest, "preview"));
        s.e.model.back();
        assert_eq!(s.e.model.page, Page::Face);
    }
    apply(&mut s, nav("mood", "preview"));
    s.e.model.dispatch(Do("end-preview"));
    assert_eq!(s.e.model.page, Page::Face);
    s.e.model.show(Page::Settings);
    s.e.model.dispatch(Do("calibrate"));
    s.e.model.back();
    assert_eq!(s.e.model.page, Page::Settings);
    unchanged(&s);
    let mut device = Rig::new(false, true);
    reject(&mut device, nav("housing", "desktop-only"));
}

#[test]
fn all_notebook_views_and_seven_new_forms_are_reachable_without_a_write() {
    let mut s = Rig::new(true, true);
    s.capture("notebook-navigation");
    for (name, filter) in [
        ("today", "today"),
        ("planner", "all"),
        ("events", "event"),
        ("tasks", "task"),
        ("notes", "note"),
        ("memory", "memory"),
        ("alarms", "remind"),
        ("timers", "timer"),
        ("briefings", "briefing"),
        ("done", "done"),
    ] {
        apply(&mut s, nav(name, "filter"));
        assert_eq!(s.e.model.page, Page::Book);
        assert_eq!(s.e.model.book.filter, filter);
        if matches!(name, "timers" | "briefings") {
            s.fire(Do("new-record"));
            assert_eq!(s.e.model.book.draft.as_ref().unwrap().kind, filter);
            s.e.model.back();
        }
    }
    apply(&mut s, nav("book_search", "search"));
    assert_eq!(s.e.model.keyboard.as_ref().unwrap().target, Target::Filter);
    s.e.model.back();
    apply(&mut s, message("find_entries", json!("커피")));
    assert_eq!(s.e.model.book.query, "커피");
    for day in ["2024-02-29", "2026-12-31"] {
        apply(&mut s, message("view_day", json!(day)));
        assert_eq!(s.e.model.book.day_view.unwrap().to_string(), day);
        assert!(s.e.model.book.query.is_empty());
    }
    for bad in ["2026-02-29", "2026-13-12", "tomorrow", "2024-6-03"] {
        reject(&mut s, message("view_day", json!(bad)));
    }
    for (k, ..) in crate::book::KINDS {
        apply(&mut s, message("new_entry", json!(k)));
        let draft = s.e.model.book.draft.as_ref().unwrap();
        assert_eq!(draft.kind, k);
        assert!(draft.id.is_none() && draft.title.is_empty());
        reject(&mut s, nav("home", "leave"));
        assert_eq!(s.e.model.book.draft.as_ref().unwrap().kind, k);
        if k == "note" {
            s.shot("blank-note")
        }
        s.e.model.back();
    }
    reject(&mut s, message("new_entry", json!("settings")));
    s.e.model.state["notebookAvailable"] = json!(false);
    reject(&mut s, nav("done", "damaged"));
    reject(&mut s, message("new_entry", json!("task")));
    reject(&mut s, message("maximize", json!("planner")));
    unchanged(&s);
}

#[test]
fn entry_open_requires_the_same_item_and_revision_until_presentation() {
    let mut s = Rig::new(true, true);
    s.e.model.state["items"] = json!([
        {"id":37,"rev":2,"kind":"note","title":"Expense log","at":"","lead":-1,"repeat":"none"}
    ]);
    let mut msg = message("view_entry", json!(37));
    reject(&mut s, msg.clone());
    msg["rev"] = json!(1);
    reject(&mut s, msg.clone());
    msg["rev"] = json!(2);
    apply(&mut s, msg.clone());
    assert_eq!(s.e.model.book.draft.as_ref().unwrap().title, "Expense log");
    s.e.model.back();
    s.e.receive(msg);
    s.step(310);
    s.e.model.state["items"][0]["rev"] = json!(3);
    s.e.ready();
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    unchanged(&s);
}

#[test]
fn named_windows_preserve_other_apps_and_refuse_to_discard_unsent_text() {
    let mut s = Rig::new(true, true);
    s.e.model.expanded[2] = true;
    for (value, page, i) in [("chat", Page::Chat, 0), ("planner", Page::Book, 1)] {
        apply(&mut s, message("maximize", json!(value)));
        assert_eq!(s.e.model.page, page);
        assert!(s.e.model.expanded[i]);
        apply(&mut s, message("minimize", json!(value)));
        assert_eq!(s.e.model.page, Page::Face);
        assert!(s.e.model.minimised[i]);
        apply(&mut s, message("restore_window", json!(value)));
        assert_eq!(s.e.model.page, page);
        assert!(!s.e.model.minimised[i] && !s.e.model.expanded[i]);
        apply(&mut s, message("close_window", json!(value)));
        assert_eq!(s.e.model.page, Page::Face);
        assert!(!s.e.model.minimised[i]);
    }
    assert!(s.e.model.expanded[2]);
    apply(&mut s, nav("search_chat", "search"));
    assert!(s.e.model.search);
    apply(&mut s, nav("chat", "normal"));
    assert!(!s.e.model.search);
    s.e.model.chat = "keep me".into();
    reject(&mut s, message("close_window", json!("chat")));
    assert_eq!(s.e.model.chat, "keep me");
    s.e.model.chat.clear();
    s.e.model.ai.dirty = true;
    reject(&mut s, nav("planner", "preserve"));
    unchanged(&s);
}

#[test]
fn scroll_receipts_depend_on_rendered_content_and_actual_motion() {
    let mut s = Rig::new(true, true);
    s.e.model.state["capabilities"] = deskpet_system::catalog("ko");
    s.e.model.state["history"] = json!((0..14)
        .map(|i| json!({"role":"user","text":format!("Row {i}")}))
        .collect::<Vec<_>>());
    s.e.model.state["items"] = json!((1..24)
        .map(|i| json!({"id":i,"rev":1,"kind":"note","title":format!("Note {i}"),"at":""}))
        .collect::<Vec<_>>());
    apply(&mut s, nav("planner", "start"));
    for (target, name) in [
        ("planner", "book"),
        ("capabilities", "apps-all"),
        ("chat", "chat"),
    ] {
        s.e.model.scroll.insert(name, 0);
        apply(&mut s, message("scroll_down", json!(target)));
        assert!(s.e.model.position(name) > 0);
        let was = s.e.model.position(name);
        apply(&mut s, message("scroll_up", json!(target)));
        assert!(s.e.model.position(name) < was);
        s.e.receive(message("scroll_up", json!(target)));
        s.step(315);
        s.e.ready();
        assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    }
    let before = s.e.model.position("chat");
    s.e.model.state["history"][0]["text"] = json!("changed");
    let mut state = s.e.model.state.clone();
    state["history"][0]["text"] = json!("another");
    s.e.receive(json!({"type":"state","state":state}));
    assert_eq!(s.e.model.position("chat"), before);
    apply(&mut s, message("find_capability", json!("수첩")));
    assert!(!s.e.model.ability_rows().is_empty());
    assert_eq!(s.e.model.capability_query, "수첩");
    unchanged(&s);
}

#[test]
fn latest_sources_only_by_position_and_known_url_without_launch_or_copy() {
    let mut s = Rig::new(true, true);
    s.e.model.offscreen = true;
    s.e.model.state["history"] = json!([
        {"role":"assistant","text":"older","sources":[{"url":"https://old.example/item"}]},
        {"role":"assistant","text":"recent","sources":[{"url":"https://new.example/report","title":"Official news","text":"Read locally"}]},
        {"role":"user","text":"my choice","sources":[{"url":"https://spoof.example/"}]}
    ]);
    let mut msg = message("show_source", json!(1));
    for url in [
        "https://old.example/item",
        "https://spoof.example/",
        "file:///tmp/note",
        "https://new.example/other",
    ] {
        msg["url"] = json!(url);
        reject(&mut s, msg.clone());
        assert!(s.e.model.dialog.is_none());
    }
    msg["url"] = json!("https://new.example/report");
    apply(&mut s, msg.clone());
    assert!(
        matches!(&s.e.model.dialog,Some(Dialog::Info{body,..}) if body.contains("Official news"))
    );
    s.e.model.back();
    msg["value"] = json!(0);
    reject(&mut s, msg.clone());
    msg["value"] = json!(2);
    reject(&mut s, msg.clone());
    msg["value"] = json!(1);
    msg["destination"] = json!("copy_source");
    reject(&mut s, msg.clone());
    msg["destination"] = json!("show_source");
    s.e.receive(msg);
    s.step(315);
    s.e.model.state["history"][1]["sources"][0]["url"] = json!("https://new.example/new");
    s.e.ready();
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    unchanged(&s);
}

#[test]
fn photo_close_is_only_for_a_visible_preview_and_does_not_grant_permissions() {
    let mut s = Rig::new(false, true);
    reject(&mut s, nav("hide_photo", "empty"));
    let photo = crate::model::Photograph {
        value: tiny_skia::Pixmap::new(10, 10).unwrap(),
        until: 9000,
    };
    s.e.model.photo = Some(photo);
    s.e.model.camera = true;
    reject(&mut s, nav("hide_photo", "capturing"));
    s.e.model.camera = false;
    reject(&mut s, nav("home", "hidden"));
    apply(&mut s, nav("hide_photo", "preview"));
    assert!(s.e.model.photo.is_none());
    apply(&mut s, nav("greet", "hello"));
    assert_eq!(s.e.model.reaction.map(|r| r.0), Some("happy"));
    unchanged(&s);
}

fn alarm(s: &mut Rig, id: i64) {
    s.e.receive(
        json!({"type":"alert","alert":{"id":id,"title":"Private note","at":"2026-12-31T12:00"}}),
    );
    s.step(410)
}

#[test]
fn a_vote_takes_priority_over_an_existing_reminder_and_cannot_be_impersonated() {
    let mut s = Rig::new(false, true);
    alarm(&mut s, 73);
    let p = s.pending("live", "ack", "확인할까요?", "미확인 알림 1건");
    s.e.receive(json!({"type":"confirm","pending":p}));
    s.step(400);
    assert!(s.e.model.alert.is_some() && s.e.model.pending.is_some());
    assert!(s.e.layout.find("알림 확인").is_none());
    assert!(s.e.layout.find("모모에게 요청").is_none());
    reject(&mut s, nav("notifications", "p"));
    reject(&mut s, nav("wake", "p"));
    s.e.model.dispatch(S("ask-alert", "73".into()));
    s.no_action("confirm");
    s.no_action("ack");
    s.clicked(518, 390);
    let r = s.request("confirm");
    assert_eq!(r["body"]["allow"], false);
    s.reply(&r, json!({"ok":true}));
    assert!(s.e.model.alert.is_some() && s.e.model.pending.is_none());
    s.clicked(606, 357);
    assert_eq!(s.request("ack")["body"]["id"], 73);
}

#[test]
fn ask_momo_leaves_alert_unread_and_return_or_new_arrival_reopens_the_sheet() {
    let mut s = Rig::new(false, true);
    s.capture("assistant-alert");
    reject(&mut s, nav("notifications", "none"));
    alarm(&mut s, 4);
    s.shot("incoming");
    s.clicked(210, 357);
    s.step(315);
    s.shot("ask");
    assert_eq!(s.e.model.page, Page::Chat);
    assert!(s.e.model.alert.is_none() && s.e.model.chat.is_empty());
    assert_eq!(s.e.model.state["alerts"].as_array().unwrap().len(), 1);
    s.state();
    s.no_action("chat");
    s.no_action("confirm");
    s.no_action("ack");
    assert!(s.e.model.alert.is_none());
    s.clicked(603, 429);
    assert!(matches!(
        s.e.model.keyboard.as_ref().map(|e| &e.target),
        Some(Target::Chat)
    ));
    s.e.model.back();
    s.step(315);
    let p = s.pending("decline", "ack", "확인할까요?", "미확인 알림 1건");
    s.e.receive(json!({"type":"confirm","pending":p}));
    s.step(410);
    s.clicked(518, 390);
    let r = s.request("confirm");
    assert_eq!(r["body"]["allow"], false);
    s.reply(&r, json!({"ok":true}));
    s.step(410);
    assert!(s.e.model.alert.is_none());
    s.clicked(500, 40);
    assert_eq!(s.e.model.alert.as_ref().unwrap()["id"], 4);
    s.step(380);
    s.clicked(210, 357);
    apply(&mut s, nav("notifications", "reveal"));
    assert_eq!(s.e.model.alert.as_ref().unwrap()["id"], 4);
    s.step(390);
    s.clicked(210, 357);
    alarm(&mut s, 11);
    assert_eq!(s.e.model.alert.as_ref().unwrap()["id"], 11);
    s.no_action("ack");
    s.no_action("chat");
    let p = s.pending("accept", "ack", "확인할까요?", "미확인 알림 1건");
    s.e.receive(json!({"type":"confirm","pending":p}));
    s.step(410);
    s.clicked(650, 390);
    let r = s.request("confirm");
    assert_eq!(r["body"]["allow"], true);
    s.reply(&r, json!({"ok":true}));
    s.e.model.state["alerts"] = json!([]);
    s.state();
    assert!(s.e.model.alert.is_none() && s.e.model.parked_alerts.is_empty());
}

#[test]
fn incoming_alert_cannot_drop_keyboard_or_editor() {
    let mut s = Rig::new(false, true);
    s.e.model.show(Page::Chat);
    s.e.model.begin_edit(Target::Chat);
    s.e.model.enter_text("Unsent input");
    alarm(&mut s, 1);
    assert!(s.e.layout.find("모모에게 요청").is_none());
    s.clicked(210, 357);
    assert_eq!(s.e.model.keyboard.as_ref().unwrap().value, "Unsent input");
    assert!(s.e.model.alert.is_some());
    s.no_action("ack");
    s.no_action("chat");
}

#[test]
fn unread_shortcuts_only_fill_the_requested_localized_draft() {
    let mut s = Rig::new(true, true);
    s.capture("alert-prompts");
    for language in ["ko", "en", "ja", "zh-CN"] {
        s.e.model.state["config"]["language"] = json!(language);
        s.e.model.state["capabilities"] = deskpet_system::catalog(language);
        s.e.model.state["history"] = json!([]);
        s.e.model.state["alerts"] = json!([]);
        s.state();
        alarm(&mut s, 90);
        s.clicked(210, 357);
        s.step(300);
        s.shot(&format!("single-{language}"));
        s.clicked(294, 274);
        let action = s.e.model.command_example("os_control.ack_current").unwrap();
        assert_eq!(s.e.model.chat, action);
        assert_eq!(
            deskpet_system::parse(action, language).unwrap()[0].1["action"],
            "ack_current"
        );
        s.e.model.chat.clear();
        s.step(300);
        s.clicked(513, 277);
        assert_eq!(
            s.e.model.chat,
            s.e.model.command_example("os_status.alerts").unwrap()
        );
        s.e.model.chat.clear();
        s.e.model.state["history"] =
            json!([{"role":"user","text":"..."},{"role":"assistant","text":"OK"}]);
        alarm(&mut s, 91);
        s.clicked(210, 357);
        s.step(300);
        s.shot(&format!("multiple-{language}"));
        let action =
            s.e.model
                .command_example("os_control.ack_all")
                .unwrap()
                .to_owned();
        s.fire(S("draft", action.clone()));
        assert_eq!(s.e.model.chat, action);
        s.e.model.chat.clear();
        assert_eq!(s.e.model.state["alerts"].as_array().unwrap().len(), 2);
        assert!(s.e.model.pending.is_none());
        assert!(s.e.model.parked_alerts.len() == 2);
        s.no_action("ack");
        s.no_action("confirm");
        s.no_action("chat");
        s.no_action("search");
    }
}

#[test]
fn clipboard_copy_needs_one_exact_user_authorization_and_a_presented_frame() {
    const URL: &str = "https://source.example.org/one";
    let mut s = Rig::new(true, true);
    s.e.model.state["history"] = json!([{
        "role":"assistant", "text":"...", "sources":[{"url":URL,"title":"Source"}]
    }]);
    let mut request = message("copy_source", json!(1));
    request["url"] = json!(URL);
    reject(&mut s, request.clone());
    let authorize = |s: &mut Rig, id: &str, kind: &str, url: &str, allow: bool| {
        let mut p = s.pending(id, kind, "복사할까요?", &format!("출처 · 1\n{url}"));
        p["url"] = json!(url);
        s.e.receive(json!({"type":"confirm","pending":p}));
        s.step(400);
        s.fire(Vote(id.into(), allow));
        s.request("confirm")
    };
    for (id, kind, url, allow) in [
        ("denied", "copy_source", URL, false),
        ("unrelated", "system", URL, true),
        (
            "other-link",
            "copy_source",
            "https://source.example.org/two",
            true,
        ),
    ] {
        let r = authorize(&mut s, id, kind, url, allow);
        s.reply(&r, json!({"ok":true}));
        reject(&mut s, request.clone());
    }
    let r = authorize(&mut s, "accepted", "copy_source", URL, true);
    s.e.receive(request.clone());
    assert!(s.e.model.deferred.is_some());
    assert!(s.e.model.visit.is_none());
    s.reply(&r, json!({"ok":true}));
    s.step(260);
    assert!(s.e.model.visit.is_some());
    let mut copies = Vec::new();
    s.e.model.present_with(|link| {
        copies.push(link.to_owned());
        true
    });
    assert_eq!(copies, [URL]);
    assert_eq!(take_ack(&mut s.e.model)["ok"], true);
    s.e.model.present_with(|_| panic!("copied twice"));
    s.e.model.back();
    reject(&mut s, request.clone());

    let r = authorize(&mut s, "expire", "copy_source", URL, true);
    s.reply(&r, json!({"ok":true}));
    s.e.receive(request.clone());
    s.e.model
        .present_with(|_| panic!("copied before rendering"));
    assert!(s.e.model.visit.is_some());
    s.step(9000);
    s.e.model.present_with(|_| panic!("copied after expiry"));
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    s.e.model.back();
    let r = authorize(&mut s, "failure", "copy_source", URL, true);
    s.reply(&r, json!({"ok":true}));
    s.e.receive(request.clone());
    s.step(300);
    s.e.model.present_with(|_| false);
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    s.e.model.back();
    reject(&mut s, request.clone());

    let r = authorize(&mut s, "cancelled", "copy_source", URL, true);
    s.reply(&r, json!({"ok":true}));
    s.e.receive(request.clone());
    s.step(310);
    s.e.receive(json!({"type":"interrupt"}));
    s.e.model
        .present_with(|_| panic!("copied after interruption"));
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    s.e.model.back();

    let r = authorize(&mut s, "disconnected", "copy_source", URL, true);
    s.reply(&r, json!({"ok":true}));
    s.e.receive(json!({"type":"disconnect"}));
    assert!(s.e.model.copy_approval.is_none());
    reject(&mut s, request);
}

#[test]
fn navigation_handles_only_declared_fields_and_does_not_pretend_a_hidden_page_was_drawn() {
    let mut s = Rig::new(true, true);
    for (name, value) in [
        ("find_entries", json!("")),
        ("find_entries", json!("https://example.org/")),
        ("find_capability", json!("한".repeat(81))),
        ("view_day", json!("2026-01-01T15:00")),
        ("view_entry", json!({"id":42,"rev":1})),
        ("close_window", json!("settings")),
        ("new_entry", json!("abc")),
    ] {
        reject(&mut s, message(name, value));
    }
    s.e.receive(nav("notes", "switch"));
    s.e.model.show(Page::Control);
    s.step(260);
    s.e.ready();
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    s.e.receive(nav("tasks", "blocked"));
    let pending = s.pending("private", "delete", "수첩에서 삭제할까요?", "...");
    s.e.receive(json!({"type":"confirm","pending":pending}));
    s.step(360);
    s.e.ready();
    assert_eq!(take_ack(&mut s.e.model)["ok"], false);
    unchanged(&s);
}
