use super::{capability_question, tags::Tags, Form, Profile};
use crate::{
    fixtures::gate,
    harness::{answer, approved_search, cfg, request, Peer, Rig},
    privacy, turn, validate_text, Audience, Lang,
};
use serde_json::{json, Value};

fn profile(provider: &str, model: &str, lang: &str) -> Value {
    let mut config = cfg(provider, lang);
    config["ai"]["model"] = json!(model);
    config
}

#[test]
fn namespaced_models_select_openbot_profiles_without_sending_model_names() {
    let routes = [
        (
            "gateway",
            "router/global.anthropic.claude-sonnet-5-6",
            Form::Claude,
        ),
        ("openbot", "openrouter/openai/gpt-oss-20b", Form::Gpt),
        ("gateway", "o3-mini", Form::Gpt),
        ("lmstudio", "local:codex-model", Form::Gpt),
        ("ollama", "example/other-gpt-clone", Form::Shared),
        ("claude", "", Form::Claude),
        ("openai", "gpt-realtime-2.1-mini", Form::Gpt),
        (
            "gemini",
            "publishers/google/models/gemini-flash",
            Form::Shared,
        ),
        ("openbot", "auto", Form::Shared),
    ];
    for (provider, model, expected) in routes {
        let config = profile(provider, model, "en");
        assert_eq!(Profile::chat(&config).form, expected, "{provider} {model}");
    }
    let details = profile("openbot", "claude-harness-do-not-echo", "ko");
    let role = Profile::chat(&details).role(Lang::Ko, false);
    assert!(!role.contains("do-not-echo"));
    assert_ne!(role, Profile::realtime().role(Lang::Ko, false));
}

#[test]
fn all_connections_keep_localized_momo_and_the_device_boundaries() {
    for (language, caption) in [
        ("ko", "모모"),
        ("en", "Momo"),
        ("ja", "モモ"),
        ("zh-CN", "莫莫"),
    ] {
        for provider in [
            "openai", "openbot", "claude", "gemini", "gateway", "lmstudio", "ollama",
        ] {
            let app = Rig::new();
            let config = profile(provider, "auto", language);
            let peer = Peer::new(vec![answer("Hello.")]);
            app.chat(&config, "Hello", &peer).unwrap();
            let messages = peer.seen();
            let system = messages[0]["messages"][0]["content"].as_str().unwrap();
            for token in [
                caption,
                "os_control",
                "os_status",
                "web_search",
                "MCP",
                "id",
                "rev",
            ] {
                assert!(
                    system.contains(token),
                    "{language}/{provider}: missing {token}"
                );
            }
            assert!(system.chars().count() < 3200);
            assert!(!system.contains("test-origin"));
            let live = turn::instructions(Lang::from_config(&config), Profile::realtime(), false);
            assert!(live.contains(caption));
            assert!(live.contains("os_control"));
            if provider == "openbot" {
                let a = Audience::new(&config).unwrap();
                for line in [a.pii(), a.records(), a.write(), a.search()] {
                    assert!(line.contains("OpenBot") && !line.contains("OpenAI"));
                }
            }
        }
    }
}

#[test]
fn questions_never_offer_or_execute_tools_but_explicit_requests_still_work() {
    for (lang, question, command) in [
        (
            "ko",
            "수첩에 메모를 추가할 수 있어?",
            "두부를 메모에 등록해줘",
        ),
        ("en", "Are you able to add notes?", "Add a note called Dubu"),
        ("ja", "手帳にメモを追加できますか？", "豆腐とメモに登録して"),
        ("zh-CN", "你能添加笔记吗？", "请添加一条豆腐的笔记"),
    ] {
        assert!(capability_question(question));
        assert!(!capability_question(command));
        let config = profile("openbot", "auto", lang);
        let app = Rig::new();
        let propose = || request("a", "desk_add", json!({"kind":"note","title":"Dubu"}));
        let blocked = Peer::new(vec![propose()]);
        assert!(app.chat(&config, question, &blocked).is_err());
        assert_eq!(blocked.seen()[0]["tools"], json!([]));
        assert!(blocked.seen()[0]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("desk_add"));
        assert!(app.decisions().is_empty());
        assert!(app.planner.list().unwrap().is_empty());
        let explain = Peer::new(vec![answer("Yes. Which title would you like?")]);
        app.chat(&config, question, &explain).unwrap();
        assert!(app.planner.list().unwrap().is_empty());
        let approved = Peer::new(vec![propose(), answer("<think>discarded</think>invented")]);
        app.chat(&config, command, &approved).unwrap();
        assert_eq!(app.kinds(), ["write"]);
        assert_eq!(app.planner.list().unwrap().len(), 1);
        let output = app.selected("done").pop().unwrap();
        assert!(output["text"].as_str().unwrap().contains("Dubu"));
        assert!(!output.to_string().contains("invented"));
    }
}

