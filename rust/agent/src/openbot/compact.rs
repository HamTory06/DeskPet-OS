//! A short tool menu for small OpenBot models. This only narrows the schema
//! sent to the model. The original utterance and actual tool call still go
//! through the device's ordinary intent, authorization and receipt checks.
use crate::Lang;
use deskpet_system::Proposal;
use serde_json::{json, Value};

fn eligible(ai: &Value) -> bool {
    if ai["provider"] != "openbot" {
        return false;
    }
    let model = ai["model"].as_str().unwrap_or("").trim();
    model.eq_ignore_ascii_case("auto")
        || model.eq_ignore_ascii_case("qwen3-momo")
        || re!(r"(?i)^qwen3[-_:]0\.6b(?:$|[-_.:@+])")
            .is_match(model.rsplit('/').next().unwrap_or(""))
}

pub(crate) fn intent(question: &str, lang: Lang) -> Option<Proposal> {
    if question.chars().count() > 500 || super::capability_question(question) {
        return None;
    }
    let locale = lang.t("ko", "en", "ja", "zh-CN");
    let mut direct = deskpet_system::parse(question, locale).ok()?;
    if !direct.is_empty() {
        return (direct.len() == 1).then(|| direct.remove(0));
    }
    // Accept device-addressing words at the edges only. Never pull one
    // imperative or one number out of a compound, conditional or quoted text.
    let phrase = question.trim().trim_end_matches(['.', '!', '。']).trim();
    let body = match lang {
        Lang::En => {
            let s=re!(r"(?i)^(?:(?:hey )?momo[, ]+)?(?:please )?(?:for|on) (?:this|my|the) (?:device|deskpet|monitor)[, ]+").replace(phrase,"");
            re!(r"(?i)(?:,? (?:right )?now| on this device)$")
                .replace(&s, "")
                .into_owned()
        }
        Lang::Ko => {
            re!(r"^(?:모모야[ ,]*)?(?:(?:이\s*기기|이\s*장치)(?:에서|의|에)\s*|지금\s*){1,2}")
                .replace(phrase, "")
                .into_owned()
        }
        Lang::Ja => re!(r"^(?:モモ[、, ]*)?(?:この(?:端末|機器)(?:で|の)|今すぐ)[、, ]*")
            .replace(phrase, "")
            .into_owned(),
        Lang::Zh => re!(r"^(?:莫莫[、, ]*)?(?:请)?(?:在这台设备上|现在)[、, ]*")
            .replace(phrase, "")
            .into_owned(),
    };
    if body == phrase {
        return None;
    }
    let mut candidates = deskpet_system::parse(&body, locale).ok()?;
    if candidates.len() != 1 {
        return None;
    }
    let one = candidates.remove(0);
    // The complete inner sentence must be accepted by the same closed grammar.
    // Addressing the device can never re-enable a user-only preference.
    Some(one)
}

