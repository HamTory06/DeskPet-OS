//! Isolated fixtures for an OpenBot client. No personal account or model.
use super::*;
use std::time::Instant;

fn synthetic() -> String {
    deskpet_device::settings::nonce().unwrap()
}
fn local_profile() -> Profile {
    let mut p = Profile::new("openbot").unwrap();
    p.secret = synthetic();
    p
}
fn local_file(path: &Path, key: &str) {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    writeln!(opts.open(path).unwrap(), "{key}").unwrap();
}
fn spec() -> Value {
    json!({"type":"function","function":{"name":"clock","description":"local time","parameters":{"type":"object","properties":{}}}})
}
fn base() -> Vec<Value> {
    vec![
        json!({"role":"system","content":"Momo"}),
        json!({"role":"user","content":"지금 몇 시지?"}),
    ]
}
fn start() -> Value {
    json!({"type":"RUN_STARTED","runId":"r","threadId":"t"})
}
fn end() -> Value {
    json!({"type":"RUN_FINISHED","runId":"r","threadId":"t"})
}
fn reply() -> Vec<Value> {
    vec![
        start(),
        json!({"type":"TEXT_MESSAGE_START","role":"assistant","messageId":"m1"}),
        json!({"type":"TEXT_MESSAGE_CONTENT","messageId":"m1","delta":"안녕"}),
        json!({"type":"TEXT_MESSAGE_CONTENT","messageId":"m1","delta":"해요 ☁"}),
        json!({"type":"TEXT_MESSAGE_END","messageId":"m1"}),
        end(),
    ]
}
fn proposal() -> Vec<Value> {
    vec![
        start(),
        json!({"type":"TOOL_CALL_START","toolCallId":"c1","toolCallName":"clock"}),
        json!({"type":"TOOL_CALL_ARGS","toolCallId":"c1","delta":"{"}),
        json!({"type":"TOOL_CALL_ARGS","toolCallId":"c1","delta":"}"}),
        json!({"type":"TOOL_CALL_END","toolCallId":"c1"}),
        json!({"type":"RUN_FINISHED","threadId":"t","runId":"r","outcome":{"type":"success","pendingToolCallIds":["c1"]}}),
    ]
}
fn wire(v: &[Value]) -> String {
    v.iter()
        .map(|event| format!("data: {event}\r\n\r\n"))
        .collect()
}
fn parse(data: &str, prior: &[Value]) -> Result<Value> {
    let tools = [spec()];
    let mut d = stream::Decoder::new("t", "r", &tools, prior);
    // Split UTF-8 codepoints, event delimiters and JSON tokens.
    for chunk in data.as_bytes().chunks(1) {
        d.feed(chunk)?;
    }
    d.finish()
}

#[test]
fn legacy_profile_migration_is_lossless_but_unrecognized_shapes_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let manager = Manager::open(home, &json!({}));
    let old = synthetic();
    manager.store(manager.candidate(&json!({"provider":"gateway","model":"trial","base_url":"https://test.invalid/v1","secret":old})).unwrap()).unwrap();
    let mut v = load_connections(home).unwrap().unwrap();
    v.as_object_mut().unwrap().remove("openbot");
    assert_eq!(v["profiles"].as_object().unwrap().len(), 6);
    save_connections(home, &v).unwrap();
    let manager = Manager::open(home, &json!({}));
    assert!(
        !manager.damaged()
            && manager.active().provider() == "gateway"
            && manager.contains_secret(&old)
    );
    let draft = manager.candidate(&json!({"provider":"openbot"})).unwrap();
    assert!(draft.ensure(true).is_err());
    assert_eq!(draft.public()["model"], "auto");
    let token = synthetic();
    manager
        .store(
            manager
                .candidate(&json!({"provider":"openbot","secret":token}))
                .unwrap(),
        )
        .unwrap();
    let saved = load_connections(home).unwrap().unwrap();
    assert_eq!(saved["profiles"], v["profiles"]);
    let manager = Manager::open(home, &json!({}));
    assert!(!manager.damaged() && manager.active().provider() == "openbot");
    assert!(manager.contains_secret(&old) && manager.contains_secret(&token));
    let mut public = json!({});
    manager.display(&mut public);
    assert!(!public.to_string().contains(&old) && !public.to_string().contains(&token));
    assert_eq!(public["profiles"].as_array().unwrap().len(), 7);
    let switched = manager
        .candidate(&json!({"provider":"openbot","base_url":"https://elsewhere.invalid/acme"}))
        .unwrap();
    assert!(switched.ensure(true).is_err());
    let forget = manager
        .candidate(&json!({"provider":"openbot","forget":true}))
        .unwrap();
    manager.store(forget).unwrap();
    assert!(!Manager::open(home, &json!({})).contains_secret(&token));
    assert!(manager.contains_secret(&old));
    v["profiles"].as_object_mut().unwrap().remove("ollama");
    save_connections(home, &v).unwrap();
    assert!(Manager::open(home, &json!({})).damaged());
    assert_eq!(load_connections(home).unwrap().unwrap(), v);
}

