//! The production WebSocket framing is exercised against a loopback-only peer.
//! Scripted sessions do not read environment keys or contact model providers.
use crate::{
    fixtures::gate,
    harness::*,
    realtime::Session,
    socket::{Channel, Live},
    Audience, Input, Job,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    net::{TcpListener, TcpStream},
    sync::mpsc::sync_channel,
    thread,
    time::Duration,
};
use tungstenite::{Message, WebSocket};

fn updated() -> Value {
    json!({"type":"session.updated","session":{"type":"realtime",
    "audio":{"input":{"turn_detection":{"create_response":false}}}}})
}
fn delta(s: &str) -> Value {
    json!({"type":"response.output_text.delta","delta":s})
}
fn done() -> Value {
    json!({"type":"response.done","response":{"status":"completed","output":[]}})
}
fn tool(id: &str, name: &str, args: Value) -> Value {
    json!({"type":"response.done","response":{"status":"completed","output":[
        {"type":"function_call","name":name,"call_id":id,"arguments":args.to_string()}]}})
}
fn spoken(id: &str, text: &str) -> Vec<Value> {
    vec![
        json!({"type":"input_audio_buffer.speech_started","item_id":id}),
        json!({"type":"input_audio_buffer.speech_stopped","item_id":id}),
        json!({"type":"input_audio_buffer.committed","item_id":id}),
        json!({"type":"conversation.item.input_audio_transcription.completed","item_id":id,"transcript":text}),
    ]
}
fn audio(id: &str) -> Value {
    json!({"type":"response.output_audio.delta","item_id":id,"delta":B64.encode(vec![0;7680])})
}
struct Script {
    packets: VecDeque<Value>,
    sent: Vec<Value>,
}
impl Script {
    fn new(expected: Vec<Value>) -> Self {
        Self {
            packets: expected.into(),
            sent: Vec::new(),
        }
    }
    fn count(&self, name: &str) -> usize {
        self.sent.iter().filter(|v| v["type"] == name).count()
    }
}
impl Channel for Script {
    fn send(&mut self, body: Value) -> Result<(), String> {
        self.sent.push(body);
        Ok(())
    }
    fn receive(&mut self) -> Result<Option<Value>, String> {
        self.packets
            .pop_front()
            .map(Some)
            .ok_or_else(|| "simulated network disconnect".to_owned())
    }
}
fn run(
    app: &Rig,
    io: &mut dyn Channel,
    config: &Value,
    question: Option<&str>,
    input: Vec<Input>,
) -> Result<(), String> {
    let (tx, rx) = sync_channel(22);
    for command in input {
        tx.send(command).unwrap();
    }
    app.use_channel(tx);
    let search = approved_search();
    Session::new(
        &app.agent,
        app,
        &search,
        &json!({}),
        rx,
        config,
        Audience::new(config)?,
    )
    .run(io, question)
}
fn receive(socket: &mut WebSocket<TcpStream>) -> Value {
    let data = socket.read().unwrap();
    serde_json::from_str(data.to_text().unwrap()).unwrap()
}
fn send(socket: &mut WebSocket<TcpStream>, packet: Value) {
    socket
        .send(Message::Text(packet.to_string().into()))
        .unwrap();
}

