//! Named AI connections. This layer only sends traffic requested by the owner.
//! Secrets are stored separately from visible settings. Profiles are bound to an
//! exact destination; editing a base URL never forwards the old credentials.
mod oauth;
mod openbot;
mod protocol;
use deskpet_device::settings::{load_connections, save_connections};
pub use openbot::Conversation;
use reqwest::{
    blocking::{Client, RequestBuilder, Response},
    header::{HeaderName, HeaderValue},
    Url,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub type Result<T> = std::result::Result<T, String>;
pub use deskpet_system::AI_PROVIDERS as NAMES;
pub const REALTIME: &str = "gpt-realtime-2.1-mini";
const INVALID: &str = "AI 연결 설정을 확인해 주세요.";
const AUTH: &str = "인증 정보를 확인해 주세요.";
const FAILED: &str = "AI 서버에 연결하지 못했어요. 주소와 서버 상태를 확인해 주세요.";
const CHANGED: &str = "서버 주소나 인증 방식이 바뀌었어요. 인증 정보를 다시 입력해 주세요.";
const UNKNOWN: &str = "서버의 응답 형식을 확인해 주세요.";
fn epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn label(provider: &str) -> &'static str {
    match provider {
        "openai" => "OpenAI Realtime",
        "claude" => "Claude",
        "gemini" => "Gemini",
        "lmstudio" => "LM Studio",
        "ollama" => "Ollama",
        "gateway" => "Gateway",
        "openbot" => "OpenBot",
        _ => "AI",
    }
}

fn http(wait: u64) -> Result<Client> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .user_agent("DeskPet/1.0")
        .connect_timeout(Duration::from_secs(7))
        .timeout(Duration::from_secs(wait))
        .build()
        .map_err(|_| FAILED.into())
}

fn read_json(response: Response, limit: u64) -> Result<Value> {
    if response.content_length().is_some_and(|v| v > limit) {
        return Err(UNKNOWN.into());
    }
    let mut data = vec![];
    response
        .take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|_| FAILED)?;
    if data.len() as u64 > limit {
        return Err(UNKNOWN.into());
    }
    serde_json::from_slice(&data).map_err(|_| UNKNOWN.into())
}
fn check_status(status: reqwest::StatusCode) -> Result<()> {
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 | 403 => AUTH,
            404 => "주소와 모델 ID를 확인해 주세요.",
            429 => "제공자의 한도에 도달했어요. 나중에 다시 시도해 주세요.",
            300..=399 => "다른 주소로의 자동 이동은 허용하지 않아요.",
            400 | 413 | 422 => "선택한 모델의 대화와 도구 지원 여부를 확인해 주세요.",
            _ => FAILED,
        }
        .into());
    }
    Ok(())
}
fn checked_request(req: RequestBuilder, max: u64) -> Result<Value> {
    let r = req.send().map_err(|_| FAILED)?;
    check_status(r.status())?;
    read_json(r, max)
}

fn checked_url(raw: &str, oauth: bool, secret: bool) -> Result<Url> {
    if raw.is_empty()
        || raw.len() > 768
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(INVALID.into());
    }
    let u = Url::parse(raw).map_err(|_| INVALID)?;
    let name = u.host_str().ok_or(INVALID)?.trim_matches(['[', ']']);
    if u.password().is_some()
        || !u.username().is_empty()
        || u.query().is_some()
        || u.fragment().is_some()
        || name.eq_ignore_ascii_case("metadata.google.internal")
        || name.eq_ignore_ascii_case("metadata")
        || u.port() == Some(0)
    {
        return Err(INVALID.into());
    }
    let (loopback, private) = match name.parse::<IpAddr>() {
        Ok(IpAddr::V4(v)) => {
            if v.is_link_local()
                || v.is_unspecified()
                || v.is_multicast()
                || v.is_broadcast()
                || v.octets()[0] == 0
            {
                return Err(INVALID.into());
            }
            (
                v.is_loopback(),
                v.is_private() || (v.octets()[0] == 100 && (64..128).contains(&v.octets()[1])),
            )
        }
        Ok(IpAddr::V6(v)) => {
            if v.is_multicast()
                || v.is_unspecified()
                || v.is_unicast_link_local()
                || v.to_ipv4_mapped().is_some()
            {
                return Err(INVALID.into());
            }
            (v.is_loopback(), v.is_unique_local())
        }
        Err(_) => (
            name.eq_ignore_ascii_case("localhost"),
            name.ends_with(".local"),
        ),
    };
    if u.scheme() != "https"
        && !(u.scheme() == "http" && (loopback || (!oauth && !secret && private)))
    {
        return Err("외부 주소와 인증 정보에는 HTTPS가 필요해요. 기기 내부 서버는 127.0.0.1을 사용할 수 있어요.".into());
    }
    Ok(u)
}

