//! Backend-independent view state. Only acknowledged operations update saved data.
use crate::art::Motion;
use crate::book::Notebook;
use crate::draw::R;
use crate::input::{Editor, Key, Lang, Target};
use chrono::{DateTime, FixedOffset, Utc};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use tiny_skia::Pixmap;

pub trait Json {
    fn txt(&self, key: &str) -> &str;
    fn yes(&self, key: &str) -> bool;
    fn num(&self, key: &str) -> i64;
    fn amount(&self, key: &str) -> f64;
    fn list(&self, key: &str) -> &[Value];
}
impl Json for Value {
    fn txt(&self, key: &str) -> &str {
        self[key].as_str().unwrap_or_default()
    }
    fn yes(&self, key: &str) -> bool {
        self[key].as_bool().unwrap_or_default()
    }
    fn num(&self, key: &str) -> i64 {
        self[key].as_i64().unwrap_or_default()
    }
    fn amount(&self, key: &str) -> f64 {
        self[key].as_f64().unwrap_or_default()
    }
    fn list(&self, key: &str) -> &[Value] {
        self[key].as_array().map(Vec::as_slice).unwrap_or_default()
    }
}

pub fn kst() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap())
}
pub fn dow(n: u32) -> &'static str {
    ["월", "화", "수", "목", "금", "토", "일"][n as usize % 7]
}
pub fn coord_id(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| v.as_i64().map(|x| x.to_string()).unwrap_or_default())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Starting,
    Welcome,
    Wifi,
    Api,
    Face,
    Control,
    Abilities,
    Chat,
    Settings,
    Book,
    Check,
    Housing,
    Preview,
}
impl Page {
    pub fn index(self) -> Option<usize> {
        match self {
            Self::Chat => Some(0),
            Self::Book => Some(1),
            Self::Settings => Some(2),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Do(&'static str),
    N(&'static str, i64),
    S(&'static str, String),
    Vote(String, bool),
    Entry(Target),
    Key(Key),
    Slide(&'static str),
    Source(usize, usize),
    Row(i64, i64, bool),
}
#[derive(Clone)]
pub struct Hit {
    pub area: R,
    pub label: String,
    pub act: Action,
}
pub struct Scroll {
    pub area: R,
    pub name: &'static str,
    pub maximum: i32,
    pub offset: i32,
}
#[derive(Default)]
pub struct Layout {
    pub hits: Vec<Hit>,
    pub scrolls: Vec<Scroll>,
}
impl Layout {
    pub fn at(&self, x: i32, y: i32) -> Option<&Hit> {
        self.hits.iter().rev().find(|hit| hit.area.has(x, y))
    }
    pub fn scroller(&self, x: i32, y: i32) -> Option<&Scroll> {
        self.scrolls.iter().rev().find(|s| s.area.has(x, y))
    }
    #[cfg(test)]
    pub fn find(&self, label: &str) -> Option<&Hit> {
        self.hits.iter().rev().find(|hit| hit.label == label)
    }
    pub fn reset(&mut self) {
        self.hits.clear();
        self.scrolls.clear();
    }
}
pub struct Pointer {
    pub start: (i32, i32),
    pub pos: (i32, i32),
    pub since: u64,
    pub act: Option<Action>,
    pub hit_area: R,
    pub scroll: Option<(&'static str, i32, i32)>,
    pub dragged: bool,
    pub vertical: bool,
    pub next_repeat: u64,
    pub repeated: bool,
    pub offset: i32,
}

pub enum Dialog {
    Capability(String),
    Info {
        title: String,
        body: String,
        copy: Option<String>,
    },
    Confirm {
        title: String,
        body: String,
        yes: String,
        act: Action,
        danger: bool,
    },
    Choice {
        title: String,
        key: &'static str,
        items: Vec<(String, String)>,
        selected: String,
    },
}
pub struct Field {
    pub title: String,
    pub hint: String,
    pub value: String,
    pub language: Lang,
    pub limit: usize,
    pub secret: bool,
}
impl Field {
    pub fn new(title: &str, hint: &str, limit: usize, language: Lang, secret: bool) -> Self {
        Self {
            title: title.into(),
            hint: hint.into(),
            value: String::new(),
            language,
            limit,
            secret,
        }
    }
}
pub enum FormKind {
    Wifi,
    Credential(&'static str),
    Server,
}
pub struct Form {
    pub kind: FormKind,
    pub title: String,
    pub submit: String,
    pub note: String,
    pub fields: Vec<Field>,
}
pub enum Reply {
    Silent,
    Notify,
    Setup,
    WifiScan,
    Form(u64),
    Discovery,
    Settings(Value),
    Chat(String),
    Planner {
        close_editor: bool,
    },
    Confirm {
        id: String,
        delete_id: Option<i64>,
        allow: bool,
    },
    Ack(String),
    Ai(&'static str, u64),
    Backup,
    Voice,
    VoicePrivacy(&'static str),
}
pub struct InFlight {
    pub action: &'static str,
    pub feedback: Reply,
    pub expires: u64,
}
pub struct Toast {
    pub text: String,
    pub until: u64,
    pub error: bool,
}
pub(crate) struct CopyApproval {
    pub id: String,
    pub url: String,
    pub until: u64,
    pub confirmed: bool,
}
pub struct Photograph {
    pub value: Pixmap,
    pub until: u64,
}
pub struct Model {
    pub capability_group: usize,
    pub capability_query: String,
    pub offscreen: bool,
    pub visit: Option<crate::navigation::Visit>,
    pub deferred: Option<(Value, u64)>,
    pub dock_requested_until: u64,
    pub ai: crate::connection::Connection,
    pub simulator: bool,
    pub visible: bool,
    pub connected: bool,
    pub now: u64,
    pub time: DateTime<FixedOffset>,
    pub page: Page,
    pub expanded: [bool; 3],
    pub minimised: [bool; 3],
    pub entry_at: u64,
    pub state: Value,
    pub motion: Motion,
    pub dock_until: u64,
    pub dock_at: u64,
    pub dock_closed: Option<u64>,
    pub preview: usize,
    pub preview_from_settings: bool,
    pub chat_scroll_fixed: bool,
    pub sleep_at: Option<u64>,
    pub reaction: Option<(&'static str, u64)>,
    pub scroll: HashMap<&'static str, i32>,
    pub focus: Option<usize>,
    pub hover: Option<(i32, i32)>,
    pub pointer: Option<Pointer>,
    pub tab: &'static str,
    pub networks: Vec<Value>,
    pub wifi_info: String,
    pub search: bool,
    pub chat: String,
    pub partial: String,
    pub book: Notebook,
    pub keyboard: Option<Editor>,
    pub form: Option<Form>,
    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub layer_at: u64,
    pub form_id: u64,
    pub pending: Option<Value>,
    pub pending_at: u64,
    pub alert: Option<Value>,
    pub parked_alerts: HashSet<String>,
    pub alert_at: u64,
    pub decisions: VecDeque<String>,
    pub bell_ids: VecDeque<String>,
    pub warning: String,
    pub audio: Value,
    pub voice_requested: bool,
    pub held: bool,
    pub expect_photo: bool,
    pub(crate) copy_approval: Option<CopyApproval>,
    pub camera: bool,
    pub photo: Option<Photograph>,
    pub touches: Vec<(f32, f32)>,
    pub sliding: Option<(&'static str, i32)>,
    pub pending_ops: HashMap<u64, InFlight>,
    pub outgoing: VecDeque<Value>,
    pub next_id: u64,
    pub sent_ready: bool,
    pub notice_refresh: u64,
    pub last_tick: u64,
    pub needs_redraw: bool,
    pub last_paint: u64,
    pub last_release: Option<(Action, u64)>,
    pub dialog_opened: u64,
}
impl Model {
    pub fn new(simulator: bool) -> Self {
        Self {
            capability_group: 0,
            capability_query: String::new(),
            ai: Default::default(),
            offscreen: false,
            visit: None,
            deferred: None,
            dock_requested_until: 0,
            simulator,
            visible: true,
            connected: true,
            now: 0,
            time: kst(),
            page: Page::Starting,
            expanded: [false; 3],
            minimised: [false; 3],
            entry_at: 0,
            state: json!({}),
            motion: Motion::default(),
            dock_until: 0,
            dock_at: 0,
            dock_closed: None,
            preview: 0,
            preview_from_settings: false,
            chat_scroll_fixed: false,
            sleep_at: None,
            reaction: None,
            scroll: HashMap::new(),
            focus: None,
            hover: None,
            pointer: None,
            tab: "voice",
            networks: vec![],
            wifi_info: String::new(),
            search: false,
            chat: String::new(),
            partial: String::new(),
            book: Notebook::default(),
            keyboard: None,
            form: None,
            dialog: None,
            toast: None,
            layer_at: 0,
            form_id: 0,
            pending: None,
            pending_at: 0,
            alert: None,
            parked_alerts: HashSet::new(),
            alert_at: 0,
            decisions: VecDeque::new(),
            bell_ids: VecDeque::new(),
            warning: String::new(),
            audio: json!({}),
            voice_requested: false,
            held: false,
            expect_photo: false,
            copy_approval: None,
            camera: false,
            photo: None,
            touches: vec![],
            sliding: None,
            pending_ops: HashMap::new(),
            outgoing: VecDeque::new(),
            next_id: 1,
            sent_ready: false,
            notice_refresh: 0,
            last_tick: 0,
            needs_redraw: true,
            last_paint: 0,
            last_release: None,
            dialog_opened: 0,
        }
    }
    pub fn config(&self) -> &Value {
        &self.state["config"]
    }
    pub fn window_display(&self) -> bool {
        self.simulator || self.state["displayInfo"].txt("kind") == "window"
    }
    pub fn external_monitor(&self) -> bool {
        matches!(self.state["displayInfo"].txt("kind"), "hdmi" | "dp")
    }
    pub fn display_choice(&self, key: &str) -> &str {
        let saved = self.config().txt(key);
        match key {
            "displayMode" if deskpet_system::valid_mode(saved) => saved,
            "displayOutput" if matches!(saved, "hdmi" | "dsi") => saved,
            _ => "auto",
        }
    }
    pub fn display_ids(&self, key: &str) -> impl Iterator<Item = &str> {
        let info = &self.state["displayInfo"];
        let mode = key == "displayMode";
        let source = match key {
            "displayMode" => info.list("modes"),
            "displayOutput" if !self.window_display() => info.list("outputs"),
            _ => &[],
        };
        source
            .iter()
            .take(256)
            .filter_map(Value::as_str)
            .filter(move |id| {
                if mode {
                    *id != "auto" && deskpet_system::valid_mode(id)
                } else {
                    matches!(*id, "hdmi" | "dsi")
                }
            })
    }
    /// Keep the compositor's order, with Auto as an escape if a screen is unplugged.
    pub fn display_options(&self, key: &str) -> Vec<(String, String)> {
        if key == "displayOutput" && self.window_display() {
            return vec![];
        }
        let mut seen = std::collections::HashSet::new();
        let mut options = vec![("auto".into(), "자동".into())];
        if key == "displayAspect" {
            let info = &self.state["displayInfo"];
            let modes = self
                .display_ids("displayMode")
                .map(String::from)
                .collect::<Vec<_>>();
            for (ratio, mode) in deskpet_system::aspect_choices(
                &modes,
                info.num("width").max(0) as u32,
                info.num("height").max(0) as u32,
            ) {
                let text = format!("{ratio}  ·  {}", mode.replace('x', " × "));
                options.push((mode, text));
            }
            return options;
        }
        for id in self.display_ids(key).filter(|id| seen.insert(*id)) {
            let label = if key == "displayMode" {
                id.replace('x', " × ")
            } else {
                id.to_ascii_uppercase()
            };
            options.push((id.into(), label));
        }
        options
    }
    pub fn reduce(&self) -> bool {
        self.config().yes("reduceMotion")
    }
    pub fn solid(&self) -> bool {
        self.config().yes("reduceTransparency")
    }
    pub fn zoom(&self) -> bool {
        self.page.index().map(|i| self.expanded[i]).unwrap_or(false)
    }
    pub fn position(&self, name: &'static str) -> i32 {
        *self.scroll.get(name).unwrap_or(&0)
    }
    pub fn busy(&self) -> bool {
        (self.state.yes("busy") && !self.state.yes("voice"))
            || matches!(
                self.state.txt("phase"),
                "thinking" | "searching" | "speaking"
            )
            || self.audio.yes("playing")
    }
    pub fn mic(&self) -> bool {
        self.audio.yes("active") || self.voice_requested || self.state.yes("voice")
    }
    pub fn dock(&self) -> bool {
        self.now < self.dock_until
            && self.sleep_at.is_none()
            && (!self.busy() || self.now < self.dock_requested_until)
            && !self.mic()
    }
    pub fn setting(&self, name: &'static str) -> i32 {
        if let Some((key, value)) = self.sliding {
            if key == name {
                return value;
            }
        }
        self.config().num(name) as i32
    }
    pub fn waiting(&self, action: &str) -> bool {
        self.pending_ops.values().any(|p| p.action == action)
    }
    pub fn warning(&mut self, message: impl Into<String>) {
        self.toast = Some(Toast {
            text: message.into(),
            until: self.now + 4100,
            error: true,
        });
        self.needs_redraw = true;
    }
    pub fn success(&mut self, message: impl Into<String>) {
        self.toast = Some(Toast {
            text: message.into(),
            until: self.now + 2300,
            error: false,
        });
        self.needs_redraw = true;
    }
    pub fn info(&mut self, title: &str, body: impl Into<String>) {
        self.dialog = Some(Dialog::Info {
            title: title.into(),
            body: body.into(),
            copy: None,
        });
        self.open_layer();
    }
    pub fn ask(&mut self, title: &str, body: &str, yes: &str, act: Action, danger: bool) {
        self.dialog = Some(Dialog::Confirm {
            title: title.into(),
            body: body.into(),
            yes: yes.into(),
            act,
            danger,
        });
        self.open_layer();
    }
    pub fn choose(
        &mut self,
        title: &str,
        key: &'static str,
        items: Vec<(String, String)>,
        selected: &str,
    ) {
        self.dialog = Some(Dialog::Choice {
            title: title.into(),
            key,
            items,
            selected: selected.into(),
        });
        self.open_layer();
    }
    pub fn open_layer(&mut self) {
        self.ai.reveal_until = 0;
        self.layer_at = self.now;
        self.dialog_opened = self.now;
        self.scroll.remove("sheet");
        self.focus = None;
        self.pointer = None;
        self.toast = None;
        self.needs_redraw = true;
    }
    pub fn has_layer(&self) -> bool {
        self.pending.is_some()
            || self.alert.is_some()
            || self.keyboard.is_some()
            || self.dialog.is_some()
            || self.form.is_some()
            || self.photo.is_some()
            || self.camera
            || self.ai.login.is_some()
    }
    pub fn show(&mut self, page: Page) {
        self.ai.reveal_until = 0;
        self.preview_from_settings = self.page == Page::Settings
            && matches!(page, Page::Preview | Page::Check | Page::Housing);
        self.page = page;
        self.focus = None;
        self.pointer = None;
        self.hover = None;
        self.toast = None;
        self.sliding = None;
        self.entry_at = self.now;
        self.needs_redraw = true;
        if let Some(i) = page.index() {
            self.minimised[i] = false
        }
    }
    pub fn set_dock(&mut self, show: bool) {
        if show {
            if self.dock_until <= self.now {
                self.dock_at = self.now
            }
            self.dock_until = self.now + 12000;
            self.dock_closed = None;
        } else {
            if self.dock_until > self.now {
                self.dock_closed = Some(self.now)
            }
            self.dock_until = 0;
        }
        self.needs_redraw = true;
    }
    pub fn home(&mut self, show_dock: bool) {
        self.sleep_at = None;
        self.show(Page::Face);
        self.set_dock(show_dock);
    }
    pub fn current_mood(&self) -> &str {
        if self.alert.is_some() {
            return "alert";
        }
        if matches!(self.page, Page::Preview | Page::Housing) {
            return crate::art::MOODS[self.preview].0;
        }
        if let Some(ts) = self.sleep_at {
            return if self.now < ts + 1250 {
                "sleepy"
            } else {
                "sleep"
            };
        }
        if !self.connected {
            return "offline";
        }
        if self.audio.yes("playing") {
            return "speaking";
        }
        if self.busy() {
            return self.state.txt("phase");
        }
        if self.audio.yes("capturing") {
            return "listening";
        }
        if let Some((mood, until)) = self.reaction {
            if until > self.now {
                return mood;
            }
        }
        if self.page == Page::Face && !self.state.yes("online") && !self.embedded_chat() {
            return "offline";
        }
        "idle"
    }
    pub fn op(&mut self, op: &'static str) {
        let id = self.next_id;
        self.next_id += 1;
        self.outgoing.push_back(json!({"op":op,"id":id}));
    }
    pub fn request(&mut self, action: &'static str, mut args: Value, feedback: Reply) {
        if !self.connected && action != "voice_stop" {
            self.warning("비서 서비스에 다시 연결하고 있어요.");
            return;
        }
        if self.pending_ops.len() >= 24 && !matches!(action, "voice_stop" | "stop" | "confirm") {
            self.warning("먼저 진행 중인 작업을 마쳐 주세요.");
            return;
        }
        if self.waiting(action) && !matches!(action, "settings" | "voice_stop" | "stop" | "planner")
        {
            return;
        }
        if !args.is_object() {
            args = json!({})
        }
        args["action"] = Value::String(action.into());
        let id = self.next_id;
        self.next_id += 1;
        self.pending_ops.insert(
            id,
            InFlight {
                action,
                feedback,
                expires: self.now + 60000,
            },
        );
        self.outgoing
            .push_back(json!({"id":id,"op":"action","body":args}));
        self.needs_redraw = true;
    }
    pub fn change(&mut self, key: &str, v: Value) {
        if matches!(key, "brightness" | "rotation") && self.external_monitor() {
            return;
        }
        let values = if key == "displayOutput" {
            json!({"displayOutput":v,"displayMode":"auto"})
        } else {
            json!({(key):v})
        };
        self.request(
            "settings",
            json!({"values":values}),
            Reply::Settings(values),
        );
    }
}