#[test]
fn real_websocket_framing_two_speech_turns_and_playback_truncation() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let (tcp, peer) = listener.accept().unwrap();
        assert!(peer.ip().is_loopback());
        tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut ws = tungstenite::accept(tcp).unwrap();
        let init = receive(&mut ws);
        assert_eq!(init["type"], "session.update");
        let input = &init["session"]["audio"]["input"];
        assert_eq!(input["format"], json!({"type":"audio/pcm","rate":24000}));
        assert_eq!(input["turn_detection"]["create_response"], false);
        assert_eq!(input["turn_detection"]["interrupt_response"], false);
        assert_eq!(input["noise_reduction"]["type"], "far_field");
        assert_eq!(input["transcription"]["languages"], json!(["ko"]));
        assert_eq!(init["session"]["audio"]["output"]["voice"], "marin");
        send(&mut ws, updated());
        let packet = receive(&mut ws);
        assert_eq!(packet["type"], "input_audio_buffer.append");
        assert_eq!(packet["audio"], B64.encode(vec![0; 7680]));
        for event in spoken("q1", "안녕하세요") {
            send(&mut ws, event);
        }
        assert_eq!(receive(&mut ws)["type"], "response.create");
        send(&mut ws, audio("a1"));
        for event in spoken("q2", "다시 말해 줘") {
            send(&mut ws, event);
        }
        assert_eq!(receive(&mut ws)["type"], "response.cancel");
        send(
            &mut ws,
            json!({"type":"response.done","response":{"status":"cancelled"}}),
        );
        let trunc = receive(&mut ws);
        assert_eq!(trunc["type"], "conversation.item.truncate");
        assert_eq!(trunc["audio_end_ms"], 82);
        assert_eq!(trunc["item_id"], "a1");
        assert_eq!(receive(&mut ws)["type"], "response.create");
        send(&mut ws, audio("a2"));
        send(
            &mut ws,
            json!({"type":"response.output_audio_transcript.done","transcript":"다시 말씀드려요."}),
        );
        send(&mut ws, done());
        assert!(matches!(ws.read(), Ok(Message::Close(_)) | Err(_)));
    });
    let stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    let (raw, _) = tungstenite::client(format!("ws://{addr}/test"), stream).unwrap();
    let mut peer = Live::new(raw);
    let mut config = cfg("openai", "ko");
    config["audio"] = true.into();
    let app = Rig::new();
    run(
        &app,
        &mut peer,
        &config,
        None,
        vec![Input::Pcm(vec![0; 7680])],
    )
    .unwrap();
    drop(peer);
    worker.join().unwrap();
    assert_eq!(app.selected("audio").len(), 2);
    assert_eq!(app.selected("transcript").len(), 2);
    assert_eq!(app.selected("interrupt").len(), 1);
    assert_eq!(app.selected("user").len(), 2);
    assert_eq!(app.selected("done").len(), 1);
    assert_eq!(app.selected("done")[0]["text"], "다시 말씀드려요.");
    assert_eq!(app.agent.memory.lock().unwrap().turns.len(), 1);
}

#[test]
fn speech_hold_flushes_waiting_pcm_and_resumes_after_tool() {
    let _guard = gate();
    let app = Rig::new();
    let mut packets = vec![updated()];
    packets.extend(spoken("s", "오늘 뉴스 알려줘"));
    packets.extend([
        tool("q", "web_search", json!({"query":"오늘 공개 뉴스"})),
        delta("공개 시험 뉴스입니다."),
        done(),
    ]);
    let mut ws = Script::new(packets);
    run(
        &app,
        &mut ws,
        &cfg("openai", "ko"),
        None,
        vec![Input::Pcm(vec![0; 7680])],
    )
    .unwrap();
    assert_eq!(app.kinds(), ["search"]);
    let holds = app.selected("input_hold");
    assert_eq!(holds.len(), 2);
    assert_eq!(holds[0]["active"], true);
    assert_eq!(holds[1]["active"], false);
    assert_eq!(ws.count("input_audio_buffer.append"), 1);
    assert_eq!(ws.count("response.create"), 2);
    assert_eq!(
        app.selected("done")[0]["sources"].as_array().unwrap().len(),
        2
    );
}

#[test]
fn language_changes_both_instructions_and_transcription() {
    for (lang, asr, text) in [
        ("ko", "ko", "한국어"),
        ("en", "en", "English"),
        ("ja", "ja", "日本語"),
        ("zh-CN", "zh", "简体中文"),
    ] {
        let app = Rig::new();
        let mut ws = Script::new(vec![updated()]);
        run(&app, &mut ws, &cfg("openai", lang), None, vec![Input::Stop]).unwrap();
        let handshake = &ws.sent[0]["session"];
        assert_eq!(
            handshake["audio"]["input"]["transcription"]["languages"],
            json!([asr])
        );
        assert!(handshake["instructions"].as_str().unwrap().contains(text));
        let mut text_ws = Script::new(vec![updated(), delta("Hello"), done()]);
        run(
            &app,
            &mut text_ws,
            &cfg("openai", lang),
            Some("Hello"),
            vec![],
        )
        .unwrap();
        let first = &text_ws.sent[0]["session"];
        assert_eq!(first["audio"]["input"]["turn_detection"], Value::Null);
        assert_eq!(first["output_modalities"], json!(["text"]));
        assert!(text_ws.sent[2]["response"]["instructions"]
            .as_str()
            .unwrap()
            .contains(text));
    }
}

