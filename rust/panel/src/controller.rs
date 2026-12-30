//! Route explicit UI actions to the service. All remote responses are handled asynchronously.
use crate::input::{Editor, Key as K, Lang, Target};
use crate::model::{Action, Action::*, Dialog, Field, Form, FormKind, Json, Model, Page, Reply};
use crate::settings::SECTIONS;
use serde_json::json;

impl Model {
    fn end_page(&mut self, minimise: bool) {
        if !minimise && self.page == Page::Settings {
            self.reset_ai()
        }
        if self.mic() {
            self.end_voice()
        }
        self.park_window(self.page, minimise);
        self.home(true);
        if !self.parked_alerts.is_empty() {
            self.reopen_alerts()
        }
    }

    // Explicit agent targets never back out of, minimize or change Settings.
    // Unlike manually ending a conversation, parking a named app does not
    // terminate a voice session that is delivering the request.
    pub(crate) fn park_window(&mut self, page: Page, minimise: bool) {
        if let Some(i) = page.index() {
            self.minimised[i] = minimise;
            if !minimise {
                self.expanded[i] = false;
                match page {
                    Page::Chat => {
                        self.chat_scroll_fixed = false;
                        self.chat.clear();
                        self.search = false;
                        self.scroll.remove("chat");
                    }
                    Page::Book => {
                        self.book = Default::default();
                        self.scroll.remove("book");
                    }
                    Page::Settings => {
                        self.tab = "voice";
                        self.scroll.remove("settings");
                        self.networks.clear();
                    }
                    _ => {}
                }
            }
        }
    }

    fn close_preview(&mut self) {
        if self.preview_from_settings {
            self.show(Page::Settings)
        } else {
            self.home(true)
        }
    }

    pub fn back(&mut self) {
        self.needs_redraw = true;
        if let Some(p) = &self.pending {
            let id = crate::model::coord_id(&p["id"]);
            self.vote(&id, false);
            return;
        }
        if self.alert.is_some() || self.camera {
            return;
        }
        if self.ai.login.is_some() {
            self.cancel_login();
            return;
        }
        if self.photo.take().is_some()
            || self.keyboard.take().is_some()
            || self.dialog.take().is_some()
            || self.form.take().is_some()
        {
            self.open_layer();
            return;
        }
        match self.page {
            Page::Wifi => self.show(Page::Welcome),
            Page::Api => {
                self.reset_ai();
                self.show(Page::Wifi)
            }
            Page::Starting | Page::Welcome => {}
            Page::Check | Page::Housing | Page::Preview => self.close_preview(),
            Page::Control => self.home(true),
            Page::Abilities => self.show(Page::Control),
            Page::Book if self.book.picker.take().is_some() => {}
            Page::Book if self.book.draft.take().is_some() => {}
            _ if self.mic() => self.end_voice(),
            _ if self.busy() => self.request("stop", json!({}), Reply::Silent),
            Page::Face => self.home(!self.dock()),
            _ => self.end_page(false),
        }
    }
    pub fn end_voice(&mut self) {
        self.request("voice_stop", json!({}), Reply::Silent);
        self.voice_requested = false;
        self.held = false;
        self.state["voice"] = json!(false);
        self.partial.clear();
        self.audio = json!({});
        self.needs_redraw = true;
    }
    pub fn voice(&mut self) {
        if self.mic() {
            self.end_voice();
            return;
        }
        if self.busy() || self.waiting("voice_start") {
            return;
        }
        let cfg = self.config();
        let provider = cfg["ai"].txt("provider");
        if !provider.is_empty() && provider != "openai" {
            self.info("음성 대화 준비","현재 연결은 글로 대화와 도구를 지원해요. 음성 대화는 OpenAI Realtime을 선택하세요.");
        } else if !(cfg.yes("openai") || cfg["ai"].yes("key_set")) {
            self.ask(
                "음성 대화 준비",
                "설정에서 먼저 OpenAI API 키를 입력하세요.",
                "AI 연결",
                Do("connect-ai"),
                false,
            )
        } else if !cfg.yes("share") {
            self.ask("선택한 AI로 전송할까요?","기기에서 처리하지 못한 대화 내용과 문맥을 OpenAI로 보내요. 음성 대화는 유료 API를 사용해요.",
                "전송 허용",Do("voice-share"),false)
        } else if !cfg.yes("mic") {
            self.ask("마이크 사용을 허용할까요?","음성 대화 중에는 주변 소리도 OpenAI로 전송돼요. 마이크 끄기를 누르면 입력을 멈춰요.",
                "마이크 허용",Do("voice-mic"),false)
        } else if !self.state.yes("online") {
            self.warning("네트워크 연결을 확인해 주세요.")
        } else if self.visible && self.connected {
            self.voice_requested = true;
            self.set_dock(false);
            self.request("voice_start", json!({}), Reply::Voice)
        }
    }
    pub fn face_tap(&mut self, long: bool) {
        if self.sleep_at.take().is_some() {
            self.reaction = Some(("surprised", self.now + 850));
            self.set_dock(true);
        } else if self.mic() || long {
            self.voice()
        } else if self.busy() {
            self.request("stop", json!({}), Reply::Silent)
        } else {
            let visible = !self.dock();
            if visible {
                self.reaction = Some(("happy", self.now + 850))
            }
            self.set_dock(visible);
        }
    }