pub(crate) fn compact_tools(config: &Value, question: &str, tools: &[Value]) -> Option<Vec<Value>> {
    if tools.is_empty() || !eligible(&config["ai"]) {
        return None;
    }
    let lang = Lang::from_config(config);
    let (name, args) = intent(question, lang)?;
    let (key, description) = match name.as_str() {
        "os_status" => (
            "section",
            lang.t(
                "요청한 기기 상태 한 가지만 조회합니다.",
                "Call to read the requested device status.",
                "依頼された端末の状態だけを確認します。",
                "仅查询请求的设备状态。",
            ),
        ),
        "os_control" => (
            "action",
            lang.t(
                "요청한 동작을 도구로 제안하고 기기의 확인 결과를 기다리세요.",
                "Call this function for the requested action and wait for the device receipt.",
                "依頼された操作を提案し、端末の確認結果を待ちます。",
                "调用此函数提议指定操作，等待设备确认。",
            ),
        ),
        _ => return None,
    };
    let selected = args[key].as_str()?;
    if matches!(selected, "find_entries" | "find_capability") && args.get("value").is_some() {
        // Private free text must not be copied into a model-facing schema.
        return None;
    }
    let mut matching = tools
        .iter()
        .filter(|entry| entry["type"] == "function" && entry["function"]["name"] == name);
    let original = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let supported = deskpet_system::tools(lang.t("ko", "en", "ja", "zh-CN"));
    let contract = supported
        .as_array()?
        .iter()
        .find(|row| row["name"] == name)?;
    // An older or host-restricted declaration is authoritative. Do not
    // replace it with a reconstructed schema or add another tool.
    if original["function"]["parameters"] != contract["parameters"] {
        return None;
    }
    let mut parameters = json!({"type":"object","additionalProperties":false,
        "properties":{(key):{"type":"string","enum":[selected]}},"required":[key]});
    if let Some(value) = args.get("value") {
        let kind = match value {
            Value::Bool(_) => "boolean",
            Value::Number(v) if v.is_u64() => "integer",
            Value::String(_) => "string",
            _ => return None,
        };
        parameters["properties"]["value"] = json!({"type":kind,"enum":[value]});
        parameters["required"] = json!([key, "value"]);
    }
    let mut smaller = original.clone();
    smaller["function"]["description"] = json!(description);
    smaller["function"]["parameters"] = parameters;
    Some(vec![smaller])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        chat::chat_tools,
        harness::{approved_search, cfg, request, Peer},
        system_tests::Device,
        Audience, Host,
    };

    const ACK: &str = "For this device please acknowledge alert 39 now";
    struct Local(Device, &'static str);
    impl Host for Local {
        fn tools(&self) -> Value {
            let mut all = deskpet_planner::tools_for(self.1);
            all.as_array_mut()
                .unwrap()
                .extend_from_slice(deskpet_system::tools(self.1).as_array().unwrap());
            all
        }
        fn system(&self, name: &str, args: &Value) -> Result<Value, String> {
            self.0.system(name, args)
        }
        fn cancelled(&self) -> bool {
            self.0.cancelled()
        }
        fn emit(&self, event: Value) {
            self.0.emit(event)
        }
        fn approve(&self, title: &str, detail: &str, kind: &str) -> bool {
            self.0.approve(title, detail, kind)
        }
        fn bind(&self, _: &str, _: &Value) -> Result<(Value, String), String> {
            panic!("unexpected planner access")
        }
        fn execute(&self, _: &str, _: &Value) -> Result<Value, String> {
            panic!("unexpected planner action")
        }
    }
    fn menu(language: &'static str) -> (Value, Vec<Value>) {
        let mut config = cfg("openbot", language);
        config["ai"]["model"] = json!("auto");
        let host = Local(Device::applied(), language);
        let all = chat_tools(&host, &approved_search(), Audience::new(&config).unwrap()).unwrap();
        assert_eq!(all.len(), 11);
        (config, all)
    }
    #[test]
    fn address_words_preserve_one_requested_alert_or_status_in_all_four_languages() {
        for (lang, level, read) in [
            (
                "ko",
                "이 기기에서 알림 39번을 확인해줘",
                "이 기기에서 현재 화면 밝기 알려 줘",
            ),
            (
                "en",
                ACK,
                "On this device please show the current screen brightness",
            ),
            (
                "ja",
                "この端末で通知39を確認済みにして",
                "この端末で今の画面の明るさを教えて",
            ),
            (
                "zh-CN",
                "请在这台设备上确认39号提醒",
                "在这台设备上查看当前屏幕亮度",
            ),
        ] {
            let (config, all) = menu(lang);
            let one = compact_tools(&config, level, &all)
                .unwrap_or_else(|| panic!("level not focused: {lang}"));
            assert_eq!(one.len(), 1);
            let f = &one[0]["function"];
            assert_eq!(f["name"], "os_control");
            let p = &f["parameters"];
            assert_eq!(p["required"], json!(["action", "value"]));
            assert_eq!(p["additionalProperties"], false);
            assert_eq!(
                p["properties"]["action"],
                json!({"type":"string","enum":["ack"]})
            );
            assert_eq!(
                p["properties"]["value"],
                json!({"type":"integer","enum":[39]})
            );
            let status = compact_tools(&config, read, &all)
                .unwrap_or_else(|| panic!("read not focused: {lang}"));
            assert_eq!(status.len(), 1);
            assert_eq!(status[0]["function"]["name"], "os_status");
            let p = &status[0]["function"]["parameters"];
            assert_eq!(p["required"], json!(["section"]));
            assert_eq!(p["properties"]["section"]["enum"], json!(["appearance"]));
            let size = |v: &[Value]| serde_json::to_vec(v).unwrap().len();
            assert!(size(&one) < size(&all) / 8);
            assert!(size(&status) < size(&all) / 8);
            println!(
                "compact {lang} catalog_bytes={} level_bytes={} status_bytes={}",
                size(&all),
                size(&one),
                size(&status)
            );
        }
    }
    #[test]
    fn schema_narrowing_never_introduces_new_types_or_unavailable_tools() {
        let (cfg, all) = menu("en");
        for q in [
            "Set screen brightness to 60%",
            "Set volume to 0%",
            "Enable microphone",
            "Open settings",
            "Open AI settings",
            "Connect to Wi-Fi",
            "For this device please set the speaker volume to 39 percent now",
        ] {
            assert!(compact_tools(&cfg, q, &all).is_none(), "{q}");
        }
        for (q, action, value) in [
            ("Open tasks", "open", Some(json!("tasks"))),
            ("Open a new note editor", "new_entry", Some(json!("note"))),
            ("Acknowledge alert 84", "ack", Some(json!(84))),
            ("Expand planner", "maximize", Some(json!("planner"))),
            ("Wake up", "wake", None),
        ] {
            let small =
                compact_tools(&cfg, q, &all).unwrap_or_else(|| panic!("no candidate for {q}"));
            let p = &small[0]["function"]["parameters"];
            assert_eq!(p["properties"]["action"]["enum"], json!([action]));
            if let Some(value) = value {
                let kind = if value.is_boolean() {
                    "boolean"
                } else if value.is_number() {
                    "integer"
                } else {
                    "string"
                };
                assert_eq!(
                    p["properties"]["value"],
                    json!({"type":kind,"enum":[value]})
                );
                assert!(deskpet_system::validate(
                    "os_control",
                    &json!({"action":action,"value":value})
                )
                .is_ok());
            } else {
                assert_eq!(p["required"], json!(["action"]));
                assert!(p["properties"].get("value").is_none());
            }
        }
        assert!(compact_tools(&cfg, ACK, &[]).is_none());
        let mut restricted = all;
        let control = restricted
            .iter_mut()
            .find(|v| v["function"]["name"] == "os_control")
            .unwrap();
        control["function"]["parameters"]["properties"]["action"]["enum"] = json!(["brightness"]);
        assert!(compact_tools(&cfg, ACK, &restricted).is_none());
        restricted.retain(|v| v["function"]["name"] != "os_control");
        assert!(compact_tools(&cfg, ACK, &restricted).is_none());
    }
    #[test]
    fn unrelated_models_and_mixed_ambiguous_or_sensitive_requests_keep_the_menu() {
        let (mut cfg, all) = menu("en");
        for q in [
            "Say hello in one short friendly sentence for my desk.",
            "Please wish me a pleasant morning using your clock for context.",
            "Can you set reminders?",
            "Set volume",
            "Set brightness to 3%",
            "Set volume to 102%",
            "For this device please set the speaker volume to 39 percent now and open settings",
            "If volume is 39 change brightness to 50",
            "Do not set volume to 39",
            "Search for news and set volume to 39",
            "Save a note about volume 39",
            "Show status and open settings",
            "For this device show the display and set brightness to 50",
            "OpenBot token: do-not-send",
            "Connect to Wi-Fi \"test-only-network\"",
        ] {
            assert!(compact_tools(&cfg, q, &all).is_none(), "{q}");
        }
        for model in [
            "auto",
            "qwen3-momo",
            "Qwen/Qwen3-0.6B",
            "Qwen3-0.6B-Q8_0.gguf",
            "qwen3:0.6b",
        ] {
            cfg["ai"]["model"] = json!(model);
            assert!(compact_tools(&cfg, ACK, &all).is_some(), "{model}");
        }
        for model in [
            "qwen3-0.6bigger",
            "qwen3-8b",
            "qwen2.5",
            "gpt-oss",
            "unknown",
            "",
        ] {
            cfg["ai"]["model"] = json!(model);
            assert!(compact_tools(&cfg, ACK, &all).is_none(), "{model}");
        }
        cfg["ai"]["model"] = json!("qwen3-momo");
        cfg["ai"]["on_device"] = json!(true);
        assert!(compact_tools(&cfg, ACK, &all).is_some());
        for provider in [
            "claude", "gemini", "openai", "lmstudio", "ollama", "gateway",
        ] {
            cfg["ai"]["provider"] = json!(provider);
            assert!(compact_tools(&cfg, ACK, &all).is_none(), "{provider}");
        }
    }
    #[test]
    fn the_device_still_rejects_wrong_values_and_requires_confirmation() {
        for (value, allow, accepted, calls) in [
            (90, true, false, 0),
            (39, false, false, 1),
            (39, true, true, 1),
        ] {
            let host = Local(Device::applied(), "en");
            host.0.inner.approve_all(allow);
            let peer = Peer::new(vec![request(
                "ack",
                "os_control",
                json!({"action":"ack","value":value}),
            )]);
            let (config, _) = menu("en");
            let result = host
                .0
                .inner
                .agent
                .run_chat(&host, &config, &json!({}), ACK, &peer);
            assert_eq!(result.is_ok(), accepted, "{result:?}");
            assert_eq!(host.0.count(), calls);
            assert_eq!(host.0.inner.decisions().len(), calls);
            assert_eq!(host.0.inner.selected("done").len(), usize::from(accepted));
            assert_eq!(peer.seen()[0]["tools"].as_array().unwrap().len(), 1);
            assert_eq!(
                peer.seen()[0]["tools"][0]["function"]["parameters"]["properties"]["value"]["enum"],
                json!([39])
            );
            assert!(host.0.inner.agent.memory.lock().unwrap().turns.is_empty());
        }
    }
}

