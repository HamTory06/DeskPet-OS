//! Request/reply correlation, alert delivery and timing are shared by both platform backends.
use crate::model::*;
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::Cursor;
use tiny_skia::Pixmap;

fn photo(text: &str) -> Option<Pixmap> {
    if text.len() > 2_100_000 {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text)
        .ok()?;
    if bytes.len() > 1_500_000 {
        return None;
    }
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    decoder.set_max_decoding_buffer_size(8 << 20);
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    let w = info.width as u32;
    let h = info.height as u32;
    if w == 0 || h == 0 || w > 1920 || h > 1200 {
        return None;
    }
    let data = decoder.decode().ok()?;
    let mut image = Pixmap::new(w, h)?;
    let n = (w * h) as usize;
    if data.len() == n * 3 {
        for (pixel, incoming) in image
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(data.as_chunks::<3>().0)
        {
            pixel.copy_from_slice(&[incoming[0], incoming[1], incoming[2], 255])
        }
    } else if data.len() == n {
        for (pixel, &v) in image
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(data.iter())
        {
            pixel.copy_from_slice(&[v, v, v, 255])
        }
    } else {
        return None;
    }
    Some(image)
}

fn tail(text: &str, max: usize) -> String {
    let n = text.chars().count();
    text.chars().skip(n.saturating_sub(max)).collect()
}

