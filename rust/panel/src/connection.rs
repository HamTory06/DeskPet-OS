//! Configured assistant profiles. Credentials are write-only. The service decides which
//! endpoints, headers, destinations and authentication modes are allowed.
use crate::draw::*;
use crate::input::{Editor, Lang, Target};
use crate::model::{coord_id, Action::*, Json, Model, Reply};
use crate::view::View;
use serde_json::{json, Value};

pub(crate) mod openbot;

pub const PROFILES: [(&str, &str); 7] = [
    ("openai", "OpenAI Realtime"),
    ("claude", "Claude"),
    ("gemini", "Gemini"),
    ("gateway", "Gateway"),
    ("lmstudio", "LM Studio"),
    ("ollama", "Ollama"),
    ("openbot", "OpenBot"),
];
const METHODS: [(&str, &str); 3] = [
    ("api_key", "API 키"),
    ("oauth", "OAuth 2.0 기기 코드"),
    ("none", "인증 없음"),
];
pub fn display_provider(name: &str) -> &str {
    PROFILES
        .iter()
        .find(|t| t.0 == name)
        .map(|t| t.1)
        .unwrap_or(name)
}

#[derive(Default)]
pub struct CustomHeader {
    pub name: String,
    pub value: String,
    pub stored_name: Option<String>,
}
pub struct Login {
    pub id: Value,
    pub code: String,
    pub uri: String,
    pub expire: u64,
    pub next: u64,
    pub interval: u64,
}
#[derive(Default)]
pub struct Connection {
    pub profile: Value,
    pub secret: String,
    pub forget: bool,
    // An explicit, unsaved choice only. The token itself stays in the service.
    pub local_pair: bool,
    pub details: bool,
    pub reveal_until: u64,
    pub headers: Vec<CustomHeader>,
    pub dirty: bool,
    pub edited: bool,
    pub changed: u64,
    pub login: Option<Login>,
    pub consent: Option<(String, &'static str, u64)>,
}
impl Connection {
    fn openbot(&self) -> bool {
        self.profile.txt("provider") == "openbot"
    }
    fn address_editable(&self) -> bool {
        self.writable() || self.openbot()
    }
    /// These profiles allow selection of an authentication scheme and header.
    pub fn writable(&self) -> bool {
        matches!(
            self.profile.txt("provider"),
            "gateway" | "lmstudio" | "ollama"
        )
    }
    fn allows_headers(&self) -> bool {
        matches!(
            self.profile.txt("provider"),
            "claude" | "gemini" | "gateway" | "lmstudio" | "ollama"
        )
    }
    pub fn label(&self) -> &str {
        display_provider(self.profile.txt("provider"))
    }
    fn set(&mut self, profile: &Value) {
        let stamp = self.changed.wrapping_add(1);
        let mut clean = Self {
            changed: stamp,
            profile: json!({}),
            ..Self::default()
        };
        for field in [
            "provider",
            "model",
            "base_url",
            "auth",
            "header",
            "client_id",
            "device_url",
            "token_url",
            "scope",
            "oauth_connected",
            "key_set",
            "on_device",
        ] {
            if let Some(v) = profile.get(field) {
                clean.profile[field] = v.clone()
            }
        }
        if clean.openbot() {
            if profile.txt("auth") != "api_key" || profile.txt("header") != openbot::HEADER {
                clean.profile["key_set"] = json!(false);
            }
            clean.profile["auth"] = json!("api_key");
            clean.profile["header"] = json!(openbot::HEADER);
            for private in ["client_id", "device_url", "token_url", "scope"] {
                clean.profile[private] = json!("");
            }
            clean.profile["oauth_connected"] = json!(false);
            *self = clean;
            return;
        }
        clean.headers = profile
            .list("headers")
            .iter()
            .take(8)
            .map(|row| {
                let name = row.txt("name").to_owned();
                CustomHeader {
                    stored_name: row.yes("saved").then(|| name.clone()),
                    name,
                    value: String::new(),
                }
            })
            .collect();
        *self = clean;
    }
    pub(crate) fn changed(&mut self) {
        self.changed = self.changed.wrapping_add(1);
        self.dirty = true;
        self.edited = true;
        self.reveal_until = 0;
    }
    fn rebind(&mut self) {
        self.secret.clear();
        self.forget = false;
        self.local_pair = false;
        self.profile["on_device"] = json!(false);
        self.profile["key_set"] = json!(false);
        self.profile["oauth_connected"] = json!(false);
        for h in &mut self.headers {
            h.value.clear();
            h.stored_name = None
        }
    }
    pub fn sync(&mut self, config: &Value) {
        if self.dirty || self.login.is_some() || self.consent.is_some() {
            return;
        }
        if self.profile.txt("provider").is_empty() {
            if config["ai"].is_object() {
                self.set(&config["ai"])
            } else if let Some(v) = config.list("profiles").first() {
                self.set(v)
            } else {
                self.set(
                    &json!({"provider":"openai","model":config.txt("model"),"auth":"api_key",
                    "header":"bearer","key_set":config.yes("openai")}),
                );
            }
        } else if let Some(v) = config
            .list("profiles")
            .iter()
            .find(|v| v.txt("provider") == self.profile.txt("provider"))
        {
            if v.txt("model") != self.profile.txt("model")
                || v.txt("base_url") != self.profile.txt("base_url")
                || v.yes("key_set") != self.profile.yes("key_set")
                || v.yes("oauth_connected") != self.profile.yes("oauth_connected")
                || v.yes("on_device") != self.profile.yes("on_device")
            {
                self.set(v)
            }
        }
    }
    fn body(&self, command: &str) -> Result<Value, &'static str> {
        let mut profile = self.profile.clone();
        let auth = profile.txt("auth");
        let keyed = auth == "api_key";
        if !PROFILES.iter().any(|v| v.0 == profile.txt("provider"))
            || !METHODS.iter().any(|v| v.0 == auth)
        {
            return Err("AI 연결 설정을 먼저 확인하세요.");
        }
        if self.address_editable() && profile.txt("base_url").trim().is_empty() {
            return Err("서버 주소를 입력하세요.");
        }
        if self.openbot() {
            openbot::verify(self, command)?;
            profile["local_pair"] = json!(self.local_pair);
        }
        let mut headers = Vec::new();
        if self.allows_headers() {
            for row in &self.headers {
                let name = row.name.trim();
                if name.is_empty() {
                    return Err("헤더 이름을 입력하세요.");
                }
                if name.len() > 64
                    || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    || headers
                        .iter()
                        .any(|s: &Value| s.txt("name").eq_ignore_ascii_case(name))
                {
                    return Err("헤더 이름과 중복 여부를 확인하세요.");
                }
                if row.value.len() > 1024 || !row.value.bytes().all(|c| matches!(c, 32..=126)) {
                    return Err("입력값을 확인해 주세요.");
                }
                if row.value.is_empty()
                    && !row
                        .stored_name
                        .as_ref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                {
                    return Err("새 헤더 값을 입력하세요.");
                }
                headers.push(json!({"name":name,"value":row.value}));
            }
        }
        profile["headers"] = json!(headers);
        profile["secret"] = json!(if keyed && !self.forget {
            self.secret.as_str()
        } else {
            ""
        });
        profile["forget"] = json!(self.forget);
        Ok(profile)
    }
}

