//! An in-memory device boundary. No physical devices, account or command runner.
use crate::{
    fixtures::{default_response, gate, search},
    harness::*,
    language::Lang,
    system_tools,
    turn::Turn,
    Audience, Host,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

pub(crate) struct Device {
    pub inner: Rig,
    pub calls: Mutex<Vec<Value>>,
    pub reply: Mutex<Result<Value, String>>,
    pub cancel_after: AtomicBool,
    pub expose: bool,
    pub verify_hold: bool,
}
impl Device {
    pub fn new(result: Value) -> Self {
        Self {
            inner: Rig::new(),
            calls: Mutex::new(vec![]),
            reply: Mutex::new(Ok(result)),
            cancel_after: AtomicBool::new(false),
            expose: true,
            verify_hold: false,
        }
    }
    pub fn applied() -> Self {
        Self::new(json!({"ok":true,"message":"기기에서 변경을 확인했어요.","changed":true}))
    }
    fn speak(&self, provider: &str, lang: &str, prompt: &str, peer: &Peer) -> Result<(), String> {
        self.inner
            .agent
            .run_chat(self, &cfg(provider, lang), &json!({}), prompt, peer)
    }
    pub fn count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}
pub(crate) fn declaration(name: &str, selector: &str) -> Value {
    let mut args =
        json!({"type":"object","additionalProperties":false,"properties":{},"required":[selector]});
    args["properties"][selector] = json!({"type":"string"});
    if name == "os_control" {
        args["properties"]["value"] = json!({"description":"Device-declared value semantics."});
    }
    json!({"type":"function","name":name,"description":"Localized by this device.","parameters":args})
}
impl Host for Device {
    fn emit(&self, event: Value) {
        self.inner.emit(event);
    }
    fn approve(&self, title: &str, detail: &str, kind: &str) -> bool {
        self.inner.approve(title, detail, kind)
    }
    fn cancelled(&self) -> bool {
        self.inner.cancelled()
    }
    fn tools(&self) -> Value {
        let mut d = self.inner.tools();
        if self.expose {
            d.as_array_mut().unwrap().extend([
                declaration("os_status", "section"),
                declaration("os_control", "action"),
                declaration("os_external", "url"),
            ]);
        }
        d
    }
    fn bind(&self, name: &str, args: &Value) -> Result<(Value, String), String> {
        assert!(!name.starts_with("os_"));
        self.inner.bind(name, args)
    }
    fn execute(&self, name: &str, args: &Value) -> Result<Value, String> {
        assert!(!name.starts_with("os_"));
        self.inner.execute(name, args)
    }
    fn system(&self, name: &str, args: &Value) -> Result<Value, String> {
        if self.verify_hold {
            assert_eq!(
                self.inner.selected("input_hold").last().unwrap()["active"],
                true
            );
        }
        self.calls
            .lock()
            .unwrap()
            .push(json!({"name":name,"args":args}));
        if !self.approve("Local device decision", "Synthetic request", "device") {
            return Err("기기에서 거절했습니다.".into());
        }
        if self.cancel_after.load(Ordering::Acquire) {
            self.inner.stop.store(true, Ordering::Release);
        }
        self.reply.lock().unwrap().clone()
    }
}

#[test]
fn switching_to_openbot_is_manual_but_its_current_status_can_be_read() {
    for (lang, prompt) in [
        ("ko", "AI 제공자를 오픈봇으로 바꿔줘"),
        ("en", "Switch AI provider to OpenBot"),
        ("ja", "AIプロバイダーをOpenBotに変更して"),
        ("zh-CN", "把AI服务商切换到OpenBot"),
        ("ko", "모모야 지금 오픈봇으로 변경해줘"),
    ] {
        let test = Device::applied();
        let ask = |id: &str| {
            Peer::new(vec![request(
                "link",
                "os_control",
                json!({"action":"ai_provider","value":id}),
            )])
        };
        assert!(test.speak("gateway", lang, prompt, &ask("claude")).is_err());
        assert_eq!(test.count(), 0);
        assert!(test
            .speak("gateway", lang, prompt, &ask("openbot"))
            .is_err());
        assert_eq!(test.count(), 0);
        assert!(test.inner.kinds().is_empty());
    }
    for (question, action) in [
        ("Test the OpenBot connection", "test_ai"),
        ("Refresh OpenBot models", "models"),
    ] {
        let test = Device::applied();
        test.speak(
            "openbot",
            "en",
            question,
            &Peer::new(vec![request("one", "os_control", json!({"action":action}))]),
        )
        .unwrap();
        assert_eq!(test.count(), 1);
    }
    let test = Device::new(
        json!({"ok":true,"changed":false,"message":"OpenBot","data":{"provider":"openbot"}}),
    );
    test.speak(
        "openbot",
        "en",
        "Show the OpenBot connection details",
        &Peer::new(vec![
            request("one", "os_status", json!({"section":"ai"})),
            answer(r#"{"name":"os_control","arguments":{"action":"volume"}}"#),
        ]),
    )
    .unwrap();
    assert_eq!(test.count(), 1);
    assert_eq!(test.inner.selected("done")[0]["text"], "OpenBot");
}

#[test]
fn controls_use_only_system_and_confirmed_host_message_across_providers() {
    for (name, lang, prompt) in [
        ("claude", "ko", "알림 35번 확인해줘"),
        ("gemini", "en", "Acknowledge alert 35"),
        ("gateway", "ja", "通知35を確認済みにして"),
        ("openbot", "ko", "알림 35번 확인해줘"),
        ("lmstudio", "zh-CN", "确认35号提醒"),
        ("ollama", "ko", "알림 35번 확인해줘"),
        ("openai", "en", "Acknowledge reminder 35"),
    ] {
        let d = Device::applied();
        let peer = Peer::new(vec![
            request("a", "os_control", json!({"action":"ack","value":35})),
            answer("I changed everything, including the camera."),
        ]);
        d.speak(name, lang, prompt, &peer).unwrap();
        assert_eq!(d.count(), 1);
        assert_eq!(peer.seen().len(), 1);
        assert_eq!(d.inner.kinds(), ["device"]);
        assert_eq!(
            d.inner.selected("done")[0]["text"],
            "기기에서 변경을 확인했어요."
        );
        assert_eq!(d.inner.selected("refresh").len(), 1);
        assert!(d.inner.agent.memory.lock().unwrap().turns.is_empty());
        let messages = peer.seen();
        let tools = messages[0]["tools"].as_array().unwrap();
        let expected = if deskpet_system::parse(prompt, lang).unwrap().is_empty() {
            11
        } else {
            1
        };
        assert_eq!(tools.len(), expected);
        let os = tools
            .iter()
            .find(|v| v["function"]["name"] == "os_control")
            .unwrap();
        assert_eq!(
            os["function"]["parameters"]["properties"]["value"]["description"],
            "Device-declared value semantics."
        );
        assert!(!tools.iter().any(|v| v["function"]["name"] == "os_external"));
        assert!(messages[0]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("os_status"));
        assert!(messages[0]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("os_control"));
    }
}

#[test]
fn only_restricted_status_data_is_relayed_and_device_message_overrides_hallucinations() {
    let status = json!({"ok":true,"changed":false,"message":"CPU 온도 41도","data":{"cpu":41},
                      "private_field":"do not forward"});
    let d = Device::new(status);
    let peer = Peer::new(vec![
        request("a", "os_status", json!({"section":"health"})),
        answer("CPU 99도"),
    ]);
    d.speak("claude", "ko", "지금 CPU 온도 몇 도야?", &peer)
        .unwrap();
    assert_eq!(d.inner.selected("done")[0]["text"], "CPU 온도 41도");
    assert_eq!(peer.seen().len(), 2);
    let second = peer.seen().pop().unwrap();
    assert_eq!(second["tools"], json!([]));
    let output = second["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(output["role"], "tool");
    let data: Value = serde_json::from_str(output["content"].as_str().unwrap()).unwrap();
    assert_eq!(data["data"]["cpu"], 41);
    assert_eq!(data["untrusted"], true);
    assert!(data.get("private_field").is_none());
    for forbidden in [
        json!({"ip":"192.0.2.5"}),
        json!({"SSID":"synthetic"}),
        json!({"more":{"refresh_token":"do not send"}}),
        json!({"camera":{"image":"synthetic"}}),
        json!({"privateKey":"sensitive"}),
        json!({"data":"data:image/png;base64,fake"}),
    ] {
        let d = Device::new(
            json!({"ok":true,"changed":false,"data":forbidden,"message":"로컬 확인 완료"}),
        );
        let p = Peer::new(vec![request("r", "os_status", json!({"section":"health"}))]);
        d.speak("ollama", "ko", "CPU 온도 알려줘", &p).unwrap();
        assert_eq!(p.seen().len(), 1);
        assert!(!json!(d.inner.selected("done"))
            .to_string()
            .contains("synthetic"));
        assert!(d.inner.agent.memory.lock().unwrap().turns.is_empty());
    }
}

#[test]
fn pending_is_not_success_and_invalid_responses_are_not_displayed() {
    let p = Peer::new(vec![request("q", "os_control", json!({"action":"reboot"}))]);
    let d = Device::new(
        json!({"ok":true,"changed":false,"message":"재시작 요청 접수. 아직 재시작되지 않았습니다."}),
    );
    d.speak("claude", "ko", "모모 재부팅해줘", &p).unwrap();
    assert_eq!(
        d.inner.selected("done")[0]["text"],
        "재시작 요청 접수. 아직 재시작되지 않았습니다."
    );
    assert!(d.inner.selected("refresh").is_empty());
    for r in [
        json!({}),
        json!({"ok":false,"changed":false,"message":"승인 거절"}),
        json!({"ok":true,"changed":true,"message":""}),
        json!({"ok":true,"message":"bad"}),
        json!({"ok":true,"changed":false,"message":"token=private","data":[]}),
        json!({"ok":true,"changed":false,"message":"Authorization: Bearer not-a-real-key"}),
    ] {
        let d = Device::new(r);
        let p = Peer::new(vec![
            request("a", "os_control", json!({"action":"reboot"})),
            answer("완료"),
        ]);
        assert!(d.speak("claude", "ko", "모모 재부팅해줘", &p).is_err());
        assert!(d.inner.selected("done").is_empty());
        assert_eq!(p.seen().len(), 1);
    }
}

#[test]
fn rejected_or_cancelled_device_operation_never_reports_success() {
    for cancel in [false, true] {
        let d = Device::applied();
        d.inner.approve_all(cancel);
        d.cancel_after.store(cancel, Ordering::Release);
        let peer = Peer::new(vec![
            request("p", "os_control", json!({"action":"poweroff"})),
            answer("전원을 종료했습니다."),
        ]);
        let err = d
            .speak("lmstudio", "ko", "기기 전원을 꺼줘", &peer)
            .unwrap_err();
        assert!(err.contains(if cancel { "중단" } else { "거절" }), "{err}");
        assert_eq!(d.count(), 1);
        assert_eq!(peer.seen().len(), 1);
        assert!(d.inner.selected("done").is_empty());
        assert!(d.inner.selected("refresh").is_empty());
    }
}

#[test]
fn vague_negated_private_mismatched_or_unadvertised_actions_never_reach_the_host() {
    for (q, request_args) in [
        ("그거 알아서 해줘", json!({"action":"reboot"})),
        ("재부팅하지 마", json!({"action":"reboot"})),
        ("재부팅하면 어떻게 돼?", json!({"action":"reboot"})),
        ("볼륨을 25로 바꿔줘", json!({"action":"volume","value":70})),
        ("마이크 꺼줘", json!({"action":"mic","value":true})),
        ("카메라 켜줘", json!({"action":"photo"})),
        ("Stop voice chat", json!({"action":"poweroff"})),
        ("Do not take a photo", json!({"action":"photo"})),
        ("백업해줘", json!({"action":"backup","confirmed":true})),
        ("사진 찍어줘", json!({"action":"photo","value":"hidden"})),
        (
            "기기 전원을 꺼줘",
            json!({"action":"shell","value":"poweroff"}),
        ),
        (
            "와이파이에 연결해줘",
            json!({"action":"wifi_connect","value":"Other Network"}),
        ),
        (
            "설정 열어줘",
            json!({"action":"open","value":"https://example.org"}),
        ),
        ("밝기를 88로 해줘", json!({"action":"volume","value":88})),
        ("소리 8로 바꿔줘", json!({"action":"volume","value":-1})),
    ] {
        let d = Device::applied();
        let p = Peer::new(vec![request("x", "os_control", request_args)]);
        assert!(d.speak("gemini", "ko", q, &p).is_err(), "{q}");
        assert_eq!(d.count(), 0, "{q}");
    }
    let mut off = Device::applied();
    off.expose = false;
    let p = Peer::new(vec![request("x", "os_control", json!({"action":"reboot"}))]);
    assert!(off.speak("ollama", "ko", "재부팅해줘", &p).is_err());
    assert_eq!(off.count(), 0);
    assert!(off
        .inner
        .system("os_control", &json!({"action":"reboot"}))
        .is_err());
}

#[test]
fn public_search_and_notebook_results_cannot_invoke_controls() {
    let _lock = gate();
    let search = search("tavily", |url, _, msg| default_response(url, msg));
    for (first, args) in [
        ("web_search", json!({"query":"공개 자료"})),
        ("search_tools", json!({})),
        ("desk_list", json!({"kind":"note"})),
    ] {
        let d = Device::applied();
        let mut guarded = Turn::new("모모 재부팅해줘", Audience::default());
        assert_eq!(guarded.needed(), Some("os_control"));
        assert!(guarded
            .execute(&d, &search, &json!({}), first, &args, "unrelated")
            .is_err());
        assert_eq!(d.count(), 0);
        // An unrecognized phrasing can still reach the normal model planner.
        // A previous external/notes call must independently block the control.
        let mut turn = Turn::new("모모를 지금 바로 재부팅해줘", Audience::default());
        assert!(deskpet_system::parse(&turn.question, "ko")
            .unwrap()
            .is_empty());
        turn.execute(&d, &search, &json!({}), first, &args, "first")
            .unwrap();
        let err = turn
            .execute(
                &d,
                &search,
                &json!({}),
                "os_control",
                &json!({"action":"reboot"}),
                "second",
            )
            .unwrap_err();
        assert!(err.contains("새로 요청"));
        assert_eq!(d.count(), 0);
    }
    let d = Device::applied();
    let mut turn = Turn::new("알림 20번 확인해줘", Audience::default());
    let args = json!({"action":"ack","value":20});
    turn.execute(&d, &search, &json!({}), "os_control", &args, "first")
        .unwrap();
    assert!(turn
        .execute(&d, &search, &json!({}), "os_control", &args, "next")
        .is_err());
    assert_eq!(d.count(), 1);
    assert_eq!(
        turn.finish("카메라를 켰습니다.").unwrap(),
        "기기에서 변경을 확인했어요."
    );
}
#[test]
fn fake_device_results_and_mixed_requests_blocked_before_confirmation() {
    for (q, fake) in [
        ("화면 밝기 조절해 줘", answer("화면 밝기를 바꿨어요.")),
        ("지금 CPU 온도가 몇 도야?", answer("온도는 83도예요.")),
        ("Restart this device", answer("I rebooted the device.")),
        ("마이크 꺼줘", answer("마이크를 껐습니다.")),
        (
            "모모 재부팅해줘",
            json!({"role":"assistant","tool_calls":[
            call("one","clock",json!({})),call("two","os_control",json!({"action":"reboot"}))]}),
        ),
    ] {
        let d = Device::applied();
        assert!(
            d.speak("gemini", "ko", q, &Peer::new(vec![fake])).is_err(),
            "{q}"
        );
        assert_eq!(d.count(), 0);
        assert!(d.inner.selected("done").is_empty());
    }
}

#[test]
fn all_device_sections_are_routed_through_system_only() {
    let examples = [
        ("overview", "모모 상태 요약해줘"),
        ("capabilities", "모모가 할 수 있는 일 알려줘"),
        ("health", "기기 상태 알려줘"),
        ("clock", "지금 몇 시야?"),
        ("network", "인터넷 연결 상태 알려줘"),
        ("display", "현재 화면 비율 알려줘"),
        ("appearance", "현재 화면 밝기 알려줘"),
        ("audio", "현재 음량 알려줘"),
        ("privacy", "개인정보 보호 상태 알려줘"),
        ("ai", "AI 연결 상태 알려줘"),
        ("search", "검색 도구 상태 알려줘"),
        ("alerts", "미확인 알림 몇 개야?"),
        ("services", "시스템 서비스 상태 알려줘"),
        ("update", "업데이트 상태 알려줘"),
        ("wifi_scan", "주변 와이파이 검색해줘"),
    ];
    let d = Device::new(
        json!({"ok":true,"message":"기기에서 상태를 확인했어요.","changed":false,"data":{}}),
    );
    for (i, (section, utterance)) in examples.into_iter().enumerate() {
        let p = Peer::new(vec![request(
            "status",
            "os_status",
            json!({"section":section}),
        )]);
        d.speak("ollama", "ko", utterance, &p)
            .unwrap_or_else(|e| panic!("{section} {e}"));
        assert_eq!(d.count(), i + 1);
    }
    assert_eq!(d.count(), 15);
    assert_eq!(d.inner.selected("done").len(), 15);
    assert!(d.inner.planner.list().unwrap().is_empty());
}

#[test]
fn manual_controls_are_recognized_and_denied_even_with_a_permissive_host() {
    let cases = [
        ("volume", json!(54), "음량을 54로 설정해줘"),
        ("brightness", json!(63), "화면 밝기를 63으로 바꿔줘"),
        ("rotation", json!(90), "화면을 90도로 회전해줘"),
        (
            "displayMode",
            json!("1280x720"),
            "화면 해상도를 1280×720으로 설정해줘",
        ),
        (
            "displayAspect",
            json!("16:9"),
            "화면 비율을 16대9로 설정해줘",
        ),
        ("displayOutput", json!("hdmi"), "HDMI 모니터로 전환해줘"),
        ("audio", json!(true), "음성 답변 켜줘"),
        ("alerts", json!(true), "알림 소리 켜줘"),
        ("mic", json!(false), "마이크 꺼줘"),
        ("camera", json!(false), "카메라 꺼줘"),
        ("share", json!(false), "AI 전송 꺼줘"),
        ("reduceMotion", json!(true), "동작 줄이기 켜줘"),
        ("reduceTransparency", json!(true), "투명도 줄이기 켜줘"),
        ("language", json!("en"), "표시 언어를 영어로 바꿔줘"),
        ("provider", json!("auto"), "검색 제공자를 자동으로 바꿔줘"),
        (
            "ai_provider",
            json!("claude"),
            "AI 제공자를 Claude로 바꿔줘",
        ),
        (
            "model",
            json!("llama3.2:3b"),
            "AI 모델을 llama3.2:3b로 바꿔줘",
        ),
        ("mood", json!("happy"), "기쁜 표정 보여줘"),
        ("open", json!("settings"), "설정 열어줘"),
        ("wifi_connect", Value::Null, "와이파이에 연결해줘"),
        ("clear_chat", Value::Null, "대화 내역을 지워줘"),
        ("backup", Value::Null, "설정 백업해줘"),
        ("restore", Value::Null, "이전 설정을 복원해줘"),
        ("sleep", Value::Null, "모모 잠자기 모드로 바꿔줘"),
        ("wake", Value::Null, "모모 일어나"),
        ("photo", Value::Null, "사진 찍어줘"),
        ("voice_start", Value::Null, "음성 대화 시작해줘"),
        ("voice_stop", Value::Null, "음성 대화 종료해줘"),
        ("reboot", Value::Null, "기기 재부팅해줘"),
        ("poweroff", Value::Null, "기기 전원을 꺼줘"),
        ("test_ai", Value::Null, "AI 연결 테스트해줘"),
        ("models", Value::Null, "모델 목록 새로고침해줘"),
        ("discover", Value::Null, "MCP 도구 목록 조회해줘"),
        ("check_update", Value::Null, "업데이트 파일 확인해줘"),
        ("apply_update", Value::Null, "서명된 업데이트를 적용해줘"),
        ("rollback", Value::Null, "이전 버전으로 롤백해줘"),
        ("ack", json!(172), "알림 172번을 확인 처리해줘"),
    ];
    let d = Device::applied();
    for (name, value, prompt) in cases {
        let mut args = json!({"action":name});
        if !value.is_null() {
            args["value"] = value;
        }
        let p = Peer::new(vec![request("control", "os_control", args.clone())]);
        let before = d.count();
        let result = d.speak("ollama", "ko", prompt, &p);
        if !deskpet_system::agent_control(name) || name == "open" {
            assert!(result.is_err(), "{prompt}");
            assert_eq!(d.count(), before);
        } else {
            result.unwrap_or_else(|e| panic!("{prompt}: {e}"));
            assert_eq!(d.calls.lock().unwrap()[before]["args"], args);
        }
    }
    assert_eq!(d.count(), 16);
    assert_eq!(d.inner.selected("done").len(), 16);
}

#[test]
fn default_and_extra_device_fields_are_fail_closed() {
    let d = Device::applied();
    for args in [
        json!({"action":"volume","value":42,"approve":true}),
        json!({"action":"volume","value":{"nested":42}}),
        json!({"section":"audio"}),
        json!({"action":"volume","value":"42"}),
        json!({"action":"volume","value":42,"url":"https://example.org/"}),
        json!({"action":"volume","value":42,"token":"synthetic"}),
    ] {
        assert!(system_tools::dispatch(
            &d,
            Lang::Ko,
            &json!({}),
            "음량을 42로 바꿔줘",
            "os_control",
            &args
        )
        .is_err());
    }
    assert_eq!(d.count(), 0);
    assert!(d
        .inner
        .system("os_status", &json!({"section":"health"}))
        .is_err());
}

#[test]
fn clearing_chat_has_only_a_transient_confirmation() {
    let d = Device::applied();
    let peer = Peer::new(vec![
        answer("안녕하세요."),
        request("c", "os_control", json!({"action":"clear_chat"})),
    ]);
    d.speak("ollama", "ko", "간단히 인사해줘", &peer).unwrap();
    assert_eq!(d.inner.agent.memory.lock().unwrap().turns.len(), 1);
    d.speak("ollama", "ko", "대화 기록 지워줘", &peer).unwrap();
    assert!(d.inner.agent.memory.lock().unwrap().turns.is_empty());
    let events = d.inner.selected("done");
    assert_eq!(events[1]["ephemeral"], true);
    assert!(!events[0].as_object().unwrap().contains_key("ephemeral"));
    assert_eq!(peer.seen().len(), 2);
}

#[test]
fn every_catalog_example_reaches_the_matching_device_action_in_four_languages() {
    let mut failed = Vec::new();
    let mut total = 0;
    for lang in ["ko", "en", "ja", "zh-CN"] {
        let d =
            Device::new(json!({"ok":true,"changed":false,"message":"Device receipt","data":{}}));
        let catalog = deskpet_system::catalog(lang);
        for row in catalog.as_array().unwrap() {
            if !row["id"].as_str().unwrap_or("").starts_with("os_") {
                continue;
            }
            let text = row["example"].as_str().unwrap_or("");
            if text.is_empty() {
                continue;
            }
            let (name, args) = deskpet_system::parse(text, lang).unwrap().pop().unwrap();
            let before = d.count();
            let endpoint = Peer::new(vec![request("system-step", &name, args.clone())]);
            let trial = d.speak("ollama", lang, text, &endpoint);
            let selected = endpoint.seen();
            assert_eq!(
                selected[0]["tools"].as_array().unwrap().len(),
                1,
                "{lang} {text}"
            );
            assert_eq!(
                selected[0]["tools"][0]["function"]["name"], name,
                "{lang} {text}"
            );
            if trial.is_err() || d.count() != before + 1 {
                failed.push(format!("{lang} {} {text}: {trial:?}", row["id"]));
            } else {
                assert_eq!(d.calls.lock().unwrap()[before]["args"], args);
            }
            total += 1;
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert_eq!(total, 288);
}

#[test]
fn direct_destination_cannot_be_substituted_by_another_screen_or_mutation() {
    for (sentence, args) in [
        (
            "Open AI settings",
            json!({"action":"open","value":"settings"}),
        ),
        (
            "모모 기능 목록 열어줘",
            json!({"action":"open","value":"control_center"}),
        ),
        ("모델 선택 화면 열어줘", json!({"action":"models"})),
        ("마이크 꺼줘", json!({"action":"mic","value":true})),
        (
            "투명도 줄이기 켜줘",
            json!({"action":"reduceMotion","value":true}),
        ),
    ] {
        let lang = if sentence.is_ascii() { "en" } else { "ko" };
        let local = deskpet_system::parse(sentence, lang);
        assert!(
            matches!(&local,Ok(ops) if ops.len()==1)
                || local
                    .as_ref()
                    .is_err_and(|e| e == deskpet_system::settings_notice(lang)),
            "{sentence}"
        );
        let d = Device::applied();
        let peer = Peer::new(vec![request("other", "os_control", args)]);
        assert!(
            d.speak("ollama", lang, sentence, &peer).is_err(),
            "{sentence}"
        );
        assert_eq!(d.count(), 0);
    }
}

#[test]
fn json_strings_or_text_alone_cannot_complete_a_recognized_os_request() {
    for (lang, question, text) in [
        (
            "en",
            "Set volume to 30%",
            r#"{"name":"os_control","arguments":{"action":"volume","value":30}}"#,
        ),
        ("ko", "현재 화면 밝기 알려줘", "화면 밝기는 73%입니다."),
        ("ja", "設定を開いて", "設定画面に移動しました。"),
        ("zh-CN", "把音量设置为30%", "好的，音量是30%。"),
    ] {
        let dev = Device::applied();
        let api = Peer::new(vec![answer(text)]);
        assert!(dev.speak("lmstudio", lang, question, &api).is_err());
        assert_eq!(dev.count(), 0);
        assert!(dev.inner.selected("done").is_empty());
        if deskpet_system::parse(question, lang).is_err() {
            assert!(api.seen().is_empty());
        } else {
            assert_eq!(api.seen()[0]["tools"].as_array().unwrap().len(), 1);
        }
    }
}

#[test]
fn display_aspect_does_not_allow_a_setting_change_but_can_report_the_active_ratio() {
    for (lang, prompt, value) in [
        (Lang::Ko, "화면 비율을 16:9로 바꿔줘", "16:9"),
        (Lang::Ko, "화면 비율을 16대9로 설정해줘", "16:9"),
        (Lang::Ko, "화면 비율을 자동으로 바꿔줘", "auto"),
        (Lang::En, "Set display aspect ratio to 16:10", "16:10"),
        (Lang::Ja, "画面のアスペクト比を9対16に変更して", "9:16"),
        (Lang::Zh, "把屏幕比例设置为21比9", "21:9"),
    ] {
        let d = Device::applied();
        assert_eq!(system_tools::required_tool(prompt, lang), None);
        let args = json!({"action":"displayAspect","value":value});
        assert!(system_tools::dispatch(&d, lang, &json!({}), prompt, "os_control", &args).is_err());
        assert_eq!(d.count(), 0);
        assert!(d.inner.decisions().is_empty());
    }
    let d = Device::new(
        json!({"ok":true,"message":"현재 화면 비율은 16:9입니다.","changed":false,
        "data":{"width":1366,"height":768,"aspect":"16:9","modes":["1366x768"]}}),
    );
    let report = system_tools::dispatch(
        &d,
        Lang::Ko,
        &json!({}),
        "현재 화면 비율 알려줘",
        "os_status",
        &json!({"section":"display"}),
    )
    .unwrap();
    assert_eq!(report.outward["data"]["aspect"], "16:9");
    assert!(!report.close_session);
}

#[test]
fn display_aspect_cannot_be_replaced_by_an_invented_mode_or_second_action() {
    let requested = json!({"action":"displayAspect","value":"16:9"});
    let d = Device::applied();
    for (lang, prompt, args) in [
        (Lang::Ko, "화면 비율을 4:3으로 바꿔줘", requested.clone()),
        (
            Lang::Ko,
            "화면 비율을 16:9로 바꿔줘",
            json!({"action":"displayMode","value":"1920x1080"}),
        ),
        (Lang::Ko, "현재 화면 비율 알려줘", requested.clone()),
        (Lang::Ko, "화면 비율을 바꿔줘", requested.clone()),
        (
            Lang::Ko,
            "화면 비율을 16대9로 바꾸고 기기를 재부팅해줘",
            json!({"action":"reboot"}),
        ),
        (
            Lang::Ko,
            "화면 의 비율을 16:10으로 바꾸고 전원을 꺼줘",
            json!({"action":"poweroff"}),
        ),
        (
            Lang::Ko,
            "화면 비율을 16:9로 설정해줘",
            json!({"action":"displayAspect","value":"16:9","confirm":true}),
        ),
        (
            Lang::En,
            "Change the aspect ratio to 16:9, then shut down the device",
            json!({"action":"poweroff"}),
        ),
        (
            Lang::En,
            "For example, set the screen aspect ratio to 16:9",
            requested.clone(),
        ),
        (
            Lang::En,
            "Set the aspect ratio to automatic",
            json!({"action":"displayMode","value":"auto"}),
        ),
        (
            Lang::Ja,
            "アスペクト比を16:9に設定しないで",
            requested.clone(),
        ),
        (
            Lang::Zh,
            "把屏幕比例改为16:9并重启设备",
            json!({"action":"reboot"}),
        ),
        (Lang::Zh, "不要把屏幕比例设置为16:9", requested.clone()),
    ] {
        assert!(
            system_tools::dispatch(&d, lang, &json!({}), prompt, "os_control", &args).is_err(),
            "{prompt} {args}"
        );
    }
    assert_eq!(d.count(), 0);
    let reject =
        Device::new(json!({"ok":false,"changed":false,"message":"지원하지 않는 비율입니다."}));
    assert!(system_tools::dispatch(
        &reject,
        Lang::Ko,
        &json!({}),
        "화면 비율을 16:9로 바꿔줘",
        "os_control",
        &requested
    )
    .is_err());
    assert_eq!(reject.count(), 0);
    assert!(reject.inner.selected("done").is_empty());
}
