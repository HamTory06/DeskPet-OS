//! A closed, declarative interface to DeskPet OS. This crate has no I/O,
//! no executable callbacks and no privilege to approve or carry out a request.
#![forbid(unsafe_code)]

use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

mod catalog;
mod display;
mod intent;
mod policy;
pub use policy::{agent_control, agent_screen, settings_notice, MANUAL};
mod schema;
pub use catalog::catalog;
pub use display::{
    aspect_choices, aspect_ratio, valid_aspect, valid_display_size, valid_mode, MAX_DISPLAY_EDGE,
    MAX_DISPLAY_PIXELS,
};
pub use schema::tools;

const MAX_ID: u64 = 9_007_199_254_740_991;
const INVALID: &str = "Invalid DeskPet operation or arguments.";
const PRIVATE: &str = "Enter private values only on the device.";
pub const MOODS: [&str; 14] = [
    "idle",
    "blink",
    "happy",
    "sad",
    "surprised",
    "sleepy",
    "sleep",
    "listening",
    "thinking",
    "searching",
    "speaking",
    "alert",
    "error",
    "offline",
];
pub const LANGUAGES: [&str; 4] = ["ko", "en", "ja", "zh-CN"];
pub const AI_PROVIDERS: [&str; 7] = [
    "openai", "claude", "gemini", "gateway", "lmstudio", "ollama", "openbot",
];
const BUILTIN_SEARCH: [&str; 4] = ["auto", "tavily", "exa", "firecrawl"];
pub type Proposal = (String, Value);

/// The app must still validate the full command and its originating request.
/// Unknown actions use the conservative policy and fail validate().
pub fn permission(action: &str) -> &'static str {
    match action {
        "open" | "mood" | "wake" | "voice_stop" | "check_update" | "greet" | "hide_photo"
        | "stop" | "new_entry" | "view_day" | "view_entry" | "find_entries" | "find_capability"
        | "maximize" | "minimize" | "restore_window" | "close_window" | "scroll_up"
        | "scroll_down" | "show_source" => "user",
        name if !agent_control(name) && catalog::ACTIONS.iter().any(|r| r.name == name) => {
            "local_only"
        }
        _ => "confirm",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    Ko,
    En,
    Ja,
    Zh,
}
impl Language {
    fn select(tag: &str) -> Self {
        match tag
            .trim()
            .split(['-', '_', '.'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "en" => Self::En,
            "ja" => Self::Ja,
            "zh" => Self::Zh,
            _ => Self::Ko,
        }
    }
    fn text(self, values: [&'static str; 4]) -> &'static str {
        values[self as usize]
    }
    fn private(self) -> String {
        self.text([
            "키와 비밀번호는 기기의 설정 화면에서만 입력해 주세요.",
            "Use device settings to enter keys and passwords.",
            "キーやパスワードは端末の設定で入力してください。",
            "请在设备设置中输入密钥和密码。",
        ])
        .to_owned()
    }
}

static CONTROL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]").expect("control characters"));
static CREDENTIAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
    r"(?i)(?:sk[-_]|tvly[-_]|exa[-_]|gsk_|ya29\.|gh[pousr]_|AIza|AKIA|xox[baprs]-)[a-z0-9_.-]{5,}|",
    r"-----BEGIN [A-Z ]*PRIVATE KEY|bearer\s+\S{4,}|authorization\s*:|eyJ[a-z0-9_-]{6,}\.[a-z0-9_-]{5,}\.[a-z0-9_-]{5,}|",
    r"(?:api[ _-]?(?:key|키|キー|密钥)|(?:access|refresh)[ _-]?token|token|secret|password|passphrase|passwd|",
    r"비밀\s*번호|비번|인증\s*키|인증\s*번호|토큰|패스워드|암호|パスワード|暗証番号|トークン|密码|口令|密钥|令牌)",
    r"\s*(?:(?:[:=：]|(?:is|は|为|是|는|은)\s*)\s*\S+|\s+[A-Za-z0-9_+./=-]{4,})"
)).expect("credential guards")
});

fn confidential(s: &str) -> bool {
    CONTROL.is_match(s) || CREDENTIAL.is_match(&s.nfkc().collect::<String>())
}

fn provider(name: &str) -> bool {
    // Membership in the locally registered list is checked again by the service.
    if BUILTIN_SEARCH.contains(&name) {
        return true;
    }
    if name == "openai" || !(1..=32).contains(&name.len()) || confidential(name) {
        return false;
    }
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
}

/// A public model ID exposed by a managed engine follows the same rules as
/// the ID in a device-initiated model switch. It must never be a credential.
pub fn public_model_id(value: &str) -> bool {
    model_id(value) && !model_credential(value) && !confidential(value)
}

fn model_id(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/+@-".contains(&b))
        && !value.contains("..")
        && !value.contains("://")
}

