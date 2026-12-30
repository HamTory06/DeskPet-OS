//! Local assistant. Model calls propose work; only a current, explicit decision
//! can disclose notebook entries, delete them, capture photos or change power.
use crate::{lock, Result, VERSION};
use base64::Engine;
use chrono::Utc;
use deskpet_agent::{Agent, ChatEndpoint, Host, Input, Job};
use deskpet_device::{
    hardware::Hardware,
    settings::{nonce, validate_key, Settings},
};
use deskpet_panel::service_text;
use deskpet_planner::Planner;
use deskpet_providers::{Manager, Profile};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Arc, Mutex, Weak,
    },
    thread,
    time::{Duration, Instant},
};

const BUSY: &str = "먼저 진행 중인 작업을 마쳐 주세요.";
const REVIEW: &str = "먼저 확인창에서 선택해 주세요.";
const EXPIRED: &str = "만료됐거나 이미 처리한 확인 요청이에요.";
const DAMAGED: &str =
    "수첩 무결성 오류 · 원본을 보존했어요. 복구 전에는 수첩과 알림이 동작하지 않아요.";
const BAD: &str = "입력값을 확인해 주세요.";
const STOPPED: &str = "요청을 중단했어요.";
const MUTED: &str = "설정에서 AI 연결과 대화 전송 권한을 확인해 주세요.";
const OFFLINE: &str = "오프라인에서는 이 연결을 사용할 수 없어요.";
const MAX_HISTORY: usize = 32;

#[derive(Default)]
struct Hub {
    streams: Mutex<HashMap<u64, SyncSender<Value>>>,
    serial: AtomicU64,
}
pub struct Subscription {
    hub: Weak<Hub>,
    id: u64,
    pub queue: Receiver<Value>,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(h) = self.hub.upgrade() {
            lock(&h.streams).remove(&self.id);
        }
    }
}
impl Hub {
    fn send(&self, event: Value) {
        lock(&self.streams).retain(|_, s| s.try_send(event.clone()).is_ok());
    }
    fn listen(self: &Arc<Self>) -> Result<Subscription> {
        let mut list = lock(&self.streams);
        if list.len() >= 5 {
            return Err("이미 열려 있는 모모 화면을 확인해 주세요.".into());
        }
        let id = self.serial.fetch_add(1, Ordering::Relaxed);
        let (tx, queue) = mpsc::sync_channel(160);
        list.insert(id, tx);
        Ok(Subscription {
            hub: Arc::downgrade(self),
            id,
            queue,
        })
    }
}

enum Decision {
    Async(SyncSender<bool>),
    ChangeItem(String, Value),
    DeleteHistory,
    Power(String),
    Photo,
    SaveKey(String, String),
    Set(Value),
    Restore(Value),
    Provider(Box<Profile>),
}

struct Pending {
    public: Value,
    expires: Instant,
    decision: Decision,
}
struct Room {
    pending: Option<Pending>,
    history: VecDeque<Value>,
    phase: String,
    job: Option<SyncSender<Input>>,
    voice: bool,
    hold: bool,
    camera: bool,
}
impl Room {
    fn refuse(&mut self) {
        if let Some(Pending {
            decision: Decision::Async(tx),
            ..
        }) = self.pending.take()
        {
            let _ = tx.try_send(false);
        }
    }
}
pub struct Assistant {
    prefs: Mutex<Settings>,
    endpoints: Manager,
    planner: Option<Planner>,
    agent: Agent,
    pub hardware: Hardware,
    room: Mutex<Room>,
    commands: Mutex<()>,
    cancelled: AtomicBool,
    pub exiting: Arc<AtomicBool>,
    hub: Arc<Hub>,
    id: String,
    pub display_ready: Mutex<Option<Instant>>,
    pub display_count: Mutex<u32>,
    screen: Mutex<Value>,
    display_revision: AtomicU64,
    nav: Mutex<Option<system::Navigation>>,
}
mod display;
mod system;
struct Chat<'a>(&'a Assistant, deskpet_providers::Conversation<'a>);
impl ChatEndpoint for Chat<'_> {
    fn complete(&self, messages: &[Value], tools: &[Value]) -> Result<Value> {
        self.1.complete(messages, tools, || self.0.cancelled())
    }
}
enum Work {
    Chat(String),
    Voice,
    Search(String),
    Photo,
}

fn str_field<'a>(row: &'a Value, key: &str) -> Result<&'a str> {
    row[key].as_str().ok_or_else(|| BAD.into())
}
fn msg(s: &str) -> Result<Value> {
    Ok(json!({"message":s}))
}