impl Model {
    pub fn active_ai(&self) -> &str {
        let p = self.config()["ai"].txt("provider");
        if p.is_empty() {
            "openai"
        } else {
            p
        }
    }
    /// Only the active OS-provisioned profile may claim on-device processing.
    /// A loopback URL, a pending selection or a portable engine is insufficient.
    pub fn embedded_profile(&self) -> bool {
        let cfg = self.config();
        let ai = &cfg["ai"];
        cfg.yes("embeddedAssistant")
            && self.active_ai() == "openbot"
            && ai.yes("on_device")
            && ai.yes("key_set")
            && matches!(ai.txt("model"), "auto" | "qwen3-momo")
            && ai.txt("base_url").trim_end_matches('/') == openbot::LOCAL
    }

    pub fn embedded_chat(&self) -> bool {
        self.connected && self.config().yes("share") && self.embedded_profile()
    }

    pub fn connection_busy(&self) -> bool {
        ["ai_apply", "ai_test", "ai_models", "ai_oauth_start"]
            .iter()
            .any(|a| self.waiting(a))
    }
    pub fn ai_edit(&self, target: Target) -> Option<Editor> {
        if self.connection_busy() || self.ai.login.is_some() {
            return None;
        }
        let ai = &self.ai;
        let (title, value, limit, private) = match target {
            Target::Ai("model") if ai.openbot() => ("모델 ID", ai.profile.txt("model"), 128, false),
            Target::Ai("base_url") if ai.openbot() => {
                ("엔진 주소", ai.profile.txt("base_url"), 768, false)
            }
            Target::Ai("secret") if ai.openbot() => {
                ("엔진 토큰 입력", ai.secret.as_str(), 256, true)
            }
            Target::Ai("model") if ai.profile.txt("provider") != "openai" => {
                ("모델 ID", ai.profile.txt("model"), 196, false)
            }
            Target::Ai("base_url") if ai.writable() => {
                ("기본 주소", ai.profile.txt("base_url"), 768, false)
            }
            Target::Ai("secret") if ai.profile.txt("auth") == "api_key" => {
                ("API 키 입력", ai.secret.as_str(), 2048, true)
            }
            Target::Ai("client_id") if ai.writable() => {
                ("클라이언트 ID", ai.profile.txt("client_id"), 180, false)
            }
            Target::Ai("device_url") if ai.writable() => {
                ("기기 코드 주소", ai.profile.txt("device_url"), 768, false)
            }
            Target::Ai("token_url") if ai.writable() => {
                ("토큰 주소", ai.profile.txt("token_url"), 768, false)
            }
            Target::Ai("scope") if ai.writable() => {
                ("권한 범위", ai.profile.txt("scope"), 640, false)
            }
            Target::Header(i, false) if ai.allows_headers() => {
                ("헤더 이름", ai.headers.get(i)?.name.as_str(), 64, false)
            }
            Target::Header(i, true) if ai.allows_headers() => {
                ("헤더 값", ai.headers.get(i)?.value.as_str(), 1024, true)
            }
            _ => return None,
        };
        Some(Editor::new(
            target,
            title,
            value,
            limit,
            Lang::Latin,
            private,
        ))
    }
    pub fn write_ai_field(&mut self, target: Target, mut value: String) {
        let ai = &mut self.ai;
        if ai.openbot() {
            match target {
                Target::Ai("secret" | "base_url" | "model") => {}
                _ => return,
            }
        }
        match target {
            Target::Ai("secret") => {
                ai.local_pair = false;
                ai.secret = if ai.openbot() {
                    value
                } else {
                    value.trim().into()
                };
                ai.forget = false
            }
            Target::Ai(key) => {
                if ai.includes_engine_token(&value) {
                    self.warning("주소에는 로그인 정보나 키를 넣지 마세요.");
                    return;
                }
                if ai.openbot() && key == "model" {
                    if value.trim().is_empty() {
                        value = "auto".into();
                    } else if !openbot::valid_id(value.trim()) {
                        self.warning(openbot::MODEL);
                        return;
                    }
                }
                if key == "base_url" || key == "device_url" || key == "token_url" {
                    value = value.trim().into();
                    if value.contains(['?', '#', '@']) || value.chars().any(char::is_whitespace) {
                        self.warning("주소에는 로그인 정보나 키를 넣지 마세요.");
                        return;
                    }
                }
                if matches!(
                    key,
                    "client_id" | "device_url" | "token_url" | "scope" | "base_url"
                ) && ai.profile.txt(key) != value.trim()
                {
                    ai.rebind()
                }
                ai.profile[key] = json!(value.trim());
            }
            Target::Header(i, is_value) => {
                let Some(row) = ai.headers.get_mut(i) else {
                    return;
                };
                if is_value {
                    row.value = value
                } else {
                    if !row.name.eq_ignore_ascii_case(value.trim()) {
                        row.value.clear();
                        row.stored_name = None
                    }
                    row.name = value.trim().into()
                }
            }
            _ => return,
        }
        ai.changed();
    }