#[test]
fn unverified_completion_never_releases_reviewed_audio_or_history() {
    let app = Rig::new();
    let mut config = cfg("openai", "ko");
    config["audio"] = true.into();
    let mut ws = Script::new(vec![
        updated(),
        audio("guess"),
        delta("등록했어요."),
        done(),
    ]);
    assert!(run(
        &app,
        &mut ws,
        &config,
        Some("일정에 올려 줄 수 있을까?"),
        vec![]
    )
    .is_err());
    assert!(app.selected("audio").is_empty());
    assert!(app.selected("done").is_empty());
    assert!(app.agent.memory.lock().unwrap().turns.is_empty());
    assert!(app.planner.list().unwrap().is_empty());
    let mut ws = Script::new(vec![updated(), delta("거짓 수치 927"), done()]);
    assert!(run(&app, &mut ws, &config, Some("방금 주가 알려줘."), vec![]).is_err());
    assert!(app.selected("done").is_empty());
    assert_eq!(ws.sent[2]["response"]["tool_choice"]["name"], "web_search");
}

#[test]
fn disconnects_denials_and_mixed_calls_are_not_replayed() {
    let app = Rig::new();
    let mut ws = Script::new(vec![updated(), delta("불완전한 답")]);
    assert!(run(
        &app,
        &mut ws,
        &cfg("openai", "ko"),
        Some("안녕하세요"),
        vec![]
    )
    .is_err());
    assert_eq!(ws.count("response.create"), 1);
    app.approve_all(false);
    let mut ws = Script::new(vec![
        updated(),
        tool("q", "web_search", json!({"query":"오늘의 뉴스"})),
    ]);
    assert!(run(
        &app,
        &mut ws,
        &cfg("openai", "ko"),
        Some("오늘 뉴스는?"),
        vec![]
    )
    .is_err());
    assert_eq!(app.kinds(), ["search"]);
    assert_eq!(ws.count("conversation.item.create"), 1);
    assert_eq!(ws.count("response.create"), 1);
    let multiple = json!({"type":"response.done","response":{"status":"completed","output":[
       {"type":"function_call","name":"web_search","arguments":"{}","call_id":"a"},
       {"type":"function_call","name":"desk_add","arguments":"{}","call_id":"b"}
    ]}});
    let mut ws = Script::new(vec![updated(), multiple]);
    assert!(run(
        &app,
        &mut ws,
        &cfg("openai", "ko"),
        Some("내일 비가 오면 알람을 설정해줘."),
        vec![]
    )
    .is_err());
    assert_eq!(app.kinds(), ["search"]);
    assert!(app.selected("done").is_empty());
    assert!(app.planner.list().unwrap().is_empty());
}

#[test]
fn malformed_voice_input_unsafe_vad_or_missing_consent_fail_closed() {
    let app = Rig::new();
    for size in [0, 1, 3, 24002] {
        let mut ws = Script::new(vec![updated()]);
        assert!(run(
            &app,
            &mut ws,
            &cfg("openai", "ko"),
            None,
            vec![Input::Pcm(vec![0; size])]
        )
        .is_err());
        assert_eq!(ws.count("input_audio_buffer.append"), 0);
    }
    let mut ws = Script::new(vec![json!({"type":"session.updated","session":{}})]);
    assert!(run(
        &app,
        &mut ws,
        &cfg("openai", "ko"),
        None,
        vec![Input::Pcm(vec![0; 7680])]
    )
    .is_err());
    assert_eq!(ws.count("input_audio_buffer.append"), 0);
    let (_, rx) = sync_channel(22);
    assert!(app
        .agent
        .run(&app, &json!({"share":false}), &json!({}), Job::Voice, rx)
        .is_err());
    assert!(app.selected("done").is_empty());
}

