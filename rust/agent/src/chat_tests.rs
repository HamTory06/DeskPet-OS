use crate::{
    fixtures::{gate, search},
    harness::*,
    network::issue,
    Agent, Host, Job,
};
use serde_json::json;
use std::sync::{atomic::Ordering, mpsc::sync_channel};

#[test]
fn opening_an_agent_creates_no_files_or_background_jobs() {
    let home = tempfile::tempdir().unwrap();
    let agent = Agent::open(home.path()).unwrap();
    fn thread_safe<T: Send + Sync>(_: &T) {}
    thread_safe(&agent);
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
    assert!(agent.check_api("").is_err());
    agent.clear();
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}
#[test]
fn no_provider_bypasses_consent_and_pii_precedes_connection() {
    for (provider, caption) in [
        ("openai", "OpenAI"),
        ("claude", "Claude"),
        ("gemini", "Gemini"),
        ("gateway", "API Gateway"),
        ("openbot", "OpenBot"),
        ("lmstudio", "LM Studio"),
        ("ollama", "Ollama"),
    ] {
        for language in ["ko", "en", "ja", "zh-CN"] {
            let mut config = cfg(provider, language);
            let app = Rig::new();
            let peer = Peer::new(vec![]);
            config["share"] = false.into();
            assert!(app.chat(&config, "hello", &peer).is_err());
            config["share"] = true.into();
            app.approve_all(false);
            assert!(app
                .chat(&config, "write about qa@example.org", &peer)
                .is_err());
            assert!(peer.seen().is_empty());
            assert_eq!(app.kinds(), ["share"]);
            let approval = app.decisions().remove(0);
            let title = approval["title"].as_str().unwrap();
            assert!(title.contains(caption), "{title}");
            if provider != "openai" {
                assert!(!title.contains("OpenAI"));
            }
            if language != "ko" {
                assert!(!title.contains("개인정보"));
            }
        }
    }
}

