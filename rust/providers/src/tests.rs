use super::*;
use std::sync::mpsc;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

struct TestApi {
    base: String,
    rx: mpsc::Receiver<(String, String)>,
    thread: thread::JoinHandle<()>,
}
impl TestApi {
    fn new(responses: Vec<(u16, Value)>) -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", socket.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || {
            for (status, response) in responses {
                let (mut client, addr) = socket.accept().unwrap();
                assert!(addr.ip().is_loopback());
                client
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(client.try_clone().unwrap());
                let mut headers = String::new();
                let mut len = 0;
                loop {
                    let mut s = String::new();
                    reader.read_line(&mut s).unwrap();
                    if s.trim().is_empty() {
                        break;
                    }
                    if let Some(size) = s.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = size.trim().parse().unwrap();
                    }
                    headers.push_str(&s);
                }
                let mut data = vec![0; len];
                reader.read_exact(&mut data).unwrap();
                tx.send((headers.to_lowercase(), String::from_utf8(data).unwrap()))
                    .unwrap();
                let body = response.to_string();
                write!(client,"HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap()
            }
        });
        Self { base, rx, thread }
    }
    fn request(&self) -> (String, String) {
        self.rx.recv_timeout(Duration::from_secs(3)).unwrap()
    }
    fn done(self) {
        self.thread.join().unwrap()
    }
}

#[test]
fn profiles_are_independent_and_redacted() {
    let temp = tempfile::tempdir().unwrap();
    let db = Manager::open(temp.path(), &json!({}));
    let mut cfg = json!({});
    db.display(&mut cfg);
    assert_eq!(cfg["profiles"].as_array().unwrap().len(), NAMES.len());
    let p=db.candidate(&json!({"provider":"gateway","base_url":"https://gateway.example/v1","model":"local",
        "auth":"api_key","secret":"test-credential-never-print","headers":[{"name":"X-Project","value":"synthetic-secret"}]})).unwrap();
    db.store(p).unwrap();
    let db = Manager::open(temp.path(), &json!({}));
    db.display(&mut cfg);
    assert!(cfg["ai"]["key_set"] == true && cfg["ai"]["headers"][0]["saved"] == true);
    assert!(
        !cfg.to_string().contains("test-credential")
            && !cfg.to_string().contains("synthetic-secret")
    );
    let p = db.candidate(&cfg["ai"]).unwrap();
    assert_eq!(p.headers.len(), 1);
    assert!(db.contains_secret("synthetic-secret"));
    let changed = db
        .candidate(
            &json!({"provider":"gateway","base_url":"https://other.example/v1","model":"next"}),
        )
        .unwrap();
    assert!(changed.secret.is_empty() && changed.headers.is_empty());
    assert!(changed.ensure(true).is_err());
    assert_eq!(db.active().name(), "Gateway");
    assert!(!temp.path().join("usage.sqlite3").exists());
    assert!(db
        .candidate(&json!({"provider":"openai","base_url":"https://other.example/v1"}))
        .is_err())
}

#[test]
fn header_abuse_and_unsafe_endpoint_rejected() {
    let p = Profile::new("lmstudio").unwrap();
    for h in [
        "hOSt",
        "x-api-key",
        "Authorization",
        "Content-Length",
        "Transfer-Encoding",
        "X-Foo:Bad",
        "Cookie",
        "X-Header\nX-Test",
    ] {
        assert!(
            p.update(&json!({"headers":[{"name":h,"value":"some"}]}))
                .is_err(),
            "{h}"
        );
    }
    for url in [
        "file:///etc/passwd",
        "http://not-private.example/v1",
        "http://169.254.169.254",
        "http://0.0.0.0:5555",
        "https://user:pw@api.example/v1",
        "https://demo.example/v1?token=foo",
    ] {
        assert!(p.update(&json!({"base_url":url})).is_err(), "{url}");
    }
    assert!(p
        .update(&json!({"base_url":"http://192.168.88.11:1111","auth":"api_key","secret":"sample"}))
        .is_err());
    assert!(p
        .update(
            &json!({"headers":[{"name":"X-Test","value":"one"},{"name":"x-test","value":"two"}]})
        )
        .is_err())
}