#[test]
fn late_cancellation_is_harmless_and_unauthorized_errors_are_local() {
    let app = Rig::new();
    let mut ws = Script::new(vec![
        updated(),
        json!({"type":"error","error":{"code":"response_cancel_not_active"}}),
        delta("정상 응답"),
        done(),
    ]);
    run(
        &app,
        &mut ws,
        &cfg("openai", "ko"),
        Some("짧은 응원 한마디 해줘"),
        vec![],
    )
    .unwrap();
    let mut ws = Script::new(vec![
        json!({"type":"error","error":{"code":"invalid_api_key","message":"private server error"}}),
    ]);
    let err = run(
        &app,
        &mut ws,
        &cfg("openai", "ko"),
        Some("짧은 응원 한마디 해줘"),
        vec![],
    )
    .unwrap_err();
    assert!(!err.contains("private"));
    assert!(err.contains("인증"));
}

fn run_device(
    app: &crate::system_tests::Device,
    ws: &mut Script,
    question: Option<&str>,
) -> Result<(), String> {
    let mut config = cfg("openai", "ko");
    config["audio"] = true.into();
    let (tx, rx) = sync_channel(22);
    if question.is_none() {
        tx.send(Input::Pcm(vec![0; 7680])).unwrap();
    }
    app.inner.use_channel(tx);
    Session::new(
        &app.inner.agent,
        app,
        &approved_search(),
        &json!({}),
        rx,
        &config,
        Audience::new(&config)?,
    )
    .run(ws, question)
}

#[test]
fn device_control_holds_voice_before_approval_and_resumes_without_late_pcm() {
    use crate::system_tests::Device;
    for accepted in [true, false] {
        let mut app = Device::applied();
        app.verify_hold = true;
        app.inner.approve_all(accepted);
        let mut packets = vec![updated()];
        packets.extend(spoken("speech", "알림 35번 확인해줘"));
        packets.extend([
            audio("unconfirmed"),
            delta("볼륨이 99입니다."),
            tool("ack", "os_control", json!({"action":"ack","value":35})),
        ]);
        let mut ws = Script::new(packets);
        let result = run_device(&app, &mut ws, None);
        assert_eq!(result.is_ok(), accepted, "{result:?}");
        assert_eq!(app.count(), 1);
        assert_eq!(app.inner.selected("audio").len(), 0);
        assert_eq!(app.inner.selected("done").len(), usize::from(accepted));
        let holds = app.inner.selected("input_hold");
        assert_eq!(holds.len(), 2);
        assert_eq!(holds[0]["active"], true);
        assert_eq!(holds[1]["active"], false);
        assert_eq!(ws.count("input_audio_buffer.append"), 1);
        assert_eq!(ws.count("response.create"), 1);
        assert_eq!(ws.sent[0]["session"]["tools"].as_array().unwrap().len(), 11);
        assert!(!json!(ws.sent).to_string().contains("기기에서 변경"));
    }
}

#[test]
fn realtime_service_result_blocks_unverified_speech_and_session_change_leaks() {
    use crate::system_tests::Device;
    let app = Device::new(
        json!({"ok":true,"message":"기기 상태는 정상입니다.","data":{"health":"ok"},"changed":false}),
    );
    let mut ws = Script::new(vec![
        updated(),
        tool("r", "os_status", json!({"section":"health"})),
        audio("unverified"),
        delta("시스템 온도가 125도입니다."),
        done(),
    ]);
    run_device(&app, &mut ws, Some("기기 상태 알려줘")).unwrap();
    assert_eq!(
        app.inner.selected("done")[0]["text"],
        "기기 상태는 정상입니다."
    );
    assert!(app.inner.selected("audio").is_empty());
    assert_eq!(ws.count("response.create"), 2);
    let app = Device::applied();
    let mut packets = vec![updated()];
    app.inner
        .continue_once
        .store(true, std::sync::atomic::Ordering::Release);
    packets.extend(spoken("voice", "AI 전송 꺼줘"));
    // A manual request produces a localized response, not a provider turn.
    // After that, a newly spoken voice-stop request terminates the session.
    packets.extend(spoken("later", "음성 대화 종료해줘"));
    packets.push(tool("end", "os_control", json!({"action":"voice_stop"})));
    let mut ws = Script::new(packets);
    run_device(&app, &mut ws, None).unwrap();
    assert_eq!(app.count(), 1);
    assert_eq!(app.calls.lock().unwrap()[0]["args"]["action"], "voice_stop");
    assert_eq!(
        app.inner.selected("done")[0]["text"],
        deskpet_system::settings_notice("ko")
    );
    assert_eq!(ws.count("conversation.item.create"), 0);
    assert_eq!(ws.count("response.create"), 1);
    assert!(app.inner.agent.memory.lock().unwrap().turns.is_empty());
}