fn model_credential(value: &str) -> bool {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)(?:^|[/@:])(?:hf_[a-z0-9_-]{5,}|sk-|sk_|tvly-|gh[pousr]_|bearer:|(?:secret|password|passwd|api[_-]?key|private[_-]?key|access[_-]?token|token)[:/_-])|^[^/:@]+:(?:pass(?:word)?|secret|token)[^/@]*@"
    ).expect("model credential guard")
    });
    SECRET.is_match(value)
}

fn ssid(name: &str) -> bool {
    static MASK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^\s*(?:https?|file|ftp):|(?:password|passwd|passphrase|secret|api[ _-]?key|token|비밀\s*번호|비번|암호|パスワード|密码|密钥)|[;|<>{}$\\]|(?:^|\s)\.\.(?:/|$)"
    ).expect("SSID boundaries")
    });
    let normalized = name.nfkc().collect::<String>();
    !name.is_empty()
        && name.len() <= 32
        && name.trim() == name
        && !confidential(name)
        && !MASK.is_match(&normalized)
        && !normalized.starts_with(['/', '~'])
        && !normalized.contains("://")
}

/// Validate only the current request. No nested action, token, path, approval
/// boolean or recipient is accepted. Read-only and mutation requests are
/// intentionally not interchangeable.
pub fn validate(name: &str, args: &Value) -> Result<Value, String> {
    let checked = validate_shape(name, args)?;
    if name == "os_control" && !policy::allowed(&checked) {
        return Err(policy::MANUAL.into());
    }
    Ok(checked)
}

// The offline grammar also recognizes manual settings. Recognizing one lets
// the service explain the restriction without invoking an external model.
fn validate_shape(name: &str, args: &Value) -> Result<Value, String> {
    let map = args.as_object().ok_or(INVALID)?;
    match name {
        "os_status" => {
            if map.len() != 1
                || !args["section"]
                    .as_str()
                    .is_some_and(|s| catalog::SECTIONS.iter().any(|a| a.name == s))
            {
                return Err(INVALID.into());
            }
        }
        "os_control" => {
            if map.len() > 2
                || map
                    .keys()
                    .any(|k| !matches!(k.as_str(), "action" | "value"))
            {
                return Err(INVALID.into());
            }
            let action = args["action"].as_str().ok_or(INVALID)?;
            let spec = catalog::ACTIONS
                .iter()
                .find(|a| a.name == action)
                .ok_or(INVALID)?;
            use catalog::Arg::*;
            let value = map.get("value");
            if let Some(Value::String(s)) = value {
                if (spec.arg != Filter && s.len() > 128)
                    || confidential(s)
                    || (spec.arg == Model && model_credential(s))
                {
                    return Err(PRIVATE.into());
                }
            }
            let valid = match (spec.arg, value) {
                (Absent, None) | (Network, None) => true,
                (Bool, Some(v)) => v.is_boolean(),
                (Level(min), Some(v)) => v.as_u64().is_some_and(|n| (min..=100).contains(&n)),
                (Rotation, Some(v)) => matches!(v.as_u64(), Some(90 | 270)),
                (DisplayMode, Some(v)) => v.as_str().is_some_and(valid_mode),
                (DisplayAspect, Some(v)) => v.as_str().is_some_and(valid_aspect),
                (DisplayOutput, Some(v)) => matches!(v.as_str(), Some("auto" | "dsi" | "hdmi")),
                (Identifier, Some(v)) => v.as_u64().is_some_and(|n| (1..=MAX_ID).contains(&n)),
                (Locale, Some(v)) => v.as_str().is_some_and(|s| LANGUAGES.contains(&s)),
                (Search, Some(v)) => v.as_str().is_some_and(provider),
                (Ai, Some(v)) => v.as_str().is_some_and(|s| AI_PROVIDERS.contains(&s)),
                (Model, Some(v)) => v.as_str().is_some_and(model_id),
                (Mood, Some(v)) => v.as_str().is_some_and(|s| MOODS.contains(&s)),
                (Screen, Some(v)) => v
                    .as_str()
                    .is_some_and(|s| catalog::SCREENS.iter().any(|a| a.name == s)),
                (Network, Some(v)) => v.as_str().is_some_and(ssid),
                (Day, Some(v)) => v.as_str().is_some_and(policy::valid_date),
                (Filter, Some(v)) => v.as_str().is_some_and(policy::valid_filter),
                (SourceIndex, Some(v)) => v.as_u64().is_some_and(|n| (1..=20).contains(&n)),
                (AppWindow, Some(v)) => matches!(v.as_str(), Some("chat" | "planner")),
                (Scrollable, Some(v)) => {
                    matches!(v.as_str(), Some("chat" | "planner" | "capabilities"))
                }
                (ItemKind, Some(v)) => matches!(
                    v.as_str(),
                    Some("event" | "task" | "note" | "memory" | "alarm" | "timer" | "briefing")
                ),
                _ => false,
            };
            if !valid {
                return Err(INVALID.into());
            }
        }
        _ => return Err(INVALID.into()),
    }
    Ok(args.clone())
}