#[test]
fn openai_format_local_models_and_gateway_chat() {
    let api = TestApi::new(vec![
        (200, json!({"data":[{"id":"demo"},{"id":"demo"}]})),
        (
            200,
            json!({"choices":[{"message":{"role":"assistant","content":"ok"}}]}),
        ),
    ]);
    let p=Profile::new("gateway").unwrap().update(&json!({"base_url":format!("{}/v1",api.base),"model":"demo","auth":"api_key",
         "secret":"sample-token-in-test","header":"x-api-key","headers":[{"name":"X-Project","value":"sample-project"}]})).unwrap();
    assert_eq!(p.models().unwrap(), ["demo"]);
    let a = api.request();
    assert!(a.0.starts_with("get /v1/models ") && a.1.is_empty());
    let answer = p
        .complete(&[json!({"role":"user","content":"테스트"})], &[])
        .unwrap();
    assert_eq!(answer["content"], "ok");
    let (wire, data) = api.request();
    assert!(
        wire.starts_with("post /v1/chat/completions ")
            && wire.contains("x-api-key: sample-token-in-test")
    );
    assert!(wire.contains("x-project: sample-project") && !wire.contains("authorization:"));
    assert_eq!(
        serde_json::from_str::<Value>(&data).unwrap()["model"],
        "demo"
    );
    api.done();
}

#[test]
fn local_aliases_and_bearer() {
    for provider in ["lmstudio", "ollama"] {
        let api = TestApi::new(vec![(200, json!({"data":[{"id":"korean"}]}))]);
        let p = Profile::new(provider)
            .unwrap()
            .update(&json!({"base_url":api.base,"model":"korean"}))
            .unwrap();
        assert_eq!(p.models().unwrap(), ["korean"]);
        let (h, _) = api.request();
        assert!(h.starts_with("get /v1/models ") && !h.contains("authorization:"));
        api.done();
    }
    let api = TestApi::new(vec![(200, json!({"data":[{"id":"models/gemini-helium"}]}))]);
    let mut p = Profile::new("gemini").unwrap();
    p.base_url = api.base.clone();
    p.secret = "sample-gemini".into();
    assert_eq!(p.models().unwrap(), ["gemini-helium"]);
    let (headers, _) = api.request();
    assert!(headers.contains("authorization: bearer sample-gemini"));
    api.done()
}

#[test]
fn claude_message_and_tool_mapping() {
    let api = TestApi::new(vec![(
        200,
        json!({"role":"assistant","content":[{"type":"text","text":"ok"},
        {"type":"tool_use","id":"t2","name":"briefing","input":{"day":"tomorrow"}}]}),
    )]);
    let mut p = Profile::new("claude").unwrap();
    p.base_url = format!("{}/v1", api.base);
    p.secret = "sample-claude".to_owned();
    let r=p.complete(&[
        json!({"role":"system","content":"system"}),
        json!({"role":"user","content":"please"}),
        json!({"role":"assistant","tool_calls":[{"id":"t1","function":{"name":"desk_list","arguments":"{}"}}]}),
        json!({"role":"tool","tool_call_id":"t1","content":"none"})
    ],&[json!({"type":"function","function":{"name":"desk_list","description":"read","parameters":{"type":"object"}}})]).unwrap();
    let (h, b) = api.request();
    let body: Value = serde_json::from_str(&b).unwrap();
    assert!(
        h.starts_with("post /v1/messages ")
            && h.contains("x-api-key: sample-claude")
            && h.contains("anthropic-version: 2023-06-01")
    );
    assert_eq!(body["messages"][1]["content"][0]["type"], "tool_use");
    assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "t1");
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    assert_eq!(body["system"], "system");
    assert_eq!(
        r["tool_calls"][0]["function"]["arguments"],
        r#"{"day":"tomorrow"}"#
    );
    api.done()
}

