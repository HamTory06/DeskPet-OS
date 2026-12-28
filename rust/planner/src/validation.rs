//! Validate before generating a receipt. Never include the original values in errors.
use crate::TOOLS;
use regex::Regex;
use serde_json::{Map, Value};
use std::sync::LazyLock;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;

pub(crate) type Args = Map<String, Value>;
pub(crate) const BAD_INPUT: &str = "수첩 명령이나 입력 항목을 확인해 주세요.";
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:(?:^|[^a-z0-9])(?:sk-|tvly-|exa-)[\w.-]{6,}|bearer\s+\S{6,}|(?:api[_ -]?key|password|비밀번호|비번|인증\s*키)\s*[:=]\s*\S+)"
).expect("credential detector")
});
static CONTROLS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[[\p{Cc}\p{Cf}]--[\r\n\t\u{200d}]]").expect("Unicode character categories")
});

pub(crate) fn arguments<'a>(name: &str, args: &'a Value) -> Result<&'a Args, String> {
    let args = args.as_object().ok_or(BAD_INPUT)?;
    let fields = TOOLS
        .as_array()
        .and_then(|tools| tools.iter().find(|t| t["name"] == name))
        .and_then(|t| t["parameters"]["properties"].as_object())
        .ok_or(BAD_INPUT)?;
    if args.keys().any(|key| !fields.contains_key(key)) {
        return Err(BAD_INPUT.into());
    }
    Ok(args)
}

pub(crate) fn number(v: Option<&Value>, low: i64, high: i64, label: &str) -> Result<i64, String> {
    v.and_then(Value::as_i64)
        .filter(|n| (low..=high).contains(n))
        .ok_or_else(|| format!("{label}를 확인해 주세요."))
}

pub(crate) fn field<'a>(args: &'a Args, name: &str, default: &'a str) -> Result<&'a str, String> {
    match args.get(name) {
        Some(v) => v.as_str().ok_or_else(|| BAD_INPUT.to_owned()),
        None => Ok(default),
    }
}

pub(crate) fn clean(value: &str, limit: usize, empty: bool) -> Result<String, String> {
    if value.chars().count() > limit {
        return Err(format!("글자는 {limit}자 이내로 입력해 주세요."));
    }
    let normal: String = value.nfc().collect();
    let text = normal.trim();
    if text.is_empty() && !empty {
        return Err("내용을 입력해 주세요.".into());
    }
    if CONTROLS.is_match(text) {
        return Err("내용에 사용할 수 없는 문자가 있어요.".into());
    }
    if SECRET.is_match(&text.nfkc().collect::<String>()) {
        return Err("인증 정보는 수첩에 입력하지 마세요.".into());
    }
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

pub(crate) fn key(text: &str) -> String {
    text.nfkc()
        .case_fold()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn kind_label(kind: &str) -> Result<&'static str, String> {
    match kind {
        "event" => Ok("일정"),
        "task" => Ok("할 일"),
        "note" => Ok("메모"),
        "memory" => Ok("기억"),
        "alarm" => Ok("알람"),
        "timer" => Ok("타이머"),
        "briefing" => Ok("브리핑"),
        _ => Err("항목 종류를 선택해 주세요.".into()),
    }
}

pub(crate) fn repeat_label(repeat: &str) -> Result<&'static str, String> {
    match repeat {
        "none" => Ok(""),
        "daily" => Ok("매일"),
        "weekdays" => Ok("평일마다"),
        "weekly" => Ok("매주"),
        "monthly" => Ok("매월"),
        _ => Err("반복 주기를 확인해 주세요.".into()),
    }
}
