//! Native Windows and Wayland host. All drawing is software rendered, no display server of our own.
use crate::engine::Engine;
use crate::input::Key as EditKey;
use crate::model::Page;
use crate::viewport::Viewport;
use serde_json::{json, Value};
use softbuffer::{Context, Surface};
use std::num::NonZeroU32;
use std::sync::{
    mpsc::{Receiver, Sender, TryRecvError},
    Arc,
};
use std::time::{Duration, Instant};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Fullscreen, Window, WindowId},
};

struct Display {
    surface: Surface<Arc<Window>, Arc<Window>>,
    _context: Context<Arc<Window>>,
    window: Arc<Window>,
    size: (u32, u32),
}
fn mode_size(s: &str) -> Option<PhysicalSize<u32>> {
    if !deskpet_system::valid_mode(s) {
        return None;
    }
    let (a, b) = s.split_once('x')?;
    Some(PhysicalSize::new(a.parse().ok()?, b.parse().ok()?))
}

fn window_modes(w: u32, h: u32) -> Vec<String> {
    let mut list = Vec::new();
    for (x, y) in [
        (640, 384),
        (640, 480),
        (800, 480),
        (800, 600),
        (960, 540),
        (1024, 600),
        (1024, 768),
        (1280, 720),
        (1280, 800),
        (1366, 768),
        (1440, 900),
        (1600, 900),
        (1920, 1080),
        (1920, 1200),
        (2560, 1440),
        (2560, 1600),
        (3440, 1440),
        (3840, 2160),
        (960, 640),
        (1024, 1024),
        (1152, 864),
        (1280, 960),
        (1280, 1024),
        (1440, 960),
        (1600, 1200),
        (1920, 800),
        (2048, 864),
        (2560, 1080),
        (3840, 1600),
        (3840, 1080),
        (5120, 1440),
        (1080, 3840),
        (1440, 5120),
        (480, 800),
        (600, 800),
        (800, 1280),
        (720, 1280),
        (1080, 1920),
        (w, h),
    ] {
        let name = format!("{x}x{y}");
        if ((x + 16 <= w && y + 65 <= h) || (w, h) == (x, y))
            && deskpet_system::valid_mode(&name)
            && !list.contains(&name)
        {
            list.push(name);
        }
    }
    list
}

fn default_size(w: u32, h: u32, dpi: f64) -> PhysicalSize<u32> {
    let s = dpi
        .min((w.saturating_sub(24) as f64 / 800.).max(0.4))
        .min((h.saturating_sub(80) as f64 / 480.).max(0.4));
    PhysicalSize::new(
        (800. * s).round() as u32,
        ((480. * s).round() as u32).max(240),
    )
}

fn mode_list_for(window: &Window) -> PhysicalSize<u32> {
    window
        .current_monitor()
        .or_else(|| window.primary_monitor())
        .map(|m| m.size())
        .unwrap_or(PhysicalSize::new(1920, 1080))
}
fn preset_from_environment() -> Option<PhysicalSize<u32>> {
    std::env::var("DESKPET_WINDOW_SIZE")
        .ok()
        .as_deref()
        .and_then(mode_size)
}

fn display_frame(display: &mut Display, engine: &mut Engine) -> Result<(), String> {
    let PhysicalSize { width, height } = display.window.inner_size();
    let (Some(w), Some(h)) = (NonZeroU32::new(width), NonZeroU32::new(height)) else {
        return Ok(());
    };
    if display.size != (width, height) {
        display
            .surface
            .resize(w, h)
            .map_err(|_| "화면 크기를 설정하지 못했어요.")?;
        display.size = (width, height);
        if engine.canvas.resize(width, height)? {
            if engine.model.page == Page::Check {
                engine.model.touches.clear();
            }
            engine.model.needs_redraw = true;
        }
    }
    if engine.model.needs_redraw {
        engine.draw()
    }
    let source = engine.canvas.image.data();
    let mut buffer = display
        .surface
        .buffer_mut()
        .map_err(|_| "화면 메모리에 연결하지 못했어요.")?;
    let drawing = engine.canvas.viewport;
    if (width, height) == (drawing.width, drawing.height) {
        // Every path and glyph has already been drawn at the physical pixel
        // density. The common path only converts RGBA into softbuffer XRGB.
        for (out, rgba) in buffer.iter_mut().zip(source.as_chunks::<4>().0) {
            *out = u32::from_le_bytes([rgba[2], rgba[1], rgba[0], 0]);
        }
    } else {
        // A very large, manually resized desktop window may exceed the 4K
        // raster budget. Retain the same geometry, even at these extremes.
        for y in 0..height as usize {
            let row = y * drawing.height as usize / height as usize * drawing.width as usize;
            let dest = y * width as usize;
            for x in 0..width as usize {
                let p = (row + x * drawing.width as usize / width as usize) * 4;
                buffer[dest + x] = u32::from_le_bytes([source[p + 2], source[p + 1], source[p], 0]);
            }
        }
    }
    display.window.pre_present_notify();
    buffer.present().map_err(|_| "화면을 표시할 수 없어요.")?;
    engine.ready();
    Ok(())
}

