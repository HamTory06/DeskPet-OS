//! Convert the same, approved agent messages to the selected provider.
use super::*;

pub fn chat_request(profile: &Profile, messages: &[Value], tools: &[Value]) -> Result<Value> {
    if messages.is_empty() {
        return Err(INVALID.into());
    }
    let mut request = json!({"model":profile.model,"messages":messages,"stream":false});
    if !tools.is_empty() {
        request["tools"] = Value::Array(tools.to_vec());
        request["tool_choice"] = json!("auto")
    }
    Ok(request)
}

pub fn claude_request(profile: &Profile, messages: &[Value], tools: &[Value]) -> Result<Value> {
    let mut instructions = Vec::new();
    let mut rows = Vec::<Value>::new();
    for row in messages {
        match row["role"].as_str().ok_or(INVALID)? {
            "system" | "developer" => instructions.push(row["content"].as_str().ok_or(INVALID)?),
            "user" => {
                rows.push(json!({"role":"user","content":row["content"].as_str().ok_or(INVALID)?}))
            }
            "assistant" => {
                let mut blocks = Vec::new();
                if let Some(text) = row["content"].as_str().filter(|t| !t.is_empty()) {
                    blocks.push(json!({"type":"text","text":text}));
                }
                if let Some(calls) = row["tool_calls"].as_array() {
                    for call in calls {
                        let args: Value = serde_json::from_str(
                            call["function"]["arguments"].as_str().ok_or(INVALID)?,
                        )
                        .map_err(|_| INVALID)?;
                        if !args.is_object() {
                            return Err(INVALID.into());
                        }
                        blocks.push(json!({"type":"tool_use","id":call["id"].as_str().ok_or(INVALID)?,
                                           "name":call["function"]["name"].as_str().ok_or(INVALID)?,"input":args}));
                    }
                }
                if !blocks.is_empty() {
                    rows.push(json!({"role":"assistant","content":blocks}))
                }
            }
            "tool" => {
                let result = json!({"type":"tool_result","tool_use_id":row["tool_call_id"].as_str().ok_or(INVALID)?,
                                  "content":row["content"].as_str().ok_or(INVALID)?});
                if let Some(last) = rows
                    .last_mut()
                    .filter(|r| r["role"] == "user" && r["content"].is_array())
                {
                    last["content"].as_array_mut().unwrap().push(result);
                } else {
                    rows.push(json!({"role":"user","content":[result]}))
                }
            }
            _ => return Err(INVALID.into()),
        }
    }
    if rows.is_empty() {
        return Err(INVALID.into());
    }
    let mut body = json!({"model":profile.model,"messages":rows,"max_tokens":1536});
    if !instructions.is_empty() {
        body["system"] = json!(instructions.join("\n\n"))
    }
    if !tools.is_empty() {
        let mut functions = Vec::with_capacity(tools.len());
        for tool in tools {
            let f = &tool["function"];
            if !f["parameters"].is_object() {
                return Err(INVALID.into());
            }
            functions.push(json!({"name":f["name"].as_str().ok_or(INVALID)?,
                                 "description":f["description"].as_str().unwrap_or_default(),
                                 "input_schema":f["parameters"]}));
        }
        body["tools"] = json!(functions);
    }
    Ok(body)
}

pub fn claude_result(response: &Value) -> Result<Value> {
    if response["role"] != "assistant" || response["stop_reason"] == "max_tokens" {
        return Err(UNKNOWN.into());
    }
    let mut calls = vec![];
    let mut text = vec![];
    for block in response["content"].as_array().ok_or(UNKNOWN)? {
        match block["type"].as_str() {
            Some("text") => text.push(block["text"].as_str().ok_or(UNKNOWN)?),
            Some("tool_use") => {
                if !block["input"].is_object() {
                    return Err(UNKNOWN.into());
                }
                calls.push(json!({"type":"function","id":block["id"].as_str().ok_or(UNKNOWN)?,
                            "function":{"name":block["name"].as_str().ok_or(UNKNOWN)?,"arguments":block["input"].to_string()}}))
            }
            // Internal reasoning and unsupported remote tool traffic aren't commands.
            Some("thinking" | "redacted_thinking") => {}
            _ => return Err(UNKNOWN.into()),
        }
    }
    if calls.is_empty() && text.is_empty() {
        return Err(UNKNOWN.into());
    }
    let mut out = json!({"role":"assistant","content":text.join("\n")});
    if !calls.is_empty() {
        out["tool_calls"] = json!(calls)
    }
    Ok(out)
}
