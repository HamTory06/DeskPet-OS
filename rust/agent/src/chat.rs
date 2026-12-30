//! Normalized Chat Completions adapter. The parent service supplies an
//! authenticated provider. Responses are proposals, not execution records.
use crate::{
    openbot::Profile,
    privacy,
    search::Search,
    strict,
    turn::{self, active, phase, Turn, WRITE},
    validate_external, validate_text, Agent, Audience, ChatEndpoint, Host, Scope,
};
use serde_json::{json, Value};

type Result<T> = std::result::Result<T, String>;

pub(crate) fn chat_tools(
    host: &dyn Host,
    search: &Search,
    audience: Audience,
) -> Result<Vec<Value>> {
    let declarations = turn::tools(host, search, audience.lang)?;
    declarations.as_array().ok_or("도구 명세를 확인해 주세요.")?.iter().map(|item|{
        Ok(json!({"type":"function","function":{
            "name":item["name"],"description":item["description"],"parameters":item["parameters"]
        }}))
    }).collect()
}

impl Agent {
    /// Text input is recorded by the host. No OpenAI endpoint or credential
    /// is involved unless it is the endpoint selected by the caller.
    pub fn run_chat(
        &self,
        host: &dyn Host,
        config: &Value,
        keys: &Value,
        prompt: &str,
        endpoint: &dyn ChatEndpoint,
    ) -> Result<()> {
        let _active_request = self.lock()?;
        let search = Search::new(config, keys, self.cache.clone()).map_err(|e| e.label())?;
        complete(self, host, config, keys, prompt, endpoint, &search)
    }
}

fn refused(a: Audience) -> String {
    a.lang
        .t(
            "안전하게 확인할 수 없는 응답이에요.",
            "I couldn't verify the provider's reply.",
            "応答の内容を確認できませんでした。",
            "无法核实提供商的回复。",
        )
        .into()
}

fn endpoint_error(message: String, keys: &Value, a: Audience) -> String {
    if message.trim().is_empty()
        || message.chars().count() > 360
        || privacy::has_key(&message, keys)
        || message.contains("://")
        || re!(r"(?i)</?(?:think|thought)\b").is_match(&message)
        || message.contains(['{', '}', '\r', '\n'])
    {
        a.lang
            .t(
                "선택한 AI에 연결하지 못했어요.",
                "Could not connect to the selected provider.",
                "選択したサービスに接続できませんでした。",
                "无法连接所选服务。",
            )
            .into()
    } else {
        message
    }
}