#[test]
fn oauth_device_code_throttle_exchange_apply_and_refresh() {
    let api = TestApi::new(vec![
        (
            200,
            json!({"user_code":"ABCD-EFGH","device_code":"sample-private-code","interval":1,"expires_in":600,"verification_uri":"https://verify.example/activate"}),
        ),
        (400, json!({"error":"authorization_pending"})),
        (400, json!({"error":"slow_down"})),
        (
            200,
            json!({"access_token":"mock-bearer-access","refresh_token":"sample-refresh","expires_in":4,"token_type":"Bearer"}),
        ),
        (
            200,
            json!({"access_token":"mock-rotated-access","expires_in":3600,"token_type":"Bearer"}),
        ),
        (200, json!({"data":[{"id":"local-fixture"}]})),
    ]);
    let temp = tempfile::tempdir().unwrap();
    let db = Manager::open(temp.path(), &json!({}));
    let form = json!({"provider":"gateway","base_url":format!("{}/v1",api.base),"auth":"oauth",
        "model":"local-fixture","client_id":"client-test","scope":"read",
        "device_url":format!("{}/code",api.base),"token_url":format!("{}/token",api.base)});
    let p = db.candidate(&form).unwrap();
    let challenge = db.begin(p).unwrap();
    let id = challenge["oauth"]["id"].as_str().unwrap();
    assert_eq!(challenge["oauth"]["user_code"], "ABCD-EFGH");
    assert!(!challenge.to_string().contains("sample-private-code"));
    assert!(api.request().1.contains("client_id=client-test"));
    assert_eq!(db.poll(id).unwrap()["status"], "pending");
    assert!(api.rx.try_recv().is_err());
    for (status, interval) in [("pending", 1), ("pending", 6), ("authorized", 6)] {
        locked(&db.flow).as_mut().unwrap().allow_poll_for_test();
        let result = db.poll(id).unwrap();
        assert_eq!(result["status"], status);
        assert_eq!(result["interval"], interval);
        assert!(api.request().1.contains("device_code=sample-private-code"));
    }
    let p = db.candidate(&form).unwrap();
    assert!(p.token.is_some());
    let mut alternate = form.clone();
    alternate["base_url"] = json!("https://other.example/v1");
    assert!(db.candidate(&alternate).unwrap().token.is_none());
    db.store(p).unwrap();
    let db = Manager::open(temp.path(), &json!({}));
    let live = db.prepare(db.active()).unwrap();
    assert!(api.request().1.contains("grant_type=refresh_token"));
    assert_eq!(live.models().unwrap(), ["local-fixture"]);
    assert!(api
        .request()
        .0
        .contains("authorization: bearer mock-rotated-access"));
    assert!(!live.public().to_string().contains("sample-refresh"));
    api.done();
}
#[test]
fn oauth_cancel_decline_and_timeout() {
    for code in ["access_denied", "expired_token", "cancel"] {
        let mut answers = vec![(
            200,
            json!({"verification_uri":"https://verify.example/activate","user_code":"USER-CODE",
                                        "device_code":"private-device","expires_in":300}),
        )];
        if code != "cancel" {
            answers.push((400, json!({"error":code})))
        }
        let api = TestApi::new(answers);
        let dir = tempfile::tempdir().unwrap();
        let db = Manager::open(dir.path(), &json!({}));
        let conf = json!({"provider":"gateway","auth":"oauth","device_url":format!("{}/start",api.base),
            "token_url":format!("{}/oauth",api.base),"base_url":format!("{}/v1",api.base),"client_id":"local-test"});
        let challenge = db.begin(db.candidate(&conf).unwrap()).unwrap();
        let id = challenge["oauth"]["id"].as_str().unwrap();
        let _ = api.request();
        assert!(db.poll("incorrect").is_err());
        if code == "cancel" {
            assert!(db.cancel(id));
        } else {
            locked(&db.flow).as_mut().unwrap().allow_poll_for_test();
            let v = db.poll(id).unwrap();
            assert_eq!(
                v["status"],
                if code == "access_denied" {
                    "denied"
                } else {
                    "expired"
                }
            );
            let _ = api.request();
        }
        assert!(db.poll(id).is_err());
        api.done()
    }
}
