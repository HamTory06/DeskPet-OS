//! Agent messages can request named views and actions, never commands, button
//! coordinates, approval decisions, credentials or persistent settings.
use crate::art::MOODS;
use crate::book::{Draft, Picker, KINDS};
use crate::input::Target;
use crate::model::{coord_id, Action::*, Dialog, Json, Layout, Model, Page, Reply};
use chrono::{Datelike, NaiveDate};
use serde_json::{json, Value};

pub struct Visit {
    id: String,
    destination: String,
    page: Page,
    painted: bool,
    layer: bool,
    expected: Expected,
}

enum Expected {
    Screen,
    Window(usize, bool, bool),
    Scroll {
        name: &'static str,
        down: bool,
        moved: Option<bool>,
    },
    Day(NaiveDate),
    Filter(&'static str),
    Query(String),
    Capability(String),
    Create(&'static str),
    Edit(i64, i64),
    Source {
        n: usize,
        url: String,
        copy_until: Option<u64>,
    },
    Alert(String),
}

fn safe_text(value: &str, n: usize) -> bool {
    value.chars().count() <= n
        && !value.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        })
}

fn query(value: &Value) -> Option<&str> {
    let text = value.as_str()?;
    (!text.is_empty() && text.trim() == text && safe_text(text, 80)).then_some(text)
}

fn app(value: &str) -> Option<Page> {
    match value {
        "chat" => Some(Page::Chat),
        "planner" => Some(Page::Book),
        _ => None,
    }
}

fn view_filter(dest: &str) -> Option<&'static str> {
    Some(match dest {
        "today" => "today",
        "planner" => "all",
        "calendar" | "events" => "event",
        "tasks" => "task",
        "notes" => "note",
        "memory" => "memory",
        "alarms" => "remind",
        "timers" => "timer",
        "briefings" => "briefing",
        "done" => "done",
        _ => return None,
    })
}

impl Model {
    pub(crate) fn send_navigation(&mut self, id: &str, destination: &str, ok: bool) {
        if !id.is_empty() {
            self.outgoing
                .push_back(json!({"op":"navigated","nav_id":id,"destination":destination,"ok":ok}));
        }
    }

    // The renderer knows the current viewport, row heights and content length.
    // Calculate against the clamped offset, including chat's "follow end" sentinel.
    pub(crate) fn viewport_offset(&self, name: &'static str, maximum: i32, height: i32) -> i32 {
        let offset = self.position(name).clamp(0, maximum);
        if let Some(Expected::Scroll {
            name: target,
            down,
            moved: None,
        }) = self.visit.as_ref().map(|visit| &visit.expected)
        {
            if *target == name {
                let step = (height - 32).max(1);
                return (offset + if *down { step } else { -step }).clamp(0, maximum);
            }
        }
        offset
    }

    pub(crate) fn navigation_frame(&mut self, layout: &Layout) {
        let Some(visit) = self.visit.as_mut() else {
            return;
        };
        visit.painted = true;
        if let Expected::Scroll { name, moved, .. } = &mut visit.expected {
            if moved.is_none() {
                let Some(scroll) = layout.scrolls.iter().find(|s| s.name == *name) else {
                    *moved = Some(false);
                    return;
                };
                let was = self
                    .scroll
                    .get(name)
                    .copied()
                    .unwrap_or_default()
                    .clamp(0, scroll.maximum);
                *moved = Some(was != scroll.offset);
                self.scroll.insert(name, scroll.offset);
                if *name == "chat" {
                    self.chat_scroll_fixed = scroll.offset < scroll.maximum;
                }
            }
        }
    }