#[test]
fn endpoint_only_gets_clean_bounded_messages_and_matching_scope() {
    let app = Rig::new();
    let mut config = cfg("ollama", "en");
    let peer = Peer::new((0..12).map(|_| answer("Dubu.")).collect());
    for _ in 0..7 {
        app.chat(&config, "What is the dog's name?", &peer).unwrap();
    }
    let history = peer.seen();
    let first = &history[0];
    assert_eq!(first["messages"].as_array().unwrap().len(), 2);
    assert!(first["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("English"));
    assert_eq!(history[1]["messages"][1]["role"], "user");
    assert_eq!(history[1]["messages"][2]["role"], "assistant");
    assert_eq!(history[1]["messages"][2]["content"], "Dubu.");
    assert_eq!(history[6]["messages"].as_array().unwrap().len(), 12);
    assert!(first["tools"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["type"] == "function"
            && v["function"]["name"].is_string()
            && v["function"]["parameters"].is_object()));
    assert!(!first["tools"].to_string().contains("수첩"));
    for (key, value) in [
        ("provider", "claude"),
        ("model", "other"),
        ("base_url", "other-endpoint"),
    ] {
        config["ai"][key] = value.into();
        app.chat(&config, "A separate conversation.", &peer)
            .unwrap();
        assert_eq!(
            peer.seen().last().unwrap()["messages"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
    config["language"] = "ja".into();
    app.chat(&config, "こんにちは", &peer).unwrap();
    let japanese = peer.seen().pop().unwrap();
    assert_eq!(japanese["messages"].as_array().unwrap().len(), 2);
    assert!(japanese["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("日本語"));
    app.agent.clear();
    app.chat(&config, "もう一度", &peer).unwrap();
    assert_eq!(
        peer.seen().last().unwrap()["messages"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(app.selected("user").is_empty());
}

#[test]
fn four_korean_requests_actual_planner_mock_model_and_search() {
    let _guard = gate();
    let app = Rig::new();
    let config = cfg("claude", "ko");
    let search = approved_search();
    for prompt in [
        "내일 오후 3시에 거래처 미팅 등록해줘.",
        "그거 30분 전에 알려줘.",
    ] {
        let plan = app.planner.parse(prompt).unwrap();
        assert!(!plan.is_empty(), "{prompt}");
        for (name, params) in plan {
            let (bound, _) = app.bind(&name, &params).unwrap();
            app.execute(&name, &bound).unwrap();
        }
    }
    let listing = app.planner.list().unwrap();
    assert_eq!(listing.len(), 1);
    let day = tomorrow();
    assert_eq!(listing[0]["at"], format!("{day}T15:00"));
    assert_eq!(listing[0]["notify_at"], format!("{day}T14:30:00"));
    let umbrella = Peer::new(vec![
        request(
            "q1",
            "web_search",
            json!({"query":format!("성남시 {day} 비 예보")}),
        ),
        request(
            "w1",
            "desk_add",
            json!({"kind":"alarm","title":"우산 챙기기","at":format!("{day}T08:00"),"lead":0}),
        ),
        answer("오후 5시 알림을 등록했어요."),
    ]);
    app.chat_with_search(
        &config,
        "내일 성남 날씨 확인해서 비가 오면 아침 8시에 우산 챙기라고 알려줘.",
        &umbrella,
        &search,
    )
    .unwrap();
    assert_eq!(app.kinds(), ["search", "write"]);
    let approvals = app.decisions();
    assert!(approvals[0]["detail"].as_str().unwrap().contains("Claude"));
    assert!(approvals[1]["detail"]
        .as_str()
        .unwrap()
        .contains("자동 재검색은 없어요"));
    assert!(!json!(approvals).to_string().contains("OpenAI"));
    let checked = app.selected("done").remove(0);
    assert_eq!(checked["sources"].as_array().unwrap().len(), 2);
    let body = checked["text"].as_str().unwrap();
    assert!(
        body.contains("현재 조회") && body.contains("8시") && !body.contains("5시"),
        "{body}"
    );
    let log = umbrella.seen();
    assert_eq!(log.len(), 3);
    assert_eq!(log[1]["messages"][2]["role"], "assistant");
    assert_eq!(log[1]["messages"][3]["role"], "tool");
    assert_eq!(log[1]["messages"][3]["tool_call_id"], "q1");
    let listing = app.planner.list().unwrap();
    assert_eq!(listing.len(), 2);
    assert!(listing
        .iter()
        .any(|v| v["kind"] == "alarm" && v["at"] == format!("{day}T08:00")));
    app.execute(
        "desk_add",
        &json!({"kind":"event","title":"시연","at":today()}),
    )
    .unwrap();
    let news = Peer::new(vec![
        request("q2", "web_search", json!({"query":"국내 주요 뉴스"})),
        request("b1", "briefing", json!({"scope":"today"})),
        answer("공개 시험 뉴스 요약"),
    ]);
    app.chat_with_search(
        &config,
        "오늘 일정이랑 주요 뉴스 브리핑해줘.",
        &news,
        &search,
    )
    .unwrap();
    let last = app.selected("done").pop().unwrap();
    let text = last["text"].as_str().unwrap();
    assert!(
        text.contains("내 수첩") && text.contains("시연") && text.contains("공개 자료"),
        "{text}"
    );
    assert_eq!(app.kinds(), ["search", "write", "search", "share"]);
    assert!(app.decisions()[3]["title"]
        .as_str()
        .unwrap()
        .contains("Claude"));
    assert!(app.planner.integrity_check().unwrap());
    let reopened =
        deskpet_planner::Planner::open(&app.home.path().join("notebook.sqlite3")).unwrap();
    assert_eq!(reopened.list().unwrap().len(), 3);
}

#[test]
fn no_forged_tool_results_citations_or_silent_writes() {
    for forged in [
        answer("오늘 최신 수치는 927입니다."),
        json!({"role":"tool","content":"검색 완료"}),
        json!({"role":"assistant","content":"정답","sources":[{"site":"wrong.example"}]}),
        request("x", "system_reboot", json!({})),
        json!({"role":"assistant","tool_calls":[call("q","web_search",json!({"query":"성남 날씨"})),
            call("w","desk_add",json!({"kind":"note","title":"skip"}))]}),
        json!({"role":"assistant","tool_calls":[{"type":"function","id":"x","function":{
            "name":"web_search","arguments":r#"{"query":"first","query":"other"}"#}}]}),
    ] {
        let app = Rig::new();
        let peer = Peer::new(vec![forged]);
        let deny = search("tavily", |_, _, _| {
            panic!("a forged result reached the network")
        });
        assert!(app
            .chat_with_search(&cfg("gemini", "ko"), "오늘 성남 날씨 알려줘", &peer, &deny)
            .is_err());
        assert!(
            app.selected("done").is_empty()
                && app.decisions().is_empty()
                && app.planner.list().unwrap().is_empty()
        );
        assert_eq!(peer.seen().len(), 1);
    }
}

#[test]
fn live_request_requires_a_real_mcp_receipt_not_model_assertion() {
    let _guard = gate();
    for failure in ["quota", "timeout", "empty", "unsafe", "network"] {
        let app = Rig::new();
        let peer = Peer::new(vec![
            request("weather", "web_search", json!({"query":"공개 날씨"})),
            answer("비가 와요."),
        ]);
        let mcp = search("tavily", move |_, _, _| Err(issue(failure)));
        assert!(app
            .chat_with_search(&cfg("lmstudio", "ko"), "오늘 날씨 알려줘", &peer, &mcp)
            .is_err());
        assert_eq!(peer.seen().len(), 1);
        assert!(app.selected("done").is_empty());
        assert!(app.decisions()[0]["detail"]
            .as_str()
            .unwrap()
            .contains("LM Studio"));
    }
}

#[test]
fn denied_sharing_never_appends_a_tool_result() {
    let app = Rig::new();
    app.execute("desk_add", &json!({"kind":"memory","title":"개인 선호"}))
        .unwrap();
    app.approve_all(false);
    let requester = Peer::new(vec![
        request("read", "desk_list", json!({"kind":"memory"})),
        answer("not allowed"),
    ]);
    assert!(app
        .chat(&cfg("lmstudio", "en"), "Look up my preferences", &requester)
        .is_err());
    assert_eq!(requester.seen().len(), 1);
    assert!(!json!(requester.seen()).to_string().contains("개인 선호"));
    assert!(app.decisions()[0]["detail"]
        .as_str()
        .unwrap()
        .contains("개인 선호"));
    assert!(app.decisions()[0]["title"]
        .as_str()
        .unwrap()
        .contains("LM Studio"));
    let peer = Peer::new(vec![request(
        "q",
        "web_search",
        json!({"query":"Seoul forecast"}),
    )]);
    let deny = search("tavily", |_, _, _| panic!("denied search reached network"));
    assert!(app
        .chat_with_search(&cfg("gemini", "en"), "Seoul weather", &peer, &deny)
        .is_err());
    assert_eq!(app.kinds(), ["share", "search"]);
    assert!(app.selected("done").is_empty());
    assert!(app.selected("audio").is_empty());
}

#[test]
fn receipt_supersedes_model_and_changes_are_reviewed_in_all_languages() {
    for (lang, question, title) in [
        ("ko", "두부를 메모에 등록해줘", "수첩 변경"),
        ("en", "Add a note called Dubu", "Allow this notebook"),
        ("ja", "豆腐とメモに登録して", "手帳"),
        ("zh-CN", "请添加一条豆腐的笔记", "更改笔记"),
    ] {
        let app = Rig::new();
        let peer = Peer::new(vec![
            request("write", "desk_add", json!({"kind":"note","title":"Dubu"})),
            answer("invented"),
        ]);
        app.chat(&cfg("gateway", lang), question, &peer).unwrap();
        assert_eq!(app.kinds(), ["write"]);
        let approval = app.decisions().remove(0);
        assert!(approval["title"].as_str().unwrap().contains(title));
        assert!(approval["detail"].as_str().unwrap().contains("API Gateway"));
        assert!(!approval.to_string().contains("OpenAI"));
        let result = app.selected("done").remove(0);
        assert!(result["text"].as_str().unwrap().contains("Dubu"));
        assert!(!result["text"].as_str().unwrap().contains("invented"));
        assert_eq!(app.planner.list().unwrap().len(), 1);
    }
}

#[test]
fn provider_secrets_are_rejected_before_any_disclosure() {
    let app = Rig::new();
    let hidden = "fixture-provider-value";
    let peer = Peer::new(vec![answer(hidden)]);
    let config = cfg("claude", "en");
    let keys = json!({"ai":hidden});
    assert!(app
        .agent
        .run_chat(&app, &config, &keys, hidden, &peer)
        .is_err());
    assert!(peer.seen().is_empty());
    assert!(app
        .agent
        .run_chat(&app, &config, &keys, "A short conversation", &peer)
        .is_err());
    assert!(!json!(app.events.lock().unwrap().clone())
        .to_string()
        .contains(hidden));
    let (_, rx) = sync_channel(22);
    assert!(app
        .agent
        .run(&app, &config, &keys, Job::Search(hidden.into()), rx)
        .is_err());
    assert!(app.kinds().is_empty());
    app.stop.store(true, Ordering::Release);
    assert!(app.chat(&config, "Stop", &peer).is_err());
}

#[test]
fn contradictory_undated_wrong_place_or_time_cannot_reach_alarm_consent() {
    use crate::{turn::Turn, Audience};
    let app = Rig::new();
    let q = "내일 성남 날씨 확인해서 비가 오면 아침 8시에 우산 챙기라고 알려줘.";
    let day = tomorrow();
    let search = approved_search();
    let old = format!("1999{} 성남시 비 예보", &day[4..]);
    for (phrase, freshness, time) in [
        ("내일 부산에 비가 내립니다.", "today", "08:00"),
        ("내일 성남은 비가 내리지 않을 전망입니다.", "today", "08:00"),
        (
            "성남에 오늘 비가 내립니다. 내일은 구름만 많겠습니다.",
            "today",
            "08:00",
        ),
        ("내일 성남에 비가 내립니다.", "older", "08:00"),
        ("성남에 비가 내려요.", "today", "08:00"),
        ("내일 성남에 비가 내려요.", "today", "17:00"),
        (
            "내일 성남에 비가 내려요. 내일 성남은 강수량이 0mm입니다.",
            "today",
            "08:00",
        ),
        (&old, "today", "08:00"),
    ] {
        let mut turn = Turn::new(q, Audience::default());
        turn.sites
            .push(json!({"site":"alpha.example","text":phrase,"freshness":freshness}));
        let args = json!({"kind":"alarm","title":"우산 챙기기","at":format!("{day}T{time}")});
        assert!(
            turn.execute(&app, &search, &json!({}), "desk_add", &args, "a")
                .is_err(),
            "{phrase}"
        );
        assert!(turn
            .finish("우산 알람을 맞춰 뒀어요.")
            .unwrap()
            .contains("저장되지 않았어요."));
    }
    assert!(app.planner.list().unwrap().is_empty());
    assert!(app.decisions().is_empty());
}

#[test]
fn edits_require_fresh_review_and_delete_requires_explicit_request() {
    use crate::{turn::Turn, Audience};
    let rig = Rig::new();
    let search = approved_search();
    let row = rig
        .execute("desk_add", &json!({"kind":"note","title":"처음"}))
        .unwrap()["item"]
        .clone();
    let id = row["id"].clone();
    let mut turn = Turn::new("메모를 변경해줘", Audience::default());
    let change = json!({"id":id,"title":"변경 시도"});
    let remove = json!({"id":id,"action":"delete"});
    assert!(turn
        .execute(&rig, &search, &json!({}), "desk_edit", &change, "1")
        .is_err());
    turn.execute(
        &rig,
        &search,
        &json!({}),
        "desk_list",
        &json!({"kind":"note"}),
        "2",
    )
    .unwrap();
    assert!(turn
        .execute(&rig, &search, &json!({}), "desk_action", &remove, "3")
        .is_err());
    rig.execute("desk_edit", &json!({"id":id,"title":"새 버전"}))
        .unwrap();
    assert!(turn
        .execute(&rig, &search, &json!({}), "desk_edit", &change, "4")
        .is_err());
    assert_eq!(rig.kinds(), ["share"]);
    let mut explicit = Turn::new("메모 삭제해줘", Audience::default());
    explicit
        .execute(
            &rig,
            &search,
            &json!({}),
            "desk_list",
            &json!({"kind":"note"}),
            "1",
        )
        .unwrap();
    rig.approve_all(false);
    assert!(explicit
        .execute(&rig, &search, &json!({}), "desk_action", &remove, "2")
        .is_err());
    assert_eq!(rig.kinds(), ["share", "share", "delete"]);
    assert_eq!(rig.planner.list().unwrap()[0]["title"], "새 버전");
    rig.approve_all(true);
    explicit
        .execute(&rig, &search, &json!({}), "desk_action", &remove, "3")
        .unwrap();
    assert!(rig.planner.list().unwrap().is_empty());
}

#[test]
fn duplicate_writes_and_call_ids_are_not_replayed() {
    use crate::{turn::Turn, Audience};
    let rig = Rig::new();
    let s = approved_search();
    let mut t = Turn::new("노트에 메모 등록해줘", Audience::default());
    let args = json!({"title":"한 번만","kind":"note"});
    t.execute(&rig, &s, &json!({}), "desk_add", &args, "original")
        .unwrap();
    for id in ["original", "new-id"] {
        assert!(t
            .execute(&rig, &s, &json!({}), "desk_add", &args, id)
            .is_err());
    }
    assert_eq!(rig.planner.list().unwrap().len(), 1);
    assert_eq!(rig.kinds(), ["write"]);
    let mut read = Turn::new("내일 거래처 미팅 시간 알려줘", Audience::default());
    assert!(read.finish("미팅은 5시에 있어요.").is_err());
    assert!(read
        .execute(
            &rig,
            &s,
            &json!({}),
            "desk_list",
            &json!({"kind":"memory"}),
            "m"
        )
        .is_err());
    read.execute(
        &rig,
        &s,
        &json!({}),
        "desk_list",
        &json!({"kind":"event","scope":"tomorrow"}),
        "e",
    )
    .unwrap();
    let verified = read.finish("미팅은 5시에 있어요.").unwrap();
    assert!(verified.contains("찾지 못") && !verified.contains("5시"));
}