    fn select_profile(&mut self, name: &str) {
        let Some(row) = self
            .config()
            .list("profiles")
            .iter()
            .find(|v| v.txt("provider") == name)
            .cloned()
        else {
            self.warning("등록된 AI 연결 정보를 찾을 수 없어요.");
            return;
        };
        self.ai.set(&row);
        self.ai.dirty = self.active_ai() != name;
        self.scroll.remove("ai");
    }
    fn submit_ai(&mut self, command: &'static str) {
        if self.connection_busy() || self.ai.login.is_some() {
            return;
        }
        let ai = match self.ai.body(command) {
            Ok(data) => data,
            Err(e) => {
                self.warning(e);
                return;
            }
        };
        if command == "ai_oauth_start" && ai.txt("auth") != "oauth" {
            return;
        }
        self.ai.reveal_until = 0;
        self.request(
            command,
            json!({"ai":ai}),
            Reply::Ai(command, self.ai.changed),
        );
    }
    pub fn ai_click(&mut self, key: &'static str) {
        if self.connection_busy() && !matches!(key, "oauth-cancel" | "copy-code" | "copy-uri") {
            return;
        }
        match key {
            "ai-embedded" if self.config().yes("embeddedAssistant") && !self.ai.edited => {
                self.select_profile("openbot");
                if self.ai.can_pair() {
                    self.ai.profile["model"] = json!("auto");
                    self.ai.local_pair = true;
                    self.ai.changed();
                }
            }
            "ai-details" if self.ai.openbot() => {
                self.ai.details = !self.ai.details;
                self.scroll.remove("ai");
            }
            "ai-provider" => {
                let rows = self
                    .config()
                    .list("profiles")
                    .iter()
                    .map(|row| row.txt("provider"))
                    .filter(|name| PROFILES.iter().any(|p| p.0 == *name))
                    .map(|s| {
                        (
                            s.to_string(),
                            if s == "openbot" && self.config().yes("embeddedAssistant") {
                                self.tr("OpenBot · 내장 AI").to_owned()
                            } else {
                                display_provider(s).to_string()
                            },
                        )
                    })
                    .collect();
                let selected = self.ai.profile.txt("provider").to_string();
                self.choose("AI 연결", "ai-select", rows, &selected)
            }
            "ai-auth" if self.ai.writable() => {
                let selected = self.ai.profile.txt("auth").to_string();
                self.choose(
                    "인증 방식",
                    "ai-auth-set",
                    METHODS
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                    &selected,
                );
            }
            "ai-header" if self.ai.writable() => {
                let selected = self.ai.profile.txt("header").to_string();
                self.choose(
                    "인증 헤더",
                    "ai-header-set",
                    vec![
                        ("bearer".into(), "Bearer".into()),
                        ("x-api-key".into(), "x-api-key".into()),
                    ],
                    &selected,
                );
            }
            "ai-local-pair" if self.ai.can_pair() => {
                self.toast = None;
                self.ai.secret.clear();
                self.ai.forget = false;
                self.ai.local_pair = !self.ai.local_pair;
                self.ai.details = false;
                self.scroll.remove("ai");
                self.ai.changed();
            }
            "ai-eye" if !self.ai.openbot() && !self.ai.secret.is_empty() => {
                self.ai.reveal_until = if self.ai.reveal_until <= self.now {
                    self.now + 8000
                } else {
                    0
                }
            }
            "ai-forget" => {
                if !self.ai.forget {
                    let (title, note) = if self.ai.openbot() {
                        (
                            "저장된 엔진 토큰 삭제",
                            "변경 사항을 적용하면 저장된 엔진 토큰을 지워요.",
                        )
                    } else {
                        (
                            "저장된 키 삭제",
                            "변경 사항을 적용할 때 기존 키를 삭제해요.",
                        )
                    };
                    self.ask(title, note, "삭제", Do("ai-clear"), true)
                } else {
                    self.ai.forget = false;
                    self.ai.changed()
                }
            }
            "ai-clear" => {
                self.ai.secret.clear();
                self.ai.local_pair = false;
                self.ai.forget = true;
                self.ai.changed()
            }
            "ai-add-header" if self.ai.allows_headers() && self.ai.headers.len() < 8 => {
                self.ai.headers.push(CustomHeader::default());
                self.ai.changed();
                self.scroll.insert("ai", i32::MAX / 2);
                self.begin_edit(Target::Header(self.ai.headers.len() - 1, false));
            }
            "ai-models" => self.submit_ai("ai_models"),
            "ai-test" => self.submit_ai("ai_test"),
            "ai-apply" => self.submit_ai("ai_apply"),
            "ai-sign-in" => self.submit_ai("ai_oauth_start"),
            "oauth-cancel" => self.cancel_login(),
            "copy-code" | "copy-uri" => {
                if let Some(login) = &self.ai.login {
                    let data = if key == "copy-code" {
                        &login.code
                    } else {
                        &login.uri
                    };
                    if self.simulator && !self.offscreen && crate::platform::clipboard_write(data) {
                        self.success("복사했어요.")
                    }
                }
            }
            "ai-locked" => self.info(
                "연결 대상",
                format!(
                    "{}\n{}\n{}",
                    self.ai.label(),
                    self.ai.profile.txt("base_url"),
                    self.ai.profile.txt("model")
                ),
            ),
            _ => {}
        }
    }

