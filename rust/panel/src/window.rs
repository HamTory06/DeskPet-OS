//! Native Windows and Wayland host. All drawing is software rendered, no display server of our own.
use crate::draw::{H, W};
use crate::engine::Engine;
use crate::input::Key as EditKey;
use crate::model::Page;
use serde_json::Value;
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
#[derive(Clone, Copy)]
pub struct Bounds {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
}
impl Bounds {
    pub fn new(width: u32, height: u32) -> Self {
        let scale = (width as f64 / W as f64).min(height as f64 / H as f64);
        let w = (W as f64 * scale).round().max(1.) as u32;
        let h = (H as f64 * scale).round().max(1.) as u32;
        Self {
            left: (width as i32 - w as i32) / 2,
            top: (height as i32 - h as i32) / 2,
            width: w,
            height: h,
        }
    }
    pub fn point(self, x: f64, y: f64) -> (f32, f32) {
        (
            ((x - self.left as f64) * W as f64 / self.width as f64) as f32,
            ((y - self.top as f64) * H as f64 / self.height as f64) as f32,
        )
    }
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
        display.size = (width, height)
    }
    if engine.model.needs_redraw {
        engine.draw()
    }
    let source = engine.canvas.image.data();
    let mut buffer = display
        .surface
        .buffer_mut()
        .map_err(|_| "화면 메모리에 연결하지 못했어요.")?;
    if width == W as u32 && height == H as u32 {
        for (out, rgba) in buffer.iter_mut().zip(source.as_chunks::<4>().0) {
            *out = u32::from_le_bytes([rgba[2], rgba[1], rgba[0], 0]);
        }
    } else {
        let area = Bounds::new(width, height);
        buffer.fill(0);
        for y in 0..area.height as usize {
            let row = (y * H as usize / area.height as usize) * W as usize;
            let offset = (area.top as usize + y) * width as usize + area.left as usize;
            for x in 0..area.width as usize {
                let p = (row + x * W as usize / area.width as usize) * 4;
                buffer[offset + x] =
                    u32::from_le_bytes([source[p + 2], source[p + 1], source[p], 0])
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
}
impl Native {
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    fn bounds(&self) -> Bounds {
        let size = self.display.as_ref().unwrap().window.inner_size();
        Bounds::new(size.width, size.height)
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
            .with_min_inner_size(LogicalSize::new(640., 384.))
            .with_decorations(desktop);
        if !desktop {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)))
        }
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
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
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
                self.engine.model.hover = None;
                self.engine.model.needs_redraw = true
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if self.touch.is_none() && now >= self.ignore_mouse_until => {
                if state == ElementState::Pressed {
                    self.engine
                        .pointer_down(self.mouse.0.floor() as i32, self.mouse.1.floor() as i32)
                } else {
                    self.engine.pointer_end(Some(self.mouse))
                }
            }
            WindowEvent::Touch(t) => {
                self.ignore_mouse_until = now + 350;
                self.engine.model.hover = None;
                let (x, y) = self.bounds().point(t.location.x, t.location.y);
                match t.phase {
                    TouchPhase::Started if self.touch.is_none() => {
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
                        self.engine.pointer_end(Some((x, y)))
                    }
                    TouchPhase::Cancelled => {
                        self.touch = None;
                        self.engine.pointer_end(None)
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, v) => (v * 55.).round() as i32,
                    MouseScrollDelta::PixelDelta(px) => px.y.round() as i32,
                };
                self.engine
                    .wheel(self.mouse.0 as i32, self.mouse.1 as i32, dy)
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