impl Assistant {
    pub fn open(home: &Path, simulator: bool) -> Result<Arc<Self>> {
        let mut prefs = Settings::open(home, deskpet_agent::validate_servers)?;
        let endpoints = Manager::open(home, &prefs.credentials());
        if endpoints.damaged() {
            prefs
                .warning
                .push_str(" AI 연결 파일을 복구하기 전에는 외부 AI를 사용하지 않아요.");
        }
        let planner = Planner::open(&home.join("notebook.sqlite3")).ok();
        if let Some(p) = &planner {
            p.set_language(prefs.public()["language"].as_str().unwrap_or("ko"));
        } else {
            prefs.warning.push_str(DAMAGED);
        }
        let agent = Agent::open(home)?;
        let instance = Self {
            prefs: Mutex::new(prefs),
            endpoints,
            planner,
            agent,
            hardware: Hardware::new(home, simulator),
            commands: Mutex::new(()),
            room: Mutex::new(Room {
                pending: None,
                history: VecDeque::new(),
                phase: "idle".into(),
                job: None,
                voice: false,
                hold: false,
                camera: false,
            }),
            cancelled: AtomicBool::new(false),
            exiting: Arc::new(AtomicBool::new(false)),
            hub: Arc::new(Hub::default()),
            id: nonce()?,
            display_ready: Mutex::new(None),
            display_count: Mutex::new(0),
            screen: Mutex::new(Value::Null),
            display_revision: AtomicU64::new(0),
            nav: Mutex::new(None),
        };
        Ok(Arc::new(instance))
    }