    fn still_shown(&self, visit: &Visit) -> bool {
        if !self.connected
            || !self.visible
            || !self.state.yes("setup")
            || self.page != visit.page
            || self.pending.is_some()
            || self.camera
            || self.photo.is_some()
            || self.has_layer() != visit.layer
            || (self.alert.is_some() && visit.destination != "notifications")
            || (self.page == Page::Book && self.state["notebookAvailable"] == false)
        {
            return false;
        }
        match &visit.expected {
            Expected::Window(index, expanded, minimised) => {
                self.expanded[*index] == *expanded && self.minimised[*index] == *minimised
            }
            Expected::Scroll { moved, .. } => *moved == Some(true),
            Expected::Day(day) => self.book.day_view == Some(*day),
            Expected::Filter(filter) => {
                self.book.filter == *filter
                    && self.book.query.is_empty()
                    && self.book.day_view.is_none()
            }
            Expected::Query(q) => self.book.query == *q,
            Expected::Capability(q) => self.capability_group == 0 && self.capability_query == *q,
            Expected::Create(kind) => self
                .book
                .draft
                .as_ref()
                .is_some_and(|d| d.id.is_none() && d.kind == *kind),
            Expected::Edit(id, rev) => {
                self.book
                    .draft
                    .as_ref()
                    .is_some_and(|d| d.id == Some((*id, *rev)))
                    && self
                        .state
                        .list("items")
                        .iter()
                        .any(|row| row["id"] == *id && row["rev"] == *rev)
            }
            Expected::Alert(id) => self
                .alert
                .as_ref()
                .is_some_and(|item| coord_id(&item["id"]) == *id),
            Expected::Source { n, url, copy_until } => {
                matches!(&self.dialog, Some(Dialog::Info { body, .. }) if body.ends_with(url))
                    && self.latest_source(*n, url).is_some()
                    && copy_until
                        .is_none_or(|until| self.simulator && !self.offscreen && self.now < until)
            }
            Expected::Screen => match visit.destination.as_str() {
                "dock" => self.dock(),
                "calendar" => matches!(self.book.picker, Some(Picker::Calendar(_))),
                "keyboard" => self
                    .keyboard
                    .as_ref()
                    .is_some_and(|e| e.target == Target::Chat),
                "book_search" => self
                    .keyboard
                    .as_ref()
                    .is_some_and(|e| e.target == Target::Filter),
                "chat" => !self.search,
                "search_chat" => self.search,
                "sleep" => self.sleep_at.is_some(),
                "wake" => self.sleep_at.is_none(),
                "voice_start" => {
                    self.voice_ready()
                        && matches!(
                            self.dialog,
                            Some(Dialog::Confirm {
                                act: Do("start-permitted-voice"),
                                ..
                            })
                        )
                }
                _ => true,
            },
        }
    }

    pub(crate) fn presented(&mut self) {
        self.present_with(crate::platform::clipboard_write)
    }

    // The production renderer only calls this after a buffer was presented.
    // Tests can exercise the one-shot copy without using a real clipboard.
    pub(crate) fn present_with(&mut self, copy: impl FnOnce(&str) -> bool) {
        if !self.visit.as_ref().is_some_and(|v| v.painted) {
            return;
        }
        let v = self.visit.take().unwrap();
        let mut ok = self.still_shown(&v);
        if let Expected::Source {
            url,
            copy_until: Some(_),
            ..
        } = &v.expected
        {
            ok = ok && copy(url);
            if !ok {
                self.warning("주소를 복사하지 못했어요.")
            }
        }
        self.send_navigation(&v.id, &v.destination, ok)
    }

    pub(crate) fn stop_navigation(&mut self) {
        self.copy_approval = None;
        if let Some(v) = self.visit.take() {
            self.send_navigation(&v.id, &v.destination, false)
        }
        if let Some((msg, _)) = self.deferred.take() {
            self.send_navigation(msg.txt("nav_id"), msg.txt("destination"), false)
        }
    }

    pub(crate) fn resume_navigation(&mut self) {
        if let Some((msg, deadline)) = self.deferred.take() {
            if self.now >= deadline {
                self.copy_approval = None;
                self.send_navigation(msg.txt("nav_id"), msg.txt("destination"), false)
            } else if self.pending.is_some() || self.waiting("confirm") {
                self.deferred = Some((msg, deadline));
            } else {
                self.navigate(msg)
            }
        }
    }

    pub(crate) fn voice_ready(&self) -> bool {
        let cfg = self.config();
        self.active_ai() == "openai"
            && !self.mic()
            && cfg.yes("mic")
            && cfg.yes("share")
            && (cfg.yes("openai") || cfg["ai"].yes("key_set"))
    }