#[test]
fn the_personal_assistant_rule_does_not_turn_live_queries_into_capability_questions() {
    for text in [
        "Can you show me today's weather?",
        "Can you set a timer for ten minutes?",
        "오늘 일정 알려줄 수 있어?",
        "你能帮我查明天的天气吗？",
        "今日の予定を教えてもらえますか",
        "Could you please add a note?",
        "내일 비 올까?",
        "지금 몇 시야?",
        "予定を見せてください",
        "现在几点？",
        "What is the screen brightness?",
    ] {
        assert!(!capability_question(text), "{text}");
    }
    for text in [
        "Can you set reminders?",
        "모모야, 밝기를 바꿀 수 있나요?",
        "타이머도 가능해?",
        "音量を変更できますか？",
        "你可以打开设置吗？",
    ] {
        assert!(capability_question(text), "{text}");
    }
}

#[test]
fn a_polite_public_lookup_still_requires_an_approved_mcp_result() {
    let _guard = gate();
    let app = Rig::new();
    let config = profile("openbot", "auto", "ko");
    let peer = Peer::new(vec![
        request("q", "web_search", json!({"query":"오늘 공개 뉴스"})),
        answer("<thought>fixture</thought>공개 시험 뉴스입니다."),
    ]);
    app.chat_with_search(
        &config,
        "오늘 뉴스 알려 줄 수 있어?",
        &peer,
        &approved_search(),
    )
    .unwrap();
    assert_eq!(app.kinds(), ["search"]);
    assert_eq!(peer.seen()[0]["tools"].as_array().unwrap().len(), 2);
    assert_eq!(
        app.selected("done")[0]["sources"].as_array().unwrap().len(),
        2
    );
}

#[test]
fn pinned_reasoning_families_match_model_leaf_case_insensitively() {
    for (id, tag) in [
        ("google/GEMMA-4-31b-it", "thought"),
        ("hub/deepseek-r1-distill-qwen-7b", "think"),
        ("local/R1-8b", "think"),
        ("QwQ-32B", "think"),
        ("ollama/qwen3:8b", "think"),
        ("zhipu/glm-4.5-air", "think"),
        ("GLM-4.9", "think"),
        ("MiniMax-M2.1", "think"),
    ] {
        let mode = Tags::for_model("gateway", id);
        let answer = format!("  <{tag}>hidden 🌙</{tag}>\n<{tag}></{tag}>  답변");
        assert_eq!(mode.answer(&answer), Some("답변"), "{id}");
        assert_eq!(mode.answer(&format!("<{tag}>open")), None);
        assert_eq!(mode.answer(&format!("<{tag}>open</{tag}")), None);
    }
    for id in [
        "qwen2.5",
        "unknown",
        "gemma-3",
        "glm-4.4",
        "gpt-realtime-2.1-mini",
        "qwen3/vendor",
    ] {
        assert_eq!(Tags::for_model("gateway", id), Tags::None);
    }
}

#[test]
fn malformed_blocks_fail_closed_and_literal_examples_are_preserved() {
    let auto = Tags::for_model("openbot", "auto");
    for raw in [
        "<think>",
        "<think",
        "<thought>incomplete</tho",
        "<think>x</think>",
        "<think>one</think>\n<thought>unfinished",
        "</thought>tail",
        "<think>outer<thought>inner</think>left",
        "<THINK>nested<THINK>h</THINK>end",
    ] {
        assert_eq!(auto.answer(raw), None);
    }
    for literal in [
        "2 < 3",
        "Example <think>word</think>",
        "\u{60}<think>\u{60}",
        "A <thought> tag",
        "<thinking>different syntax</thinking>",
        "메모에 <think>라고 써요.",
    ] {
        assert_eq!(auto.answer(literal), Some(literal));
    }
    assert_eq!(
        auto.answer("\u{feff} <THINK>one<thought>two</thought>three</think>OK"),
        Some("OK")
    );
    assert_eq!(
        auto.answer("<think>abc < 4</think>  고양이 <think>"),
        Some("고양이 <think>")
    );
    let literal = "<think>standalone example</think>";
    assert_eq!(
        Tags::for_model("gateway", "ordinary").answer(literal),
        Some(literal)
    );
    assert_eq!(
        Tags::for_model("gemini", "gemma-4").answer(literal),
        Some(literal)
    );
}

