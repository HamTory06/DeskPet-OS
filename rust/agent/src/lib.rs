//! DeskPet's agent core. Audio and the on-device confirmation UI belong to the host.
//! No background network tasks, credential discovery or automatic replays.
#![forbid(unsafe_code)]
use serde_json::Value;

macro_rules! re {
    ($pattern:expr) => {{
        static PATTERN: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("static expression"));
        &*PATTERN
    }};
}
fn clip(s: &str, limit: usize) -> &str {
    s.char_indices().nth(limit).map_or(s, |(end, _)| &s[..end])
}

mod chat;
mod clock;
mod language;
use language::{Audience, Lang};
mod network;
mod openbot;
mod privacy;
mod schema;
mod search;
mod sources;
mod strict;
mod transport;
mod turn;
pub use privacy::{validate_external, validate_text};
pub use search::validate_servers;

/// Requested job. Only this invocation may use credentials supplied by the host.
pub enum Job {
    Text(String),
    Voice,
    Search(String),
}

/// One client command. PCM is little-endian signed 16-bit, 24 kHz mono.
pub enum Input {
    Pcm(Vec<u8>),
    Played(u32),
    Interrupt,
    Stop,
}

/// Application-owned capabilities. A model request is never an approval.
pub trait Host: Send + Sync {
    fn emit(&self, event: Value);
    fn approve(&self, title: &str, detail: &str, kind: &str) -> bool;
    fn cancelled(&self) -> bool;
    fn bind(&self, name: &str, args: &Value) -> Result<(Value, String), String>;
    fn execute(&self, name: &str, args: &Value) -> Result<Value, String>;
    /// Only the trusted host may request local approval and execute a named
    /// device operation. Older hosts explicitly deny this capability.
    fn system(&self, _name: &str, _args: &Value) -> Result<Value, String> {
        Err("이 기기에서는 해당 시스템 작업을 사용할 수 없어요.".into())
    }
    fn tools(&self) -> Value;
}

mod realtime;
mod socket;
mod system_tools;

use std::{
    collections::VecDeque,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
        Mutex,
    },
};

#[derive(Default)]
struct Context {
    generation: u64,
    scope: Option<Scope>,
    turns: VecDeque<(String, String)>,
}
#[derive(PartialEq, Eq)]
struct Scope {
    lang: Lang,
    provider: &'static str,
    endpoint: String,
    model: String,
    realtime: bool,
}
impl Scope {
    fn from(config: &Value, audience: Audience, realtime: bool) -> Self {
        let ai = &config["ai"];
        Self {
            lang: audience.lang,
            provider: audience.name,
            endpoint: ai["base_url"].as_str().unwrap_or("").to_owned(),
            model: ai["model"].as_str().unwrap_or("").to_owned(),
            realtime,
        }
    }
}

/// One in-memory agent per private profile. No state files are opened.
pub struct Agent {
    memory: Mutex<Context>,
    cache: search::Cache,
    busy: AtomicBool,
}

struct Running<'a>(&'a AtomicBool);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Agent {
    pub fn open(_home: &Path) -> Result<Self, String> {
        Ok(Self {
            memory: Mutex::default(),
            cache: search::Cache::default(),
            busy: AtomicBool::new(false),
        })
    }

    pub fn clear(&self) {
        let mut memory = self.memory.lock().unwrap_or_else(|e| e.into_inner());
        memory.generation = memory.generation.wrapping_add(1);
        memory.turns.clear();
        memory.scope = None;
    }
    fn context(&self, scope: Scope) -> (u64, Vec<(String, String)>) {
        let mut memory = self.memory.lock().unwrap_or_else(|e| e.into_inner());
        if memory.scope.as_ref() != Some(&scope) {
            memory.turns.clear();
            memory.scope = Some(scope);
            memory.generation = memory.generation.wrapping_add(1);
        }
        (memory.generation, memory.turns.iter().cloned().collect())
    }
    fn remember(&self, generation: u64, question: &str, answer: &str) {
        if question.trim().is_empty() || answer.is_empty() {
            return;
        }
        let mut memory = self.memory.lock().unwrap_or_else(|e| e.into_inner());
        if memory.generation != generation {
            return;
        }
        if memory.turns.len() == 5 {
            memory.turns.pop_front();
        }
        memory
            .turns
            .push_back((clip(question, 1400).into(), clip(answer, 1600).into()));
    }

    pub fn discover(&self, config: &Value, keys: &Value) -> Result<Value, String> {
        search::Search::new(config, keys, self.cache.clone())
            .and_then(|s| s.discover(&|| false))
            .map_err(|e| e.label())
    }
    pub fn check_api(&self, key: &str) -> Result<String, String> {
        socket::check_api(key)
    }

    fn lock(&self) -> Result<Running<'_>, String> {
        self.busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "진행 중인 작업을 마치거나 중지해 주세요.")?;
        Ok(Running(&self.busy))
    }

    pub fn run(
        &self,
        host: &dyn Host,
        config: &Value,
        keys: &Value,
        job: Job,
        input: Receiver<Input>,
    ) -> Result<(), String> {
        let _running = self.lock()?;
        turn::active(host)?;
        let lang = Lang::from_config(config);
        let search =
            search::Search::new(config, keys, self.cache.clone()).map_err(|e| e.label())?;
        let question = match job {
            Job::Search(q) => return turn::direct(host, &search, &q, lang),
            Job::Text(q) => {
                validate_text(&q, keys)?;
                Some(q.trim().to_owned())
            }
            Job::Voice => None,
        };
        let audience = Audience::new(config)?;
        if audience.name != "OpenAI" {
            return Err(lang
                .t(
                    "이 연결은 OpenAI Realtime 전용입니다.",
                    "This connection is for OpenAI Realtime only.",
                    "この接続は OpenAI Realtime 専用です。",
                    "此连接仅用于 OpenAI Realtime。",
                )
                .into());
        }
        let voice = question.is_none();
        let key = keys["openai"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("먼저 OpenAI API 키를 등록해 주세요.")?;
        if config["share"] != true {
            return Err(lang.consent_required());
        }
        if config["openai"] != true || (voice && config["mic"] != true) {
            return Err("OpenAI 키와 대화 전송 동의를 확인해 주세요.".into());
        }
        if let Some(q) = question.as_deref() {
            if validate_external(q)? && !host.approve(&audience.pii(), q, "share") {
                return Err("대화를 외부로 보내지 않았어요.".into());
            }
        }
        turn::active(host)?;
        let mut stream = socket::open(key, voice)?;
        turn::active(host)?;
        realtime::Session::new(self, host, &search, keys, input, config, audience)
            .run(&mut stream, question.as_deref())
    }
}

#[cfg(test)]
mod fixtures;

/// The host selects and authenticates its provider. Use the OpenAI Chat
/// Completions message and tool shape, returning one normalized assistant message.
pub trait ChatEndpoint: Send + Sync {
    fn complete(&self, messages: &[Value], tools: &[Value]) -> Result<Value, String>;
}

#[cfg(test)]
mod chat_tests;
#[cfg(test)]
mod harness;

#[cfg(test)]
mod realtime_tests;

#[cfg(test)]
mod system_tests;
