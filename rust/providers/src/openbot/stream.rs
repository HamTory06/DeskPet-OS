//! Strict subset of AG-UI on SSE. Never apply remote state, tool results,
//! approval requests, middleware messages or uncommitted assistant output.
use super::*;

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase"
)]
enum Event {
    RunStarted {
        thread_id: String,
        run_id: String,
    },
    TextMessageStart {
        message_id: String,
        role: String,
    },
    TextMessageContent {
        message_id: String,
        delta: String,
    },
    TextMessageEnd {
        message_id: String,
    },
    ToolCallStart {
        tool_call_id: String,
        tool_call_name: String,
    },
    ToolCallArgs {
        tool_call_id: String,
        delta: String,
    },
    ToolCallEnd {
        tool_call_id: String,
    },
    RunFinished {
        thread_id: String,
        run_id: String,
        outcome: Option<Outcome>,
    },
    RunError,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    pending_tool_call_ids: Vec<String>,
}
struct Proposal {
    id: String,
    name: String,
    args: String,
    closed: bool,
}

pub(super) struct Decoder<'a> {
    thread: &'a str,
    run: &'a str,
    allowed: BTreeSet<&'a str>,
    used: BTreeSet<String>,
    bytes: usize,
    line: Vec<u8>,
    data: Vec<u8>,
    count: usize,
    started: bool,
    finished: bool,
    message: Option<String>,
    text: String,
    proposals: Vec<Proposal>,
}

fn identifier(s: &str) -> bool {
    (1..=512).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

impl<'a> Decoder<'a> {
    pub(super) fn new(
        thread: &'a str,
        run: &'a str,
        tools: &'a [Value],
        messages: &[Value],
    ) -> Self {
        let allowed = tools
            .iter()
            .filter_map(|t| t["function"]["name"].as_str())
            .collect();
        let used = messages
            .iter()
            .filter_map(|m| m["tool_call_id"].as_str().map(str::to_owned))
            .collect();
        Self {
            thread,
            run,
            allowed,
            used,
            bytes: 0,
            line: vec![],
            data: vec![],
            count: 0,
            started: false,
            finished: false,
            message: None,
            text: String::new(),
            proposals: vec![],
        }
    }
    pub(super) fn feed(&mut self, bytes: &[u8]) -> Result<()> {
        self.bytes += bytes.len();
        if self.bytes > MAX_RESPONSE {
            return Err(UNKNOWN.into());
        }
        for &b in bytes {
            if b != b'\n' {
                if self.line.len() >= 128 * 1024 {
                    return Err(UNKNOWN.into());
                }
                self.line.push(b);
                continue;
            }
            if self.line.last() == Some(&b'\r') {
                self.line.pop();
            }
            if self.line.is_empty() {
                if !self.data.is_empty() {
                    self.count += 1;
                    if self.count > 32768 {
                        return Err(UNKNOWN.into());
                    }
                    let event = serde_json::from_slice::<Event>(&self.data).map_err(|_| UNKNOWN)?;
                    self.data.clear();
                    self.accept(event)?;
                }
            } else if let Some(value) = self.line.strip_prefix(b"data:") {
                if self.data.len() + value.len() > 128 * 1024 {
                    return Err(UNKNOWN.into());
                }
                self.data
                    .extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
                self.data.push(b'\n');
            } else if !self.line.starts_with(b":") {
                return Err(UNKNOWN.into());
            }
            self.line.clear();
        }
        Ok(())
    }

    fn accept(&mut self, event: Event) -> Result<()> {
        if self.finished {
            return Err(UNKNOWN.into());
        }
        if !self.started {
            match event {
                Event::RunStarted { thread_id, run_id }
                    if thread_id == self.thread && run_id == self.run =>
                {
                    self.started = true;
                    return Ok(());
                }
                _ => return Err(UNKNOWN.into()),
            }
        }
        match event {
            Event::TextMessageStart { message_id, role }
                if self.message.is_none()
                    && role == "assistant"
                    && identifier(&message_id)
                    && self.used.insert(message_id.clone()) =>
            {
                self.message = Some(message_id);
            }
            Event::TextMessageContent { message_id, delta }
                if self.message.as_ref() == Some(&message_id) =>
            {
                if self.text.len() + delta.len() > 48000 {
                    return Err(UNKNOWN.into());
                }
                self.text.push_str(&delta)
            }
            Event::TextMessageEnd { message_id } if self.message.as_ref() == Some(&message_id) => {
                self.message = None;
            }
            Event::ToolCallStart {
                tool_call_id,
                tool_call_name,
            } if self.allowed.contains(tool_call_name.as_str())
                && self.proposals.len() < 8
                && identifier(&tool_call_id)
                && self.used.insert(tool_call_id.clone()) =>
            {
                self.proposals.push(Proposal {
                    id: tool_call_id,
                    name: tool_call_name,
                    args: String::new(),
                    closed: false,
                });
            }
            Event::ToolCallArgs {
                tool_call_id,
                delta,
            } => {
                let call = self.open_call(&tool_call_id)?;
                if call.args.len() + delta.len() > 16384 {
                    return Err(UNKNOWN.into());
                }
                call.args.push_str(&delta);
            }
            Event::ToolCallEnd { tool_call_id } => {
                let call = self.open_call(&tool_call_id)?;
                if !serde_json::from_str::<Value>(&call.args).is_ok_and(|v| v.is_object()) {
                    return Err(UNKNOWN.into());
                }
                // Keep original argument bytes. The agent rejects duplicate keys
                // before it validates schemas, user intent and any permissions.
                call.closed = true;
            }
            Event::RunFinished {
                thread_id,
                run_id,
                outcome,
            } if thread_id == self.thread
                && run_id == self.run
                && self.message.is_none()
                && self.proposals.iter().all(|c| c.closed) =>
            {
                let pending = match outcome {
                    None => vec![],
                    Some(o) if o.kind == "success" => o.pending_tool_call_ids,
                    _ => return Err(UNKNOWN.into()),
                };
                if pending.len() != self.proposals.len()
                    || !self.proposals.iter().all(|c| pending.contains(&c.id))
                {
                    return Err(UNKNOWN.into());
                }
                self.finished = true;
            }
            Event::RunError => return Err(FAILED.into()),
            _ => return Err(UNKNOWN.into()),
        }
        Ok(())
    }
    fn open_call(&mut self, id: &str) -> Result<&mut Proposal> {
        self.proposals
            .iter_mut()
            .find(|c| c.id == id && !c.closed)
            .ok_or_else(|| UNKNOWN.into())
    }
    pub(super) fn finish(self) -> Result<Value> {
        if !self.finished || !self.line.is_empty() || !self.data.is_empty() {
            return Err(UNKNOWN.into());
        }
        if self.proposals.is_empty() {
            if self.text.trim().is_empty() || self.text.chars().count() > 12000 {
                return Err(UNKNOWN.into());
            }
            return Ok(json!({"role":"assistant","content":self.text}));
        }
        let calls: Vec<_> = self
            .proposals
            .into_iter()
            .map(|p| {
                json!({"type":"function","id":p.id,
            "function":{"name":p.name,"arguments":p.args}})
            })
            .collect();
        Ok(json!({"role":"assistant","content":null,"tool_calls":calls}))
    }
}