impl Model {
    pub fn receive(&mut self, mut msg: Value) {
        self.needs_redraw = true;
        let kind = msg.txt("type");
        match kind {
            "navigate" => self.navigate(msg),
            "state" => {
                let Some(state) = msg.get_mut("state").map(Value::take) else {
                    return;
                };
                if !state["config"].is_object() {
                    self.warning("설정 정보를 읽을 수 없어요.");
                    return;
                }
                let first = self.page == Page::Starting;
                let refresh = self.state["history"] != state["history"];
                self.connected = true;
                self.state = state;
                self.ai.sync(&self.state["config"]);
                if first {
                    if self.state.yes("setup") {
                        self.home(self.simulator)
                    } else {
                        self.show(Page::Welcome)
                    }
                } else if self.state.yes("setup")
                    && matches!(self.page, Page::Welcome | Page::Api | Page::Wifi)
                {
                    self.home(true);
                }
                if refresh && !self.chat_scroll_fixed {
                    self.scroll.insert("chat", i32::MAX / 2);
                }
                let permission = self.config();
                if self.mic()
                    && !(permission.yes("mic")
                        && permission.yes("share")
                        && permission.yes("openai"))
                {
                    self.end_voice();
                }
                let notice = self.state.txt("warning").to_owned();
                if !notice.is_empty() && notice != self.warning {
                    self.warning = notice.clone();
                    self.info("기기 상태 확인", notice);
                }
                self.camera = self.state.yes("cameraActive") && self.visible;
                self.set_pending(self.state["pending"].clone());
                self.sync_alerts();
            }
            "reply" => {
                let Some(id) = msg["id"].as_u64() else { return };
                if let Some(op) = self.pending_ops.remove(&id) {
                    self.reply(op, msg["result"].take());
                }
            }
            "refresh" => self.op("state"),
            "phase" => self.state["phase"] = msg["phase"].clone(),
            "voice" => {
                self.state["voice"] = msg["active"].clone();
                self.voice_requested = false;
                if !msg.yes("active") {
                    self.held = false
                }
            }
            "input_hold" => self.held = msg.yes("active"),
            "device_audio" => {
                let was_active = self.audio.yes("active") || self.audio.yes("playing");
                self.audio = msg;
                if self.audio.yes("active") {
                    self.voice_requested = false
                }
                if !self.visible && self.audio.yes("active") && !was_active {
                    self.end_voice()
                }
            }
            "transcript" => self.partial = tail(msg.txt("text"), 1500),
            "text" => {
                self.partial.push_str(msg.txt("text"));
                self.partial = tail(&self.partial, 3500);
            }
            "interrupt" => {
                self.stop_navigation();
                self.partial.clear()
            }
            "done" => {
                self.partial.clear();
                if !self.state.yes("voice") {
                    self.state["busy"] = json!(false)
                }
                self.op("state");
            }
            "confirm" => self.set_pending(msg["pending"].clone()),
            "alert" => {
                if msg["alert"].is_object() {
                    let item = msg["alert"].clone();
                    let id = coord_id(&item["id"]);
                    if !self
                        .state
                        .list("alerts")
                        .iter()
                        .any(|v| coord_id(&v["id"]) == id)
                    {
                        if !self.state["alerts"].is_array() {
                            self.state["alerts"] = json!([])
                        }
                        self.state["alerts"].as_array_mut().unwrap().push(item);
                    }
                    self.sync_alerts();
                }
            }
            "camera" => self.camera = msg.yes("active") && self.visible,
            "photo" => {
                self.camera = false;
                if self.expect_photo && self.visible && self.config().yes("camera") {
                    if let Some(value) = photo(msg.txt("jpeg")) {
                        self.photo = Some(Photograph {
                            value,
                            until: self.now + 30_000,
                        });
                        self.open_layer();
                    } else {
                        self.warning("사진을 표시할 수 없어요.")
                    }
                }
                self.expect_photo = false;
            }
            "touch" => {
                if self.has_layer() || !self.visible || !self.state.yes("setup") {
                    return;
                }
                if self.page != Page::Face || self.sleep_at.is_some() {
                    self.home(true)
                } else if self.mic() {
                    self.end_voice()
                } else {
                    self.voice()
                }
            }
            "error" => {
                self.stop_navigation();
                self.camera = false;
                self.expect_photo = false;
                if self.mic() {
                    self.end_voice()
                }
                self.partial.clear();
                self.reaction = Some(("error", self.now + 4000));
                self.warning(if msg.txt("message").is_empty() {
                    "작업을 마치지 못했어요."
                } else {
                    msg.txt("message")
                });
            }
            "disconnect" | "disconnected" => {
                self.stop_navigation();
                self.connected = false;
                self.parked_alerts.clear();
                self.sent_ready = false;
                self.ai.login = None;
                self.ai.reveal_until = 0;
                self.end_voice();
                self.state["busy"] = json!(false);
                self.state["phase"] = json!("offline");
                self.photo = None;
                self.camera = false;
                self.expect_photo = false;
                self.set_pending(Value::Null);
                self.pending_ops.clear();
                self.pointer = None;
            }
            _ => {}
        }
    }
    fn set_pending(&mut self, request: Value) {
        let id = coord_id(&request["id"]);
        if !id.is_empty() && self.decisions.contains(&id) {
            return;
        }
        if self
            .pending
            .as_ref()
            .map(|p| coord_id(&p["id"]))
            .unwrap_or_default()
            == id
        {
            return;
        }
        if !id.is_empty() {
            self.copy_approval = None;
        }
        self.pending = if id.is_empty() { None } else { Some(request) };
        self.ai.reveal_until = 0;
        self.pending_at = self.now;
        self.pointer = None;
        self.sliding = None;
        self.focus = None;
        self.toast = None;
        self.scroll.remove("approval");
    }
    pub(crate) fn can_ask_about_alert(&self) -> bool {
        self.can_leave_view()
            && self.pending.is_none()
            && self.photo.is_none()
            && !self.waiting("confirm")
            && !self.waiting("ack")
            && self.now.saturating_sub(self.alert_at) >= 350
    }

    // This is only a temporary view change. Do not acknowledge anything,
    // fill in any request or send personal reminder contents to a model.
    pub(crate) fn park_alerts(&mut self, id: &str) {
        if !self.can_ask_about_alert()
            || id.is_empty()
            || self.alert.as_ref().is_none_or(|a| coord_id(&a["id"]) != id)
        {
            return;
        }
        let ids: std::collections::HashSet<_> = self
            .state
            .list("alerts")
            .iter()
            .map(|row| coord_id(&row["id"]))
            .collect();
        if !ids.contains(id) {
            return;
        }
        self.parked_alerts = ids;
        self.alert = None;
        self.search = false;
        self.chat_scroll_fixed = false;
        self.scroll.insert("chat", i32::MAX / 2);
        self.show(Page::Chat);
    }