struct Call {
    id: String,
    name: String,
    args: Value,
    wire: Value,
}
fn parse_calls(
    reply: &Value,
    available: &[Value],
    keys: &Value,
    audience: Audience,
) -> Result<Vec<Call>> {
    let invalid = || refused(audience);
    if reply["role"] != "assistant"
        || [
            "receipt",
            "sources",
            "tool_call_id",
            "function_call",
            "result",
        ]
        .iter()
        .any(|field| reply.get(*field).is_some_and(|v| !v.is_null()))
    {
        return Err(invalid());
    }
    let Some(raw) = reply.get("tool_calls").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let calls = raw
        .as_array()
        .filter(|c| c.len() <= 8)
        .ok_or_else(invalid)?;
    let mut result: Vec<Call> = Vec::new();
    for entry in calls {
        let id = entry["id"]
            .as_str()
            .filter(|s| re!(r"^[a-zA-Z0-9_.:-]{1,512}$").is_match(s))
            .ok_or_else(invalid)?;
        let name = entry["function"]["name"].as_str().ok_or_else(invalid)?;
        let args = entry["function"]["arguments"]
            .as_str()
            .filter(|s| s.len() <= 16_384)
            .and_then(|raw| strict::parse(raw.as_bytes()))
            .filter(Value::is_object)
            .ok_or_else(invalid)?;
        if entry["type"] != "function"
            || result.iter().any(|c| c.id == id)
            || !available.iter().any(|v| v["function"]["name"] == name)
            || privacy::has_key(&args.to_string(), keys)
            || privacy::has_key(id, keys)
        {
            return Err(invalid());
        }
        let wire = json!({"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}});
        result.push(Call {
            id: id.to_owned(),
            name: name.to_owned(),
            args,
            wire,
        });
    }
    Ok(result)
}

pub(crate) fn complete(
    agent: &Agent,
    host: &dyn Host,
    config: &Value,
    keys: &Value,
    prompt: &str,
    endpoint: &dyn ChatEndpoint,
    search: &Search,
) -> Result<()> {
    active(host)?;
    let audience = Audience::new(config)?;
    let lang = audience.lang;
    if !config["ai"]["provider"].is_string() {
        return Err(refused(audience));
    }
    if config["share"] != true {
        return Err(lang.consent_required());
    }
    let prompt = prompt.trim();
    validate_text(prompt, keys)?;
    if let Some(message) = crate::system_tools::settings_block(prompt, lang) {
        return Err(message.into());
    }
    if validate_external(prompt)? && !host.approve(&audience.pii(), prompt, "share") {
        return Err(lang.declined());
    }
    active(host)?;
    let tools = chat_tools(host, search, audience)?;
    let profile = Profile::chat(config);
    let mut turn = Turn::chat(prompt, audience);
    let (generation, prior) = agent.context(Scope::from(config, audience, false));
    let casual =
        !turn.explaining() && turn.needed().is_none() && crate::openbot::greeting(config, prompt);
    let simple_control = config["ai"]["model"] == "qwen3-momo"
        && crate::openbot::compact_tools(config, prompt, &tools).is_some();
    let mut instructions = if casual || simple_control {
        crate::openbot::small_instruction(lang, casual, prompt).to_owned()
    } else {
        turn::instructions(lang, profile, turn.explaining())
    };
    if turn.explaining() {
        instructions.push_str(&crate::openbot::available(lang, &tools));
    }
    let mut messages = vec![json!({"role":"system","content":instructions})];
    for (q, a) in prior {
        if privacy::has_key(&q, keys) || privacy::has_key(&a, keys) {
            continue;
        }
        messages.push(json!({"role":"user","content":q}));
        messages.push(json!({"role":"assistant","content":a}));
    }
    messages.push(json!({"role":"user","content":prompt}));
    for step in 0..7 {
        active(host)?;
        phase(host, "thinking");
        let required = turn.needed();
        // ChatEndpoint deliberately exposes no provider-specific choice option.
        // Send the smallest useful catalogue and enforce the choice on return.
        let available = if casual
            || turn.explaining()
            || step == 6
            || turn.tool_count() >= 8
            || turn.system.is_some()
        {
            vec![]
        } else {
            tools
                .iter()
                .filter(|t| {
                    required.is_none_or(|name| {
                        t["function"]["name"] == name
                            || (name == "web_search" && t["function"]["name"] == "search_tools")
                    })
                })
                .cloned()
                .collect::<Vec<_>>()
        };
        let available =
            crate::openbot::compact_tools(config, prompt, &available).unwrap_or(available);
        if messages.iter().map(|v| v.to_string().len()).sum::<usize>() > 256 * 1024 {
            return Err(refused(audience));
        }
        let reply = endpoint
            .complete(&messages, &available)
            .map_err(|e| endpoint_error(e, keys, audience))?;
        active(host)?;
        let calls = parse_calls(&reply, &available, keys, audience)?;
        if calls.is_empty() {
            let text = reply["content"]
                .as_str()
                .map(str::trim)
                .filter(|s| {
                    !s.is_empty() && s.chars().count() <= 12_000 && !privacy::has_key(s, keys)
                })
                .and_then(|s| profile.answer(s))
                .ok_or_else(|| refused(audience))?;
            let answer = turn.finish_chat(text)?;
            active(host)?;
            host.emit(json!({"type":"done","text":answer,"sources":turn.sites}));
            if turn.system.is_none() {
                agent.remember(generation, prompt, &answer);
            }
            return Ok(());
        }
        if let Some(needed) = required {
            let discovery =
                needed == "web_search" && calls.len() == 1 && calls[0].name == "search_tools";
            if !discovery && !calls.iter().any(|c| c.name == needed) {
                return Err(refused(audience));
            }
        }
        if calls.len() + turn.tool_count() > 8
            || step >= 6
            || (calls.len() > 1
                && calls.iter().any(|c| {
                    WRITE.contains(&c.name.as_str()) || crate::system_tools::is_system(&c.name)
                }))
        {
            return Err(refused(audience));
        }
        // Do not carry unverified prose or remote extension fields into later steps.
        let sanitized = calls.iter().map(|c| &c.wire).collect::<Vec<_>>();
        messages.push(json!({"role":"assistant","content":null,"tool_calls":sanitized}));
        for call in calls {
            active(host)?;
            let result = turn.execute(host, search, keys, &call.name, &call.args, &call.id)?;
            active(host)?;
            if let Some(report) = turn.system.as_ref().filter(|r| r.local_only) {
                report.deliver(agent, host);
                return Ok(());
            }
            messages
                .push(json!({"role":"tool","tool_call_id":call.id,"content":result.to_string()}));
        }
    }
    Err(refused(audience))
}