    pub(crate) fn can_leave_view(&self) -> bool {
        let sent_text = self
            .pending_ops
            .values()
            .any(|op| matches!(&op.feedback, Reply::Chat(text) if self.chat.trim() == text));
        self.connected
            && self.visible
            && self.state.yes("setup")
            && self.visit.is_none()
            && self.deferred.is_none()
            && self.keyboard.is_none()
            && self.form.is_none()
            && self.dialog.is_none()
            && !self.camera
            && !self.expect_photo
            && self.ai.login.is_none()
            && !self.ai.edited
            && !self.ai.dirty
            && self.ai.consent.is_none()
            && self.book.draft.is_none()
            && self.book.picker.is_none()
            && self.sliding.is_none()
            && (self.chat.trim().is_empty() || sent_text)
            && !self.connection_busy()
            && self.ai.reveal_until <= self.now
    }

    pub(crate) fn navigate(&mut self, msg: Value) {
        let id = msg.txt("nav_id");
        let dest = msg.txt("destination");
        if id.is_empty() || !safe_text(id, 256) || !safe_text(dest, 48) {
            return;
        }
        let safe = self.can_leave_view()
            && self.pointer.is_none()
            && (self.alert.is_none() || dest == "notifications")
            && (self.photo.is_none() || dest == "hide_photo");
        if safe
            && self
                .pending_ops
                .values()
                .any(|op| matches!(op.feedback, Reply::Confirm { allow: true, .. }))
        {
            self.deferred = Some((msg, self.now + 2000));
            return;
        }
        let permitted = safe && self.pending.is_none() && !self.waiting("confirm");
        // A consent applies only to the very next navigation and the exact
        // source that was shown. Never reuse it after a failed operation.
        let grant = self.copy_approval.take();
        let copy_until = if dest == "copy_source" {
            let allowed = grant.filter(|g| {
                g.confirmed
                    && g.url == msg.txt("url")
                    && self.now < g.until
                    && self.simulator
                    && !self.offscreen
            });
            if allowed.is_none() {
                if permitted {
                    self.warning(if !self.simulator || self.offscreen {
                        "주소 복사는 Windows 앱에서만 지원해요. 출처에서 주소를 확인하세요."
                    } else {
                        "주소를 복사하지 못했어요."
                    })
                }
                self.send_navigation(id, dest, false);
                return;
            }
            allowed.map(|g| g.until)
        } else {
            None
        };
        let Some(expected) = permitted
            .then(|| self.perform_navigation(&msg, dest, copy_until))
            .flatten()
        else {
            self.send_navigation(id, dest, false);
            return;
        };
        self.visit = Some(Visit {
            id: id.into(),
            destination: dest.into(),
            page: self.page,
            painted: false,
            layer: self.has_layer(),
            expected,
        });
        self.needs_redraw = true;
    }