    pub(crate) fn reopen_alerts(&mut self) {
        self.parked_alerts.clear();
        self.sync_alerts();
        self.needs_redraw = true;
    }

    fn sync_alerts(&mut self) {
        if self.pending.is_some() || !self.visible || !self.state.yes("setup") {
            return;
        }
        let alerts = self.state.list("alerts");
        let next = if self.parked_alerts.is_empty() {
            alerts.first()
        } else {
            let remaining: std::collections::HashSet<_> =
                alerts.iter().map(|a| coord_id(&a["id"])).collect();
            self.parked_alerts.retain(|id| remaining.contains(id));
            alerts
                .iter()
                .find(|a| !self.parked_alerts.contains(&coord_id(&a["id"])))
        }
        .cloned();
        if let Some(alert) = next {
            let id = coord_id(&alert["id"]);
            if self
                .alert
                .as_ref()
                .is_some_and(|v| coord_id(&v["id"]) == id)
            {
                return;
            }
            if self.mic() {
                self.end_voice()
            }
            self.alert = Some(alert);
            self.alert_at = self.now;
            self.scroll.remove("alert");
            self.pointer = None;
            self.sliding = None;
            self.focus = None;
            if !self.bell_ids.contains(&id) && self.config().yes("alerts") {
                if self.bell_ids.len() >= 128 {
                    self.bell_ids.pop_front();
                }
                self.bell_ids.push_back(id);
                self.op("bell");
            }
        } else {
            self.alert = None
        }
    }
    pub fn vote(&mut self, id: &str, allow: bool) {
        let Some(p) = &self.pending else { return };
        if coord_id(&p["id"]) != id
            || self.waiting("confirm")
            || self.decisions.iter().any(|s| s == id)
        {
            return;
        }
        if allow
            && (self.now.saturating_sub(self.pending_at) < 360
                || (p.num("expires") > 0 && p.num("expires") <= self.time.timestamp()))
        {
            return;
        }
        self.expect_photo = allow && p.txt("kind") == "photo";
        let url = p.txt("url");
        self.copy_approval = (allow
            && self.simulator
            && !self.offscreen
            && self.visible
            && p.txt("kind") == "copy_source"
            && !url.is_empty()
            && url.len() <= 4096
            && p.txt("detail").lines().last() == Some(url))
        .then(|| CopyApproval {
            id: id.into(),
            url: url.into(),
            until: self.now.saturating_add(8500),
            confirmed: false,
        });
        let delete_id = if allow && p.txt("kind") == "delete" {
            self.book.draft.as_ref().and_then(|d| d.id.map(|v| v.0))
        } else {
            None
        };
        self.request(
            "confirm",
            json!({"id":p["id"],"allow":allow}),
            Reply::Confirm {
                id: id.into(),
                delete_id,
                allow,
            },
        );
    }
    fn reply(&mut self, op: InFlight, res: Value) {
        if !res.yes("ok") {
            if op.action == "ai_oauth_poll" {
                self.cancel_login()
            }
            if op.action == "voice_start" {
                self.voice_requested = false
            }
            if op.action == "confirm" {
                self.copy_approval = None;
                self.expect_photo = false;
                self.camera = false;
                self.op("state")
            }
            if op.action == "wifi_scan" {
                self.wifi_info = "목록을 불러오지 못했어요. 직접 입력할 수 있어요.".into()
            }
            let text = self.ai.guarded_message(res.txt("message"));
            self.warning(if text.is_empty() {
                "처리 결과를 확인할 수 없어요."
            } else {
                text
            });
            return;
        }
        let has_pending = res["pending"].is_object();
        if has_pending {
            self.set_pending(res["pending"].clone())
        }
        let message = self.ai.guarded_message(res.txt("message"));
        match op.feedback {
            Reply::Ai(name, stamp) => self.ai_reply(name, stamp, &res),
            Reply::Silent => {}
            Reply::Notify => {
                if !message.is_empty() {
                    self.success(message)
                }
            }
            Reply::Setup => {
                self.state["setup"] = json!(true);
                self.home(true);
            }
            Reply::WifiScan => {
                self.networks = res.list("networks").iter().take(40).cloned().collect();
                self.wifi_info = if self.networks.is_empty() {
                    "네트워크 이름을 직접 입력해 주세요.".into()
                } else {
                    self.fill("네트워크 {0}개", &[&self.networks.len().to_string()])
                };
            }
            Reply::Form(id) => {
                if self.form_id == id {
                    self.form = None;
                    self.keyboard = None
                }
                if !has_pending && !message.is_empty() {
                    self.success(message)
                }
            }
            Reply::Discovery => {
                let mut list = Vec::new();
                for tool in res.list("tools") {
                    let fields = tool["inputSchema"]["properties"]
                        .as_object()
                        .map(|p| p.keys().cloned().collect::<Vec<_>>().join(", "))
                        .unwrap_or_default();
                    list.push(self.fill(
                        "{0} · {1}\n입력 항목 · {2}",
                        &[tool.txt("provider"), tool.txt("name"), &fields],
                    ));
                }
                let detail = if list.is_empty() {
                    if message.is_empty() {
                        "도구를 찾지 못했어요.".into()
                    } else {
                        message.into()
                    }
                } else {
                    self.fill(
                        "도구 목록을 확인했어요. 검색은 따로 시험해 주세요.\n\n{0}",
                        &[&list.join("\n\n")],
                    )
                };
                if self.page == Page::Settings && self.tab == "search" && !self.has_layer() {
                    self.info("MCP 도구 확인", detail)
                }
            }
            Reply::Settings(values) => {
                if let Some(map) = values.as_object() {
                    for (k, v) in map {
                        self.state["config"][k] = v.clone()
                    }
                }
                if !self.window_display()
                    && (values.get("rotation").is_some() || values.get("displayMode").is_some())
                {
                    self.success("잠시 후 화면 설정이 적용돼요.")
                } else if !message.is_empty() && message != "설정을 저장했어요." {
                    self.success(message)
                }
            }
            Reply::Chat(text) => {
                if self.chat.trim() == text {
                    self.chat.clear()
                }
                if !self.chat_scroll_fixed {
                    self.scroll.insert("chat", i32::MAX / 2);
                }
            }
            Reply::Planner { close_editor } => {
                if has_pending {
                    return;
                }
                if close_editor {
                    if res["item"].is_object() {
                        self.book_saved(&res["item"]);
                        self.success("수첩에 저장했어요.");
                    } else {
                        self.warning("저장된 항목을 확인할 수 없어요.")
                    }
                } else if !message.is_empty() {
                    self.success(message)
                }
            }
            Reply::Confirm {
                id,
                delete_id,
                allow,
            } => {
                if let Some(approval) = &mut self.copy_approval {
                    approval.confirmed = allow && approval.id == id && self.visible && !has_pending;
                }
                if self.ai.consent.as_ref().is_some_and(|v| v.0 == id) {
                    let (_, kind, stamp) = self.ai.consent.take().unwrap();
                    if allow {
                        self.ai_reply(kind, stamp, &res)
                    }
                }
                if self.decisions.len() >= 128 {
                    self.decisions.pop_front();
                }
                self.decisions.push_back(id.clone());
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| coord_id(&p["id"]) == id)
                {
                    self.set_pending(Value::Null)
                }
                if let Some(deleted) = delete_id {
                    if self
                        .book
                        .draft
                        .as_ref()
                        .and_then(|d| d.id)
                        .is_some_and(|i| i.0 == deleted)
                    {
                        self.book.draft = None;
                    }
                }
                if !message.is_empty() {
                    self.success(message)
                }
                self.sync_alerts();
            }
            Reply::Ack(id) => {
                if let Some(alerts) = self.state["alerts"].as_array_mut() {
                    alerts.retain(|v| coord_id(&v["id"]) != id)
                }
                self.sync_alerts();
            }
            Reply::Backup => {
                if self.simulator && !self.offscreen {
                    match crate::platform::save_backup(&res["backup"]) {
                        Ok(true) => self.success("설정을 백업했어요."),
                        Ok(false) => {}
                        Err(s) => self.warning(s),
                    }
                } else {
                    self.success("이 기기에 화면과 소리 설정을 백업했어요.")
                }
            }
            Reply::Voice => {
                self.voice_requested = false;
            }
            Reply::VoicePrivacy(key) => {
                self.state["config"][key] = json!(true);
                if self.visible && !self.has_layer() {
                    self.voice()
                }
            }
        }
    }
    pub fn set_visible(&mut self, value: bool) {
        if !value {
            self.stop_navigation();
            self.ai.reveal_until = 0;
            self.end_voice();
            self.photo = None;
            self.camera = false;
            self.expect_photo = false;
            self.pointer = None;
            self.sliding = None;
        } else if !self.visible {
            self.op("state");
            self.sync_alerts();
        }
        self.visible = value;
        self.needs_redraw = true;
    }

    pub fn tick(&mut self, now: u64) {
        self.now = now;
        if self
            .copy_approval
            .as_ref()
            .is_some_and(|grant| now >= grant.until)
        {
            self.copy_approval = None;
        }
        self.resume_navigation();
        self.login_tick();
        if now / 1000 != self.last_tick / 1000 {
            self.time = kst();
            if self.pending.is_some()
                || self.photo.is_some()
                || self.dock()
                || self.page == Page::Book
                || self.reaction.is_some()
            {
                self.needs_redraw = true
            }
            if self.reaction.as_ref().is_some_and(|p| p.1 <= now) {
                self.reaction = None
            }
            if self.page == Page::Settings
                && self.tab == "health"
                && self.connected
                && self.now >= self.notice_refresh
            {
                self.op("state");
                self.notice_refresh = self.now + 5000;
            }
            let timed: Vec<_> = self
                .pending_ops
                .iter()
                .filter_map(|(id, p)| (p.expires < now).then_some(*id))
                .collect();
            if !timed.is_empty() {
                for id in timed {
                    self.pending_ops.remove(&id);
                }
                self.voice_requested = false;
                self.warning("처리 결과를 다시 확인해 주세요.");
                self.op("state");
            }
        }
        if self.photo.as_ref().is_some_and(|p| p.until <= now) {
            self.photo = None;
            self.needs_redraw = true
        }
        if self.toast.as_ref().is_some_and(|p| p.until <= now) {
            self.toast = None;
            self.needs_redraw = true
        }
        if self.dock_until > 0 && now >= self.dock_until {
            self.dock_closed = Some(now);
            self.dock_until = 0;
            self.needs_redraw = true;
        }
        if self.dock_closed.is_some_and(|t| t + 151 <= now) {
            self.dock_closed = None;
            self.needs_redraw = true
        }
        for (enabled, ts, ms) in [
            (self.pending.is_some(), self.pending_at, 360),
            (self.alert.is_some(), self.alert_at, 350),
            (self.dialog.is_some(), self.dialog_opened, 230),
        ] {
            if enabled && self.last_tick < ts + ms && now >= ts + ms {
                self.needs_redraw = true
            }
        }
        if self
            .last_release
            .as_ref()
            .is_some_and(|(_, ts)| now >= *ts + 100)
        {
            self.last_release = None;
            self.needs_redraw = true;
        }
        self.last_tick = now;
        if !self.visible {
            return;
        }
        let animation = !self.reduce()
            && (self.last_release.is_some()
                || self.dock_closed.is_some()
                || (self.dock() && self.page == Page::Face && now < self.dock_at + 220)
                || (self.page.index().is_some() && now < self.entry_at + 217)
                || (self.has_layer() && self.keyboard.is_none() && now < self.layer_at + 267));
        let animated = matches!(
            self.page,
            Page::Face | Page::Welcome | Page::Housing | Page::Preview | Page::Starting
        );
        let still = self.reduce();
        let dt = now.saturating_sub(self.last_paint);
        if animation && dt >= 16 || animated && dt >= self.motion.interval(now, still) {
            self.needs_redraw = true
        }
    }
    pub fn animate(&mut self) {
        let mood = self.current_mood().to_owned();
        let mut level = if mood == "listening" {
            self.audio.amount("input_level")
        } else {
            self.audio.amount("output_level")
        } as f32;
        if matches!(self.page, Page::Housing | Page::Preview) {
            level = 0.36 + (self.now as f32 * 0.011).sin() * 0.36
        }
        self.motion.advance(self.now, &mood, level, self.reduce());
    }
}