    pub fn start(self: &Arc<Self>) {
        let app = Arc::clone(self);
        thread::spawn(move || {
            let mut tick = 0u64;
            while !app.stopping() {
                if app.hardware.refresh(tick % 20 == 0) {
                    app.refresh()
                }
                if tick == 0 && !app.hardware.simulator {
                    let v = app.config()["brightness"].as_u64().unwrap_or(80);
                    let _ = app.hardware.brightness(v);
                }
                tick = tick.wrapping_add(1);
                for _ in 0..60 {
                    if app.stopping() {
                        return;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
        });
        let app = Arc::clone(self);
        thread::spawn(move || {
            let mut previous = BTreeSet::new();
            while !app.stopping() {
                app.expire();
                if let Some(book) = &app.planner {
                    match book.due() {
                        Ok(rows) => {
                            let ids = rows
                                .iter()
                                .filter_map(|a| a["id"].as_i64())
                                .collect::<BTreeSet<_>>();
                            if let Some(row) = rows.iter().find(|a| {
                                a["id"].as_i64().is_some_and(|id| !previous.contains(&id))
                            }) {
                                if lock(&app.prefs).setup {
                                    app.hub.send(json!({"type":"alert","alert":row}));
                                }
                                app.refresh();
                            }
                            previous = ids;
                        }
                        Err(e) => app.hub.send(json!({"type":"error","message":e})),
                    }
                }
                for _ in 0..10 {
                    if app.stopping() {
                        return;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
        });
        #[cfg(target_os = "linux")]
        if !self.hardware.simulator {
            let app = Arc::clone(self);
            thread::spawn(move || {
                deskpet_device::hardware::watch_gpio(&app.hardware, &app.exiting, || app.touch())
            });
        }
    }
    pub fn shutdown(&self) {
        self.exiting.store(true, Ordering::Release);
        self.stop();
        lock(&self.hub.streams).clear();
    }
    pub fn stopping(&self) -> bool {
        self.exiting.load(Ordering::Acquire)
    }
    pub fn listen(&self) -> Result<Subscription> {
        self.hub.listen()
    }
    fn refresh(&self) {
        self.hub.send(json!({"type":"refresh"}));
    }
    fn touch(&self) {
        if lock(&self.prefs).setup && lock(&self.room).pending.is_none() {
            self.hub.send(json!({"type":"touch"}))
        }
    }
    pub fn config(&self) -> Value {
        let mut cfg = lock(&self.prefs).public();
        self.endpoints.display(&mut cfg);
        cfg
    }
    fn keys(&self) -> Value {
        self.endpoints
            .secrets_for_filters(lock(&self.prefs).credentials())
    }
    fn book(&self) -> Result<&Planner> {
        self.planner.as_ref().ok_or_else(|| DAMAGED.into())
    }
    pub fn status(&self) -> Value {
        let seen =
            lock(&self.display_ready).is_some_and(|i| i.elapsed() < Duration::from_secs(125));
        json!({"ok":!self.stopping(),"version":VERSION,"native":"rust","instance":self.id,
               "display":seen,"rotation":lock(&self.prefs).public()["rotation"]})
    }
    pub fn state(&self) -> Value {
        self.expire();
        // Snapshot job state before reading its results. Otherwise a worker
        // that finishes between the settings read and the room read can
        // report idle alongside an earlier (not yet confirmed) value.
        // Never hold the room lock during a database or hardware query.
        let session = {
            let r = lock(&self.room);
            json!({"pending":r.pending.as_ref().map(|p|&p.public),"history":r.history,
                   "phase":r.phase,"voice":r.voice,"busy":r.job.is_some(),
                   "input_hold":r.hold,"cameraActive":r.camera})
        };
        let (setup, mut warning, mut config, display_revision) = {
            let prefs = lock(&self.prefs);
            (
                prefs.setup,
                prefs.warning.clone(),
                prefs.public(),
                self.display_revision.load(Ordering::Relaxed),
            )
        };
        self.endpoints.display(&mut config);
        let data = self
            .planner
            .as_ref()
            .and_then(|p| Some((p.list().ok()?, p.due().ok()?)));
        let usable = data.is_some();
        if !usable && !warning.contains(DAMAGED) {
            warning.push_str(DAMAGED);
        }
        let (items, alerts) = data.unwrap_or_default();
        let language = config["language"].as_str().unwrap_or("ko");
        if !warning.is_empty() && language != "ko" {
            // Warning fragments are generated by the service. Never translate user data.
            for notice in [
                "설정을 읽지 못해 안전한 기본값으로 시작했어요. 백업을 확인하세요.",
                " 키 저장소를 읽지 못해 외부 연결을 중지했어요.",
                " AI 연결 파일을 복구하기 전에는 외부 AI를 사용하지 않아요.",
                "화면 연결 정보를 확인할 수 없어 자동 설정을 사용해요.",
                DAMAGED,
            ] {
                warning = warning.replace(notice, service_text(language, notice));
            }
        }
        let features = self.features(language);
        let network = self.hardware.link();
        let health = self.hardware.health();
        let mut result = json!({"version":VERSION,"native":"rust","simulator":self.hardware.simulator,
               "setup":setup,"config":config,"capabilities":features,"online":!network.address.is_empty(),"ip":network.address,
               "wifi":network.wifi,"simulatedOffline":self.hardware.offline.load(Ordering::Relaxed),
               "displayInfo":self.display_state(),"displayRevision":display_revision,"health":health,"notebookAvailable":usable,"items":items,"alerts":alerts,"warning":warning});
        if let (Some(fields), Value::Object(session)) = (result.as_object_mut(), session) {
            fields.extend(session);
        }
        result
    }
    fn remember(&self, role: &str, text: &str, sources: Value) {
        let mut r = lock(&self.room);
        if r.history.len() >= MAX_HISTORY {
            r.history.pop_front();
        }
        r.history.push_back(json!({"role":role,"text":text.chars().take(8000).collect::<String>(),"sources":sources}));
    }
    fn expire(&self) {
        let mut room = lock(&self.room);
        if room
            .pending
            .as_ref()
            .is_some_and(|p| p.expires <= Instant::now())
        {
            room.refuse();
            self.refresh()
        }
    }
    fn review_action(&self, title: &str, description: &str, kind: &str, url: Option<&str>) -> bool {
        let (tx, rx) = mpsc::sync_channel(1);
        if self
            .offer_action(title, description, kind, Decision::Async(tx), url)
            .is_err()
        {
            return false;
        }
        loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(v) => return v && !self.cancelled(),
                Err(mpsc::RecvTimeoutError::Disconnected) => return false,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if self.cancelled() {
                return false;
            }
            self.expire()
        }
    }
    fn offer(&self, title: &str, detail: &str, kind: &str, decision: Decision) -> Result<Value> {
        self.offer_action(title, detail, kind, decision, None)
    }
    fn offer_action(
        &self,
        title: &str,
        detail: &str,
        kind: &str,
        decision: Decision,
        url: Option<&str>,
    ) -> Result<Value> {
        if (kind == "copy_source") != url.is_some() {
            return Err(BAD.into());
        }
        let lang = self.language();
        let title = service_text(&lang, title);
        let detail = service_text(&lang, detail);
        let mut room = lock(&self.room);
        if room.pending.is_some() {
            return Err(REVIEW.into());
        }
        if matches!(decision, Decision::Async(_)) && self.cancelled() {
            return Err(STOPPED.into());
        }
        let mut meta = json!({"id":nonce()?,"title":title,"detail":detail,"kind":kind,"expires":Utc::now().timestamp()+90});
        if let Some(url) = url {
            meta["url"] = json!(url);
        }
        room.pending = Some(Pending {
            public: meta.clone(),
            expires: Instant::now() + Duration::from_secs(90),
            decision,
        });
        self.hub.send(json!({"type":"confirm","pending":meta}));
        Ok(json!({"pending":meta}))
    }
    fn decide(self: &Arc<Self>, id: &str, allow: bool) -> Result<Value> {
        self.expire();
        let decision = {
            let mut room = lock(&self.room);
            if room.pending.as_ref().is_none_or(|p| p.public["id"] != id) {
                return Err(EXPIRED.into());
            }
            room.pending.take().ok_or(EXPIRED)?.decision
        };
        self.refresh();
        if let Decision::Async(tx) = decision {
            tx.try_send(allow).map_err(|_| EXPIRED)?;
            return Ok(json!({}));
        }
        if !allow {
            return msg("취소했어요.");
        }
        let result = match decision {
            Decision::DeleteHistory => {
                lock(&self.room).history.clear();
                self.book().map(|p| p.clear_context()).ok();
                self.agent.clear();
                msg("대화를 지웠어요.")
            }
            Decision::ChangeItem(name, args) => self.book()?.execute(&name, &args),
            Decision::Power(mode) => {
                self.hardware.power(&mode)?;
                msg(if self.hardware.simulator {
                    "PC 전원은 그대로 유지돼요."
                } else {
                    "전원 요청을 전달했어요."
                })
            }
            Decision::Photo => self.launch(Work::Photo),
            Decision::SaveKey(name, value) => self.set_key(&name, &value),
            Decision::Set(fields) => self.settings(fields, true),
            Decision::Provider(p) => {
                // Any change of provider, token, endpoint or model invalidates the
                // previous user's sharing choice and resets the AI context.
                lock(&self.prefs).change(&json!({"mic":false,"share":false}), false, false)?;
                self.agent.clear();
                let local = p.on_device();
                self.endpoints.store(*p)?;
                msg(if local {
                    "내장 AI를 선택했어요. 대화하려면 허용을 켜 주세요."
                } else {
                    "AI 연결 설정을 적용했어요."
                })
            }
            Decision::Restore(fields) => self.settings(fields, false),
            Decision::Async(_) => unreachable!(),
        };
        self.refresh();
        result
    }
    fn set_key(&self, name: &str, val: &str) -> Result<Value> {
        if name == "openai" {
            lock(&self.prefs).change(&json!({"mic":false,"share":false}), false, false)?;
            self.agent.clear();
            self.endpoints.replace_openai_key(val)?;
            if lock(&self.prefs).public()["openai"] == true {
                lock(&self.prefs).set_key("openai", "")?;
            }
        } else {
            lock(&self.prefs).set_key(name, val)?;
        }
        self.refresh();
        msg(if val.is_empty() {
            "키를 해제했어요."
        } else {
            "키를 저장했어요."
        })
    }
    fn settings(&self, values: Value, internal: bool) -> Result<Value> {
        let values = self.display_request(values)?;
        let mut prefs = lock(&self.prefs);
        prefs.change(&values, false, internal)?;
        // Track explicit choices independently of window drags, F11 and
        // compositor reports. Re-selecting the current preset must apply it.
        if values.get("displayMode").is_some() {
            self.display_revision.fetch_add(1, Ordering::Relaxed);
        }
        drop(prefs);
        if let Some(lang) = values["language"].as_str() {
            if let Some(p) = &self.planner {
                p.set_language(lang)
            }
            self.agent.clear()
        }
        if values["share"] == false {
            self.agent.clear();
        }
        let backlight = values["brightness"]
            .as_u64()
            .is_none_or(|v| self.hardware.brightness(v));
        self.refresh();
        msg(if backlight {
            "설정을 저장했어요."
        } else {
            "설정은 저장했지만 화면 밝기를 조절할 수 없어요."
        })
    }
    pub fn stop(&self) {
        self.cancelled.store(true, Ordering::Release);
        let mut room = lock(&self.room);
        room.refuse();
        if let Some(tx) = &room.job {
            let _ = tx.try_send(Input::Stop);
        }
        self.hub.send(json!({"type":"interrupt"}));
        self.refresh();
    }
    pub fn disconnect(&self) {
        *lock(&self.display_ready) = None;
        *lock(&self.screen) = Value::Null;
        let r = lock(&self.room);
        let stop = r.voice || r.pending.is_some() || r.job.is_some();
        drop(r);
        if stop {
            self.stop()
        }
    }
    fn permitted(&self, voice: bool) -> Result<()> {
        if self.hardware.offline.load(Ordering::Relaxed) {
            return Err(OFFLINE.into());
        }
        let p = self.endpoints.active();
        if voice && p.provider() != "openai" {
            return Err("음성은 OpenAI Realtime 연결에서 지원해요.".into());
        }
        let c = self.config();
        if c["share"] != true || voice && c["mic"] != true {
            return Err(MUTED.into());
        }
        p.ensure(true)
    }
    fn launch(self: &Arc<Self>, work: Work) -> Result<Value> {
        let voice = matches!(work, Work::Voice);
        if voice {
            self.permitted(true)?
        }
        let (tx, rx) = mpsc::sync_channel(22);
        {
            let mut r = lock(&self.room);
            if r.pending.is_some() || r.job.is_some() || self.stopping() {
                return Err(BUSY.into());
            }
            self.cancelled.store(false, Ordering::Release);
            r.job = Some(tx);
            r.voice = voice;
            r.hold = false;
            r.phase = if voice { "connecting" } else { "thinking" }.into();
        }
        if voice {
            self.hub.send(json!({"type":"voice","active":true}));
        }
        self.refresh();
        let app = Arc::clone(self);
        let thread = thread::Builder::new()
            .name("momo-job".into())
            .spawn(move || {
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.run(work, rx)))
                        .unwrap_or_else(|_| Err("요청을 처리하지 못했어요.".into()));
                if let Err(problem) = result {
                    if !app.cancelled() {
                        let problem = service_text(&app.language(), &problem);
                        app.remember("assistant", problem, json!([]));
                        app.hub.send(json!({"type":"error","message":problem}));
                    }
                }
                {
                    let mut r = lock(&app.room);
                    r.job = None;
                    r.voice = false;
                    r.hold = false;
                    r.camera = false;
                    r.phase = "idle".into();
                    if matches!(
                        r.pending.as_ref().map(|v| &v.decision),
                        Some(Decision::Async(_))
                    ) {
                        r.refuse();
                    }
                }
                if voice {
                    app.hub.send(json!({"type":"voice","active":false}));
                }
                app.hub.send(json!({"type":"phase","phase":"idle"}));
                app.refresh();
            });
        if thread.is_err() {
            let mut r = lock(&self.room);
            r.job = None;
            r.voice = false;
            r.phase = "idle".into();
            if voice {
                self.hub.send(json!({"type":"voice","active":false}));
            }
            return Err(BUSY.into());
        }
        Ok(json!({}))
    }

    fn run(&self, work: Work, rx: Receiver<Input>) -> Result<()> {
        let cfg = self.config();
        let keys = self.keys();
        match work {
            Work::Voice => {
                self.permitted(true)?;
                self.agent.run(self, &cfg, &keys, Job::Voice, rx)
            }
            Work::Photo => {
                if cfg["camera"] != true {
                    return Err("카메라 사용 허용을 확인하세요.".into());
                }
                lock(&self.room).camera = true;
                self.hub.send(json!({"type":"camera","active":true}));
                let shot = self.hardware.photo();
                if let Ok(bytes) = &shot {
                    if !self.cancelled() && self.config()["camera"] == true {
                        self.hub.send(json!({"type":"photo","jpeg":bytes}));
                    }
                }
                lock(&self.room).camera = false;
                self.hub.send(json!({"type":"camera","active":false}));
                shot.map(|_| ())
            }
            Work::Search(q) => {
                if self.hardware.offline.load(Ordering::Relaxed) {
                    return Err(OFFLINE.into());
                }
                if self.endpoints.contains_secret(&q) {
                    return Err("키와 암호를 검색하지 마세요.".into());
                }
                self.agent.run(self, &cfg, &keys, Job::Search(q), rx)
            }
            Work::Chat(q) => {
                deskpet_agent::validate_text(&q, &keys)?;
                if self.endpoints.contains_secret(&q) {
                    return Err("대화에 인증 정보를 입력하지 마세요.".into());
                }
                let language = self.language();
                let planned = match deskpet_system::parse(&q, &language) {
                    Ok(steps) => steps,
                    Err(note) if note == deskpet_system::settings_notice(&language) => {
                        // A recognized Settings request never leaves the device.
                        // Login details and other private input were rejected above.
                        self.remember("user", &q, json!([]));
                        self.emit(json!({"type":"done","text":note,"sources":[]}));
                        return Ok(());
                    }
                    Err(error) => return Err(error),
                };
                if planned.is_empty() {
                    if let Some(query) = deskpet_system::public_search(&q, &language) {
                        return self.run(Work::Search(query), rx);
                    }
                }
                self.remember("user", &q, json!([]));
                self.refresh();
                if !planned.is_empty() {
                    return self.run_local_system(planned);
                }
                if self.planner.is_none()
                    && [
                        "수첩",
                        "일정",
                        "알림",
                        "기억",
                        "등록",
                        "알람",
                        "타이머",
                        "메모",
                        "할 일",
                        "미팅",
                        "calendar",
                        "task",
                        "remind",
                        "meeting",
                        "notes",
                        "alarm",
                        "timer",
                        "予定",
                        "手帳",
                        "提醒",
                        "日程",
                        "闹钟",
                    ]
                    .iter()
                    .any(|s| q.to_lowercase().contains(s))
                {
                    return Err(DAMAGED.into());
                }
                let plan = if let Some(p) = &self.planner {
                    p.parse(&q)?
                } else {
                    vec![]
                };
                if !plan.is_empty() {
                    let mut receipt = Vec::new();
                    for (op, args) in plan {
                        if self.cancelled() {
                            return Err(STOPPED.into());
                        }
                        let (data, before) = self.book()?.bind(&op, &args)?;
                        if op == "desk_action"
                            && data["action"] == "delete"
                            && !self.approve(
                                "수첩에서 삭제할까요?",
                                &format!(
                                    "{before}\n{}",
                                    service_text(&self.language(), "반복 항목은 전체가 삭제돼요.")
                                ),
                                "delete",
                            )
                        {
                            return Err("삭제를 취소했어요.".into());
                        }
                        if self.cancelled() {
                            return Err(STOPPED.into());
                        }
                        let result = self.book()?.execute(&op, &data)?;
                        receipt.push(
                            result["message"]
                                .as_str()
                                .ok_or("처리 결과를 확인할 수 없어요.")?
                                .to_owned(),
                        );
                        self.refresh();
                    }
                    self.emit(json!({"type":"done","text":receipt.join("\n"),"sources":[]}));
                    return Ok(());
                }
                self.permitted(false)?;
                let p = self.endpoints.prepare(self.endpoints.active())?;
                if p.provider() == "openai" {
                    self.agent.run(self, &cfg, &keys, Job::Text(q), rx)
                } else {
                    let chat = Chat(self, p.conversation(&self.language())?);
                    let mut cfg = cfg;
                    cfg["ai"]["model"] = json!(chat.1.resolve_model(|| self.cancelled())?);
                    if self.cancelled() {
                        return Err(STOPPED.into());
                    }
                    self.agent.run_chat(self, &cfg, &self.keys(), &q, &chat)
                }
            }
        }
    }

    fn feed(&self, cmd: Input) -> Result<Value> {
        let r = lock(&self.room);
        if !r.voice
            || self.cancelled()
            || (matches!(cmd, Input::Pcm(_)) && (r.pending.is_some() || r.hold))
        {
            return Ok(json!({"ignored":true}));
        }
        if let Some(tx) = &r.job {
            match tx.try_send(cmd) {
                Ok(()) => return Ok(json!({})),
                Err(TrySendError::Full(_)) => return Err("음성 입력이 지연되고 있어요.".into()),
                Err(TrySendError::Disconnected(_)) => {}
            }
        }
        Ok(json!({"ignored":true}))
    }

    pub fn action(self: &Arc<Self>, d: Value) -> Result<Value> {
        match self.invoke(d) {
            Ok(mut reply) => {
                if let Some(msg) = reply.get_mut("message") {
                    if let Some(s) = msg.as_str() {
                        *msg = json!(service_text(&self.language(), s));
                    }
                }
                Ok(reply)
            }
            Err(error) => Err(service_text(&self.language(), &error).into()),
        }
    }

    fn invoke(self: &Arc<Self>, d: Value) -> Result<Value> {
        let op = str_field(&d, "action")?;
        match op {
            "pcm" => {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(str_field(&d, "pcm")?)
                    .map_err(|_| BAD)?;
                if bytes.len() != deskpet_device::audio::PACKET {
                    return Err(BAD.into());
                }
                return self.feed(Input::Pcm(bytes));
            }
            "played" => {
                return self.feed(Input::Played(
                    d["ms"].as_u64().ok_or(BAD)?.min(70_000) as u32
                ))
            }
            "voice_stop" | "stop" => {
                let room = lock(&self.room);
                let voice = room.voice;
                let interrupt = op == "stop" && voice && !room.hold && room.pending.is_none();
                drop(room);
                if interrupt {
                    return self.feed(Input::Interrupt);
                }
                if op == "stop" || voice {
                    self.stop()
                }
                return Ok(json!({}));
            }
            "touch" => {
                self.touch();
                return Ok(json!({}));
            }
            _ => {}
        }
        // A direct stop from the user must remain possible while a job is
        // active. No other text can bypass the single-job or confirmation gate.
        if op == "chat" {
            let running = {
                let r = lock(&self.room);
                (r.job.is_some(), r.voice)
            };
            if running.0 {
                let text = str_field(&d, "text")?;
                let command = deskpet_system::parse(text, &self.language())?;
                if matches!(command.as_slice(),[(name,a)] if name=="os_control" && (a["action"]=="stop"||(running.1&&a["action"]=="voice_stop")))
                {
                    self.stop();
                    return Ok(json!({"stopRequested":true}));
                }
            }
        }
        let _single = lock(&self.commands);
        self.expire();
        if op == "confirm" {
            return self.decide(str_field(&d, "id")?, d["allow"].as_bool().ok_or(BAD)?);
        }
        if op == "ack" {
            if !self.book()?.ack(d["id"].as_i64().ok_or(BAD)?)? {
                return Err("확인할 알림이 없어요.".into());
            }
            self.refresh();
            return Ok(json!({}));
        }
        if op == "settings"
            && d["values"].as_object().is_some_and(|values| {
                !values.is_empty()
                    && values.iter().all(|(name, v)| {
                        matches!(name.as_str(), "mic" | "share" | "camera") && v == false
                    })
            })
        {
            self.stop();
            return self.settings(d["values"].clone(), false);
        }
        if lock(&self.room).pending.is_some() {
            return Err(REVIEW.into());
        }
        if op == "planner" {
            let name = str_field(&d, "name")?;
            let (args, old) = self.book()?.bind(name, &d["arguments"])?;
            if name == "desk_action" && args["action"] == "delete" {
                return self.offer(
                    "수첩에서 삭제할까요?",
                    &format!(
                        "{old}\n{}",
                        service_text(&self.language(), "반복 항목은 전체가 삭제돼요.")
                    ),
                    "delete",
                    Decision::ChangeItem(name.into(), args),
                );
            }
            let data = self.book()?.execute(name, &args)?;
            self.refresh();
            return Ok(data);
        }
        if lock(&self.room).job.is_some() {
            return Err(BUSY.into());
        }
        match op {
            "setup" => {
                lock(&self.prefs).change(&json!({}), true, false)?;
                self.refresh();
                Ok(json!({}))
            }
            "settings" => self.settings(d["values"].clone(), false),
            "key" => {
                let name = str_field(&d, "provider")?;
                let value = str_field(&d, "value")?;
                validate_key(name, value)?;
                if self.config()[name] == true {
                    let kind = service_text(
                        &self.language(),
                        if value.is_empty() { "삭제" } else { "교체" },
                    );
                    return self.offer(
                        "기존 키를 변경할까요?",
                        &format!("{name} · {kind}"),
                        "key",
                        Decision::SaveKey(name.into(), value.into()),
                    );
                }
                self.set_key(name, value)
            }
            "wifi_scan" => Ok(json!({"networks":self.hardware.scan()})),
            "wifi" => {
                self.hardware.connect(
                    str_field(&d, "ssid")?,
                    d.get("password")
                        .map(Value::as_str)
                        .unwrap_or(Some(""))
                        .ok_or(BAD)?,
                )?;
                self.refresh();
                msg(if self.hardware.simulator {
                    "모의 연결 완료"
                } else {
                    "네트워크에 연결됐어요."
                })
            }
            "test_api" => {
                let keys = self.keys();
                let text = self.agent.check_api(
                    keys["openai"]
                        .as_str()
                        .ok_or("먼저 OpenAI API 키를 입력하세요.")?,
                )?;
                msg(&text)
            }
            "ai_oauth_cancel" => {
                self.endpoints.cancel(str_field(&d, "id")?);
                msg("인증을 취소했어요.")
            }
            "ai_oauth_poll" => self.endpoints.poll(str_field(&d, "id")?),
            "ai_test" | "ai_models" | "ai_apply" | "ai_oauth_start" => {
                let fields = &d["ai"];
                let p = self.endpoints.candidate(fields)?;
                if op == "ai_apply" {
                    if fields["forget"] != true {
                        p.ensure(true)?;
                    }
                    if p.on_device() {
                        let language = self.language();
                        let title = service_text(&language, "내장 AI를 사용할까요?");
                        let note = service_text(
                            &language,
                            "이 기기에서만 대화해요. 적용하면 마이크와 대화 전송이 꺼져요.",
                        );
                        return self.offer(
                            title,
                            &format!("OpenBot · Qwen3 0.6B\n{note}"),
                            "ai",
                            Decision::Provider(Box::new(p)),
                        );
                    }
                    let headers = p.public()["headers"]
                        .as_array()
                        .map(|a| a.len())
                        .unwrap_or(0);
                    let notice = if fields["forget"] == true {
                        "저장한 인증 정보를 삭제해요."
                    } else {
                        "적용 후 대화 전송을 다시 허용해 주세요."
                    };
                    let language = self.language();
                    let (title, notice) = match language.as_str() {
                        "en" => (
                            "Apply AI connection?",
                            if fields["forget"] == true {
                                "Forget the saved credentials."
                            } else {
                                "Allow sharing again after applying."
                            },
                        ),
                        "ja" => (
                            "AI接続を適用しますか？",
                            if fields["forget"] == true {
                                "保存した認証情報を削除します。"
                            } else {
                                "適用後に送信を再度許可してください。"
                            },
                        ),
                        "zh-CN" => (
                            "应用AI连接？",
                            if fields["forget"] == true {
                                "将删除已保存的凭据。"
                            } else {
                                "应用后请重新授权发送对话。"
                            },
                        ),
                        _ => ("AI 연결을 적용할까요?", notice),
                    };
                    let detail = format!(
                        "{}  ·  {}\n{}\n{}  ·  {}  ·  Headers {}\n{}",
                        p.name(),
                        p.model(),
                        p.url(),
                        p.public()["auth"].as_str().unwrap_or_default(),
                        p.public()["header"].as_str().unwrap_or_default(),
                        headers,
                        notice
                    );
                    return self.offer(title, &detail, "ai", Decision::Provider(Box::new(p)));
                }
                if self.hardware.offline.load(Ordering::Relaxed) {
                    return Err(OFFLINE.into());
                }
                if op == "ai_oauth_start" {
                    return self.endpoints.begin(p);
                }
                let p = self.endpoints.prepare(p)?;
                if p.provider() == "openai" {
                    p.ensure(true)?;
                    self.agent.check_api(p.openai_key().ok_or(MUTED)?)?;
                    return Ok(json!({"message":"연결됨","models":[p.model()]}));
                }
                let names = p.models()?;
                if op == "ai_test" && !p.model().is_empty() && !names.iter().any(|m| m == p.model())
                {
                    return Err("모델 목록을 확인하고 사용 가능한 모델을 선택해 주세요.".into());
                }
                Ok(json!({"models":names,"message":"연결됨"}))
            }
            "discover" => Ok(json!({"tools":self.agent.discover(&self.config(),&self.keys())?})),
            "mcp_add" | "mcp_remove" => {
                let cfg = self.config();
                let mut endpoints = cfg["servers"].as_array().cloned().ok_or(BAD)?;
                let name = str_field(&d, "name")?;
                let (title, detail) = if op == "mcp_add" {
                    let mut add = json!({"name":name,"url":d["url"],"tools":d["tools"]});
                    if d["field"].as_str().is_some_and(|v| !v.is_empty()) {
                        add["field"] = d["field"].clone()
                    }
                    let s = add.to_string();
                    endpoints.push(add);
                    ("검색 서버를 등록할까요?", s)
                } else {
                    let n = endpoints.len();
                    endpoints.retain(|p| p["name"] != name);
                    if endpoints.len() == n {
                        return Err("등록한 서버 이름을 확인해 주세요.".into());
                    }
                    ("검색 서버를 지울까요?", name.to_string())
                };
                let mut update = json!({"servers":endpoints});
                if op == "mcp_remove" && cfg["provider"] == name {
                    update["provider"] = json!("auto")
                }
                lock(&self.prefs).merge(&update, true)?;
                self.offer(title, &detail, "mcp", Decision::Set(update))
            }
            "chat" | "search" => {
                let text = str_field(&d, if op == "chat" { "text" } else { "query" })?.trim();
                let max = if op == "chat" { 1800 } else { 180 };
                if text.is_empty() || text.chars().count() > max {
                    return Err(BAD.into());
                }
                if self.endpoints.contains_secret(text) {
                    return Err("키와 암호는 전용 설정에서만 입력해 주세요.".into());
                }
                self.launch(if op == "chat" {
                    Work::Chat(text.into())
                } else {
                    Work::Search(text.into())
                })
            }
            "voice_start" => self.launch(Work::Voice),
            "clear" => self.offer(
                "대화를 지울까요?",
                "대화와 참조를 지워요. 수첩과 기억은 유지돼요.",
                "delete",
                Decision::DeleteHistory,
            ),
            "power" => {
                let mode = str_field(&d, "mode")?;
                let title = match mode {
                    "reboot" => "다시 시작할까요?",
                    "poweroff" => "모모를 종료할까요?",
                    _ => return Err(BAD.into()),
                };
                let detail = if self.hardware.simulator {
                    "PC 전원을 변경하지 않는 시험 모드예요."
                } else {
                    "열려 있는 대화는 종료돼요."
                };
                self.offer(title, detail, "power", Decision::Power(mode.into()))
            }
            "photo" => {
                if self.config()["camera"] != true {
                    return Err("먼저 설정에서 카메라를 허용해 주세요.".into());
                }
                self.offer(
                    "사진 한 장을 촬영할까요?",
                    "이 기기 화면에서만 확인해요. 저장하거나 전송하지 않아요.",
                    "photo",
                    Decision::Photo,
                )
            }
            "backup" => {
                Ok(json!({"backup":lock(&self.prefs).backup()?,"message":"설정을 백업했어요."}))
            }
            "restore" => {
                let fields = self.restore_values(&d["backup"])?;
                self.offer(
                    "설정을 복원할까요?",
                    "화면과 소리 설정을 복원해요. 마이크와 카메라, 대화 전송은 꺼져요.",
                    "restore",
                    Decision::Restore(fields),
                )
            }
            "simulate_network" if self.hardware.simulator => {
                self.hardware
                    .offline
                    .store(d["offline"].as_bool().ok_or(BAD)?, Ordering::Relaxed);
                self.hardware.refresh(false);
                self.refresh();
                Ok(json!({}))
            }
            _ => Err(BAD.into()),
        }
    }
    pub fn language(&self) -> String {
        lock(&self.prefs).public()["language"]
            .as_str()
            .unwrap_or("ko")
            .into()
    }
}

impl Host for Assistant {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire) || self.stopping()
    }
    fn tools(&self) -> Value {
        let lang = self.language();
        let mut all = deskpet_planner::tools_for(&lang);
        if let (Some(list), Value::Array(extra)) =
            (all.as_array_mut(), deskpet_system::tools(&lang))
        {
            list.extend(extra);
        }
        all
    }
    fn system(&self, name: &str, args: &Value) -> Result<Value> {
        self.dispatch_os(name, args)
            .map_err(|err| service_text(&self.language(), &err).to_string())
    }
    fn bind(&self, name: &str, args: &Value) -> Result<(Value, String)> {
        self.book()?.bind(name, args)
    }
    fn execute(&self, name: &str, args: &Value) -> Result<Value> {
        if self.cancelled() {
            return Err(STOPPED.into());
        }
        let v = self.book()?.execute(name, args)?;
        self.refresh();
        Ok(v)
    }
    fn approve(&self, title: &str, description: &str, kind: &str) -> bool {
        self.review_action(title, description, kind, None)
    }
    fn emit(&self, event: Value) {
        if self.cancelled() {
            return;
        }
        match event["type"].as_str() {
            Some("phase") => {
                lock(&self.room).phase = event["phase"].as_str().unwrap_or("idle").into()
            }
            Some("input_hold") => lock(&self.room).hold = event["active"] == true,
            Some("user") => {
                self.remember(
                    "user",
                    event["text"].as_str().unwrap_or_default(),
                    json!([]),
                );
                self.refresh()
            }
            Some("done") if event["ephemeral"] != true => {
                self.remember(
                    "assistant",
                    event["text"].as_str().unwrap_or_default(),
                    event.get("sources").cloned().unwrap_or_else(|| json!([])),
                );
                self.refresh();
            }
            _ => {}
        }
        self.hub.send(event)
    }
}