fn value(v: &Value, key: &str, default: &str, max: usize) -> Result<String> {
    let raw = match v.get(key) {
        Some(x) => x.as_str().ok_or(INVALID)?,
        None => default,
    };
    if raw.len() > max || raw.chars().any(|c| c.is_control()) {
        return Err(INVALID.into());
    }
    Ok(raw.trim().to_string())
}
fn clean_header(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    name.len() <= 64
        && !name.is_empty()
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        && !matches!(
            low.as_str(),
            "host"
                | "connection"
                | "upgrade"
                | "keep-alive"
                | "proxy-authorization"
                | "user-agent"
                | "authorization"
                | "cookie"
                | "set-cookie"
                | "transfer-encoding"
                | "content-length"
                | "x-api-key"
                | "x-goog-api-key"
                | "te"
                | "trailer"
                | "expect"
                | "accept"
                | "forwarded"
                | "origin"
                | "referer"
                | "anthropic-version"
        )
        && !["proxy-", "x-forwarded-", "content-", "sec-"]
            .iter()
            .any(|p| low.starts_with(p))
}
fn valid_secret(s: &str, limit: usize) -> bool {
    !s.is_empty() && s.len() <= limit && s.bytes().all(|b| matches!(b, 32..=126))
}
#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
struct Token {
    access: String,
    refresh: String,
    until: u64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Profile {
    provider: String,
    base_url: String,
    model: String,
    auth: String,
    header: String,
    secret: String,
    headers: BTreeMap<String, String>,
    device_url: String,
    token_url: String,
    client_id: String,
    scope: String,
    token: Option<Token>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    on_device: bool,
}

impl Profile {
    fn new(name: &str) -> Result<Self> {
        let (url, model, auth, header) = match name {
            "openai" => ("https://api.openai.com/v1", REALTIME, "api_key", "bearer"),
            "claude" => (
                "https://api.anthropic.com/v1",
                "claude-sonnet-5-6",
                "api_key",
                "x-api-key",
            ),
            "gemini" => (
                "https://generativelanguage.googleapis.com/v1beta/openai",
                "gemini-helium",
                "api_key",
                "bearer",
            ),
            "lmstudio" => ("http://127.0.0.1:1234/v1", "", "none", "bearer"),
            "ollama" => ("http://127.0.0.1:11434/v1", "", "none", "bearer"),
            "gateway" => ("", "", "api_key", "bearer"),
            "openbot" => (openbot::LOCAL, "auto", "api_key", openbot::HEADER),
            _ => return Err(INVALID.into()),
        };
        Ok(Self {
            provider: name.into(),
            base_url: url.into(),
            model: model.into(),
            auth: auth.into(),
            header: header.into(),
            secret: String::new(),
            headers: BTreeMap::new(),
            client_id: String::new(),
            scope: String::new(),
            token_url: String::new(),
            device_url: String::new(),
            token: None,
            on_device: false,
        })
    }
    pub fn on_device(&self) -> bool {
        self.on_device
    }
    pub fn provider(&self) -> &str {
        &self.provider
    }
    pub fn name(&self) -> &str {
        label(&self.provider)
    }
    pub fn model(&self) -> &str {
        &self.model
    }
    /// Preserve only credentials bound to the current stored destination.
    /// Agent changes must never claim a pending device login from the UI.
    pub fn with_model(&self, model: &str) -> Result<Self> {
        self.update(&json!({"model":model}))
    }
    pub fn url(&self) -> &str {
        &self.base_url
    }
    pub fn openai_key(&self) -> Option<&str> {
        if self.provider == "openai" && !self.secret.is_empty() {
            Some(&self.secret)
        } else {
            None
        }
    }
    pub fn public(&self) -> Value {
        json!({"provider":self.provider,"label":self.name(),"base_url":self.base_url,"model":self.model,
               "auth":self.auth,"header":self.header,"key_set":!self.secret.is_empty(),"on_device":self.on_device,
               "headers":self.headers.keys().map(|name|json!({"name":name,"saved":true})).collect::<Vec<_>>(),
               "client_id":self.client_id,"device_url":self.device_url,"token_url":self.token_url,
               "scope":self.scope,"oauth_connected":self.token.as_ref().is_some_and(|t|t.until>epoch()||!t.refresh.is_empty())})
    }