    // The agent cannot pick a provider, fill a draft, send a form or
    // dispatch raw buttons. Only an already displayed source can supply a URL.
    // Manual controls are handled separately.
    fn perform_navigation(
        &mut self,
        msg: &Value,
        dest: &str,
        copy_until: Option<u64>,
    ) -> Option<Expected> {
        let extra: &[&str] = match dest {
            "mood" => &["mood"],
            "view_entry" => &["value", "rev"],
            "show_source" | "copy_source" => &["value", "url"],
            "new_entry" | "find_entries" | "view_day" | "find_capability" | "maximize"
            | "minimize" | "restore_window" | "close_window" | "scroll_up" | "scroll_down" => {
                &["value"]
            }
            _ => &[],
        };
        if msg.as_object()?.keys().any(|key| {
            !matches!(key.as_str(), "type" | "nav_id" | "destination")
                && !extra.contains(&key.as_str())
        }) {
            return None;
        }
        let value = &msg["value"];
        let mut args = if deskpet_system::agent_screen(dest) {
            json!({"action":"open","value":dest})
        } else if deskpet_system::agent_control(dest) {
            json!({"action":dest})
        } else {
            return None;
        };
        if dest == "mood" {
            args["value"] = msg.get("mood").cloned().unwrap_or_else(|| json!("idle"));
        } else if msg.get("value").is_some() {
            args["value"] = value.clone();
        }
        deskpet_system::validate("os_control", &args).ok()?;
        let book = self.state["notebookAvailable"] != false;
        match dest {
            "maximize" | "minimize" | "restore_window" | "close_window" => {
                let page = app(value.as_str()?)?;
                if page == Page::Book && !book {
                    return None;
                }
                let i = page.index()?;
                match dest {
                    "maximize" | "restore_window" => {
                        self.show(page);
                        self.expanded[i] = dest == "maximize";
                    }
                    _ => {
                        // A named window can be behind Chat while the user
                        // types this command. Do not close an unrelated app.
                        let minimise = dest == "minimize";
                        if self.page == page {
                            self.home(true);
                        }
                        self.park_window(page, minimise);
                    }
                }
                return Some(Expected::Window(i, self.expanded[i], self.minimised[i]));
            }
            "scroll_up" | "scroll_down" => {
                let (page, name) = match value.as_str()? {
                    "chat" => (Page::Chat, "chat"),
                    "planner" if book => (Page::Book, "book"),
                    "capabilities" => (Page::Abilities, self.ability_scroll_name()),
                    _ => return None,
                };
                self.show(page);
                return Some(Expected::Scroll {
                    name,
                    down: dest == "scroll_down",
                    moved: None,
                });
            }
            "new_entry" if book => {
                let kind = KINDS
                    .iter()
                    .find(|entry| entry.0 == value.as_str().unwrap_or(""))?
                    .0;
                self.open_book(kind);
                self.book.draft = Some(Draft::blank(kind, self));
                return Some(Expected::Create(kind));
            }
            "find_entries" if book => {
                let text = query(value)?;
                self.open_book("all");
                self.book.query = text.to_owned();
                return Some(Expected::Query(text.to_owned()));
            }
            "view_day" if book => {
                let text = value.as_str()?;
                let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
                if !(1900..=9999).contains(&date.year()) || text != date.to_string() {
                    return None;
                }
                self.open_book("event");
                self.book.day_view = Some(date);
                return Some(Expected::Day(date));
            }
            "view_entry" if book => {
                let id = value.as_i64().filter(|n| *n > 0)?;
                let rev = msg["rev"].as_i64().filter(|n| *n > 0)?;
                if !self
                    .state
                    .list("items")
                    .iter()
                    .any(|r| r["id"] == id && r["rev"] == rev)
                {
                    return None;
                }
                self.open_book("all");
                self.notebook_action(Row(id, rev, false));
                return Some(Expected::Edit(id, rev));
            }
            "find_capability" => {
                let text = query(value)?;
                self.show(Page::Abilities);
                self.capability_group = 0;
                self.change_capability_query(text.to_owned());
                return Some(Expected::Capability(text.to_owned()));
            }
            "show_source" | "copy_source" => {
                if dest == "copy_source" && (!self.simulator || self.offscreen) {
                    return None;
                }
                let n = usize::try_from(value.as_u64()?).ok()?;
                let url = msg["url"].as_str()?;
                let (row, index) = self.latest_source(n, url)?;
                self.show(Page::Chat);
                self.show_source(row, index);
                return Some(Expected::Source {
                    n,
                    url: url.to_string(),
                    copy_until,
                });
            }
            "notifications" => {
                let id = coord_id(&self.state.list("alerts").first()?["id"]);
                if id.is_empty() || self.waiting("ack") {
                    return None;
                }
                self.reopen_alerts();
                return Some(Expected::Alert(id));
            }
            "hide_photo" if self.photo.as_ref().is_some_and(|p| p.until > self.now) => {
                self.dispatch(Do("hide-photo"));
            }
            "greet" | "wake" => {
                self.home(dest == "wake");
                self.reaction = Some(("happy", self.now + 900));
            }
            "mood" => {
                let mood = match msg.get("mood") {
                    Some(v) => v.as_str()?,
                    None => "idle",
                };
                let index = MOODS.iter().position(|m| m.0 == mood)?;
                self.preview = index;
                self.show(Page::Preview);
                self.preview_from_settings = false;
            }
            "sleep" if !self.mic() => {
                self.home(false);
                self.sleep_at = Some(self.now)
            }
            "voice_start" if self.voice_ready() => {
                self.home(true);
                self.ask(
                    "음성 대화를 시작할까요?",
                    "마이크를 켜려면 직접 시작을 눌러 주세요.",
                    "시작",
                    Do("start-permitted-voice"),
                    false,
                );
            }
            "voice_stop" => {
                self.end_voice();
                self.home(true)
            }
            _ => {
                if !self.open_screen(dest) {
                    return None;
                }
                if dest != "calendar" {
                    if let Some(filter) = view_filter(dest) {
                        return Some(Expected::Filter(filter));
                    }
                }
            }
        }
        Some(Expected::Screen)
    }