    pub(crate) fn select_tab(&mut self, tab: &str) {
        self.ai.reveal_until = 0;
        if let Some(&(key, _, _, _)) = SECTIONS.iter().find(|entry| entry.0 == tab) {
            self.tab = key;
            self.scroll.remove("settings");
            self.focus = None;
            self.notice_refresh = 0;
        }
    }
    fn switch(&mut self, key: &str) {
        match key {
            "share" => self.consent(),
            "simulatedOffline" if self.simulator => self.request(
                "simulate_network",
                json!({"offline":!self.state.yes(key)}),
                Reply::Notify,
            ),
            "mic" | "camera" if !self.config().yes(key) => {
                let (title, body) = if key == "mic" {
                    ("마이크 사용 허용","음성 대화 중에는 주변 소리도 OpenAI로 전송돼요. 마이크 끄기를 누르면 입력을 멈춰요.")
                } else {
                    (
                        "카메라 사용 허용",
                        "촬영 버튼을 누르고 화면에서 직접 승인한 경우에만 사진 한 장을 찍어요.",
                    )
                };
                self.ask(title, body, "허용", S("allow", key.into()), false);
            }
            "mic" | "camera" | "reduceMotion" | "reduceTransparency" | "audio" | "alerts" => {
                self.change(key, json!(!self.config().yes(key)))
            }
            _ => {}
        }
    }
    fn consent(&mut self) {
        if self.config().yes("share") {
            self.end_voice();
            self.change("share", json!(false))
        } else if self.ai.dirty {
            self.warning("선택한 AI 설정을 먼저 적용해 주세요.");
        } else {
            let active = &self.config()["ai"];
            let engine = self.active_ai() == "openbot";
            let local = self.embedded_profile();
            let body = format!(
                "{} · {}\n{}\n\n{}",
                crate::connection::display_provider(self.active_ai()),
                if local { "Qwen3 0.6B" } else { active.txt("model") },
                if local { self.tr("이 기기에서만 실행") } else { active.txt("base_url") },
                self.tr(if local {
                    "모모가 이 기기에서 대화와 문맥을 처리해요. 외부 검색은 따로 확인해요."
                } else if engine {
                    "선택한 OpenBot 엔진에 대화와 필요한 문맥을 보내요. 기기 제어에는 기존 승인 절차가 적용돼요."
                } else {
                    "선택한 AI에 대화 요청을 보내요. 외부 서비스는 요금이 발생할 수 있어요."
                })
            );
            self.ask(
                if local {
                    "내장 AI와 대화할까요?"
                } else if engine {
                    "OpenBot으로 전송할까요?"
                } else {
                    "선택한 AI로 전송할까요?"
                },
                &body,
                if local {
                    "대화 허용"
                } else {
                    "전송 허용"
                },
                S("allow", "share".into()),
                false,
            )
        }
    }
    fn send_chat(&mut self) {
        if self.busy() || self.mic() || self.waiting("chat") || self.waiting("search") {
            return;
        }
        let text = self.chat.trim().to_owned();
        if text.is_empty() {
            self.begin_edit(Target::Chat);
            return;
        }
        if self.search && text.chars().count() > 180 {
            self.warning("직접 검색은 180자 이내로 입력해 주세요.");
            return;
        }
        self.partial.clear();
        self.chat_scroll_fixed = false;
        if self.search {
            self.request("search", json!({"query":text}), Reply::Chat(text));
        } else {
            self.request("chat", json!({"text":text}), Reply::Chat(text))
        }
    }
    fn present(&mut self, form: Form) {
        self.form_id = self.form_id.wrapping_add(1);
        self.form = Some(form);
        self.open_layer();
    }
    pub(crate) fn wifi_form(&mut self, name: &str, secure: bool) {
        let mut ssid = Field::new("네트워크 이름", "네트워크 이름", 32, Lang::Latin, false);
        ssid.value = name.into();
        let mut fields = vec![ssid];
        if secure {
            fields.push(Field::new(
                "Wi-Fi 비밀번호",
                "Wi-Fi 비밀번호",
                63,
                Lang::Latin,
                true,
            ))
        }
        self.present(Form {
            title: "Wi-Fi 연결".into(),
            kind: FormKind::Wifi,
            fields,
            submit: "연결".into(),
            note: if secure {
                "무선 네트워크 정보는 이 기기에만 저장해요."
            } else {
                "신뢰하는 공개 네트워크만 사용하세요."
            }
            .into(),
        })
    }
    fn key_form(&mut self, provider: &'static str) {
        let name = match provider {
            "exa" => "Exa",
            "tavily" => "Tavily",
            _ => "OpenAI",
        };
        let title = self.fill("{0} API 키", &[name]);
        let key = Field::new(&title, "API 키 입력", 512, Lang::Latin, true);
        self.present(Form {
            title,
            kind: FormKind::Credential(provider),
            fields: vec![key],
            submit: "키 저장".into(),
            note: "키는 기기 전용 설정에 저장해요. 지정한 서비스에만 전송해요.".into(),
        });
    }
    pub(crate) fn mcp_form(&mut self) {
        let fields = vec![
            Field::new(
                "공급자 이름",
                "공급자 이름 · 영문 소문자로 시작",
                32,
                Lang::Latin,
                false,
            ),
            Field::new("HTTPS 주소", "HTTPS 주소", 512, Lang::Latin, false),
            Field::new(
                "허용할 검색 도구",
                "허용할 검색 도구 이름을 쉼표로 구분",
                300,
                Lang::Latin,
                false,
            ),
            Field::new(
                "검색어 필드",
                "검색어 필드 (선택 · 기본 자동 탐색)",
                80,
                Lang::Latin,
                false,
            ),
        ];
        self.present(Form {
            kind: FormKind::Server,
            title: "MCP 서버 등록".into(),
            fields,
            submit: "등록".into(),
            note: "신뢰하는 서버만 등록하세요. 주소에 키를 넣지 마세요.".into(),
        });
    }
    fn submit_form(&mut self) {
        let Some(form) = &self.form else { return };
        let input = |n: usize| {
            form.fields
                .get(n)
                .map(|v| v.value.as_str())
                .unwrap_or_default()
        };
        let (action, args) = match form.kind {
            FormKind::Credential(provider) => {
                let key = input(0).trim();
                if key.is_empty() {
                    self.warning("API 키를 입력해 주세요.");
                    return;
                }
                ("key", json!({"provider":provider,"value":key}))
            }
            FormKind::Wifi => {
                if input(0).is_empty() {
                    self.warning("네트워크 이름을 입력해 주세요.");
                    return;
                }
                if form.fields.len() == 2 && input(1).is_empty() {
                    self.warning("네트워크 비밀번호를 입력해 주세요.");
                    return;
                }
                ("wifi", json!({"ssid":input(0),"password":input(1)}))
            }
            FormKind::Server => {
                let tools = input(2)
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>();
                if input(0).trim().is_empty() || input(1).trim().is_empty() || tools.is_empty() {
                    self.warning("이름과 주소, 허용할 도구를 입력해 주세요.");
                    return;
                }
                let mut data = json!({"name":input(0).trim(),"url":input(1).trim(),"tools":tools});
                if !input(3).trim().is_empty() {
                    data["field"] = json!(input(3).trim())
                }
                ("mcp_add", data)
            }
        };
        self.request(action, args, Reply::Form(self.form_id));
        if let Some(f) = &mut self.form {
            for item in &mut f.fields {
                if item.secret {
                    item.value.clear()
                }
            }
        }
    }
    pub fn begin_edit(&mut self, target: Target) {
        use Target::*;
        let mut editor = match target {
            Capability => Editor::new(
                target,
                "기능 검색",
                &self.capability_query,
                90,
                Lang::Korean,
                false,
            ),
            Ai(_) | Header(_, _) => match self.ai_edit(target) {
                Some(edit) => edit,
                None => return,
            },
            Chat => Editor::new(
                target,
                "메시지",
                &self.chat,
                if self.search { 180 } else { 1800 },
                Lang::Korean,
                false,
            ),
            Form(n) => {
                let Some(field) = self.form.as_ref().and_then(|f| f.fields.get(n)) else {
                    return;
                };
                Editor::new(
                    target,
                    &field.title,
                    &field.value,
                    field.limit,
                    field.language,
                    field.secret,
                )
            }
            Filter => Editor::new(
                target,
                "수첩 검색",
                &self.book.query,
                240,
                Lang::Korean,
                false,
            ),
            Title => {
                let Some(draft) = &self.book.draft else {
                    return;
                };
                Editor::new(target, "수첩 내용", &draft.title, 240, Lang::Korean, false)
            }
            Duration | Lead => Editor::new(
                target,
                if target == Duration {
                    "타이머 길이 · 초"
                } else {
                    "미리 알림 · 분"
                },
                "",
                6,
                Lang::Latin,
                false,
            ),
        };
        if editor.lang == Lang::Korean {
            editor.lang = self.locale().language_input()
        }
        if editor.secret && self.mic() {
            self.end_voice();
        }
        self.keyboard = Some(editor);
        self.open_layer();
    }
    pub fn key(&mut self, key: K) {
        self.needs_redraw = true;
        if self.offscreen && matches!(key, K::Copy | K::Paste) {
            return;
        }
        let Some(edit) = &mut self.keyboard else {
            return;
        };
        match key {
            K::Paste => {
                if let Some(text) = crate::platform::clipboard_read() {
                    self.enter_text(&text)
                }
            }
            K::Copy => {
                if let Some(text) = edit.copied() {
                    crate::platform::clipboard_write(&text);
                }
            }
            K::Done => {
                if !edit.phonetic.letters.is_empty() {
                    if !edit.perform(K::Candidate(edit.phonetic.page * 7)) {
                        self.warning("입력값을 확인해 주세요.");
                        return;
                    }
                    if !edit.phonetic.letters.is_empty() {
                        return;
                    }
                }
                let edit = self.keyboard.take().unwrap();
                match edit.target {
                    Target::Capability => self.change_capability_query(edit.value),
                    Target::Ai(_) | Target::Header(_, _) => {
                        self.write_ai_field(edit.target, edit.value)
                    }
                    Target::Chat => self.chat = edit.value,
                    Target::Filter => {
                        self.book.query = edit.value.trim().into();
                        self.scroll.remove("book");
                    }
                    Target::Title => {
                        if let Some(d) = &mut self.book.draft {
                            d.title = edit.value
                        }
                    }
                    Target::Form(n) => {
                        if let Some(field) = self.form.as_mut().and_then(|f| f.fields.get_mut(n)) {
                            field.value = edit.value
                        }
                    }
                    Target::Duration | Target::Lead => {
                        if !self.set_duration(&edit.value, edit.target == Target::Lead) {
                            self.keyboard = Some(edit);
                            return;
                        }
                    }
                }
                self.focus = None;
            }
            _ => {
                if !edit.perform(key) {
                    self.warning("입력 가능한 글자 수를 확인해 주세요.")
                }
            }
        }
    }
    pub fn enter_text(&mut self, value: &str) {
        if self.pending.is_some() || self.alert.is_some() || self.camera || self.photo.is_some() {
            return;
        }
        if self.keyboard.is_none() && !self.has_layer() {
            if self.page == Page::Chat {
                self.begin_edit(Target::Chat)
            } else if self.page == Page::Book
                && self.book.draft.is_some()
                && self.book.picker.is_none()
            {
                self.begin_edit(Target::Title)
            }
        }
        if let Some(edit) = &mut self.keyboard {
            if !edit.insert(value) {
                self.warning("입력 형식과 길이를 확인해 주세요.")
            }
            self.needs_redraw = true;
        }
    }
    pub fn dispatch(&mut self, act: Action) {
        self.needs_redraw = true;
        if self.pending.is_some() && !matches!(act, Vote(..) | Do("back")) {
            return;
        }
        if self.alert.is_some()
            && self.pending.is_none()
            && !matches!(act, S("ack" | "ask-alert", _) | Do("back"))
        {
            return;
        }
        if self.ai.login.is_some()
            && self.pending.is_none()
            && self.alert.is_none()
            && !matches!(act, Do("back" | "copy-code" | "copy-uri" | "oauth-cancel"))
        {
            return;
        }
        match act {
            Do("control-center") => self.show(Page::Control),
            Do("abilities") => self.show(Page::Abilities),
            Do("abilities-clear") => self.change_capability_query(String::new()),
            N("cap-group", n) if (0..6).contains(&n) => {
                self.capability_group = n as usize;
                self.scroll.remove("apps-search");
            }
            S("cap-open", key) => self.capability_action(&key, true),
            S("cap-draft", key) => self.capability_action(&key, false),
            S("control-tab", name) => {
                self.expanded[2] = false;
                self.select_tab(&name);
                self.show(Page::Settings)
            }
            S("draft", text) => {
                if !self.open_command_draft(&text) {
                    self.warning("다른 대화 초안이 있어요. 먼저 확인해 주세요.")
                }
            }
            S("capability", key) => self.show_capability(&key),
            Do(key)
                if key.starts_with("ai-")
                    || matches!(key, "copy-code" | "copy-uri" | "oauth-cancel") =>
            {
                self.ai_click(key)
            }
            S(key, value) if key.starts_with("ai-") => self.ai_select(key, &value),
            N("ai-remove-header", n)
                if !self.connection_busy() && n >= 0 && (n as usize) < self.ai.headers.len() =>
            {
                self.ai.headers.remove(n as usize);
                self.ai.changed();
            }
            Do("language") => {
                let choices = crate::locale::LANGUAGES
                    .iter()
                    .map(|(key, name)| (key.to_string(), name.to_string()))
                    .collect();
                self.choose("표시 언어", "set-language", choices, self.locale().tag());
            }
            S("set-language", tag) => {
                self.dialog = None;
                self.focus = None;
                self.change("language", json!(tag));
            }
            Do("back") => self.back(),
            Do("close") => self.end_page(false),
            Do("minimise") => self.end_page(true),
            Do("expand") => {
                if let Some(i) = self.page.index() {
                    self.expanded[i] = !self.expanded[i];
                    self.focus = None
                }
            }
            Do("greet") => self.reaction = Some(("happy", self.now + 900)),
            Do("start") => {
                self.show(Page::Wifi);
                self.request("wifi_scan", json!({}), Reply::WifiScan)
            }
            Do("next") => self.show(Page::Api),
            Do("offline") => {
                if self.ai.dirty {
                    self.ask(
                        "변경 사항을 버릴까요?",
                        "변경 사항은 아직 적용되지 않았어요.",
                        "계속하기",
                        Do("skip-edits"),
                        true,
                    )
                } else {
                    self.request("setup", json!({}), Reply::Setup)
                }
            }
            Do("skip-edits") => {
                self.reset_ai();
                self.request("setup", json!({}), Reply::Setup)
            }
            Do("face") => self.face_tap(false),
            Do("sleep") => {
                if self.mic() {
                    self.end_voice()
                }
                self.home(false);
                self.sleep_at = Some(self.now)
            }
            Do("voice") => self.voice(),
            Do("start-permitted-voice") => {
                if self.voice_ready() {
                    self.voice()
                } else {
                    self.warning("설정에서 음성 대화 권한을 확인해 주세요.")
                }
            }
            Do("voice-stop") => self.end_voice(),
            Do("voice-share") | Do("voice-mic") => {
                let key = if act == Do("voice-share") {
                    "share"
                } else {
                    "mic"
                };
                self.request(
                    "settings",
                    json!({"values":{(key):true}}),
                    Reply::VoicePrivacy(key),
                )
            }
            Do("stop") => {
                self.stop_navigation();
                self.partial.clear();
                self.request("stop", json!({}), Reply::Silent)
            }
            Do("settings") => self.show(Page::Settings),
            Do("connect-ai") => {
                self.select_tab("voice");
                self.show(Page::Settings)
            }
            Do("health") => {
                self.select_tab("health");
                self.show(Page::Settings)
            }
            Do("book") => self.show(Page::Book),
            Do("chat") => {
                self.chat_scroll_fixed = false;
                self.show(Page::Chat);
                self.scroll.entry("chat").or_insert(i32::MAX / 2);
            }
            Do("send") => self.send_chat(),
            Do("search-mode") => self.search = !self.search,
            Do("clear") => self.request("clear", json!({}), Reply::Notify),
            S("suggest", v) => self.chat = self.tr(&v).to_owned(),
            Source(i, j) => self.show_source(i, j),
            Do("copy-source") => {
                if let Some(Dialog::Info {
                    copy: Some(url), ..
                }) = &self.dialog
                {
                    if self.simulator && !self.offscreen && crate::platform::clipboard_write(url) {
                        self.success("원문 주소를 복사했어요.")
                    } else {
                        self.warning("주소를 복사하지 못했어요.")
                    }
                }
            }
            Do("scan") => self.request("wifi_scan", json!({}), Reply::WifiScan),
            Do("manual-wifi") => self.wifi_form("", true),
            S("network", ssid) => {
                if let Some(net) = self.networks.iter().find(|n| n.txt("ssid") == ssid) {
                    self.wifi_form(&ssid, net.yes("secure"))
                }
            }
            Do("openai-key") => self.key_form("openai"),
            Do("tavily-key") => self.key_form("tavily"),
            Do("exa-key") => self.key_form("exa"),
            S("key-clear", provider) => self.request(
                "key",
                json!({"provider":provider,"value":""}),
                Reply::Notify,
            ),
            Do("consent") => self.consent(),
            Do("test-api") => self.request("test_api", json!({}), Reply::Notify),
            Do("server") => self.mcp_form(),
            S("remove-server", name) => {
                self.request("mcp_remove", json!({"name":name}), Reply::Notify)
            }
            Do("form-submit") => self.submit_form(),
            Do("provider") => {
                let mut entries = crate::settings::PROVIDERS
                    .iter()
                    .map(|(k, t)| (k.to_string(), t.to_string()))
                    .collect::<Vec<_>>();
                for v in self.config().list("servers") {
                    entries.push((v.txt("name").into(), v.txt("name").into()))
                }
                let selected = self.config().txt("provider").to_owned();
                self.choose("검색 공급자", "set-provider", entries, &selected)
            }
            S("set-provider", key) => {
                self.dialog = None;
                self.change("provider", json!(key))
            }
            Do("try-search") => {
                self.search = true;
                self.chat = self.fill(
                    "{0} 성남 날씨 예보",
                    &[&(self.time.date_naive() + chrono::Duration::days(1)).to_string()],
                );
                self.show(Page::Chat);
            }
            Do("discovery") => self.request("discover", json!({}), Reply::Discovery),
            Do("photo") => self.request("photo", json!({}), Reply::Notify),
            Do("hide-photo") => {
                self.photo = None;
                self.expect_photo = false
            }
            Do("displayAspect") => {
                let options = self.display_options("displayAspect");
                if options.len() > 1 {
                    let current = self.display_choice("displayMode").to_owned();
                    self.choose("화면 비율", "displayAspect", options, &current);
                }
            }
            S("displayAspect", mode) => {
                self.dialog = None;
                // Check the displayed size again, even if the new monitor
                // happens to support another mode of the same aspect ratio.
                if self
                    .display_options("displayAspect")
                    .iter()
                    .any(|(id, _)| id == &mode)
                {
                    if self.display_choice("displayMode") != mode || self.window_display() {
                        self.change("displayMode", json!(mode));
                    }
                } else {
                    self.warning("현재 화면에서 지원하는 해상도를 선택해 주세요.");
                }
            }
            Do(key @ ("displayMode" | "displayOutput")) => {
                let choices = self.display_options(key);
                if !choices.is_empty() {
                    let title = if key == "displayOutput" {
                        "화면 출력"
                    } else if self.window_display() {
                        "창 크기"
                    } else {
                        "화면 해상도"
                    };
                    let current = self.display_choice(key).to_owned();
                    self.choose(title, key, choices, &current)
                }
            }
            S(key @ ("displayMode" | "displayOutput"), id) => {
                self.dialog = None;
                // A plug/unplug event may have arrived while the picker was open.
                if !self.display_options(key).iter().any(|(v, _)| v == &id) {
                    self.warning(if key == "displayOutput" {
                        "연결된 화면을 선택하거나 자동을 사용하세요."
                    } else {
                        "현재 화면에서 지원하는 해상도를 선택해 주세요."
                    })
                } else if self.display_choice(key) != id || self.window_display() {
                    self.change(key, json!(id))
                }
            }
            Do("rotate") if !self.external_monitor() => {
                let current = self.config().num("rotation").to_string();
                self.choose(
                    "화면 회전",
                    "rotation",
                    vec![("90".into(), "90°".into()), ("270".into(), "270°".into())],
                    &current,
                )
            }
            S("rotation", r) => {
                self.dialog = None;
                if matches!(r.as_str(), "90" | "270") {
                    self.change("rotation", json!(if r == "270" { 270 } else { 90 }))
                }
            }
            Do("calibrate") => {
                self.touches.clear();
                self.show(Page::Check)
            }
            Do("end-preview") => self.close_preview(),
            Do("housing") if self.simulator => {
                self.preview = 0;
                self.show(Page::Housing)
            }
            Do("moods") => {
                let choices = crate::art::MOODS
                    .iter()
                    .enumerate()
                    .map(|(i, (_, v))| (i.to_string(), v.to_string()))
                    .collect();
                self.choose("표정 미리 보기", "preview", choices, "")
            }
            S("preview", which) => {
                self.dialog = None;
                self.preview = which.parse::<usize>().unwrap_or(0).min(13);
                self.show(Page::Preview)
            }
            N("mood", idx) => self.preview = idx.clamp(0, 13) as usize,
            Do("touch") if self.simulator => {
                self.home(false);
                self.request("touch", json!({}), Reply::Silent)
            }
            S("tab", name) => self.select_tab(&name),
            S("toggle", key) => self.switch(&key),
            S("allow", key) if matches!(key.as_str(), "mic" | "share" | "camera") => {
                self.change(&key, json!(true))
            }
            Do("poweroff" | "reboot") => {
                let mode = if act == Do("poweroff") {
                    "poweroff"
                } else {
                    "reboot"
                };
                self.request("power", json!({"mode":mode}), Reply::Notify)
            }
            Do("backup") => self.request("backup", json!({}), Reply::Backup),
            Do("restore") => {
                if self.simulator && !self.offscreen {
                    match crate::platform::load_backup() {
                        Ok(Some(backup)) => {
                            self.request("restore", json!({"backup":backup}), Reply::Notify)
                        }
                        Err(err) => self.warning(err),
                        _ => {}
                    }
                } else {
                    self.request("restore", json!({}), Reply::Notify)
                }
            }
            Do("accept") if self.now.saturating_sub(self.dialog_opened) >= 230 => {
                if let Some(Dialog::Confirm { act, .. }) = self.dialog.take() {
                    self.dispatch(act)
                }
            }
            Vote(id, allow) => self.vote(&id, allow),
            S("ask-alert", id) => self.park_alerts(&id),
            Do("return-alert") if !self.parked_alerts.is_empty() => self.reopen_alerts(),
            S("ack", id) if self.now.saturating_sub(self.alert_at) >= 350 => {
                if let Some(item) = &self.alert {
                    if id == crate::model::coord_id(&item["id"]) {
                        self.request("ack", json!({"id":item["id"]}), Reply::Ack(id))
                    }
                }
            }
            Entry(target) => self.begin_edit(target),
            Key(key) => self.key(key),
            _ => self.notebook_action(act),
        }
    }
}