    pub fn ai_select(&mut self, key: &'static str, value: &str) {
        self.dialog = None;
        self.focus = None;
        match key {
            "ai-select" => {
                if value == self.ai.profile.txt("provider") {
                    return;
                }
                if self.ai.edited {
                    self.ask(
                        "변경 사항을 버릴까요?",
                        "변경 사항은 아직 적용되지 않았어요.",
                        "버리기",
                        S("ai-replace", value.into()),
                        true,
                    )
                } else {
                    self.select_profile(value)
                }
            }
            "ai-replace" => self.select_profile(value),
            "ai-auth-set" if self.ai.writable() && METHODS.iter().any(|row| row.0 == value) => {
                if self.ai.profile.txt("auth") == value {
                    return;
                }
                self.ai.rebind();
                self.ai.profile["auth"] = json!(value);
                if value == "oauth" {
                    self.ai.profile["header"] = json!("bearer")
                }
                self.ai.changed()
            }
            "ai-header-set" if self.ai.writable() && matches!(value, "x-api-key" | "bearer") => {
                if self.ai.profile.txt("header") == value {
                    return;
                }
                self.ai.rebind();
                self.ai.profile["header"] = json!(value);
                self.ai.changed()
            }
            "ai-model-set" if self.ai.profile.txt("provider") != "openai" => {
                self.write_ai_field(Target::Ai("model"), value.into())
            }
            _ => {}
        }
    }
    pub fn ai_reply(&mut self, op: &'static str, stamp: u64, data: &Value) {
        if stamp != self.ai.changed {
            return;
        }
        if data["pending"].is_object() {
            self.ai.consent = Some((coord_id(&data["pending"]["id"]), op, stamp));
            return;
        }
        let message = self.ai.guarded_message(data.txt("message"));
        match op {
            "ai_models" => {
                if self.ai.openbot()
                    && (!openbot::valid_choices(data.list("models"))
                        || data
                            .list("models")
                            .iter()
                            .any(|v| v.as_str().is_some_and(|s| self.ai.includes_engine_token(s))))
                {
                    self.warning("모델 목록을 가져오지 못했어요.");
                    return;
                }
                let list = data
                    .list("models")
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty() && s.len() <= 320)
                    .take(512)
                    .map(|s| {
                        let label = if self.ai.openbot() && s == "auto" {
                            self.tr("auto · 서버 모델")
                        } else {
                            s
                        };
                        (s.to_owned(), label.to_owned())
                    })
                    .collect::<Vec<_>>();
                if list.is_empty() {
                    self.warning("모델 목록을 가져오지 못했어요.");
                    return;
                }
                let picked = self.ai.profile.txt("model").to_owned();
                self.choose("모델 선택", "ai-model-set", list, &picked);
            }
            "ai_test" => self.info(
                "연결 테스트",
                if message.is_empty() {
                    "연결됨"
                } else {
                    message
                },
            ),
            "ai_apply" => {
                self.ai = Connection::default();
                self.op("state");
                self.success(if message.is_empty() {
                    "AI 연결 설정을 적용했어요."
                } else {
                    message
                })
            }
            "ai_oauth_start" => {
                let v = &data["oauth"];
                let uri = v.txt("verification_uri");
                if coord_id(&v["id"]).is_empty()
                    || v.txt("user_code").is_empty()
                    || v.num("expires_in") < 1
                    || !uri.starts_with("https://")
                    || uri.len() > 2048
                    || uri.contains('@')
                    || uri.chars().any(char::is_control)
                {
                    self.warning("기기 인증을 시작하지 못했어요.");
                    return;
                }
                let interval = v.num("interval").clamp(1, 600) as u64 * 1000;
                self.ai.login = Some(Login {
                    id: v["id"].clone(),
                    code: v.txt("user_code").into(),
                    uri: uri.into(),
                    expire: self.now + v.num("expires_in").clamp(1, 3600) as u64 * 1000,
                    next: self.now + interval,
                    interval,
                });
                self.open_layer()
            }
            "ai_oauth_poll" if self.ai.login.is_some() => match data.txt("status") {
                "pending" => {
                    let login = self.ai.login.as_mut().unwrap();
                    if data.num("interval") > 0 {
                        login.interval = data.num("interval").clamp(1, 600) as u64 * 1000;
                    }
                    login.next = self.now + login.interval;
                }
                "authorized" => {
                    self.ai.login = None;
                    self.ai.profile["oauth_connected"] = json!(true);
                    self.ai.changed();
                    self.info("로그인 완료", "변경 사항을 적용하면 연결이 활성화돼요.");
                }
                "expired" => {
                    self.ai.login = None;
                    self.warning("로그인이 만료됐어요. 다시 시작해 주세요.")
                }
                _ => {
                    self.ai.login = None;
                    self.warning("인증이 거부됐어요.")
                }
            },
            _ => {}
        }
    }
    pub fn cancel_login(&mut self) {
        if let Some(login) = self.ai.login.take() {
            self.ai.changed = self.ai.changed.wrapping_add(1);
            self.request("ai_oauth_cancel", json!({"id":login.id}), Reply::Silent);
            self.success("인증을 취소했어요.");
        }
    }
    pub fn login_tick(&mut self) {
        if self.ai.reveal_until > 0 && self.now >= self.ai.reveal_until {
            self.ai.reveal_until = 0;
            self.needs_redraw = true
        }
        if let Some(login) = &self.ai.login {
            if login.expire <= self.now {
                self.cancel_login();
                self.warning("로그인이 만료됐어요. 다시 시작해 주세요.");
                return;
            }
            if self.visible
                && self.connected
                && self.now >= login.next
                && !self.waiting("ai_oauth_poll")
            {
                let id = login.id.clone();
                let after = self.now + login.interval;
                self.ai.login.as_mut().unwrap().next = after;
                self.request(
                    "ai_oauth_poll",
                    json!({"id":id}),
                    Reply::Ai("ai_oauth_poll", self.ai.changed),
                )
            }
            if self.now / 1000 != self.last_tick / 1000 {
                self.needs_redraw = true
            }
        }
    }
    pub fn reset_ai(&mut self) {
        self.cancel_login();
        self.ai = Connection::default();
        self.ai.sync(&self.state["config"]);
        self.scroll.remove("ai");
    }
}