#[test]
fn barge_in_discards_a_stale_system_call_and_unplayed_audio() {
    use crate::system_tests::Device;
    let app = Device::applied();
    let mut packets = vec![updated()];
    packets.extend(spoken("s1", "기기를 재부팅해줘"));
    packets.push(audio("deferred"));
    packets.extend(spoken("s2", "멈춰, 다른 얘기하자"));
    packets.push(tool("old", "os_control", json!({"action":"reboot"})));
    packets.extend([delta("다른 이야기를 시작할게요."), done()]);
    let mut ws = Script::new(packets);
    run_device(&app, &mut ws, None).unwrap();
    assert_eq!(ws.count("response.cancel"), 1);
    let cut = ws
        .sent
        .iter()
        .find(|e| e["type"] == "conversation.item.truncate")
        .unwrap();
    assert_eq!(cut["audio_end_ms"], 0);
    assert_eq!(app.count(), 0);
    assert!(app.inner.selected("audio").is_empty());
    assert!(app.inner.decisions().is_empty());
    assert_eq!(app.inner.selected("done").len(), 1);
}

#[test]
fn session_ending_actions_hold_until_teardown_and_do_not_send_a_second_byte() {
    use crate::system_tests::Device;
    for (q, args) in [
        ("잠자기", json!({"action":"sleep"})),
        ("재부팅해줘", json!({"action":"reboot"})),
        ("전원 꺼줘", json!({"action":"poweroff"})),
        ("대화 내역을 지워줘", json!({"action":"clear_chat"})),
        ("음성 대화 종료해줘", json!({"action":"voice_stop"})),
    ] {
        let mut host = Device::applied();
        host.verify_hold = true;
        // Start with a pre-existing approved exchange, then run the OS action
        // in a fresh channel with the same provider identity.
        let mut warm = Script::new(vec![updated(), delta("반갑습니다."), done()]);
        run_device(&host, &mut warm, Some("짧은 응원 한마디 해줘")).unwrap();
        assert_eq!(host.inner.agent.memory.lock().unwrap().turns.len(), 1);
        let mut events = vec![updated()];
        events.extend(spoken("action", q));
        events.push(tool("change", "os_control", args.clone()));
        events.push(delta("No extra model response should be consumed."));
        events.push(done());
        let mut ws = Script::new(events);
        run_device(&host, &mut ws, None).unwrap_or_else(|e| panic!("{q} {e}"));
        assert_eq!(ws.count("input_audio_buffer.append"), 1);
        assert_eq!(ws.count("response.create"), 1);
        assert_eq!(
            ws.count("conversation.item.create"),
            2,
            "only the two existing context rows"
        );
        assert_eq!(ws.packets.len(), 2);
        let holds = host.inner.selected("input_hold");
        assert_eq!(holds.len(), 1);
        assert_eq!(holds[0]["active"], true);
        let final_event = host.inner.selected("done").pop().unwrap();
        assert_eq!(
            final_event["ephemeral"] == true,
            args["action"] == "clear_chat"
        );
        if matches!(args["action"].as_str(), Some("clear_chat")) {
            assert!(host.inner.agent.memory.lock().unwrap().turns.is_empty());
        }
    }
}

#[test]
fn spoken_settings_requests_never_open_a_response_or_reach_any_device_tool() {
    use crate::system_tests::Device;
    for text in [
        "설정 열어줘",
        "음량 30%로 설정해줘",
        "설정을 복원해줘",
        "AI 제공자를 Claude로 바꿔줘",
        "마이크 꺼줘",
        "AI 전송 꺼줘",
    ] {
        let app = Device::applied();
        let mut packets = vec![updated()];
        packets.extend(spoken("pref", text));
        packets.push(tool(
            "forged",
            "os_control",
            json!({"action":"share","value":true}),
        ));
        let mut ws = Script::new(packets);
        assert!(run_device(&app, &mut ws, None).is_err());
        assert_eq!(app.count(), 0);
        assert_eq!(ws.count("response.create"), 0);
        assert_eq!(
            app.inner.selected("done")[0]["text"],
            deskpet_system::settings_notice("ko")
        );
        assert!(app.inner.selected("audio").is_empty());
    }
}
