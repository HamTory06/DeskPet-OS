//! Memory-only display for integration tests. No native window, device, or clipboard.
use crate::{engine::Engine, model::Page};
use serde_json::Value;
use std::path::Path;

pub struct Offscreen {
    inner: Engine,
}
impl Offscreen {
    pub fn new(simulator: bool) -> Result<Self, String> {
        let mut inner = Engine::new(simulator)?;
        inner.model.offscreen = true;
        Ok(Self { inner })
    }
    pub fn receive(&mut self, message: Value) {
        self.inner.receive(message)
    }
    pub fn step(&mut self, now_ms: u64) {
        self.inner.tick(now_ms.max(self.inner.model.now));
        if self.inner.model.needs_redraw {
            self.inner.draw()
        }
    }
    pub fn present(&mut self) {
        if self.inner.model.needs_redraw {
            self.inner.draw()
        }
        self.inner.ready();
    }
    pub fn take_output(&mut self) -> Option<Value> {
        self.inner.model.outgoing.pop_front()
    }
    pub fn page(&self) -> &'static str {
        let m = &self.inner.model;
        if m.pending.is_some() {
            return "confirmation";
        }
        if m.alert.is_some() {
            return "alert";
        }
        if m.ai.login.is_some() {
            return "oauth-login";
        }
        if m.keyboard.is_some() {
            return "keyboard";
        }
        if m.form.is_some() {
            return "form";
        }
        if m.dialog.is_some() {
            return "dialog";
        }
        match m.page {
            Page::Starting => "starting",
            Page::Welcome => "welcome",
            Page::Wifi => "wifi-setup",
            Page::Api => "ai-setup",
            Page::Control => "control_center",
            Page::Abilities => "capabilities",
            Page::Housing => "housing",
            Page::Face if m.sleep_at.is_some() => "sleep",
            Page::Face if m.dock() => "dock",
            Page::Face => "home",
            Page::Settings => {
                if m.tab == "voice" {
                    "ai"
                } else {
                    m.tab
                }
            }
            Page::Book if m.book.picker.is_some() => "calendar",
            Page::Book if m.book.draft.is_some() => "editor",
            Page::Book => match m.book.filter {
                "task" => "tasks",
                "note" => "notes",
                "memory" => "memory",
                "remind" => "alarms",
                _ => "planner",
            },
            Page::Chat => "chat",
            Page::Check => "touch_check",
            Page::Preview => "mood",
        }
    }
    pub fn tap(&mut self, x: i32, y: i32) {
        if !(0..800).contains(&x) || !(0..480).contains(&y) {
            return;
        }
        if self.inner.model.needs_redraw {
            self.inner.draw()
        }
        self.inner.pointer_down(x, y);
        self.inner.pointer_end(Some((x as f32, y as f32)))
    }
    pub fn back(&mut self) {
        self.inner.model.back()
    }
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        self.present();
        self.inner
            .canvas
            .image
            .save_png(path)
            .map_err(|_| "Unable to save a QA frame".into())
    }
}
