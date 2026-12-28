//! Requests from the assistant can reveal screens and prepare drafts. They cannot
//! press a consent button, type into a secret field, or transmit a prepared draft.
use crate::art::MOODS;
use crate::input::Target;
use crate::model::{Action::*, Json, Model, Page, Reply};
use serde_json::{json, Value};

pub struct Visit {
    id: String,
    destination: String,
    page: Page,
    painted: bool,
    layer: bool,
}
impl Visit {
    pub fn mark(&mut self, page: Page) {
        self.painted = self.page == page
    }
}
fn safe_text(value: &str, n: usize) -> bool {
    value.chars().count() <= n
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

impl Model {
    pub(crate) fn send_navigation(&mut self, id: &str, destination: &str, ok: bool) {
        if !id.is_empty() {
            self.outgoing
                .push_back(json!({"op":"navigated","nav_id":id,"destination":destination,"ok":ok}));
        }
    }
    pub(crate) fn presented(&mut self) {
        if !self.visit.as_ref().is_some_and(|v| v.painted) {
            return;
        }
        let visit = self.visit.take().unwrap();
        let shown = self.connected
            && self.visible
            && visit.page == self.page
            && self.pending.is_none()
            && self.alert.is_none()
            && !self.camera
            && self.photo.is_none()
            && visit.layer == self.has_layer()
            && (visit.destination != "dock" || self.dock());
        self.send_navigation(&visit.id, &visit.destination, shown)
    }
    pub(crate) fn stop_navigation(&mut self) {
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
                self.send_navigation(msg.txt("nav_id"), msg.txt("destination"), false)
            } else if self.pending.is_some() || self.waiting("confirm") {
                self.deferred = Some((msg, deadline));
            } else {
                self.navigate(msg)
            }
        }
    }

    pub(crate) fn navigate(&mut self, msg: Value) {
        let id = msg.txt("nav_id");
        let dest = msg.txt("destination");
        if !safe_text(id, 256) || !safe_text(dest, 48) {
            return;
        }
        // An approved service lookup can supply its result directly to the
        // model picker. A bare "open models" request still opens the settings.
        let supplied = msg.get("models").filter(|_| dest == "models");
        if let Some(models) = supplied {
            let provider = msg.txt("provider");
            let usable = models.as_array().is_some_and(|rows| {
                (1..=256).contains(&rows.len())
                    && rows.iter().all(|v| {
                        v.as_str().is_some_and(|s| {
                            !s.trim().is_empty() && s.len() <= 196 && safe_text(s, 196)
                        })
                    })
            });
            if !usable
                || provider.is_empty()
                || provider == "openai"
                || (provider == "openbot"
                    && !crate::connection::openbot::valid_choices(msg.list("models")))
                || provider != self.config()["ai"].txt("provider")
                || self.ai.dirty
                || self.ai.consent.is_some()
            {
                self.send_navigation(id, dest, false);
                return;
            }
        }
        let sent_text = self
            .pending_ops
            .values()
            .any(|op| matches!(&op.feedback,Reply::Chat(text) if self.chat.trim()==text));
        let sensitive = !self.connected
            || !self.visible
            || !self.state.yes("setup")
            || self.visit.is_some()
            || self.deferred.is_some()
            || self.keyboard.is_some()
            || self.form.is_some()
            || self.dialog.is_some()
            || self.alert.is_some()
            || self.camera
            || self.photo.is_some()
            || self.expect_photo
            || self.ai.login.is_some()
            || self.ai.edited
            || self.book.draft.is_some()
            || self.book.picker.is_some()
            || self.pointer.is_some()
            || self.sliding.is_some()
            || (!self.chat.trim().is_empty() && !sent_text)
            || self.connection_busy()
            || self.ai.reveal_until > self.now;
        if !sensitive
            && self
                .pending_ops
                .values()
                .any(|op| matches!(op.feedback, Reply::Confirm { allow: true, .. }))
        {
            self.deferred = Some((msg, self.now + 2000));
            return;
        }
        if sensitive
            || self.pending.is_some()
            || self.waiting("confirm")
            || !self.open_destination(
                dest,
                msg.txt("focus"),
                msg.txt("provider"),
                msg.txt("ssid"),
                msg.txt("mood"),
                msg.txt("draft"),
            )
        {
            self.send_navigation(id, dest, false);
            return;
        }
        if let Some(models) = supplied {
            // Reuse the manual chooser without forwarding any other fields
            // from the navigation message or starting another network call.
            self.ai_reply("ai_models", self.ai.changed, &json!({"models": models}));
        }
        if !id.is_empty() {
            self.visit = Some(Visit {
                id: id.to_owned(),
                destination: dest.to_owned(),
                page: self.page,
                painted: false,
                layer: self.has_layer(),
            });
        }
        self.needs_redraw = true;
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
        self.show(Page::Chat);
        self.scroll.insert("chat", i32::MAX / 2);
        true
    }

    pub(crate) fn open_destination(
        &mut self,
        dest: &str,
        focus: &str,
        provider: &str,
        ssid: &str,
        mood: &str,
        draft: &str,
    ) -> bool {
        if !safe_text(draft, 1800)
            || ssid.len() > 32
            || !safe_text(ssid, 32)
            || !safe_text(focus, 64)
            || !safe_text(provider, 64)
        {
            return false;
        }
        let dest = match dest {
            "settings" => match focus {
                "display" | "volume" | "brightness" | "audio" | "rotation" => "display",
                "privacy" | "mic" | "camera" => "privacy",
                "ai" | "models" | "oauth" | "language" | "system" | "health" | "search"
                | "wifi" => focus,
                _ => "settings",
            },
            _ => dest,
        };
        match dest {
            "home" => self.home(false),
            "dock" => {
                if self.mic() {
                    return false;
                }
                self.home(true);
                self.dock_requested_until = self.now + 1800;
            }
            "control_center" => self.show(Page::Control),
            "capabilities" => self.show(Page::Abilities),
            "chat" => {
                self.show(Page::Chat);
                self.search = focus == "search";
                if !draft.is_empty() {
                    self.chat = draft.to_owned()
                }
                self.scroll.insert("chat", i32::MAX / 2);
            }
            "keyboard" => {
                self.show(Page::Chat);
                self.search = false;
                if !draft.is_empty() {
                    self.chat = draft.to_owned()
                }
                self.begin_edit(Target::Chat);
            }
            "planner" | "calendar" | "tasks" | "notes" | "memory" | "alarms" => {
                if self.state["notebookAvailable"] == false {
                    return false;
                }
                let filter = match dest {
                    "calendar" => "event",
                    "tasks" => "task",
                    "notes" => "note",
                    "memory" => "memory",
                    "alarms" => "remind",
                    _ => match focus {
                        "today" => "today",
                        "event" | "events" => "event",
                        "task" | "tasks" => "task",
                        "note" | "notes" => "note",
                        "memory" => "memory",
                        "alarm" | "alarms" | "timer" | "briefing" => "remind",
                        "done" => "done",
                        _ => "all",
                    },
                };
                self.book = Default::default();
                self.book.filter = filter;
                self.expanded[1] = false;
                self.scroll.remove("book");
                self.show(Page::Book);
                if dest == "calendar" {
                    self.dispatch(Do("view-calendar"))
                } else if focus == "search" {
                    self.begin_edit(Target::Filter)
                }
            }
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
                if dest == "wifi" && (!ssid.is_empty() || focus == "connect") {
                    self.wifi_form(ssid, true)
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
                } else if dest == "display"
                    && matches!(
                        focus,
                        "reduceMotion" | "reduceTransparency" | "motion" | "transparency"
                    )
                {
                    self.scroll.insert("settings", 280);
                }
            }
            "housing" => {
                self.select_tab("display");
                self.preview = 0;
                self.show(Page::Housing)
            }
            "touch_check" => {
                self.select_tab("display");
                self.touches.clear();
                self.show(Page::Check)
            }
            "mood" => {
                let name = if mood.is_empty() { "idle" } else { mood };
                let Some(index) = MOODS.iter().position(|m| m.0 == name) else {
                    return false;
                };
                self.select_tab("display");
                self.preview = index;
                self.show(Page::Preview)
            }
            "sleep" => {
                if self.mic() {
                    return false;
                }
                self.home(false);
                self.sleep_at = Some(self.now)
            }
            "wake" => {
                self.home(true);
                self.reaction = Some(("happy", self.now + 900))
            }
            "voice_start" => {
                if self.mic() || self.active_ai() != "openai" {
                    return false;
                }
                self.home(true);
                self.ask(
                    "음성 대화를 시작할까요?",
                    "마이크를 켜려면 직접 시작을 눌러 주세요.",
                    "시작",
                    Do("voice"),
                    false,
                );
            }
            "voice_stop" => {
                self.end_voice();
                self.home(true)
            }
            _ => return false,
        }
        true
    }
}
