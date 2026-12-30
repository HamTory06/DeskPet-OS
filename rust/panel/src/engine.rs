//! Rendering and gestures share a logical display. All hit tests use panel-local pixels.
use crate::draw::{Canvas, R};
use crate::input::{Key as K, Target};
use crate::model::{Action::*, Layout, Model, Page, Pointer};
use crate::view::{ease, View};
use serde_json::{json, Value};
use unicode_segmentation::UnicodeSegmentation;

pub struct Engine {
    pub model: Model,
    pub canvas: Canvas,
    pub layout: Layout,
}
impl Engine {
    pub fn new(simulator: bool) -> Result<Self, String> {
        let mut model = Model::new(simulator);
        model.op("state");
        Ok(Self {
            model,
            canvas: Canvas::new()?,
            layout: Layout::default(),
        })
    }
    pub fn draw(&mut self) {
        let m = &mut self.model;
        m.animate();
        View {
            m,
            c: &mut self.canvas,
            l: &mut self.layout,
        }
        .paint();
        m.navigation_frame(&self.layout);
        let age = m.now.saturating_sub(m.entry_at);
        if m.page.index().is_some()
            && age < 200
            && !m.reduce()
            && !m.zoom()
            && !m.has_layer()
            && m.pointer.is_none()
        {
            let f = ease(age as f32 / 200.);
            let rendered = self.canvas.image.clone();
            crate::art::wallpaper(&mut self.canvas, m.solid());
            let inset = ((1. - f) * 14.).round() as i32;
            self.canvas
                .end_window_animation(&rendered, inset, 0.4 + 0.6 * f);
        }
        m.last_paint = m.now;
        m.needs_redraw = false;
    }
    pub fn receive(&mut self, event: Value) {
        self.model.receive(event)
    }
    pub fn tick(&mut self, now: u64) {
        self.model.tick(now);
        let m = &mut self.model;
        if let Some(p) = m.pointer.as_mut() {
            if now >= p.next_repeat && !p.dragged && p.hit_area.has(p.pos.0, p.pos.1) {
                if let Some(a @ (Key(K::Erase) | N("adjust", _) | Key(K::Move(_)))) = &p.act {
                    let action = a.clone();
                    p.repeated = true;
                    p.next_repeat = now + 85;
                    m.dispatch(action)
                }
            }
        }
    }
    pub fn ready(&mut self) {
        let m = &mut self.model;
        m.presented();
        if !m.sent_ready && m.page != Page::Starting && m.connected {
            m.sent_ready = true;
            m.op("ready");
        }
    }
    pub fn pointer_down(&mut self, x: i32, y: i32) {
        let hit = self.layout.at(x, y);
        let scroll = self
            .layout
            .scroller(x, y)
            .map(|s| (s.name, s.offset, s.maximum));
        let m = &mut self.model;
        if !m.visible || m.pointer.is_some() {
            return;
        }
        m.focus = None;
        let mut p = Pointer {
            start: (x, y),
            pos: (x, y),
            since: m.now,
            act: hit.map(|h| h.act.clone()),
            hit_area: hit.map(|h| h.area).unwrap_or_default(),
            scroll,
            dragged: false,
            vertical: false,
            next_repeat: m.now + 480,
            repeated: false,
            offset: 0,
        };
        if let Some(Slide(key)) = p.act {
            let b = p.hit_area;
            let minimum = if key == "brightness" { 10 } else { 0 };
            let cx = b.x + 14 + (m.setting(key) - minimum) * (b.w - 28) / (100 - minimum);
            if (x - cx).abs() <= 14 {
                p.offset = x - cx
            }
            m.sliding = Some((key, slide(key, b, x - p.offset)));
        }
        if p.act == Some(Do("face")) {
            m.motion.gaze(x, y, m.now)
        }
        m.pointer = Some(p);
        m.needs_redraw = true;
    }
    pub fn pointer_move(&mut self, x: i32, y: i32, hover: bool) {
        let m = &mut self.model;
        if hover && m.pointer.is_none() {
            let old = m
                .hover
                .and_then(|(x, y)| self.layout.at(x, y))
                .map(|hit| &hit.act);
            let new = self.layout.at(x, y).map(|hit| &hit.act);
            if old != new {
                m.needs_redraw = true
            }
            m.hover = Some((x, y));
        }
        let Some(p) = &mut m.pointer else { return };
        p.pos = (x, y);
        let dx = x - p.start.0;
        let dy = y - p.start.1;
        if !p.dragged && dx.abs() + dy.abs() >= 9 {
            p.dragged = true;
            p.vertical = p.scroll.is_some() && dy.abs() > dx.abs();
        }
        if p.vertical {
            m.sliding = None;
            if let Some((id, initial, max)) = p.scroll {
                let offset = (initial - dy).clamp(0, max);
                m.scroll.insert(id, offset);
                if id == "chat" && offset == max {
                    m.chat_scroll_fixed = false;
                }
            }
        } else if let Some(Slide(key)) = p.act {
            m.sliding = Some((key, slide(key, p.hit_area, x - p.offset)))
        } else if p.act == Some(Do("face")) {
            m.motion.gaze(x, y, m.now)
        }
        m.needs_redraw = true;
    }
    pub fn pointer_end(&mut self, point: Option<(f32, f32)>) {
        if let Some((x, y)) = point {
            self.pointer_move(x.floor() as i32, y.floor() as i32, false)
        }
        let m = &mut self.model;
        m.needs_redraw = true;
        let Some(p) = m.pointer.take() else { return };
        let change = m.sliding.take();
        let Some((fx, fy)) = point else { return };
        let Some(act) = p.act else { return };
        if p.vertical || p.repeated || !m.visible {
            return;
        }
        if let Some((key, value)) = change {
            if value != m.setting(key) {
                m.change(key, json!(value))
            }
            return;
        }
        let (x, y) = p.pos;
        if !p.hit_area.has(x, y) || self.layout.at(x, y).is_none_or(|h| h.act != act) {
            return;
        }
        if act == Do("face") {
            if !p.dragged {
                m.face_tap(m.now.saturating_sub(p.since) >= 720)
            }
            return;
        }
        if p.dragged {
            return;
        }
        if act == Do("point") {
            // Preserve the fractional Wayland contact. Never round to an intermediate mouse event.
            if m.touches.len() < 5 {
                m.touches.push((fx, fy))
            }
            return;
        }
        if act == Do("cursor") {
            self.cursor(x);
            return;
        }
        if !matches!(act, Key(_)) && !m.reduce() {
            m.last_release = Some((act.clone(), m.now))
        }
        m.dispatch(act)
    }
    fn cursor(&mut self, x: i32) {
        let Some(e) = &mut self.model.keyboard else {
            return;
        };
        let visible = e.displayed();
        let cursor = e.shown_offset(e.cursor);
        let before = self.canvas.width(&visible[..cursor], 20, false);
        let Some(input) = self.layout.hits.iter().find(|h| h.act == Do("cursor")) else {
            return;
        };
        let clip = input.area.inset(11);
        let target = x - clip.x + (before - clip.w + 4).max(0);
        let mut best = e.value.len();
        let mut prev = 0;
        for (i, s) in e.value.grapheme_indices(true) {
            let next = prev
                + if e.secret {
                    self.canvas.width("•", 20, false) * s.chars().count() as i32
                } else {
                    self.canvas.width(s, 20, false)
                };
            if target < (prev + next) / 2 {
                best = i;
                break;
            }
            prev = next
        }
        e.place(best)
    }
    pub fn wheel(&mut self, x: i32, y: i32, dy: i32) {
        if let Some(area) = self
            .layout
            .scroller(x, y)
            .or_else(|| self.layout.scrolls.last())
        {
            let offset = area.offset.saturating_sub(dy).clamp(0, area.maximum);
            self.model.scroll.insert(area.name, offset);
            if area.name == "chat" && offset == area.maximum {
                self.model.chat_scroll_fixed = false;
            }
            self.model.needs_redraw = true;
        }
    }
    pub fn tab(&mut self, back: bool) {
        let n = self.layout.hits.len();
        if n == 0 {
            return;
        }
        let m = &mut self.model;
        m.focus = Some(match m.focus {
            None if back => n - 1,
            None => 0,
            Some(i) if back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
        });
        m.needs_redraw = true;
    }
    pub fn key_activate(&mut self) {
        if let Some(hit) = self.model.focus.and_then(|i| self.layout.hits.get(i)) {
            self.model.dispatch(hit.act.clone())
        } else if self.model.pending.is_none() && self.model.alert.is_none() {
            if self.model.keyboard.is_some() {
                self.model.key(K::Done)
            } else if !self.model.has_layer() && self.model.page == Page::Chat {
                self.model.dispatch(Do("send"))
            }
        }
    }
    pub fn key_edit(&mut self, key: K, shift: bool) {
        let m = &mut self.model;
        if m.pending.is_some() || m.alert.is_some() || m.photo.is_some() || m.camera {
            return;
        }
        if let Some(e) = &mut m.keyboard {
            if let K::Move(d) = key {
                e.move_by(d, shift);
                m.needs_redraw = true;
                return;
            }
            m.key(key);
            return;
        }
        if let Some(hit) = m.focus.and_then(|n| self.layout.hits.get(n)) {
            if let (Slide(name), K::Move(d)) = (&hit.act, key) {
                let value = m.setting(name) + d as i32;
                m.change(
                    name,
                    json!(value.clamp(if *name == "brightness" { 10 } else { 0 }, 100)),
                );
                return;
            }
        }
        if key == K::Paste && m.page == Page::Chat && !m.has_layer() {
            m.begin_edit(Target::Chat);
            m.key(key)
        }
    }
}

fn slide(name: &str, b: R, x: i32) -> i32 {
    let low = if name == "brightness" { 10 } else { 0 };
    let span = (b.w - 28).max(1);
    low + (((x - b.x - 14).clamp(0, span) as f64 / span as f64) * (100 - low) as f64).round() as i32
}