struct Native {
    display: Option<Display>,
    engine: Engine,
    input: Receiver<Value>,
    output: Sender<Value>,
    start: Instant,
    mouse: (f32, f32),
    touch: Option<u64>,
    ignore_mouse_until: u64,
    mods: ModifiersState,
    ime_allowed: bool,
    occluded: bool,
    stopped: bool,
    failure: Option<String>,
    selected: Option<String>,
    selected_revision: u64,
    reporting: Option<Value>,
    report_at: u64,
    override_size: bool,
    last_monitor: Option<PhysicalSize<u32>>,
}
impl Native {
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    fn bounds(&self) -> Viewport {
        let size = self.display.as_ref().unwrap().window.inner_size();
        Viewport::fit(size.width, size.height)
    }
    fn accepts(&self, p: (f32, f32)) -> bool {
        Viewport::inside(p)
            || (p.0.is_finite()
                && p.1.is_finite()
                && self
                    .bounds()
                    .desktop()
                    .has(p.0.floor() as i32, p.1.floor() as i32))
            || (p.0.is_finite()
                && p.1.is_finite()
                && self
                    .engine
                    .layout
                    .at(p.0.floor() as i32, p.1.floor() as i32)
                    .is_some())
    }
    fn apply_size(&mut self) {
        if !self.engine.model.simulator || !self.engine.model.connected {
            return;
        }
        let Some(display) = self.display.as_ref() else {
            return;
        };
        let w = &display.window;
        let Some(mode) = self.engine.model.state["config"]["displayMode"].as_str() else {
            return;
        };
        let revision = self.engine.model.state["displayRevision"]
            .as_u64()
            .unwrap_or(0);
        let explicit = self.selected_revision != revision;
        if !explicit && self.selected.as_deref() == Some(mode) && self.last_monitor.is_some() {
            return;
        }
        self.selected_revision = revision;
        let previous = self.selected.replace(mode.to_string());
        let initial = previous.is_none();
        let monitor = mode_list_for(w);
        let moved = self
            .last_monitor
            .replace(monitor)
            .is_some_and(|old| old != monitor);
        if moved {
            self.reporting = None;
            self.report_at = self.now() + 125;
            self.engine.model.needs_redraw = true;
        }
        if !explicit && previous.as_deref() == Some(mode) {
            return;
        }
        if initial && (self.override_size || mode == "auto") {
            return;
        }
        self.override_size = false;
        let allowed = window_modes(monitor.width, monitor.height);
        let target = if allowed.iter().any(|p| p == mode) {
            mode_size(mode)
        } else {
            None
        };
        let size =
            target.unwrap_or_else(|| default_size(monitor.width, monitor.height, w.scale_factor()));
        if size == monitor && target.is_some() {
            w.set_fullscreen(Some(Fullscreen::Borderless(w.current_monitor())));
        } else {
            if w.fullscreen().is_some() {
                w.set_fullscreen(None);
            }
            if w.is_maximized() {
                w.set_maximized(false);
            }
            let _ = w.request_inner_size(size);
            if let Some(display) = w.current_monitor() {
                let pos = display.position();
                let outer = w.outer_size();
                let x = pos.x + monitor.width.saturating_sub(outer.width) as i32 / 2;
                let y = pos.y + monitor.height.saturating_sub(outer.height) as i32 / 2;
                w.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
            }
        }
        self.report_at = self.now() + 90;
        self.engine.model.needs_redraw = true;
        w.request_redraw();
    }
    fn report_size(&mut self) {
        if self.now() < self.report_at {
            return;
        }
        let Some(display) = self.display.as_ref() else {
            return;
        };
        let size = display.window.inner_size();
        if size.width == 0 || size.height == 0 || display.size != (size.width, size.height) {
            return;
        }
        let mut info = if self.engine.model.simulator {
            let monitor = mode_list_for(&display.window);
            let modes = window_modes(monitor.width, monitor.height);
            let fallback = !self.override_size
                && self
                    .selected
                    .as_ref()
                    .is_some_and(|v| v != "auto" && !modes.contains(v));
            json!({"output":"Window","kind":"window","modes":modes,"outputs":[],"fallback":fallback,"rotation":0})
        } else {
            std::env::var("DESKPET_DISPLAY_INFO")
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .filter(|v| v.is_object())
                .unwrap_or_else(
                    || json!({"output":"Wayland","kind":"virtual","modes":[],"fallback":false}),
                )
        };
        info["width"] = json!(size.width);
        info["height"] = json!(size.height);
        if self.reporting.as_ref() != Some(&info) {
            self.reporting = Some(info.clone());
            self.engine
                .model
                .outgoing
                .push_back(json!({"op":"display_info","body":info}));
        }
        self.report_at = u64::MAX;
    }
    fn reset_pointer(&mut self) {
        self.engine.pointer_end(None);
        self.engine.model.hover = None;
        self.mouse = (-1., -1.);
        self.touch = None;
    }
    fn pump(&mut self, ev: &ActiveEventLoop) {
        while let Some(req) = self.engine.model.outgoing.pop_front() {
            if self.output.send(req).is_err() {
                ev.exit();
                break;
            }
        }
    }
    fn close(&mut self, ev: &ActiveEventLoop) {
        if !self.stopped {
            self.stopped = true;
            self.engine.model.set_visible(false);
            self.pump(ev);
        }
        ev.exit();
    }
    fn visible(&mut self) {
        if let Some(display) = &self.display {
            let PhysicalSize { width, height } = display.window.inner_size();
            let current = !self.occluded
                && width > 0
                && height > 0
                && display.window.is_minimized() != Some(true);
            if self.engine.model.visible != current {
                self.engine.model.set_visible(current);
                self.touch = None;
            }
        }
    }
    fn key(&mut self, event: winit::event::KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        let ctrl = self.mods.control_key() || self.mods.super_key();
        let shift = self.mods.shift_key();
        let key = match event.logical_key.as_ref() {
            Key::Named(NamedKey::F11) if self.engine.model.simulator => {
                if !event.repeat {
                    if let Some(display) = self.display.as_ref() {
                        let window = &display.window;
                        let next = window
                            .fullscreen()
                            .is_none()
                            .then(|| Fullscreen::Borderless(window.current_monitor()));
                        window.set_fullscreen(next);
                    }
                }
                return;
            }
            Key::Named(NamedKey::Escape)
                if self.engine.model.simulator
                    && self
                        .display
                        .as_ref()
                        .is_some_and(|d| d.window.fullscreen().is_some()) =>
            {
                if !event.repeat {
                    self.display.as_ref().unwrap().window.set_fullscreen(None);
                }
                return;
            }
            Key::Named(NamedKey::Escape) => {
                if !event.repeat {
                    self.engine.model.back()
                }
                return;
            }
            Key::Named(NamedKey::Tab) => {
                self.engine.tab(shift);
                return;
            }
            Key::Named(NamedKey::Enter) => {
                if !event.repeat {
                    self.engine.key_activate()
                }
                return;
            }
            Key::Named(NamedKey::Space)
                if self.engine.model.focus.is_some() && self.engine.model.keyboard.is_none() =>
            {
                if !event.repeat {
                    self.engine.key_activate()
                }
                return;
            }
            Key::Named(NamedKey::Backspace) => EditKey::Erase,
            Key::Named(NamedKey::Delete) => EditKey::Delete,
            Key::Named(NamedKey::ArrowLeft) => EditKey::Move(-1),
            Key::Named(NamedKey::ArrowRight) => EditKey::Move(1),
            Key::Named(NamedKey::Home) => EditKey::Move(-2),
            Key::Named(NamedKey::End) => EditKey::Move(2),
            Key::Named(
                NamedKey::ArrowUp | NamedKey::ArrowDown | NamedKey::PageUp | NamedKey::PageDown,
            ) => {
                let delta = match event.logical_key {
                    Key::Named(NamedKey::ArrowUp) => 46,
                    Key::Named(NamedKey::ArrowDown) => -46,
                    Key::Named(NamedKey::PageUp) => 250,
                    _ => -250,
                };
                self.engine
                    .wheel(self.mouse.0 as i32, self.mouse.1 as i32, delta);
                return;
            }
            Key::Character(text) if ctrl => match text.to_ascii_lowercase().as_str() {
                "a" => EditKey::All,
                "c" => EditKey::Copy,
                "v" => EditKey::Paste,
                _ => return,
            },
            _ if !ctrl && !self.mods.alt_key() => {
                if let Some(value) = event.text.as_deref() {
                    self.engine.model.enter_text(value);
                }
                return;
            }
            _ => return,
        };
        self.engine.key_edit(key, shift)
    }
    fn setup(&mut self, ev: &ActiveEventLoop) -> Result<(), String> {
        let desktop = self.engine.model.simulator;
        let mut attrs = Window::default_attributes()
            .with_title(if desktop {
                "모모 · DeskPet OS 1.0 · PC 시뮬레이터"
            } else {
                "DeskPet OS 1.0"
            })
            .with_inner_size(LogicalSize::new(800., 480.))
            .with_min_inner_size(PhysicalSize::new(320, 240))
            .with_resizable(desktop)
            .with_decorations(desktop);
        if !desktop {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)))
        } else if let Some(screen) = ev.primary_monitor() {
            let max = screen.size();
            let preset = preset_from_environment().filter(|size| {
                *size == max || (size.width + 16 <= max.width && size.height + 65 <= max.height)
            });
            self.override_size = preset.is_some();
            if preset == Some(max) {
                attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(Some(screen))));
            } else {
                attrs =
                    attrs.with_inner_size(preset.unwrap_or_else(|| {
                        default_size(max.width, max.height, screen.scale_factor())
                    }));
            }
        }
        self.reporting = None;
        self.report_at = 0;
        self.selected = None;
        let window = Arc::new(
            ev.create_window(attrs)
                .map_err(|_| "모모 화면을 시작하지 못했어요.")?,
        );
        window.set_cursor_visible(desktop);
        let context =
            Context::new(window.clone()).map_err(|_| "그래픽 환경을 초기화하지 못했어요.")?;
        let surface = Surface::new(&context, window.clone())
            .map_err(|_| "네이티브 화면을 만들지 못했어요.")?;
        window.request_redraw();
        self.display = Some(Display {
            window,
            surface,
            _context: context,
            size: (0, 0),
        });
        self.engine.model.needs_redraw = true;
        Ok(())
    }
}
impl ApplicationHandler for Native {
    fn resumed(&mut self, ev: &ActiveEventLoop) {
        if self.display.is_none() {
            if let Err(e) = self.setup(ev) {
                self.failure = Some(e);
                self.close(ev)
            }
        }
        self.visible();
    }
    fn suspended(&mut self, ev: &ActiveEventLoop) {
        self.engine.model.set_visible(false);
        self.pump(ev);
        self.display = None;
    }
    fn window_event(&mut self, ev: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.display.as_ref().is_none_or(|d| d.window.id() != id) || self.stopped {
            return;
        }
        let now = self.now();
        self.engine.tick(now);
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                self.close(ev);
                return;
            }
            WindowEvent::Occluded(flag) => {
                self.occluded = flag;
                self.visible()
            }
            WindowEvent::Focused(false) => {
                self.touch = None;
                self.engine.pointer_end(None)
            }
            WindowEvent::Moved(_) if self.engine.model.simulator => {
                let monitor = mode_list_for(&self.display.as_ref().unwrap().window);
                if self.last_monitor != Some(monitor) {
                    self.last_monitor = Some(monitor);
                    self.reporting = None;
                    self.report_at = now + 130;
                    self.engine.model.needs_redraw = true;
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.reset_pointer();
                self.report_at = if self.reporting.is_none() {
                    0
                } else {
                    now + 95
                };
                self.visible();
                self.engine.model.needs_redraw = true
            }
            WindowEvent::RedrawRequested => {
                if self.engine.model.visible {
                    if let Err(e) = display_frame(self.display.as_mut().unwrap(), &mut self.engine)
                    {
                        self.failure = Some(e);
                        self.close(ev);
                        return;
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. }
                if now >= self.ignore_mouse_until && self.touch.is_none() =>
            {
                self.mouse = self.bounds().point(position.x, position.y);
                self.engine.pointer_move(
                    self.mouse.0.floor() as i32,
                    self.mouse.1.floor() as i32,
                    self.engine.model.simulator,
                );
            }
            WindowEvent::CursorLeft { .. } => {
                if self.touch.is_none() {
                    self.reset_pointer();
                }
                self.engine.model.hover = None;
                self.engine.model.needs_redraw = true
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if self.touch.is_none() && now >= self.ignore_mouse_until => {
                if state == ElementState::Pressed {
                    if !self.accepts(self.mouse) {
                        return;
                    }
                    self.engine
                        .pointer_down(self.mouse.0.floor() as i32, self.mouse.1.floor() as i32)
                } else {
                    self.engine
                        .pointer_end(self.accepts(self.mouse).then_some(self.mouse))
                }
            }
            WindowEvent::Touch(t) => {
                self.ignore_mouse_until = now + 350;
                self.engine.model.hover = None;
                let (x, y) = self.bounds().point(t.location.x, t.location.y);
                match t.phase {
                    TouchPhase::Started if self.touch.is_none() && self.accepts((x, y)) => {
                        self.touch = Some(t.id);
                        self.engine.pointer_down(x.floor() as i32, y.floor() as i32)
                    }
                    TouchPhase::Started => self.engine.pointer_end(None),
                    TouchPhase::Moved if self.touch == Some(t.id) => {
                        self.engine
                            .pointer_move(x.floor() as i32, y.floor() as i32, false)
                    }
                    TouchPhase::Ended if self.touch == Some(t.id) => {
                        self.touch = None;
                        self.engine
                            .pointer_end(self.accepts((x, y)).then_some((x, y)))
                    }
                    TouchPhase::Cancelled => {
                        self.touch = None;
                        self.engine.pointer_end(None)
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.accepts(self.mouse) => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, v) => (v * 55.).round() as i32,
                    MouseScrollDelta::PixelDelta(px) => {
                        (px.y / self.bounds().scale as f64).round() as i32
                    }
                };
                self.engine
                    .wheel(self.mouse.0.floor() as i32, self.mouse.1.floor() as i32, dy)
            }
            WindowEvent::ModifiersChanged(mods) => self.mods = mods.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.key(event),
            WindowEvent::Ime(Ime::Commit(text)) => self.engine.model.enter_text(&text),
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                if let Some(e) = &mut self.engine.model.keyboard {
                    e.preedit = text.chars().take(120).collect();
                    self.engine.model.needs_redraw = true
                }
            }
            _ => {}
        }
        self.pump(ev)
    }
    fn about_to_wait(&mut self, ev: &ActiveEventLoop) {
        if self.stopped {
            return;
        }
        self.engine.tick(self.now());
        for _ in 0..128 {
            match self.input.try_recv() {
                Ok(event) => self.engine.receive(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.close(ev);
                    return;
                }
            }
        }
        self.visible();
        self.apply_size();
        self.report_size();
        self.pump(ev);
        let m = &self.engine.model;
        if let Some(view) = &self.display {
            let editing = m.keyboard.is_some() && m.pending.is_none() && m.alert.is_none();
            if self.ime_allowed != editing {
                self.ime_allowed = editing;
                view.window.set_ime_allowed(editing)
            }
            if m.visible && m.needs_redraw {
                view.window.request_redraw()
            }
        }
        let interval = if !m.visible {
            100
        } else if m.pointer.is_some()
            || m.mic()
            || m.busy()
            || m.now < m.entry_at + 250
            || m.now < m.layer_at + 300
            || m.page == Page::Face
        {
            16
        } else {
            30
        };
        ev.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(interval),
        ));
    }
    fn exiting(&mut self, ev: &ActiveEventLoop) {
        if !self.stopped {
            self.engine.model.set_visible(false);
            self.pump(ev)
        }
    }
}