    fn open_book(&mut self, filter: &'static str) {
        self.book = Default::default();
        self.book.filter = filter;
        self.expanded[1] = false;
        self.scroll.remove("book");
        self.scroll.remove("draft");
        self.show(Page::Book);
    }

    fn open_screen(&mut self, dest: &str) -> bool {
        match dest {
            "home" => self.home(false),
            "dock" if !self.mic() => {
                self.home(true);
                self.dock_requested_until = self.now + 1800;
            }
            "control_center" => self.show(Page::Control),
            "capabilities" => {
                self.show(Page::Abilities);
                self.capability_group = 0;
                self.change_capability_query(String::new());
                self.scroll.remove("apps-all");
            }
            "chat" | "search_chat" | "keyboard" => {
                self.show(Page::Chat);
                self.search = dest == "search_chat";
                self.chat_scroll_fixed = false;
                self.scroll.insert("chat", i32::MAX / 2);
                if dest == "keyboard" {
                    // A pending reply may still contain the just-sent command.
                    if self.pending_ops.values().any(
                        |op| matches!(&op.feedback,Reply::Chat(text) if self.chat.trim()==text),
                    ) {
                        self.chat.clear();
                    }
                    self.begin_edit(Target::Chat);
                }
            }
            "book_search" if self.state["notebookAvailable"] != false => {
                self.open_book("all");
                self.begin_edit(Target::Filter);
            }
            "housing" if self.simulator => {
                self.preview = 0;
                self.show(Page::Housing);
                self.preview_from_settings = false;
            }
            "touch_check" => {
                self.touches.clear();
                self.show(Page::Check);
                self.preview_from_settings = false;
            }
            "notifications" if !self.state.list("alerts").is_empty() => self.reopen_alerts(),
            _ => {
                let Some(filter) = view_filter(dest) else {
                    return false;
                };
                if self.state["notebookAvailable"] == false {
                    return false;
                }
                self.open_book(filter);
                if dest == "calendar" {
                    self.notebook_action(Do("view-calendar"))
                }
            }
        }
        true
    }

    pub(crate) fn open_command_draft(&mut self, text: &str) -> bool {
        if !safe_text(text, 1800)
            || text.trim().is_empty()
            || (!self.chat.trim().is_empty() && self.chat != text)
        {
            return false;
        }
        self.chat = text.to_owned();
        self.search = false;
        self.chat_scroll_fixed = false;
        self.show(Page::Chat);
        self.scroll.insert("chat", i32::MAX / 2);
        true
    }

    // Only reached by a user's direct click in the native capability sheet.
    // This is intentionally separate from open_screen and perform_navigation.
    pub(crate) fn open_manual_destination(
        &mut self,
        dest: &str,
        focus: &str,
        provider: &str,
    ) -> bool {
        match dest {
            "settings" | "ai" | "models" | "oauth" | "privacy" | "wifi" | "display" | "search"
            | "health" | "system" | "language" => {
                if provider == "openbot" && dest == "oauth" {
                    return false;
                }
                let key = match dest {
                    "settings" | "ai" | "models" | "oauth" | "language" => "voice",
                    s => s,
                };
                if key == "voice"
                    && !provider.is_empty()
                    && !self
                        .config()
                        .list("profiles")
                        .iter()
                        .any(|p| p.txt("provider") == provider)
                {
                    return false;
                }
                self.expanded[2] = false;
                self.show(Page::Settings);
                self.select_tab(key);
                if dest == "language" {
                    self.dispatch(Do("language"))
                }
                if dest == "wifi" && focus == "connect" {
                    self.wifi_form("", true)
                }
                if key == "voice" {
                    self.scroll.remove("ai");
                    if !provider.is_empty() {
                        self.ai_select("ai-select", provider)
                    }
                    if dest == "oauth" {
                        if !self.ai.writable() {
                            self.ai_select("ai-select", "gateway")
                        }
                        if !self.ai.writable() {
                            return false;
                        }
                        self.ai_select("ai-auth-set", "oauth");
                        self.scroll.insert("ai", 201);
                    }
                    if dest == "models" && self.ai.profile.txt("provider") == "openai" {
                        self.ai_click("ai-locked")
                    }
                }
            }

            _ => return self.open_screen(dest),
        }
        true
    }
}