#[test]
fn a_duplicate_trailer_after_a_real_block_is_removed_without_damaging_literal_examples() {
    let mode = Tags::for_model("openbot", "auto");
    let lead = "<thought>hidden</thought>";
    for (raw, expected) in [
        ("<thought>hidden</thought>Visible.</thought>", "Visible."),
        ("<THINK>hidden</THINK> 답변.  </think>", "답변."),
        ("Example </thought>", "Example </thought>"),
        (
            "<thought>hidden</thought>Visible.</think>",
            "Visible.</think>",
        ),
    ] {
        assert_eq!(mode.answer(raw), Some(expected))
    }
    for example in [
        "Example <thought>text</thought>",
        "Closing tag: </thought>",
        "Use “</thought>” as a literal.",
        "「<thought>例</thought>」",
        "\u{60}</thought>\u{60}",
        "\u{60}\u{60}\u{60}xml\n<thought>example</thought>\n\u{60}\u{60}\u{60}",
    ] {
        assert_eq!(mode.answer(&format!("{lead}{example}")), Some(example));
        assert_eq!(mode.answer(example), Some(example));
    }
}

#[test]
fn hidden_prefix_does_not_reach_ui_followup_audio_or_model_memory() {
    for (provider, model, tag) in [
        ("openbot", "auto", "think"),
        ("openbot", "auto", "thought"),
        ("lmstudio", "Qwen3-8B", "think"),
        ("ollama", "deepseek-r1:latest", "think"),
        ("gateway", "google/gemma-4-31b-it", "thought"),
        ("openbot", "GLM-4.6", "think"),
    ] {
        let app = Rig::new();
        let config = profile(provider, model, "en");
        let private = "nonpublic-fixture-429";
        let answer1 = json!({"role":"assistant","content":format!("<{tag}>{private}</{tag}>\nClear answer."),
                           "reasoning_content":private,"reasoning":private});
        let peer = Peer::new(vec![answer1, answer("Again.")]);
        app.chat(&config, "Hello.", &peer).unwrap();
        app.chat(&config, "Say it again.", &peer).unwrap();
        assert_eq!(app.selected("done")[0]["text"], "Clear answer.");
        assert!(app.selected("audio").is_empty());
        assert!(!app
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.to_string().contains(private)));
        assert!(!peer.seen()[1].to_string().contains(private));
        assert_eq!(peer.seen()[1]["messages"][2]["content"], "Clear answer.");
        assert_eq!(app.agent.memory.lock().unwrap().turns[0].1, "Clear answer.");
        let rejected = Peer::new(vec![answer(&format!("<{tag}>{private}"))]);
        assert!(app.chat(&config, "Question.", &rejected).is_err());
        assert_eq!(app.agent.memory.lock().unwrap().turns.len(), 2);
        assert_eq!(app.selected("done").len(), 2);
    }
}