impl View<'_> {
    fn select_control(
        &mut self,
        b: R,
        label: &str,
        value: &str,
        action: &'static str,
        enabled: bool,
    ) {
        self.c
            .left(label, r(b.x + 14, b.y, 162, b.h), 16, true, INK);
        let item = r(b.x + 161, b.y + 4, b.w - 173, b.h - 8);
        if enabled {
            self.btn(item, value, "caret-down", "quiet", Do(action))
        } else {
            self.c.right(
                value,
                r(item.x, item.y, item.w - 32, item.h),
                16,
                false,
                HINT,
            );
            self.c
                .icon("lock", item.right() - 23, item.cy() - 10, 20, HINT);
        }
    }
    fn ai_input(&mut self, b: R, label: &str, text: &str, field: Target, editable: bool) {
        let label_width = 142;
        self.c
            .left(label, r(b.x + 14, b.y, label_width, b.h), 16, true, INK);
        let box_ = r(
            b.x + label_width + 19,
            b.y + 4,
            b.w - label_width - 30,
            b.h - 8,
        );
        let active = Entry(field);
        self.c.rect(
            box_,
            11,
            if editable && self.pressed(&active) {
                LIGHT
            } else {
                0xf1f4f9
            },
        );
        self.c
            .outline(box_, 11, if editable { LINE } else { 0xe9edf4 }, 255);
        let blank = text.is_empty();
        let value = if blank {
            match field {
                Target::Ai("base_url" | "device_url" | "token_url") => "https://…",
                Target::Ai("model") => "모델 ID",
                _ => label,
            }
        } else {
            text
        };
        self.c.literal = !blank;
        self.c.left(
            value,
            r(box_.x + 10, box_.y, box_.w - 43, box_.h),
            15,
            false,
            if !blank { INK } else { HINT },
        );
        self.c.literal = false;
        self.c.icon(
            if editable { "keyboard" } else { "lock" },
            box_.right() - 29,
            box_.cy() - 10,
            20,
            if editable { LINK } else { HINT },
        );
        self.hit(box_, label, if editable { active } else { Do("ai-locked") });
    }
    fn engine_token(&mut self, b: R, busy: bool) {
        let ai = &self.m.ai;
        let saved = ai.profile.yes("key_set");
        let can_pair = ai.can_pair();
        let prompt = "엔진 토큰 입력";
        let value = if ai.forget {
            "토큰 삭제 예정"
        } else if ai.local_pair {
            "기기 토큰 사용"
        } else if !ai.secret.is_empty() {
            "••••••••"
        } else if saved {
            "저장된 토큰 유지"
        } else {
            prompt
        };
        let field = r(
            b.x + 161,
            b.y + 4,
            b.w - 172 - 53 * i32::from(saved) - 120 * i32::from(can_pair),
            44,
        );
        self.c
            .left("엔진 토큰", r(b.x + 14, b.y, 142, b.h), 16, true, INK);
        self.c.rect(field, 11, 0xf1f4f9);
        self.c.outline(field, 11, LINE, 255);
        let ink = if ai.forget {
            RED
        } else if ai.secret.is_empty() {
            HINT
        } else {
            INK
        };
        self.c.left(
            value,
            r(field.x + 10, field.y, field.w - 44, field.h),
            15,
            false,
            ink,
        );
        self.c.icon(
            "keyboard",
            field.right() - 29,
            field.cy() - 10,
            20,
            if busy { HINT } else { LINK },
        );
        if !busy {
            self.hit(field, prompt, Entry(Target::Ai("secret")));
        }
        if can_pair {
            self.enabled(
                r(field.right() + 6, field.y, 114, field.h),
                "이 기기",
                if ai.local_pair { "check" } else { "cpu" },
                if ai.local_pair { "primary" } else { "quiet" },
                Do("ai-local-pair"),
                !busy,
            );
        }
        if saved {
            self.enabled(
                r(b.right() - 59, field.y, 48, field.h),
                "",
                if ai.forget { "arrow-arc-left" } else { "trash" },
                "warn",
                Do("ai-forget"),
                !busy,
            );
        }
    }
    // On an appliance the private engine has no URL or API key to type.
    // Selecting it only prepares a draft. The service still requires Apply
    // and a separate conversation permission.
    fn embedded_connection(&mut self, b: R, busy: bool) {
        let m = self.m;
        let ai = &m.ai;
        let saved = ai.profile.yes("on_device") && ai.profile.yes("key_set");
        let selected = ai.local_pair || saved;
        let ready = saved && !ai.dirty && m.active_ai() == "openbot";
        let x = b.x + 14;
        let y = b.y + 7;
        let w = b.w - 34;
        let first = r(x, y, w, 58);
        self.group(first);
        self.select_control(
            r(x, y + 3, w, 52),
            "제공자",
            "OpenBot",
            "ai-provider",
            !busy,
        );
        let card = r(x, y + 67, w, 112);
        self.group(card);
        let mark = r(x + 15, card.y + 16, 44, 44);
        self.c.gradient(mark, 13, 0x50aafa, 0x1367dd);
        self.c.icon("cpu", mark.x + 8, mark.y + 8, 28, WHITE);
        self.c.left(
            "Qwen3 · 0.6B",
            r(x + 73, card.y + 10, w - 245, 31),
            19,
            true,
            INK,
        );
        self.c.left(
            "이 기기에서만 실행",
            r(x + 73, card.y + 38, w - 221, 29),
            15,
            false,
            HINT,
        );
        if ready {
            self.c.right(
                "선택됨",
                r(card.right() - 155, card.y + 14, 136, 40),
                16,
                true,
                0x08754d,
            );
        } else {
            self.enabled(
                r(card.right() - 146, card.y + 14, 131, 44),
                "이 기기",
                if selected { "check" } else { "cpu" },
                if selected { "primary" } else { "quiet" },
                Do("ai-local-pair"),
                !busy,
            );
        }
        self.enabled(
            r(card.right() - 178, card.y + 63, 168, 45),
            "고급 연결 설정",
            "caret-right",
            "ghost",
            Do("ai-details"),
            !busy,
        );
        self.c.left(
            "인터넷 없이 대화할 수 있어요.",
            r(x + 16, card.y + 66, w - 198, 41),
            15,
            false,
            HINT,
        );
        let status = r(x, y + 188, w, 78);
        self.group(status);
        if ready {
            self.switch(
                status,
                3,
                "내장 AI와 대화",
                "일정과 기기 명령은 모모가 먼저 처리해요.",
                "share",
            );
        } else {
            self.c.lines(
                if selected {
                    "변경 사항을 적용한 뒤 내장 AI와 대화를 허용하세요."
                } else {
                    "이 기기를 선택하면 계정 없이 내장 AI를 사용할 수 있어요."
                },
                r(x + 16, status.y + 13, w - 32, 54),
                16,
                23,
                false,
                HINT,
            );
        }
        self.ai_footer(b, busy || !selected, selected && !ready);
    }
    pub fn ai_screen(&mut self, b: R) {
        let m = self.m;
        let ai = &m.ai;
        let p = &ai.profile;
        let local = ai.writable();
        let openai = p.txt("provider") == "openai";
        let engine = ai.openbot();
        let method = p.txt("auth");
        let login = method == "oauth";
        let busy = m.connection_busy();
        let built_in = m.config().yes("embeddedAssistant")
            && ai.can_pair()
            && ai.secret.is_empty()
            && !ai.forget;
        if built_in && !ai.details && (ai.local_pair || p.yes("on_device") || !p.yes("key_set")) {
            return self.embedded_connection(b, busy);
        }
        let key = method == "api_key";
        let count = 4 + 2 * i32::from(key) + if login { 5 } else { 0 };
        let extra = if ai.allows_headers() {
            65 + ai.headers.len() as i32 * 64
        } else {
            0
        };
        let clip = r(b.x, b.y, b.w, b.h - 72);
        let x = b.x + 14;
        let w = b.w - 34;
        let main_height = count * 52 + 6;
        let scroll = self.scroll(clip, "ai", main_height + extra + 159);
        let top = b.y + 7 - scroll;
        let g = r(x, top, w, main_height);
        self.group(g);
        let row = |index: i32| r(x, top + 3 + 52 * index, w, 52);
        for i in 1..count {
            self.c.rect(r(x + 14, row(i).y - 1, w - 28, 1), 0, LINE)
        }
        let provider = if ai.label().is_empty() {
            "제공자"
        } else {
            ai.label()
        };
        self.select_control(row(0), "제공자", provider, "ai-provider", !busy);
        let auth = METHODS
            .iter()
            .find(|v| v.0 == method)
            .map(|v| v.1)
            .unwrap_or("인증 없음");
        self.select_control(
            row(1),
            "인증 방식",
            if engine { "엔진 토큰" } else { auth },
            "ai-auth",
            local && !busy,
        );
        self.ai_input(
            row(2),
            if engine {
                "엔진 주소"
            } else {
                "기본 주소"
            },
            p.txt("base_url"),
            Target::Ai("base_url"),
            ai.address_editable() && !busy,
        );
        let mut model = row(3);
        if !openai {
            model.w -= 57;
            self.enabled(
                r(model.right() - 5, model.y + 4, 50, 44),
                "",
                "list-checks",
                "quiet",
                Do("ai-models"),
                !busy,
            );
            if let Some(last) = self.l.hits.last_mut() {
                if last.act == Do("ai-models") {
                    last.label = "모델 목록".into()
                }
            }
        }
        self.ai_input(
            model,
            "모델",
            if engine && p.txt("model") == "auto" {
                m.tr("auto · 서버 모델")
            } else {
                p.txt("model")
            },
            Target::Ai("model"),
            !openai && !busy,
        );
        if engine {
            self.engine_token(row(4), busy);
            self.select_control(row(5), "인증 헤더", openbot::HEADER, "ai-header", false);
        } else if key {
            let b = row(4);
            self.c
                .left("API 키", r(x + 14, b.y, 129, b.h), 16, true, INK);
            let saved = p.yes("key_set");
            let editable = !busy;
            let show = ai.reveal_until > m.now;
            let masked = if ai.secret.is_empty() {
                m.tr(if ai.forget {
                    "저장된 키 삭제"
                } else if saved {
                    "기존 키 유지"
                } else {
                    "API 키 입력"
                })
                .into()
            } else if show {
                ai.secret.clone()
            } else {
                "•".repeat(ai.secret.chars().count().min(24))
            };
            let area = r(x + 161, b.y + 5, w - 161 - if saved { 118 } else { 68 }, 45);
            self.c.rect(area, 11, 0xf1f4f9);
            self.c.outline(area, 11, LINE, 255);
            self.c.literal = true;
            self.c.left(
                &masked,
                area.inset(8),
                16,
                false,
                if ai.forget {
                    RED
                } else if ai.secret.is_empty() {
                    HINT
                } else {
                    INK
                },
            );
            self.c.literal = false;
            if editable {
                self.hit(area, "API 키 입력", Entry(Target::Ai("secret")))
            }
            let eye = r(area.right() + 5, b.y + 5, 48, 45);
            self.enabled(
                eye,
                "",
                if show { "eye-slash" } else { "eye" },
                "ghost",
                Do("ai-eye"),
                !ai.secret.is_empty(),
            );
            if let Some(last) = self.l.hits.last_mut() {
                if last.act == Do("ai-eye") {
                    last.label = if show { "키 가리기" } else { "키 표시" }.into()
                }
            }
            if saved {
                self.symbol(
                    eye.shift(51, 0),
                    "저장된 키 삭제",
                    if ai.forget { "arrow-arc-left" } else { "trash" },
                    "warn",
                    Do("ai-forget"),
                )
            }
            self.select_control(
                row(5),
                "인증 헤더",
                if p.txt("header") == "x-api-key" {
                    "x-api-key"
                } else {
                    "Bearer"
                },
                "ai-header",
                local && !busy,
            )
        }
        if login {
            for (i, (label, id)) in [
                ("클라이언트 ID", "client_id"),
                ("기기 코드 주소", "device_url"),
                ("토큰 주소", "token_url"),
                ("권한 범위", "scope"),
            ]
            .into_iter()
            .enumerate()
            {
                self.ai_input(
                    row(4 + i as i32),
                    label,
                    p.txt(id),
                    Target::Ai(id),
                    local && !busy,
                );
            }
            let b = row(8);
            self.c.left(
                if p.yes("oauth_connected") {
                    "로그인 완료"
                } else {
                    "OAuth 2.0"
                },
                r(x + 15, b.y, w - 254, 54),
                16,
                true,
                INK,
            );
            self.enabled(
                r(g.right() - 240, b.y + 4, 228, 47),
                "기기로 로그인",
                "lock",
                "quiet",
                Do("ai-sign-in"),
                !busy,
            );
        }
        let mut y = g.bottom() + 11;
        if ai.allows_headers() {
            self.group(r(x, y, w, extra - 6));
            self.c.left(
                "사용자 지정 헤더",
                r(x + 15, y + 4, w - 198, 50),
                16,
                true,
                INK,
            );
            self.enabled(
                r(g.right() - 176, y + 6, 161, 47),
                "헤더 추가",
                "plus",
                "quiet",
                Do("ai-add-header"),
                !busy && ai.headers.len() < 8,
            );
            for (i, header) in ai.headers.iter().enumerate() {
                let base = y + 58 + 64 * i as i32;
                self.c.rect(r(x + 14, base, w - 27, 1), 0, LINE);
                let width = (w - 87) / 2;
                for j in 0..=1 {
                    let area = r(x + 13 + j * (width + 8), base + 8, width, 46);
                    let name = if j == 0 {
                        "헤더 이름"
                    } else {
                        "헤더 값"
                    };
                    let display = if j == 0 {
                        if header.name.is_empty() {
                            m.tr(name).to_owned()
                        } else {
                            header.name.clone()
                        }
                    } else if !header.value.is_empty() {
                        "•".repeat(header.value.chars().count().min(20))
                    } else if header
                        .stored_name
                        .as_ref()
                        .is_some_and(|k| k.eq_ignore_ascii_case(&header.name))
                    {
                        m.tr("저장된 값 유지").into()
                    } else {
                        m.tr(name).into()
                    };
                    self.c.rect(area, 11, 0xf1f4f9);
                    self.c.outline(area, 11, LINE, 255);
                    self.c.literal = true;
                    self.c.left(&display, area.inset(8), 15, false, INK);
                    self.c.literal = false;
                    if !busy {
                        self.hit(area, name, Entry(Target::Header(i, j == 1)))
                    }
                }
                self.symbol(
                    r(g.right() - 60, base + 8, 47, 46),
                    "헤더 삭제",
                    "trash",
                    "warn",
                    N("ai-remove-header", i as i64),
                )
            }
            y += extra + 6;
        }
        let status = r(x, y, w, 71);
        self.group(status);
        self.switch(
            status,
            4,
            "대화 전송",
            "기기에서 처리하지 못한 요청을 선택한 AI로 보내요.",
            "share",
        );
        let note = if engine {
            "연결 테스트와 모델 목록은 /capabilities를 확인해요. 다른 기기의 엔진은 HTTPS로 연결하세요."
        } else if ai.dirty {
            "연결 대상이 바뀌면 대화 전송이 꺼져요."
        } else if openai {
            "음성은 마이크 사용을 허용한 뒤에만 전송돼요."
        } else {
            "현재 연결은 글로 대화와 도구를 지원해요. 음성 대화는 OpenAI Realtime을 선택하세요."
        };
        self.c
            .lines(note, r(x + 1, y + 77, w - 2, 55), 15, 23, false, HINT);
        self.end_scroll();
        self.ai_footer(b, busy, true);
    }
    fn ai_footer(&mut self, b: R, busy: bool, allow_apply: bool) {
        let m = self.m;
        let x = b.x + 14;
        let fy = b.bottom() - 71;
        self.c.rect(r(b.x, fy, b.w, 1), 0, LINE);
        let width = (b.w - 39) / 2;
        self.enabled(
            r(x, fy + 10, width, 49),
            if m.waiting("ai_test") {
                "연결 중"
            } else {
                "연결 테스트"
            },
            "pulse",
            "quiet",
            Do("ai-test"),
            !busy,
        );
        self.enabled(
            r(x + width + 10, fy + 10, width, 49),
            if m.waiting("ai_apply") {
                "적용 중"
            } else {
                "변경 사항 적용"
            },
            "check",
            "primary",
            Do("ai-apply"),
            !busy && allow_apply,
        );
    }

    pub fn login_screen(&mut self, login: &Login) {
        let m = self.m;
        let b = self.sheet(670, 400);
        self.sheet_title(b, "다른 기기에서 로그인", false);
        self.c.lines(
            "휴대폰에서 아래 주소를 열고 코드를 입력하세요.",
            r(b.x + 22, b.y + 66, b.w - 44, 52),
            17,
            23,
            false,
            INK,
        );
        self.detail(r(b.x + 22, b.y + 114, b.w - 44, 72), &login.uri, "oauth");
        self.c
            .rect(r(b.x + 24, b.y + 191, b.w - 48, 66), 16, 0xe9f2ff);
        let size = (17..=33)
            .rev()
            .find(|&s| self.c.width(&login.code, s, true) < b.w - 80)
            .unwrap_or(17);
        self.c.center(
            &login.code,
            r(b.x + 36, b.y + 198, b.w - 72, 52),
            size,
            true,
            LINK,
        );
        let left = login
            .expire
            .saturating_sub(m.now)
            .div_ceil(1000)
            .to_string();
        self.c.center(
            &m.fill("{0}초 후 만료", &[&left]),
            r(b.x + 26, b.y + 261, b.w - 52, 39),
            16,
            true,
            INK,
        );
        if m.simulator {
            self.btn(
                r(b.x + 20, b.bottom() - 68, 180, 48),
                "주소 복사",
                "",
                "quiet",
                Do("copy-uri"),
            );
            self.btn(
                r(b.x + 207, b.bottom() - 68, 171, 48),
                "코드 복사",
                "",
                "quiet",
                Do("copy-code"),
            );
        }
        self.btn(
            r(b.right() - 223, b.bottom() - 68, 201, 48),
            "로그인 취소",
            "x",
            "",
            Do("oauth-cancel"),
        );
    }
}