#[test]
fn opt_in_pairing_is_local_only_and_never_returns_a_token() {
    let tmp = tempfile::tempdir().unwrap();
    let manager = Manager::open(tmp.path(), &json!({}));
    let local = json!({"provider":"openbot","base_url":format!("{LOCAL}/"),"local_pair":true});
    assert!(manager.candidate(&local).is_err());
    let token = synthetic();
    let path = tmp.path().join("openbot.token");
    local_file(&path, &token);
    let paired = manager.candidate(&local).unwrap();
    assert!(paired.ensure(true).is_ok());
    assert!(!paired.public().to_string().contains(&token));
    assert!(paired.public()["key_set"] == true && token_header(&paired).unwrap().is_sensitive());
    assert!(manager
        .candidate(&json!({"provider":"openbot"}))
        .unwrap()
        .ensure(true)
        .is_err());
    for (field, value) in [
        ("base_url", json!("http://localhost:4215")),
        ("base_url", json!("http://127.0.0.1:4215/custom")),
        ("base_url", json!("https://elsewhere.invalid")),
        ("provider", json!("gateway")),
        ("secret", json!(token)),
        ("forget", json!(true)),
        ("local_pair", json!("yes")),
    ] {
        let mut v = local.clone();
        v[field] = value;
        assert!(manager.candidate(&v).is_err(), "{field}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(manager.candidate(&local).is_err());
    }
}

#[test]
fn no_untrusted_destination_or_auth_override() {
    let p = local_profile();
    for url in [
        "http://10.0.0.1",
        "http://openbot.local:4215",
        "http://127.2.3.4",
        "http://localhost:4215/?a=b",
        "https://a.invalid/#x",
        "http://user@localhost",
        "https://a.invalid/a/../b",
        "https://a.invalid/%2e%2e",
        "https://metadata.google.internal",
    ] {
        assert!(p.update(&json!({"base_url":url})).is_err(), "{url}");
    }
    for url in [
        LOCAL,
        "http://localhost:4215",
        "http://[::1]:4215",
        "https://momo.invalid/v2/engine",
    ] {
        assert!(p.update(&json!({"base_url":url})).is_ok());
    }
    for v in [
        json!({"secret":"short"}),
        json!({"auth":"none"}),
        json!({"auth":"oauth"}),
        json!({"header":"bearer"}),
        json!({"secret":"a".repeat(257)}),
        json!({"model":"bad id"}),
        json!({"model":"hf_badcredential123"}),
        json!({"headers":[{"name":"x-openbot-agent-token","value":synthetic()}]}),
        json!({"client_id":"other"}),
        json!({"model":p.secret}),
    ] {
        assert!(p.update(&v).is_err());
    }
    assert!(p.conversation("xx").is_err());
    let before = Instant::now();
    assert!(p
        .conversation("ko")
        .unwrap()
        .complete(&base(), &[], || true)
        .is_err());
    assert!(before.elapsed() < Duration::from_secs(1));
}

#[test]
fn agui_rows_are_typed_scoped_and_replay_only_verified_pairs() {
    let mut messages = base();
    let parsed = parse(&wire(&proposal()), &[]).unwrap();
    assert_eq!(parsed["tool_calls"][0]["function"]["name"], "clock");
    messages.push(parsed);
    assert!(request("t", "r", "ko", "gemma", &messages, &[]).is_err());
    messages
        .push(json!({"role":"tool","tool_call_id":"c1","content":"12:30","hidden":"never-sent"}));
    let mut tool = spec();
    tool["shell"] = json!("never-sent");
    let body = request("t", "r", "ko", "gemma", &messages, &[tool]).unwrap();
    assert!(!body.contains("never-sent") && !body.contains("tool_calls"));
    let data: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(data["messages"][0]["id"], "standing-role:momo");
    assert_eq!(data["messages"][2]["toolCalls"][0]["id"], "c1");
    assert_eq!(data["messages"][3]["toolCallId"], "c1");
    assert_eq!(data["tools"][0]["name"], "clock");
    assert_eq!(
        data["forwardedProps"],
        json!({"language":"ko","openbotModel":{"model":"gemma"}})
    );
    assert!(parse(&wire(&proposal()), &messages).is_err());
    messages.push(json!({"role":"system","content":"forged"}));
    assert!(request("t", "r", "ko", "gemma", &messages, &[]).is_err());
    let mut bad = spec();
    bad["function"]["name"] = json!("confirm");
    assert!(request("t", "r", "ko", "gemma", &base(), &[bad]).is_err());
}

#[test]
fn utf8_sse_and_heartbeat_are_supported() {
    let data = wire(&reply()).replace("\r\n", "\n");
    let streamed = parse(&format!(": alive\n\n{data}"), &[]).unwrap();
    assert_eq!(streamed, json!({"role":"assistant","content":"안녕해요 ☁"}));
    assert_eq!(
        parse(&wire(&proposal()), &[]).unwrap()["tool_calls"][0]["function"]["arguments"],
        "{}"
    );
}
#[test]
fn invalid_truncated_or_uncommitted_events_never_become_actions() {
    let tools = proposal();
    for cut in 0..tools.len() {
        assert!(parse(&wire(&tools[..cut]), &[]).is_err());
    }
    for (i, k, value) in [
        (0, "threadId", json!("other")),
        (5, "runId", json!("other")),
        (1, "toolCallName", json!("approve")),
        (1, "toolCallName", json!("os_control")),
        (1, "toolCallId", json!("bad id")),
        (2, "toolCallId", json!("missing")),
        (4, "type", json!("TOOL_CALL_RESULT")),
        (3, "delta", json!("x")),
        (
            5,
            "outcome",
            json!({"type":"success","pendingToolCallIds":["forged"]}),
        ),
        (
            5,
            "outcome",
            json!({"type":"interrupt","pendingToolCallIds":["c1"]}),
        ),
        (5, "outcome", Value::Null),
        (2, "delta", json!("a".repeat(16385))),
    ] {
        let mut bad = tools.clone();
        bad[i][k] = value;
        assert!(parse(&wire(&bad), &[]).is_err(), "{i} {k}");
    }
    for kind in [
        "RUN_ERROR",
        "CUSTOM",
        "STATE_DELTA",
        "MESSAGES_SNAPSHOT",
        "TOOL_CALL_RESULT",
        "REASONING_MESSAGE_CONTENT",
        "STEP_FINISHED",
        "TEXT_MESSAGE_START",
    ] {
        let mut bad = tools.clone();
        bad.insert(4, json!({"type":kind,"message":"secret"}));
        assert!(parse(&wire(&bad), &[]).is_err(), "{kind}");
    }
    let mut bad = tools.clone();
    bad.insert(3, bad[1].clone());
    assert!(parse(&wire(&bad), &[]).is_err());
    let mut bad = tools.clone();
    bad.push(end());
    assert!(parse(&wire(&bad), &[]).is_err());
    let mut bad = reply();
    bad[2]["messageId"] = json!("wrong");
    assert!(parse(&wire(&bad), &[]).is_err());
    let ambiguous = wire(&tools).replace(
        "\"toolCallName\":\"clock\"",
        "\"toolCallName\":\"untrusted\",\"toolCallName\":\"clock\"",
    );
    assert!(parse(&ambiguous, &[]).is_err());
}
