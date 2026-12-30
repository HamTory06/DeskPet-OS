//! Explicit response creation and controlled interruption. The server is not authorised to
//! start responses on VAD alone, and interrupted requests are not replayed.
use crate::{
    clip,
    clock::{MAX_OUTPUT, MODEL, TRANSCRIBE, VOICE_SECONDS},
    openbot::Profile,
    privacy,
    search::Search,
    socket::{self, Channel},
    strict,
    turn::{self, active, phase, Turn, WRITE},
    Agent, Audience, Host, Input, Lang, Scope,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const INVALID: &str = "음성 서버 응답을 확인할 수 없어요.";
const TIMED_OUT: &str = "응답 대기 시간을 넘었어요. 이미 보낸 요청은 자동 반복하지 않아요.";

fn session(
    host: &dyn Host,
    search: &Search,
    voice: bool,
    speak: bool,
    lang: Lang,
) -> Result<Value> {
    let pcm = json!({"type":"audio/pcm","rate":24000});
    let mut input = json!({"format":pcm,"turn_detection":null});
    if voice {
        input["turn_detection"] = json!({"type":"server_vad","threshold":0.52,"prefix_padding_ms":320,
            "silence_duration_ms":650,"create_response":false,"interrupt_response":false});
        input["noise_reduction"] = json!({"type":"far_field"});
        input["transcription"] = json!({"model":TRANSCRIBE,"languages":[lang.asr()]});
    }
    Ok(json!({
        "type":"realtime","instructions":turn::instructions(lang,Profile::realtime(),false), "tools":turn::tools(host,search,lang)?, "tool_choice":"auto",
        "max_output_tokens":MAX_OUTPUT,"output_modalities":[if speak{"audio"}else{"text"}],
        "audio":{"input":input,"output":{"format":pcm,"voice":"marin"}}
    }))
}
fn event_type(event: &Value) -> Result<&str> {
    let name = event["type"].as_str().ok_or(INVALID)?;
    if name != "error" {
        return Ok(name);
    }
    match event["error"]["code"].as_str() {
        Some("invalid_api_key") => Err(socket::status(401)),
        Some("insufficient_quota" | "rate_limit_exceeded") => Err(socket::status(429)),
        Some("response_cancel_not_active") => Ok("noop"),
        _ => Err("Realtime 요청이 거절됐어요. 권한과 음성 모델을 확인해 주세요.".into()),
    }
}
fn message(role: &str, text: &str) -> Value {
    let kind = if role == "user" {
        "input_text"
    } else {
        "output_text"
    };
    json!({"type":"conversation.item.create","item":{"type":"message","role":role,
          "content":[{"type":kind,"text":text}]}})
}
fn item_id(e: &Value) -> Result<String> {
    e["item_id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
        .map(String::from)
        .ok_or_else(|| INVALID.into())
}

pub(crate) struct Session<'a> {
    agent: &'a Agent,
    host: &'a dyn Host,
    search: &'a Search,
    keys: &'a Value,
    input: Receiver<Input>,
    speak: bool,
    audience: Audience,
    config: &'a Value,
    voice: bool,
    started: Instant,
    activity: Instant,
    deadline: Instant,
    generation: u64,
    closing: bool,
    current: Option<Turn>,
    step: u8,
    forced: Option<&'static str>,
    review: bool,
    discard: bool,
    responding: bool,
    submitted: usize,
    segments: HashSet<String>,
    pending: VecDeque<(String, Instant)>,
    transcripts: HashMap<String, String>,
    item: Option<String>,
    output_id: Option<String>,
    truncate: Option<(String, u32, Instant)>,
    output_bytes: usize,
    buffered: Vec<String>,
    delta: String,
}

impl<'a> Session<'a> {
    pub(crate) fn new(
        agent: &'a Agent,
        host: &'a dyn Host,
        search: &'a Search,
        keys: &'a Value,
        input: Receiver<Input>,
        config: &'a Value,
        audience: Audience,
    ) -> Self {
        let now = Instant::now();
        Self {
            agent,
            host,
            search,
            keys,
            input,
            speak: config["audio"] == true,
            config,
            audience,
            voice: false,
            started: now,
            activity: now,
            deadline: now,
            generation: 0,
            closing: false,
            current: None,
            step: 0,
            forced: None,
            review: false,
            discard: false,
            responding: false,
            submitted: 0,
            segments: HashSet::new(),
            pending: VecDeque::new(),
            transcripts: HashMap::new(),
            item: None,
            output_id: None,
            truncate: None,
            output_bytes: 0,
            buffered: Vec::new(),
            delta: String::new(),
        }
    }

    pub(crate) fn run(mut self, ws: &mut dyn Channel, text: Option<&str>) -> Result<()> {
        self.voice = text.is_none();
        self.drive(ws, text)
    }
    fn drive(&mut self, ws: &mut dyn Channel, text: Option<&str>) -> Result<()> {
        active(self.host)?;
        let config = session(
            self.host,
            self.search,
            self.voice,
            self.speak,
            self.audience.lang,
        )?;
        ws.send(json!({"type":"session.update","session":config}))?;
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            active(self.host)?;
            if Instant::now() >= deadline {
                return Err(TIMED_OUT.into());
            }
            let Some(event) = ws.receive()? else {
                continue;
            };
            if event_type(&event)? != "session.updated" {
                continue;
            }
            let accepted = &event["session"];
            if self.voice
                && accepted["audio"]["input"]["turn_detection"]["create_response"] != false
            {
                return Err("자동 응답 중지 설정을 확인하지 못해 마이크를 중지했어요.".into());
            }
            if accepted
                .get("max_output_tokens")
                .is_some_and(|m| m.as_u64().is_none_or(|n| n > MAX_OUTPUT))
            {
                return Err("응답 길이 한도를 확인할 수 없어 요청을 중지했어요.".into());
            }
            if accepted["model"]
                .as_str()
                .is_some_and(|name| name != MODEL && !name.starts_with(&format!("{MODEL}-")))
            {
                return Err("요청한 모델과 서버 모델이 달라요.".into());
            }
            break;
        }
        let (generation, history) =
            self.agent
                .context(Scope::from(self.config, self.audience, true));
        self.generation = generation;
        for (question, answer) in history {
            active(self.host)?;
            if privacy::has_key(&question, self.keys) || privacy::has_key(&answer, self.keys) {
                continue;
            }
            ws.send(message("user", &question))?;
            ws.send(message("assistant", &answer))?;
        }
        if let Some(q) = text {
            ws.send(message("user", q))?;
            self.new_turn(ws, q, None)?;
        } else {
            phase(self.host, "listening");
        }
        while !self.closing {
            active(self.host)?;
            if self.voice {
                self.pump(ws)?;
            }
            if self.closing {
                break;
            }
            if self.responding && Instant::now() >= self.deadline {
                return Err(TIMED_OUT.into());
            }
            if let Some(data) = ws.receive()? {
                self.event(ws, &data)?;
            }
        }
        Ok(())
    }

    fn new_turn(
        &mut self,
        ws: &mut dyn Channel,
        question: &str,
        item: Option<String>,
    ) -> Result<()> {
        self.step = 0;
        self.item = item;
        self.current = Some(Turn::new(question, self.audience));
        if self.voice {
            self.host.emit(json!({"type":"user","text":if question.is_empty(){self.audience.lang.t("음성 질문","Voice input","音声入力","语音输入")}else{question}}));
        }
        if let Some(message) = crate::system_tools::settings_block(question, self.audience.lang) {
            self.host
                .emit(json!({"type":"done","text":message,"sources":[]}));
            self.current = None;
            self.buffered.clear();
            self.output_id = None;
            self.activity = Instant::now();
            self.closing = !self.voice;
            if self.voice {
                phase(self.host, "listening");
            }
            return Ok(());
        }
        self.response(ws)
    }

    fn response(&mut self, ws: &mut dyn Channel) -> Result<()> {
        active(self.host)?;
        if self.closing {
            return Ok(());
        }
        if self.responding || self.step >= 7 {
            return Err("작업 단계 한도에서 멈췄어요. 반영된 항목을 확인해 주세요.".into());
        }
        let turn = self.current.as_ref().ok_or(INVALID)?;
        self.forced = turn.needed();
        let choice = if let Some(name) = self.forced {
            json!({"type":"function","name":name})
        } else if self.step >= 6 || turn.tool_count() >= 8 || turn.system.is_some() {
            "none".into()
        } else {
            "auto".into()
        };
        self.review = turn.review();
        self.step += 1;
        self.delta.clear();
        self.buffered.clear();
        self.output_bytes = 0;
        self.output_id = None;
        self.discard = false;
        phase(self.host, "thinking");
        self.responding = true;
        ws.send(json!({"type":"response.create","response":{"instructions":turn::instructions(self.audience.lang,Profile::realtime(),false),
            "tool_choice":choice,"output_modalities":[if self.speak{"audio"}else{"text"}]}}))?;
        self.deadline = Instant::now() + Duration::from_secs(50);
        Ok(())
    }
    fn interrupt(&mut self, ws: &mut dyn Channel) -> Result<()> {
        if self.responding && !self.discard {
            self.discard = true;
            ws.send(json!({"type":"response.cancel"}))?;
            self.deadline = Instant::now() + Duration::from_secs(10);
        }
        if let Some(id) = self.output_id.take() {
            if self.output_bytes > 0 {
                self.truncate = Some((
                    id,
                    if self.buffered.is_empty() {
                        (self.output_bytes / 48) as u32
                    } else {
                        0
                    },
                    Instant::now() + Duration::from_secs(1),
                ));
            }
        }
        self.buffered.clear();
        self.host.emit(json!({"type":"interrupt"}));
        if self.voice {
            phase(self.host, "listening");
        }
        Ok(())
    }
    fn truncate(&mut self, ws: &mut dyn Channel, ms: u32) -> Result<()> {
        if let Some((item, maximum, _)) = self.truncate.take() {
            ws.send(
                json!({"type":"conversation.item.truncate","item_id":item,"content_index":0,
                "audio_end_ms":ms.min(maximum)}),
            )?;
        }
        Ok(())
    }
    fn drain_held(&mut self) {
        // A bounded channel is required at the host. Never send an old PCM
        // fragment after a tool review or postpone an explicit stop.
        for _ in 0..64 {
            match self.input.try_recv() {
                Ok(Input::Stop | Input::Interrupt) => {
                    self.closing = true;
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }

    fn perform_calls(&mut self, ws: &mut dyn Channel, calls: &[&Value]) -> Result<()> {
        for call in calls {
            active(self.host)?;
            let name = call["name"].as_str().ok_or(INVALID)?;
            let id = call["call_id"].as_str().ok_or(INVALID)?;
            let args = call["arguments"]
                .as_str()
                .filter(|raw| raw.len() <= 16 * 1024)
                .and_then(|raw| strict::parse(raw.as_bytes()))
                .ok_or("도구 입력을 읽을 수 없어 멈췄어요.")?;
            let output = self.current.as_mut().ok_or(INVALID)?.execute(
                self.host,
                self.search,
                self.keys,
                name,
                &args,
                id,
            )?;
            active(self.host)?;
            if self
                .current
                .as_ref()
                .and_then(|t| t.system.as_ref())
                .is_some_and(|r| r.close_session)
            {
                return Ok(());
            }
            ws.send(json!({"type":"conversation.item.create","item":{
                "type":"function_call_output","call_id":id,"output":output.to_string()}}))?;
        }
        Ok(())
    }

    fn completed(&mut self, ws: &mut dyn Channel, result: &Value) -> Result<()> {
        if !self.responding {
            return Err("예상하지 않은 응답을 감지해 연결을 종료했어요.".into());
        }
        self.responding = false;
        if self.discard {
            self.current = None;
            self.discard = false;
            return Ok(());
        }
        if result["status"] != "completed" {
            return Err("AI가 답변을 마치지 못했어요. 자동으로 다시 보내지 않아요.".into());
        }
        let rows: &[Value] = match result.get("output") {
            None | Some(Value::Null) => &[],
            Some(v) => v.as_array().ok_or(INVALID)?,
        };
        let calls: Vec<_> = rows
            .iter()
            .filter(|item| item["type"] == "function_call")
            .collect();
        if let Some(needed) = self.forced {
            if !calls.iter().any(|v| v["name"] == needed) {
                return Err("필요한 도구 실행이 확인되지 않아 멈췄어요.".into());
            }
        }
        let turn = self.current.as_ref().ok_or(INVALID)?;
        if !calls.is_empty() {
            if self.step >= 7 || calls.len() + turn.tool_count() > 8 {
                return Err("도구 호출 한도에서 멈췄어요.".into());
            }
            if calls.len() > 1
                && calls.iter().any(|v| {
                    v["name"]
                        .as_str()
                        .is_some_and(|s| WRITE.contains(&s) || crate::system_tools::is_system(s))
                })
            {
                return Err("검색·조회 결과를 확인한 다음 하나씩 변경할 수 있어요. 이번 요청은 적용하지 않았어요.".into());
            }
            if self.voice {
                self.host.emit(json!({"type":"input_hold","active":true}));
                self.drain_held();
            }
            let result = if self.closing {
                Ok(())
            } else {
                self.perform_calls(ws, &calls)
            };
            if self.voice {
                self.drain_held();
                // The outer host stops voice and clears hold atomically on job
                // exit. Never reopen a device between a privacy change and close.
                let ending = self
                    .current
                    .as_ref()
                    .and_then(|t| t.system.as_ref())
                    .is_some_and(|r| r.close_session);
                if !ending && !self.closing {
                    self.host.emit(json!({"type":"input_hold","active":false}));
                }
                self.activity = Instant::now();
            }
            result?;
            if let Some(report) = self
                .current
                .as_ref()
                .and_then(|t| t.system.as_ref())
                .filter(|r| r.local_only)
            {
                active(self.host)?;
                report.deliver(self.agent, self.host);
                self.closing = self.closing || !self.voice || report.close_session;
                self.current = None;
                self.buffered.clear();
                self.output_id = None;
                if self.voice && !self.closing {
                    phase(self.host, "listening");
                }
                return Ok(());
            }
            return self.response(ws);
        }
        let raw = if !self.delta.is_empty() {
            self.delta.trim().to_owned()
        } else {
            rows.iter()
                .filter_map(|row| row["content"].as_array())
                .flatten()
                .filter_map(|p| p["transcript"].as_str().or_else(|| p["text"].as_str()))
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_string()
        };
        if raw.is_empty() {
            return Err("빈 응답을 받았어요.".into());
        }
        if raw.chars().count() > 12000 || privacy::has_key(&raw, self.keys) {
            return Err("답변 내용을 안전하게 확인할 수 없어요.".into());
        }
        let answer = turn.finish(&raw)?;
        active(self.host)?;
        if !self.buffered.is_empty()
            && (answer == raw || (turn.system.is_none() && answer.contains(&raw)))
        {
            phase(self.host, "speaking");
            for pcm in self.buffered.drain(..) {
                active(self.host)?;
                self.host.emit(json!({"type":"audio","pcm":pcm}));
            }
        } else if !self.buffered.is_empty() {
            self.output_id = None;
            self.buffered.clear();
        }
        self.host
            .emit(json!({"type":"done","text":answer,"sources":turn.sites}));
        if turn.system.is_none() {
            self.agent
                .remember(self.generation, &turn.question, &answer);
        }
        self.current = None;
        self.activity = Instant::now();
        if self.voice {
            phase(self.host, "listening");
        } else {
            self.closing = true;
        }
        Ok(())
    }

    fn event(&mut self, ws: &mut dyn Channel, e: &Value) -> Result<()> {
        let kind = event_type(e)?;
        match kind {
            "input_audio_buffer.speech_started" if self.voice => {
                self.activity = Instant::now();
                if self.responding || self.output_id.is_some() {
                    self.interrupt(ws)?;
                }
                phase(self.host, "listening");
            }
            "input_audio_buffer.committed" if self.voice => {
                let id = item_id(e)?;
                if self.segments.contains(&id) {
                    return Ok(());
                }
                if self.segments.len() >= 50 || self.pending.len() >= 3 {
                    return Err("음성 대화가 길어져 종료했어요. 다시 시작해 주세요.".into());
                }
                self.segments.insert(id.clone());
                self.pending
                    .push_back((id, Instant::now() + Duration::from_millis(1500)));
                self.activity = Instant::now();
                phase(self.host, "thinking");
            }
            "conversation.item.input_audio_transcription.completed" if self.voice => {
                let id = item_id(e)?;
                if self.transcripts.contains_key(&id) {
                    return Ok(());
                }
                if self.transcripts.len() >= 50 {
                    return Err(INVALID.into());
                }
                let text = clip(e["transcript"].as_str().unwrap_or(""), 2000)
                    .trim()
                    .to_owned();
                if privacy::has_key(&text, self.keys) {
                    return Err("음성에 인증정보가 포함되어 대화를 멈췄어요.".into());
                }
                self.transcripts.insert(id.clone(), text.clone());
                if self.item.as_deref() == Some(id.as_str()) {
                    if let Some(current) = &mut self.current {
                        current.question = text.clone();
                    }
                }
                self.host.emit(json!({"type":"transcript","text":text}));
            }
            "conversation.item.input_audio_transcription.failed" if self.voice => {
                if self.transcripts.len() >= 50 {
                    return Err(INVALID.into());
                }
                self.transcripts.entry(item_id(e)?).or_default();
            }
            "response.done" => self.completed(ws, &e["response"])?,
            _ if self.responding && !self.discard && self.forced.is_none() => {
                match kind {
                    "response.output_audio.delta" => {
                        let raw = e["delta"].as_str().ok_or(INVALID)?;
                        let data = B64.decode(raw).map_err(|_| INVALID)?;
                        if data.is_empty() || data.len() % 2 != 0 {
                            return Err("음성 응답 형식을 확인할 수 없어요.".into());
                        }
                        self.output_id = e["item_id"].as_str().map(str::to_owned);
                        if self.output_bytes == 0 && !self.review && self.speak {
                            phase(self.host, "speaking");
                        }
                        self.output_bytes += data.len();
                        if self.output_bytes > 48000 * 70 || self.buffered.len() > 4096 {
                            return Err("음성 응답 길이 한도에서 재생을 멈췄어요.".into());
                        }
                        if self.speak {
                            if self.review {
                                self.buffered.push(raw.to_owned());
                            } else {
                                self.host.emit(json!({"type":"audio","pcm":raw}));
                            }
                        }
                    }
                    "response.output_text.delta" | "response.output_audio_transcript.delta" => {
                        self.delta.push_str(e["delta"].as_str().ok_or(INVALID)?);
                    }
                    "response.output_text.done" | "response.output_audio_transcript.done" => {
                        if let Some(full) = e["text"]
                            .as_str()
                            .or_else(|| e["transcript"].as_str())
                            .filter(|s| !s.is_empty())
                        {
                            self.delta = full.to_owned();
                        }
                    }
                    _ => {}
                }
                if self.delta.chars().count() > 12000 {
                    return Err("답변이 너무 길어 중지했어요.".into());
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn pump(&mut self, ws: &mut dyn Channel) -> Result<()> {
        let stamp = Instant::now();
        if stamp.duration_since(self.started) > Duration::from_secs(VOICE_SECONDS) {
            return Err("음성 세션 시간이 끝났어요. 다시 시작해 주세요.".into());
        }
        for _ in 0..4 {
            let Ok(input) = self.input.try_recv() else {
                break;
            };
            match input {
                Input::Stop => {
                    self.closing = true;
                    return Ok(());
                }
                Input::Interrupt => self.interrupt(ws)?,
                Input::Played(ms) => self.truncate(ws, ms)?,
                Input::Pcm(raw) => {
                    let n = raw.len();
                    if !(2..=24000).contains(&n) || n % 2 != 0 {
                        return Err("음성 데이터 크기를 확인해 주세요.".into());
                    }
                    if self.submitted + n > VOICE_SECONDS as usize * 48000 {
                        return Err("음성 길이 한도에 도달했어요.".into());
                    }
                    self.submitted += n;
                    ws.send(json!({"type":"input_audio_buffer.append","audio":B64.encode(raw)}))?;
                }
            }
        }
        if self.truncate.as_ref().is_some_and(|(_, _, t)| stamp > *t) {
            self.truncate(ws, 0)?;
        }
        if !self.responding && self.truncate.is_none() {
            if let Some((item, limit)) = self.pending.front().cloned() {
                if self.transcripts.contains_key(&item) || stamp >= limit {
                    self.pending.pop_front();
                    let prompt = self.transcripts.get(&item).cloned().unwrap_or_default();
                    self.new_turn(ws, &prompt, Some(item))?;
                }
            }
        }
        if !self.responding
            && self.pending.is_empty()
            && stamp.saturating_duration_since(self.activity) > Duration::from_secs(55)
        {
            self.closing = true;
        }
        Ok(())
    }
}