/// If the user is asking only for a greeting, do not send a notebook schema
/// and every device setting to a sub-billion-parameter CPU model. Ambiguous
/// queries still go through ordinary tool selection.
pub(crate) fn greeting(config: &Value, q: &str) -> bool {
    let ai = &config["ai"];
    if ai["provider"] != "openbot" || ai["model"] != "qwen3-momo" || q.chars().count() > 90 {
        return false;
    }
    let line = q
        .trim()
        .trim_end_matches(['!', '.', '。', '！', '~', '?', '？'])
        .trim();
    match Lang::from_config(config) {
        Lang::Ko=>re!(r"^(?:모모(?:야)?[ ,]*)?(?:안녕(?:하세요|해)?|반가워|좋은 (?:아침|저녁)|고마워|잘 자|(?:오늘(?: 하루)?(?:를)? 위한 )?(?:짧은 |따뜻한 )?(?:인사|응원)(?:말| 한마디| 문장)?(?:을|를)?(?: 하나)?(?: 해| 부탁해| 적어| 써| 건네)?(?: ?줘)?)$").is_match(line),
        Lang::En=>re!(r"(?i)^(?:(?:hey|hello|hi|good morning|good evening|good night|thanks|thank you)(?:[, ]+momo)?|(?:please )?(?:say hello|(?:give|write) (?:me )?(?:a )?(?:short |warm |friendly )*(?:greeting|morning greeting))(?: in (?:one |a )?(?:short |friendly )*sentence)?(?: for (?:my [a-z]+|me))?)$").is_match(line),
        Lang::Ja=>re!(r"^(?:モモ[、 ]*)?(?:おはよう(?:ございます)?|こんにちは|こんばんは|ありがとう|おやすみ|(?:短い|優しい)?(?:朝の)?挨拶(?:を|を一つ)?(?:書いて|して)(?:ください)?)$").is_match(line),
        Lang::Zh=>re!(r"^(?:莫莫[， ]*)?(?:你好|早安|早上好|晚安|谢谢|(?:请)?写一句(?:简短)?(?:温暖)?(?:的)?(?:早安)?问候)$").is_match(line),
    }
}