/// A recognized command is a proposal, never an authorization. Unknown,
/// compound and ambiguous requests return an empty list. Do not forward
/// requests that return Err to any model or external provider.
pub fn parse(text: &str, language: &str) -> Result<Vec<Proposal>, String> {
    let requested = recognize_request(text, language)?;
    if requested
        .iter()
        .any(|(op, args)| op == "os_control" && !policy::allowed(args))
    {
        return Err(settings_notice(language).into());
    }
    Ok(requested)
}

fn recognize_request(text: &str, language: &str) -> Result<Vec<Proposal>, String> {
    let lang = Language::select(language);
    if text.len() > 16384 || CONTROL.is_match(text) {
        return Err(lang.private());
    }
    if text.is_empty() {
        return Ok(vec![]);
    }
    let normalized = text.nfkc().collect::<String>();
    let protected = CREDENTIAL.is_match(&normalized);
    if text.chars().count() > 500 {
        return if protected {
            Err(lang.private())
        } else {
            Ok(vec![])
        };
    }
    if protected {
        // The words "API key settings" can resemble a pasted key. Only an
        // exact, predefined navigation request may pass. No user value is sent.
        if let Some((name, args)) = intent::recognize(&normalized, lang) {
            if name == "os_control"
                && args["action"] == "open"
                && matches!(
                    args["value"].as_str(),
                    Some("ai" | "wifi" | "oauth" | "search")
                )
            {
                return Ok(vec![(name, args)]);
            }
        }
        return Err(lang.private());
    }
    // Parse model selectors against the raw text. A model ID is case-sensitive
    // and must not be silently corrected by Unicode folding or space removal.
    let Some((name, args)) =
        intent::model_request(text, lang).or_else(|| intent::recognize(&normalized, lang))
    else {
        return Ok(vec![]);
    };
    let data = match validate_shape(&name, &args) {
        Ok(proposal) => proposal,
        Err(message) if message == PRIVATE => return Err(lang.private()),
        Err(_) => return Ok(vec![]),
    };
    Ok(vec![(name, data)])
}

fn status(section: &str) -> Proposal {
    ("os_status".into(), json!({"section":section}))
}
fn control(action: &str, value: Option<Value>) -> Proposal {
    let mut args = json!({"action":action});
    if let Some(v) = value {
        args["value"] = v;
    }
    ("os_control".into(), args)
}
fn open(screen: &str) -> Proposal {
    control("open", Some(screen.into()))
}

/// Route an explicit public web query to the same approved MCP search as the
/// search tab, including when no conversation model has been configured.
/// A mixed request stays with the planner. Query privacy and disclosure checks
/// in the search client are still mandatory.
pub fn public_search(input: &str, language: &str) -> Option<String> {
    use crate::Language::*;
    let locale = Language::select(language);
    let text = input.trim().trim_end_matches(['.', '!', '。']).trim();
    if input.chars().count() > 240
        || confidential(text)
        || text.contains(['?', '？', ';', '|', '\n', '\r', '\\', '<', '>', '{', '}'])
    {
        return None;
    }
    let query = match locale {
        Ko if text == "오늘 주요 뉴스 검색해줘" => "오늘 주요 뉴스",
        En if text.eq_ignore_ascii_case("Search for today's top news") => "today's top news",
        Ja if text == "今日の主なニュースを検索して" => "今日の主なニュース",
        Zh if text == "搜索今天的主要新闻" => "今天的主要新闻",
        Ko => {
            let t = text
                .strip_prefix("웹에서 ")
                .or_else(|| text.strip_prefix("인터넷에서 "))?;
            t.strip_suffix(" 검색해줘")
                .or_else(|| t.strip_suffix(" 검색해 줘"))
                .or_else(|| t.strip_suffix(" 찾아줘"))?
        }
        En => {
            let n = "search the web for ".len();
            if !text.get(..n)?.eq_ignore_ascii_case("search the web for ") {
                return None;
            }
            &text[n..]
        }
        Ja => text.strip_prefix("ウェブで")?.strip_suffix("を検索して")?,
        Zh => text.strip_prefix("在网上搜索")?,
    }
    .trim();
    static MIXED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)\b(?:and then|then|never|do not|don't|unless|if)\b|",
            r"설정(?:을|에서)|내 (?:수첩|일정|메모)|전송해|하지 ?마|취소|검색하고|검색한 뒤|",
            r"しないで|してから|もし|不要|然后|并且|如果"
        ))
        .expect("search requests")
    });
    if query.is_empty() || query.chars().count() > 180 || MIXED.is_match(query) {
        return None;
    }
    Some(query.to_owned())
}

#[cfg(test)]
mod tests;