    fn bound(&self, other: &Self) -> bool {
        self.base_url == other.base_url
            && self.provider == other.provider
            && self.auth == other.auth
            && self.header == other.header
            && self.client_id == other.client_id
            && self.device_url == other.device_url
            && self.token_url == other.token_url
            && self.scope == other.scope
    }

    fn update(&self, raw: &Value) -> Result<Self> {
        let mut p = Self::new(&self.provider)?;
        let standard = matches!(self.provider.as_str(), "openai" | "claude" | "gemini");
        let mut base = value(raw, "base_url", &self.base_url, 768)?
            .trim_end_matches('/')
            .to_owned();
        if self.provider == "openbot" {
            // This root is an AG-UI endpoint. Do not strip OpenAI suffixes from
            // an operator's reverse proxy path or append "/v1" to the URL.
            openbot::check_origin(&base)?;
        } else if !standard {
            for suffix in ["/chat/completions", "/models"] {
                if let Some(start) = base.strip_suffix(suffix) {
                    base = start.trim_end_matches('/').to_owned();
                    break;
                }
            }
            if let Ok(u) = Url::parse(&base) {
                if u.path() == "/" && matches!(p.provider.as_str(), "lmstudio" | "ollama") {
                    base.push_str("/v1")
                }
            }
        } else if base != p.base_url {
            return Err(INVALID.into());
        }
        p.base_url = base;
        p.model = value(raw, "model", &self.model, 196)?;
        if !p.model.is_empty()
            && (p.model.contains("..")
                || !p
                    .model
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_./:+@".contains(c)))
        {
            return Err("모델 ID를 확인해 주세요.".into());
        }
        if p.provider == "openai" && p.model != REALTIME {
            return Err("음성 대화 모델을 확인해 주세요.".into());
        }
        p.auth = value(raw, "auth", &self.auth, 20)?;
        p.header = value(raw, "header", &self.header, 32)?;
        if p.provider == "openbot" {
            if p.auth != "api_key"
                || p.header != openbot::HEADER
                || !deskpet_system::public_model_id(&p.model)
                || raw
                    .get("headers")
                    .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
                || ["client_id", "scope", "device_url", "token_url"]
                    .iter()
                    .any(|key| raw.get(key).is_some_and(|v| v != ""))
            {
                return Err(INVALID.into());
            }
        } else if !matches!(p.header.as_str(), "bearer" | "x-api-key")
            || !matches!(p.auth.as_str(), "none" | "api_key" | "oauth")
            || (standard && p.auth != "api_key")
            || (matches!(p.provider.as_str(), "gemini" | "openai") && p.header != "bearer")
        {
            return Err(INVALID.into());
        }
        if p.auth == "oauth" {
            p.header = "bearer".into();
            p.client_id = value(raw, "client_id", &self.client_id, 180)?;
            p.device_url = value(raw, "device_url", &self.device_url, 768)?;
            p.token_url = value(raw, "token_url", &self.token_url, 768)?;
            p.scope = value(raw, "scope", &self.scope, 640)?;
            checked_url(&p.device_url, true, true)?;
            checked_url(&p.token_url, true, true)?;
            if p.client_id.is_empty() {
                return Err("OAuth 클라이언트 ID를 입력해 주세요.".into());
            }
        }
        let same = self.bound(&p);
        let forget = raw["forget"] == true;
        if p.auth == "api_key" {
            let key = value(raw, "secret", "", 2048)?;
            if !key.is_empty() && !valid_secret(&key, 2048) {
                return Err(AUTH.into());
            }
            if p.provider == "openbot" && !key.is_empty() && (!openbot::valid_token(&key) || forget)
            {
                return Err(openbot::BAD_TOKEN.into());
            }
            if p.provider == "openai" && !key.is_empty() {
                deskpet_device::settings::validate_key("openai", &key)?
            }
            p.on_device = self.on_device
                && same
                && !forget
                && key.is_empty()
                && self.provider == "openbot"
                && p.base_url == openbot::LOCAL;
            p.secret = if !key.is_empty() {
                key
            } else if same && !forget {
                self.secret.clone()
            } else {
                String::new()
            };
        }
        if p.auth == "oauth" && same && !forget {
            p.token = self.token.clone()
        }
        if let Some(rows) = raw.get("headers") {
            let fields = rows.as_array().filter(|v| v.len() <= 8).ok_or(INVALID)?;
            if !fields.is_empty() && p.provider == "openai" {
                return Err("Realtime에는 추가 헤더를 사용할 수 없어요.".into());
            }
            let mut names = BTreeSet::new();
            for field in fields {
                let name = value(field, "name", "", 64)?;
                let mut entry = value(field, "value", "", 1024)?;
                if name.is_empty() && entry.is_empty() {
                    continue;
                }
                if !clean_header(&name) || !names.insert(name.to_ascii_lowercase()) {
                    return Err("중복되거나 허용되지 않는 헤더예요.".into());
                }
                if entry.is_empty() && same {
                    entry = self.headers.get(&name).cloned().unwrap_or_default();
                }
                if !valid_secret(&entry, 1024) {
                    return Err(CHANGED.into());
                }
                p.headers.insert(name, entry);
            }
        } else if same {
            p.headers = self.headers.clone()
        }
        if p.provider == "openbot"
            && (!p.headers.is_empty()
                || p.contains_secret(&p.model)
                || p.contains_secret(&p.base_url))
        {
            return Err(INVALID.into());
        }
        if p.provider != "gateway" || !p.base_url.is_empty() {
            checked_url(
                &p.base_url,
                false,
                p.auth != "none" || !p.headers.is_empty(),
            )?;
        }
        Ok(p)
    }

    pub fn ensure(&self, need_model: bool) -> Result<()> {
        checked_url(
            &self.base_url,
            false,
            self.auth != "none" || !self.headers.is_empty(),
        )?;
        if self.provider == "openbot" {
            // Keep the transport binding across restarts and missing services.
            // A process listening on TCP 4215 cannot replace the local worker.
            if self.on_device && (!cfg!(target_os = "linux") || self.base_url != openbot::LOCAL) {
                return Err(INVALID.into());
            }
            openbot::check_origin(&self.base_url)?;
            if self.auth != "api_key"
                || self.header != openbot::HEADER
                || !self.headers.is_empty()
                || !deskpet_system::public_model_id(&self.model)
            {
                return Err(INVALID.into());
            }
            if self.secret.is_empty() {
                return Err("엔진 토큰을 입력해 주세요.".into());
            }
            if !openbot::valid_token(&self.secret) {
                return Err(openbot::BAD_TOKEN.into());
            }
        }
        if need_model && self.model.is_empty() {
            return Err("모델을 선택하거나 직접 입력해 주세요.".into());
        }
        match self.auth.as_str() {
            "api_key" if self.secret.is_empty() => Err("먼저 API 키를 입력해 주세요.".into()),
            "oauth" if self.token.is_none() => Err("먼저 기기 로그인을 마쳐 주세요.".into()),
            _ => Ok(()),
        }
    }
    fn apply_auth(&self, mut req: RequestBuilder) -> Result<RequestBuilder> {
        self.ensure(false)?;
        if self.provider == "openbot" {
            return Ok(req.header(openbot::HEADER, openbot::token_header(self)?));
        }
        if self.provider == "claude" {
            req = req.header("anthropic-version", "2023-06-01")
        }
        for (name, content) in &self.headers {
            let mut h = HeaderValue::from_str(content).map_err(|_| INVALID)?;
            h.set_sensitive(true);
            req = req.header(
                HeaderName::from_bytes(name.as_bytes()).map_err(|_| INVALID)?,
                h,
            );
        }
        match self.auth.as_str() {
            "oauth" => {
                let t = self.token.as_ref().ok_or(AUTH)?;
                if t.until <= epoch() {
                    return Err("로그인이 만료됐어요. 다시 로그인해 주세요.".into());
                }
                req = req.bearer_auth(&t.access);
            }
            "api_key" if self.header == "x-api-key" => {
                let mut h = HeaderValue::from_str(&self.secret).map_err(|_| AUTH)?;
                h.set_sensitive(true);
                req = req.header("x-api-key", h);
            }
            "api_key" => req = req.bearer_auth(&self.secret),
            "none" => {}
            _ => return Err(INVALID.into()),
        }
        Ok(req)
    }
    pub fn models(&self) -> Result<Vec<String>> {
        self.ensure(false)?;
        if self.provider == "openbot" {
            return Ok(vec!["auto".into(), openbot::capabilities(self)?]);
        }
        let endpoint = format!("{}/models", self.base_url);
        let data = checked_request(self.apply_auth(http(12)?.get(endpoint))?, 2 << 20)?;
        let rows = data
            .get("data")
            .or_else(|| data.get("models"))
            .and_then(Value::as_array)
            .ok_or(UNKNOWN)?;
        let mut choices = Vec::new();
        for row in rows {
            let name = row
                .get("id")
                .or_else(|| row.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let name = name.strip_prefix("models/").unwrap_or(name);
            if !name.is_empty()
                && name.len() <= 196
                && !self.contains_secret(name)
                && !name.contains("..")
                && !name.contains("://")
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_./:+@".contains(c))
                && !choices.iter().any(|c| c == name)
            {
                choices.push(name.to_string());
                if choices.len() >= 256 {
                    break;
                }
            }
        }
        if choices.is_empty() {
            return Err("서버에 사용할 수 있는 모델이 없어요.".into());
        }
        Ok(choices)
    }

    pub fn complete(&self, messages: &[Value], tools: &[Value]) -> Result<Value> {
        self.ensure(true)?;
        if self.provider == "openai" {
            return Err("OpenAI Realtime 세션을 사용해 주세요.".into());
        }
        if self.provider == "openbot" {
            return self.conversation("ko")?.complete(messages, tools, || false);
        }
        let (path, body) = if self.provider == "claude" {
            ("messages", protocol::claude_request(self, messages, tools)?)
        } else {
            (
                "chat/completions",
                protocol::chat_request(self, messages, tools)?,
            )
        };
        let req = http(65)?
            .post(format!("{}/{path}", self.base_url))
            .json(&body);
        let response = checked_request(self.apply_auth(req)?, 4 << 20)?;
        let parsed = if self.provider == "claude" {
            protocol::claude_result(&response)?
        } else {
            response
                .pointer("/choices/0/message")
                .filter(|v| v.is_object())
                .ok_or(UNKNOWN)?
                .clone()
        };
        if parsed["role"] != "assistant"
            || (!parsed["content"].is_string() && !parsed["tool_calls"].is_array())
        {
            return Err(UNKNOWN.into());
        }
        if self.contains_secret(&parsed.to_string()) {
            return Err("응답에 비공개 정보가 포함되어 표시하지 않았어요.".into());
        }
        Ok(parsed)
    }
    fn contains_secret(&self, text: &str) -> bool {
        std::iter::once(&self.secret)
            .chain(self.headers.values())
            .chain(self.token.iter().flat_map(|t| [&t.access, &t.refresh]))
            .any(|s| s.len() >= 8 && text.contains(s))
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct Records {
    format: u32,
    active: String,
    profiles: BTreeMap<String, Profile>,
}

impl Records {
    // Keep the original six entries in their v1 table. v1.0.1 can still open a
    // regular active connection after rollback. If OpenBot is active, its id is
    // intentionally unknown to the old version. Never forward a conversation
    // to some other provider to work around a missing engine.
    fn read(mut raw: Value) -> Result<Self> {
        let extra = raw.as_object_mut().ok_or(INVALID)?.remove("openbot");
        let mut records: Self = serde_json::from_value(raw).map_err(|_| INVALID)?;
        if records.profiles.len() != NAMES.len() - 1 || records.profiles.contains_key("openbot") {
            return Err(INVALID.into());
        }
        let extra = match extra {
            None => Profile::new("openbot")?,
            Some(value) => serde_json::from_value(value).map_err(|_| INVALID)?,
        };
        records.profiles.insert("openbot".into(), extra);
        Ok(records)
    }
    fn save(&self, path: &Path) -> Result<()> {
        let mut value = serde_json::to_value(self).map_err(|_| INVALID)?;
        let extra = value["profiles"]
            .as_object_mut()
            .ok_or(INVALID)?
            .remove("openbot")
            .ok_or(INVALID)?;
        value["openbot"] = extra;
        save_connections(path, &value)
    }
}

pub struct Manager {
    home: PathBuf,
    records: Mutex<Records>,
    flow: Mutex<Option<oauth::Flow>>,
    damaged: bool,
}

impl Manager {
    pub fn open(home: &Path, legacy: &Value) -> Self {
        let mut profiles = BTreeMap::new();
        for name in NAMES {
            let mut profile = Profile::new(name).unwrap();
            if name == "openai" {
                if let Some(key) = legacy["openai"].as_str().filter(|s| !s.is_empty()) {
                    profile.secret = key.to_owned();
                }
            }
            profiles.insert(name.to_string(), profile);
        }
        let mut damaged = false;
        let mut records = Records {
            format: 1,
            active: "openai".into(),
            profiles,
        };
        let loaded = load_connections(home).and_then(|result| {
            let Some(raw) = result else { return Ok(None) };
            let data = Records::read(raw)?;
            if data.format != 1
                || data.profiles.len() != NAMES.len()
                || !data.profiles.contains_key(&data.active)
            {
                return Err(INVALID.into());
            }
            for name in NAMES {
                let p = data.profiles.get(name).ok_or(INVALID)?;
                if p.provider != name || p.update(&p.public())? != *p {
                    return Err(INVALID.into());
                }
                if let Some(token) = &p.token {
                    if p.auth != "oauth"
                        || !valid_secret(&token.access, 8192)
                        || (!token.refresh.is_empty() && !valid_secret(&token.refresh, 8192))
                    {
                        return Err(INVALID.into());
                    }
                }
            }
            Ok(Some(data))
        });
        match loaded {
            Ok(Some(v)) => records = v,
            Ok(None) => {}
            Err(_) => {
                damaged = true;
                records.profiles.get_mut("openai").unwrap().secret.clear();
            }
        }
        Self {
            home: home.into(),
            records: Mutex::new(records),
            flow: Mutex::new(None),
            damaged,
        }
    }
    pub fn damaged(&self) -> bool {
        self.damaged
    }
    pub fn active(&self) -> Profile {
        let data = locked(&self.records);
        data.profiles[&data.active].clone()
    }
    pub fn display(&self, config: &mut Value) {
        let db = locked(&self.records);
        config["ai"] = db.profiles[&db.active].public();
        config["embeddedAssistant"] = json!(deskpet_device::settings::bundled_engine(&self.home));
        config["profiles"] = json!(NAMES
            .iter()
            .map(|n| db.profiles[*n].public())
            .collect::<Vec<_>>());
        config["openai"] = json!(db.profiles["openai"].openai_key().is_some());
    }
    pub fn contains_secret(&self, text: &str) -> bool {
        locked(&self.records)
            .profiles
            .values()
            .any(|p| p.contains_secret(text))
    }
    pub fn secrets_for_filters(&self, mut keys: Value) -> Value {
        let db = locked(&self.records);
        if let Some(k) = db.profiles["openai"].openai_key() {
            keys["openai"] = json!(k)
        } else if let Some(obj) = keys.as_object_mut() {
            obj.remove("openai");
        }
        let p = &db.profiles[&db.active];
        if let Some(token) = &p.token {
            keys["ai"] = json!(token.access)
        } else if !p.secret.is_empty() {
            keys["ai"] = json!(p.secret)
        }
        keys
    }
    pub fn candidate(&self, raw: &Value) -> Result<Profile> {
        if self.damaged {
            return Err("AI 연결 파일을 읽지 못해 변경을 중지했어요.".into());
        }
        let provider = raw["provider"].as_str().ok_or(INVALID)?;
        let mut p = locked(&self.records)
            .profiles
            .get(provider)
            .ok_or(INVALID)?
            .update(raw)?;
        if raw.get("local_pair").is_some_and(|v| !v.is_boolean()) {
            return Err(INVALID.into());
        }
        if raw["local_pair"] == true {
            if provider != "openbot"
                || p.base_url != openbot::LOCAL
                || raw["forget"] == true
                || !raw["secret"].as_str().unwrap_or_default().is_empty()
            {
                return Err(INVALID.into());
            }
            let token = deskpet_device::settings::local_engine_token(&self.home)?;
            if !openbot::valid_token(&token) {
                return Err(openbot::BAD_TOKEN.into());
            }
            p.secret = token;
            p.on_device = deskpet_device::settings::bundled_engine(&self.home);
            if p.contains_secret(&p.model) {
                return Err(INVALID.into());
            }
        }
        if p.auth == "oauth" && raw["forget"] != true {
            if let Some(token) = locked(&self.flow).as_ref().and_then(|f| f.claim(&p)) {
                p.token = Some(token);
            }
        }
        Ok(p)
    }
    pub fn store(&self, p: Profile) -> Result<()> {
        if self.damaged {
            return Err("기존 연결 정보를 보존했어요.".into());
        }
        if p.base_url.is_empty() {
            return Err(INVALID.into());
        }
        let mut db = locked(&self.records);
        let mut copy = db.clone();
        copy.active = p.provider.clone();
        copy.profiles.insert(p.provider.clone(), p);
        copy.save(&self.home)?;
        *db = copy;
        drop(db);
        *locked(&self.flow) = None;
        Ok(())
    }
    pub fn replace_openai_key(&self, key: &str) -> Result<()> {
        if self.damaged {
            return Err("AI 연결 파일을 확인해 주세요.".into());
        }
        deskpet_device::settings::validate_key("openai", key)?;
        let mut db = locked(&self.records);
        let mut copy = db.clone();
        copy.profiles.get_mut("openai").unwrap().secret = key.to_owned();
        copy.save(&self.home)?;
        *db = copy;
        Ok(())
    }

    pub fn prepare(&self, mut p: Profile) -> Result<Profile> {
        if self.damaged {
            return Err("AI 연결 파일을 확인해 주세요.".into());
        }
        if p.auth == "oauth" {
            let token = p.token.as_ref().ok_or(AUTH)?;
            if token.until <= epoch() + 15 {
                let fresh = oauth::refresh(&p, token)?;
                let mut data = locked(&self.records);
                let mut next = data.clone();
                let stored = next.profiles.get_mut(&p.provider).ok_or(INVALID)?;
                if stored.bound(&p) && stored.token == p.token {
                    stored.token = Some(fresh.clone());
                    next.save(&self.home)?;
                    *data = next;
                }
                p.token = Some(fresh);
            }
        }
        Ok(p)
    }
    pub fn begin(&self, p: Profile) -> Result<Value> {
        let (flow, challenge) = oauth::Flow::begin(p)?;
        *locked(&self.flow) = Some(flow);
        Ok(json!({"oauth":challenge}))
    }
    pub fn poll(&self, id: &str) -> Result<Value> {
        let mut current = locked(&self.flow);
        let challenge = current
            .as_mut()
            .ok_or("기기 로그인을 다시 시작해 주세요.")?;
        let result = challenge.poll(id)?;
        if matches!(result["status"].as_str(), Some("expired" | "denied")) {
            *current = None;
        }
        Ok(result)
    }
    pub fn cancel(&self, id: &str) -> bool {
        let mut flow = locked(&self.flow);
        if flow.as_ref().is_some_and(|f| f.id == id) {
            *flow = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests;