pub(crate) fn small_instruction(lang: Lang, only_chat: bool, text: &str) -> &'static str {
    if only_chat && lang == Lang::Ko && text.contains("응원") {
        return "Say one encouraging thing directly to your friend in fluent Korean. Start with 오늘도. Do not repeat the task or say their name. Output only the encouraging words.";
    }
    if only_chat {
        return lang.t(
            "Answer the user in fluent Korean only. Write a brief, warm reply to the greeting. No heading, translation or emoji.",
            "Answer in a single friendly English sentence with no heading. You have no tools on this turn.",
            "日本語で短く優しい一文を書いてください。見出しや解説は不要です。",
            "只用一句自然的中文回应。不要标题，也不要描述操作。");
    }
    lang.t(
        "사용자가 요청한 동작과 대상이 일치할 때만 제공된 함수 하나를 호출해. 텍스트로 명령을 쓰지 마. 실제 결과를 확인하기 전에는 성공이라고 말하지 마.",
        "Call the supplied function only for the exact requested target and value. Never write a command as plain text. Only a device receipt can confirm success.",
        "依頼に一致する値と操作に限り、指定の関数を一度呼び出してください。命令を文章で書かず、端末の結果が届くまでは成功と言わないでください。",
        "只有目标和数值与用户要求一致时才调用所给函数。不要以普通文本输出命令，设备确认前不要声称成功。")
}
#[cfg(test)]
mod small_tests {
    use super::*;
    #[test]
    fn only_standalone_social_messages_use_the_local_fast_path() {
        for (lang, greeting_text, control) in [
            ("ko", "모모야, 안녕!", "안녕, 화면 밝기를 50%로 바꿔 줘"),
            ("en", "Hello Momo!", "Hello Momo, tell me the latest news"),
            (
                "ja",
                "短い朝の挨拶を一つ書いてください。",
                "モモ、今日の予定を教えて",
            ),
            (
                "zh-CN",
                "写一句简短温暖的早安问候。",
                "你好，请帮我重启设备",
            ),
        ] {
            let mut cfg = json!({"language":lang,"ai":{"provider":"openbot","model":"qwen3-momo"}});
            assert!(greeting(&cfg, greeting_text));
            assert!(!greeting(&cfg, control));
            cfg["ai"]["model"] = json!("other");
            assert!(!greeting(&cfg, greeting_text));
        }
    }
}
