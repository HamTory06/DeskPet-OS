//! Native, client-executed tools for DeskPet's CopilotKit OpenBot engine.
//! A conversation spans one user request. Each model step gets its own run.
//! Only the agent can execute proposals, after validating the whole response.
use super::*;
use deskpet_device::settings::nonce;
use std::sync::OnceLock;

mod stream;

pub(super) const LOCAL: &str = "http://127.0.0.1:4215";
pub(super) const HEADER: &str = "x-openbot-agent-token";
pub(super) const BAD_TOKEN: &str = "엔진 토큰 형식을 확인해 주세요.";
const TOOLS: [&str; 11] = [
    "desk_list",
    "desk_add",
    "desk_edit",
    "desk_action",
    "timer",
    "briefing",
    "clock",
    "web_search",
    "search_tools",
    "os_status",
    "os_control",
];
#[cfg(target_os = "linux")]
const SOCKET: &str = "/run/deskpet-openbot.sock";
const MAX_BODY: usize = 512 * 1024;
const MAX_RESPONSE: usize = 2 * 1024 * 1024;

pub(super) fn valid_token(s: &str) -> bool {
    (24..=256).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
}

pub(super) fn token_header(p: &Profile) -> Result<HeaderValue> {
    let mut h = HeaderValue::from_str(&p.secret).map_err(|_| AUTH)?;
    h.set_sensitive(true);
    Ok(h)
}

pub(super) fn check_origin(base: &str) -> Result<()> {
    let parsed = checked_url(base, false, true)?;
    if parsed.scheme() == "http"
        && !matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
    {
        return Err(INVALID.into());
    }
    // A proxy can mount the engine on a path. The last segment of the
    // configured URL is not a Chat Completions route.
    if base.contains('%')
        || parsed.path().contains('%')
        || base.split('/').any(|p| matches!(p, "." | ".."))
    {
        return Err(INVALID.into());
    }
    Ok(())
}

fn server_model(p: &Profile, info: &Value) -> Result<String> {
    let model = info["momo"]["model"].as_str().ok_or(UNKNOWN)?;
    if info["custom"]["openbot.clientExecutedTools"]["version"] != 1
        || info["momo"]["version"] != 1
        || model.eq_ignore_ascii_case("auto")
        || (p.on_device && model != "qwen3-momo")
        || !deskpet_system::public_model_id(model)
        || p.contains_secret(model)
    {
        return Err(UNKNOWN.into());
    }
    Ok(model.to_owned())
}

pub(super) fn capabilities(p: &Profile) -> Result<String> {
    let client = if p.on_device {
        #[cfg(target_os = "linux")]
        {
            Client::builder()
                .unix_socket(SOCKET)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(45))
                .build()
                .map_err(|_| FAILED)?
        }
        #[cfg(not(target_os = "linux"))]
        {
            return Err(INVALID.into());
        }
    } else {
        http(12)?
    };
    let request = client.get(format!("{}/capabilities", p.base_url));
    server_model(p, &checked_request(p.apply_auth(request)?, 64 * 1024)?)
}

/// Keep unrelated local requests and provider sessions out of the same
/// OpenBot thread, including when the person reconnects the same model.
pub struct Conversation<'a> {
    profile: &'a Profile,
    thread: String,
    language: String,
    model: OnceLock<String>,
}
impl Profile {
    pub fn conversation(&self, language: &str) -> Result<Conversation<'_>> {
        let active = self.provider == "openbot";
        if active && !deskpet_system::LANGUAGES.contains(&language) {
            return Err(INVALID.into());
        }
        Ok(Conversation {
            profile: self,
            thread: if active {
                format!("thread-{}", nonce()?)
            } else {
                String::new()
            },
            language: language.to_owned(),
            model: OnceLock::new(),
        })
    }
}