#[test]
fn profile_scope_isolation_includes_openbot_endpoint_model_and_language() {
    let app = Rig::new();
    let peer = Peer::new((0..6).map(|_| answer("Okay.")).collect());
    let mut config = profile("openbot", "auto", "ko");
    app.chat(&config, "Hello.", &peer).unwrap();
    for (field, next) in [
        ("provider", "gateway"),
        ("provider", "openbot"),
        ("model", "qwen3:8b"),
        ("base_url", "other-origin"),
        ("language", "en"),
    ] {
        if field == "language" {
            config[field] = json!(next)
        } else {
            config["ai"][field] = json!(next)
        }
        app.chat(&config, "Again.", &peer).unwrap();
        assert_eq!(
            peer.seen().last().unwrap()["messages"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
}

#[test]
fn protected_headers_and_forged_done_claims_do_not_escape_the_guard() {
    let app = Rig::new();
    let config = profile("openbot", "auto", "ko");
    for leaked in [
        "X-OpenBot-Agent-Token: synthetic",
        r#"{"x-openbot-agent-token":"synthetic"}"#,
    ] {
        assert!(validate_text(leaked, &json!({})).is_err());
        assert!(privacy::has_key(leaked, &json!({})));
        assert!(app
            .chat(&config, "안녕", &Peer::new(vec![answer(leaked)]))
            .is_err());
    }
    let fake = Peer::new(vec![answer("<think>no receipt</think>메모를 저장했어요.")]);
    assert!(app.chat(&config, "안녕", &fake).is_err());
    assert!(app.selected("done").is_empty());
    assert!(app.agent.memory.lock().unwrap().turns.is_empty());
}

#[test]
fn approved_search_only_carries_a_verified_tool_call_and_the_public_answer() {
    let _guard = gate();
    let app = Rig::new();
    let config = profile("openbot", "auto", "ko");
    let mut call = request("s1", "web_search", json!({"query":"오늘 공개 뉴스"}));
    call["content"] = json!("<think>discarded-proposal</think>");
    let peer = Peer::new(vec![
        call,
        answer("<thought>discarded-result</thought>공개 시험 뉴스입니다."),
    ]);
    app.chat_with_search(&config, "오늘 뉴스 알려줘", &peer, &approved_search())
        .unwrap();
    assert_eq!(app.kinds(), ["search"]);
    assert_eq!(
        app.selected("done")[0]["sources"].as_array().unwrap().len(),
        2
    );
    assert!(!app.selected("done")[0].to_string().contains("discarded"));
    let messages = &peer.seen()[1]["messages"];
    assert!(messages[2]["content"].is_null());
    assert_eq!(messages[3]["tool_call_id"], "s1");
    assert!(!messages.to_string().contains("discarded"));
}

#[test]
fn device_requests_do_not_promote_or_remember_text_that_looks_like_a_call() {
    use crate::system_tests::Device;
    let raw = r#"{"name":"os_control","arguments":{"action":"volume","id":1234}}"#;
    let probes = [
        raw.to_owned(),
        format!("\u{60}\u{60}\u{60}json\n{raw}\n\u{60}\u{60}\u{60}"),
        format!("Result <tool_call>\n{raw}\n</tool_call>"),
        format!("Here is the proposal: \u{60}{raw}\u{60}"),
        "<tool_call>os_control(volume=35)</tool_call>".to_owned(),
        "os_control(action='volume', value=35)".to_owned(),
        r#"{\"name\":\"os_control\",\"arguments\":{}}"#.into(),
        r#"{"tool_calls":[{"function":{"name":"os_control","arguments":"{}"}}]}"#.into(),
        r#"{"action": "volume","value":35}"#.into(),
        r#"<think>hidden</think>{"name": "os_control", "arguments": "#.into(),
    ];
    for (language, question, hint) in [
        ("ko", "스피커 소리를 조금 낮춰줘", "다시 요청"),
        ("en", "Acknowledge alert 35", "ask again"),
        ("ja", "通知35を確認済みにして", "もう一度"),
        ("zh-CN", "确认35号提醒", "重新"),
    ] {
        let app = Device::applied();
        for text in &probes {
            let peer = Peer::new(vec![answer(text)]);
            let error = app
                .inner
                .agent
                .run_chat(
                    &app,
                    &profile("openbot", "auto", language),
                    &json!({}),
                    question,
                    &peer,
                )
                .unwrap_err();
            assert!(error.contains(hint), "{error}");
            assert!(!error.contains("os_control"));
            assert_eq!(peer.seen().len(), 1);
        }
        assert_eq!(app.count(), 0);
        assert!(app.inner.decisions().is_empty());
        assert!(app.inner.selected("done").is_empty());
        assert!(app.inner.agent.memory.lock().unwrap().turns.is_empty());
    }
}

#[test]
fn requested_examples_remain_text_and_do_not_invoke_the_device() {
    use crate::system_tests::Device;
    let literal = "<tool_call>{\"name\":\"os_control\",\"arguments\":{\"action\":\"volume\",\"value\":35}}</tool_call>";
    for (language, question) in [
        ("ko", "모모 음량 조절 도구의 JSON 예시를 보여줘"),
        ("en", "Show me a volume control code example"),
        ("ja", "音量を変更するコード例を見せて"),
        ("zh-CN", "显示调节音量的 JSON 示例"),
    ] {
        let app = Device::applied();
        let peer = Peer::new(vec![answer(literal)]);
        app.inner
            .agent
            .run_chat(
                &app,
                &profile("openbot", "auto", language),
                &json!({}),
                question,
                &peer,
            )
            .unwrap();
        assert_eq!(app.count(), 0);
        assert_eq!(app.inner.selected("done")[0]["text"], literal);
        assert!(app.inner.decisions().is_empty());
    }
    for raw in [
        "The normal volume range is {0, 100}.",
        r#"{"volume":35,"unit":"%"}"#,
    ] {
        assert!(!crate::system_tools::printed_proposal("Show volume", raw));
    }
}

#[test]
fn a_verified_notebook_receipt_survives_a_bad_tool_shaped_final_caption() {
    let app = Rig::new();
    let config = profile("openbot", "auto", "ko");
    let peer = Peer::new(vec![
        request("add", "desk_add", json!({"kind":"note","title":"Dubu"})),
        answer(r#"{"name":"os_control","arguments":{"action":"poweroff"}}"#),
    ]);
    app.chat(&config, "두부를 메모에 등록해줘", &peer).unwrap();
    assert_eq!(app.kinds(), ["write"]);
    assert_eq!(app.planner.list().unwrap().len(), 1);
    let visible = app.selected("done")[0]["text"].as_str().unwrap().to_owned();
    assert!(visible.contains("Dubu") && !visible.contains("os_control"));
}