/// Run the display on the main thread. The caller owns all assistant and audio work.
pub fn run(simulator: bool, input: Receiver<Value>, output: Sender<Value>) -> Result<(), String> {
    let mut app = Native {
        display: None,
        engine: Engine::new(simulator)?,
        input,
        output,
        start: Instant::now(),
        touch: None,
        mouse: (-1., -1.),
        ignore_mouse_until: 0,
        mods: ModifiersState::default(),
        ime_allowed: false,
        occluded: false,
        stopped: false,
        failure: None,
        selected: None,
        selected_revision: 0,
        reporting: None,
        report_at: 0,
        override_size: false,
        last_monitor: None,
    };
    let event_loop = EventLoop::new().map_err(|_| "화면 이벤트 처리기를 시작하지 못했어요.")?;
    event_loop
        .run_app(&mut app)
        .map_err(|_| "화면 이벤트를 처리하지 못했어요.")?;
    match app.failure {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

#[cfg(test)]
mod mode_tests {
    use super::{mode_size, window_modes};

    #[test]
    fn monitor_edges_and_rotated_modes_remain_selectable() {
        for (w, h) in [(5120, 1440), (1440, 5120)] {
            let value = format!("{w}x{h}");
            assert!(window_modes(w, h).contains(&value));
            let size = mode_size(&value).unwrap();
            assert_eq!((size.width, size.height), (w, h));
        }
        assert!(!window_modes(1920, 1080).iter().any(|m| m == "5120x1440"));
        assert!(mode_size("5120x2880").is_none());
    }
}