impl Conversation<'_> {
    pub fn complete(
        &self,
        messages: &[Value],
        tools: &[Value],
        cancelled: impl Fn() -> bool,
    ) -> Result<Value> {
        let p = self.profile;
        if p.provider != "openbot" {
            return p.complete(messages, tools);
        }
        p.ensure(true)?;
        let result = Self::wait(self.run(messages, tools), &cancelled);
        let parsed = result?;
        if cancelled() {
            return Err(STOP.into());
        }
        if p.contains_secret(&parsed.to_string()) {
            return Err(UNKNOWN.into());
        }
        Ok(parsed)
    }

    fn wait<T>(
        operation: impl std::future::Future<Output = Result<T>>,
        cancelled: impl Fn() -> bool,
    ) -> Result<T> {
        if cancelled() {
            return Err(STOP.into());
        }
        // A dropped HTTP request cancels the engine as soon as the user taps
        // Stop. Do not leave a second model request running in the background.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| FAILED)?;
        let result = rt.block_on(async {
            let pending = operation;
            let mut pending = std::pin::pin!(pending);
            loop {
                if cancelled() {
                    return Err(STOP.into());
                }
                if let Ok(result) =
                    tokio::time::timeout(Duration::from_millis(80), pending.as_mut()).await
                {
                    break result;
                }
            }
        });
        rt.shutdown_background();
        result
    }

    fn client(&self) -> Result<reqwest::Client> {
        let p = self.profile;
        let builder = reqwest::Client::builder();
        #[cfg(target_os = "linux")]
        let builder = if p.on_device {
            builder.unix_socket(SOCKET)
        } else {
            builder
        };
        let client = builder
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("DeskPet/1.0")
            .connect_timeout(Duration::from_secs(7))
            .timeout(Duration::from_secs(if p.on_device { 220 } else { 65 }))
            .build()
            .map_err(|_| FAILED)?;
        Ok(client)
    }

    // Pin the actual model before selecting a memory scope. A server that
    // changes its default model can never inherit the previous model's turns.
    pub fn resolve_model(&self, cancelled: impl Fn() -> bool) -> Result<String> {
        let p = self.profile;
        if p.provider != "openbot" {
            return Ok(p.model.clone());
        }
        p.ensure(true)?;
        Self::wait(
            async {
                self.negotiate(&self.client()?).await?;
                Ok(self.model.get().ok_or(UNKNOWN)?.clone())
            },
            cancelled,
        )
    }
    async fn negotiate(&self, client: &reqwest::Client) -> Result<()> {
        let p = self.profile;
        // Negotiate before sending a conversation. A normal OpenAI-compatible
        // host lacks these capabilities and never receives the user's text.
        if self.model.get().is_none() {
            let mut r = client
                .get(format!("{}/capabilities", p.base_url))
                .header(HEADER, token_header(p)?)
                .timeout(Duration::from_secs(if p.on_device { 45 } else { 12 }))
                .send()
                .await
                .map_err(|_| FAILED)?;
            check_status(r.status())?;
            let mut data = vec![];
            while let Some(chunk) = r.chunk().await.map_err(|_| FAILED)? {
                if data.len() + chunk.len() > 65536 {
                    return Err(UNKNOWN.into());
                }
                data.extend_from_slice(&chunk);
            }
            let actual = server_model(p, &serde_json::from_slice(&data).map_err(|_| UNKNOWN)?)?;
            if p.model != "auto" && p.model != actual {
                return Err("모델 목록을 확인하고 사용 가능한 모델을 선택해 주세요.".into());
            }
            let _ = self.model.set(actual);
        }
        Ok(())
    }
    async fn run(&self, messages: &[Value], tools: &[Value]) -> Result<Value> {
        let p = self.profile;
        let client = self.client()?;
        self.negotiate(&client).await?;
        let run_id = format!("run-{}", nonce()?);
        let body = request(
            &self.thread,
            &run_id,
            &self.language,
            self.model.get().ok_or(INVALID)?,
            messages,
            tools,
        )?;
        if body.len() > MAX_BODY || p.contains_secret(&body) {
            return Err(INVALID.into());
        }
        let mut r = client
            .post(&p.base_url)
            .header(HEADER, token_header(p)?)
            .header("Accept", "text/event-stream")
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .await
            .map_err(|_| FAILED)?;
        check_status(r.status())?;
        let is_stream = r
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"));
        if !is_stream || r.content_length().is_some_and(|n| n > MAX_RESPONSE as u64) {
            return Err(UNKNOWN.into());
        }
        let mut events = stream::Decoder::new(&self.thread, &run_id, tools, messages);
        while let Some(chunk) = r.chunk().await.map_err(|_| FAILED)? {
            events.feed(&chunk)?;
        }
        events.finish()
    }
}
const STOP: &str = "요청을 중단했어요.";

fn required(value: &Value, key: &str) -> Result<String> {
    value[key].as_str().map(str::to_owned).ok_or(INVALID.into())
}

fn request(
    thread: &str,
    run: &str,
    language: &str,
    model: &str,
    messages: &[Value],
    tools: &[Value],
) -> Result<String> {
    if messages.is_empty() || messages.len() > 96 || tools.len() > TOOLS.len() {
        return Err(INVALID.into());
    }
    let mut declarations = Vec::new();
    let mut names = BTreeSet::new();
    for tool in tools {
        let f = &tool["function"];
        let name = f["name"].as_str().ok_or(INVALID)?;
        if tool["type"] != "function"
            || !TOOLS.contains(&name)
            || !names.insert(name)
            || !f["parameters"].is_object()
        {
            return Err(INVALID.into());
        }
        declarations.push(json!({"name":name,"description":required(f,"description")?,"parameters":f["parameters"]}));
    }
    let mut rows = vec![];
    let mut outstanding = BTreeSet::new();
    let mut used = BTreeSet::new();
    for (i, m) in messages.iter().enumerate() {
        let role = m["role"].as_str().ok_or(INVALID)?;
        if role != "tool" && !outstanding.is_empty() {
            return Err(INVALID.into());
        }
        let mut row = json!({"id":format!("m-{i}"),"role":role});
        match role {
            "system" if i == 0 => {
                // OpenBot only accepts server-assigned standing roles.
                row["id"] = json!("standing-role:momo");
                row["content"] = json!(required(m, "content")?);
            }
            "user" => row["content"] = json!(required(m, "content")?),
            "assistant" => {
                if let Some(calls) = m["tool_calls"].as_array().filter(|list| !list.is_empty()) {
                    let mut proposals = vec![];
                    for c in calls {
                        let id = required(c, "id")?;
                        let f = &c["function"];
                        let name = required(f, "name")?;
                        if c["type"] != "function"
                            || !TOOLS.contains(&name.as_str())
                            || !used.insert(id.clone())
                            || used.len() > 8
                        {
                            return Err(INVALID.into());
                        }
                        outstanding.insert(id.clone());
                        proposals.push(json!({"id":id,"type":"function","function":{"name":name,"arguments":required(f,"arguments")?}}));
                    }
                    row["toolCalls"] = Value::Array(proposals);
                } else {
                    row["content"] = json!(required(m, "content")?);
                }
            }
            "tool" => {
                let id = required(m, "tool_call_id")?;
                if !outstanding.remove(&id) {
                    return Err(INVALID.into());
                }
                row["toolCallId"] = json!(id);
                row["content"] = json!(required(m, "content")?);
            }
            _ => return Err(INVALID.into()),
        }
        rows.push(row);
    }
    if !outstanding.is_empty() {
        return Err(INVALID.into());
    }
    Ok(
        json!({"threadId":thread,"runId":run,"state":{},"messages":rows,
            "tools":declarations,"context":[],
            "forwardedProps":{"language":language,"openbotModel":{"model":model}}
        })
        .to_string(),
    )
}

#[cfg(test)]
mod tests;
