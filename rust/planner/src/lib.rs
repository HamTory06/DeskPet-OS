//! Durable KST planner, permission-independent action proposals and reminders.
//! Callers must show an approval for sensitive actions before calling execute.
#![forbid(unsafe_code)]

mod calendar;
mod commands;
mod foreign;
mod language;
pub use language::tools_for;
mod records;
mod store;
mod text;
mod validation;

use calendar::Stamp;
use records::Entry;
use rusqlite::{Connection, TransactionBehavior};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use store::Safe;
use validation::arguments;

pub const MAX_ITEMS: i64 = 5_000;
pub const MAX_LEAD: i64 = 7 * 24 * 60;
pub const MAX_SECONDS: i64 = MAX_LEAD * 60;
pub const RESULT_LIMIT: usize = 20;
const ALERT_OFFSET: i64 = 1_000_000_000;
const MAX_ID: i64 = (1i64 << 53) - 1;
const NO_DB: &str = "수첩이 닫혀 있어요.";
const FOCUS_TTL: Duration = Duration::from_secs(900);

static TOOLS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("tools.json")).expect("Embedded DeskPet tool schema")
});

/// Complete Realtime function schemas, preserving the order and bounds from v1.0.
pub fn tools() -> Value {
    TOOLS.clone()
}

#[derive(Clone, Copy)]
struct Focus {
    id: i64,
    rev: i64,
    since: Instant,
}

struct State {
    db: Option<Connection>,
    focus: Option<Focus>,
    language: Language,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    Ko,
    En,
    Ja,
    Zh,
}

impl Language {
    fn select(locale: &str) -> Self {
        match locale
            .trim()
            .split(['-', '_', '.'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "en" => Self::En,
            "ja" => Self::Ja,
            "zh" => Self::Zh,
            _ => Self::Ko,
        }
    }
}

/// The database connection and short-lived conversation reference belong to the same mutex.
/// Multiple Planner instances may safely use the same SQLite file.
pub struct Planner {
    state: Mutex<State>,
    clock: Box<dyn Fn() -> Stamp + Send + Sync>,
}

impl State {
    fn access<T>(
        &mut self,
        write: bool,
        apply: impl FnOnce(&Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        let db = self.db.as_mut().ok_or(NO_DB)?;
        let behavior = if write {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        };
        let tx = db.transaction_with_behavior(behavior).safe()?;
        let answer = apply(&tx)?;
        tx.commit().safe()?;
        Ok(answer)
    }
}

impl Planner {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::with_clock(path, calendar::now)
    }

    fn with_clock(
        path: &Path,
        clock: impl Fn() -> Stamp + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Ok(Self {
            state: Mutex::new(State {
                db: Some(store::open(path)?),
                focus: None,
                language: Language::Ko,
            }),
            clock: Box::new(clock),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>, String> {
        self.state.lock().map_err(|_| store::DB_ERROR.into())
    }

    fn now(&self) -> Stamp {
        calendar::microseconds((self.clock)())
    }

    /// Full UI listing. Unlike desk_list this never changes the conversational target.
    pub fn list(&self) -> Result<Vec<Value>, String> {
        self.lock()?.access(false, |db| {
            records::rows(
                db,
                self.now(),
                records::Query {
                    scope: "all",
                    ..Default::default()
                },
            )
        })
    }

    pub fn get(&self, id: i64) -> Result<Value, String> {
        self.lock()?.access(false, |db| {
            Entry::get(db, id)?.public(self.now().date(), None)
        })
    }

    /// Freeze the revision and detail for a specific confirmation. The caller must keep
    /// the returned JSON and pass that same object to execute on approval.
    pub fn bind(&self, name: &str, args: &Value) -> Result<(Value, String), String> {
        let mut state = self.lock()?;
        let language = state.language;
        let fields = arguments(name, args).map_err(|e| language.error(e))?;
        if !matches!(name, "desk_action" | "desk_edit") {
            return Ok((args.clone(), String::new()));
        }
        state
            .access(false, |db| {
                let item = Entry::bound(db, fields)?;
                let mut params = args.clone();
                params["rev"] = json!(item.rev);
                let day = self.now().date();
                let detail = if language == Language::Ko {
                    item.description(day)?
                } else {
                    language.describe(&item.public(day, None)?)
                };
                Ok((params, detail))
            })
            .map_err(|e| language.error(e))
    }

    /// Does not ask for approval. The UI / agent owns that boundary.
    /// On success, log and expose the receipt only after SQLite has committed.
    pub fn execute(&self, name: &str, args: &Value) -> Result<Value, String> {
        let mut state = self.lock()?;
        let language = state.language;
        // A failed or ambiguous command must never leave an older, unrelated
        // item as the target of a later "it" or "that meeting".
        state.focus = None;
        let args = arguments(name, args).map_err(|e| language.error(e))?;
        let write = !matches!(name, "desk_list" | "briefing");
        let result = state
            .access(write, |db| {
                let now = self.now();
                if write {
                    records::change(db, name, args, now, language)
                } else {
                    records::query(db, name, args, now, language)
                }
            })
            .map_err(|e| language.error(e))?;
        let item = if write && result["operation"] != "delete" {
            result.get("item")
        } else if !write && result["count"] == 1 {
            result["items"].get(0)
        } else {
            None
        };
        state.focus = item.and_then(|v| {
            Some(Focus {
                id: v["id"].as_i64()?,
                rev: v["rev"].as_i64()?,
                since: Instant::now(),
            })
        });
        Ok(result)
    }

    /// UI locale never changes the KST calendar or persisted user content.
    pub fn set_language(&self, locale: &str) {
        let language = Language::select(locale);
        if let Ok(mut state) = self.lock() {
            if state.language != language {
                state.language = language;
                state.focus = None;
            }
        }
    }

    pub fn clear_context(&self) {
        if let Ok(mut state) = self.lock() {
            state.focus = None;
        }
    }

    /// At most one strictly local proposal. No writes or network access.
    pub fn parse(&self, text: &str) -> Result<Vec<(String, Value)>, String> {
        if text.is_empty()
            || text.contains(['\r', '\n'])
            || validation::clean(text, 500, false).is_err()
        {
            return Ok(Vec::new());
        }
        let mut state = self.lock()?;
        let focus = state.focus.filter(|f| f.since.elapsed() <= FOCUS_TTL);
        let language = state.language;
        state.access(false, |db| {
            let now = self.now();
            let target = match focus {
                Some(f) => Entry::fetch(db, f.id)?
                    .filter(|e| e.rev == f.rev)
                    .map(|e| e.public(now.date(), None))
                    .transpose()?,
                None => None,
            };
            match commands::parse(language, text, now, db, target.as_ref())? {
                commands::Parsed::Proposal(op, args) => return Ok(vec![(op.into(), args)]),
                commands::Parsed::Reject => return Ok(Vec::new()),
                commands::Parsed::Other => {}
            }
            if language != Language::Ko {
                return Ok(foreign::parse(language, text, now, target)
                    .into_iter()
                    .collect());
            }
            let mut error = None;
            let plan = text::parse(text, now, target, |query| {
                let view = records::Query {
                    scope: "all",
                    query,
                    ..Default::default()
                };
                match records::rows(db, now, view) {
                    Ok(mut matches) if matches.len() == 1 => matches.pop(),
                    Ok(_) => None,
                    Err(e) => {
                        error = Some(e);
                        None
                    }
                }
            });
            if let Some(e) = error {
                return Err(e);
            }
            Ok(plan.into_iter().collect())
        })
    }

    /// Persist due instances in the same transaction as their following occurrence.
    /// The normal idle tick is read-only. All pending IDs survive a restart or clock rollback.
    pub fn due(&self) -> Result<Vec<Value>, String> {
        let mut state = self.lock()?;
        let language = state.language;
        let now = self.now();
        let due = alerts::needs_advance(state.db.as_ref().ok_or(NO_DB)?, now)?;
        state
            .access(due, |db| {
                if due {
                    alerts::advance(db, now)?;
                }
                alerts::pending(db, now, language)
            })
            .map_err(|e| language.error(e))
    }

    pub fn ack(&self, id: i64) -> Result<bool, String> {
        if !(1..=MAX_ID).contains(&id) {
            return Err("알림 번호를 확인해 주세요.".into());
        }
        self.lock()?
            .access(true, |db| alerts::ack(db, id - ALERT_OFFSET))
    }

    /// Acknowledge only the exact public IDs the user reviewed. A new due
    /// occurrence, including one not yet seen by the idle tick, requires a new
    /// review. No partial batch can commit even with a second database client.
    pub fn ack_exact(&self, ids: &[i64]) -> Result<bool, String> {
        if !(1..=RESULT_LIMIT).contains(&ids.len())
            || ids.iter().any(|&id| id <= ALERT_OFFSET || id > MAX_ID)
        {
            return Ok(false);
        }
        let mut expected: Vec<_> = ids.iter().map(|id| id - ALERT_OFFSET).collect();
        expected.sort_unstable();
        if expected.windows(2).any(|w| w[0] == w[1]) {
            return Ok(false);
        }
        self.lock()?
            .access(true, |db| alerts::ack_exact(db, self.now(), &expected))
    }

    pub fn integrity_check(&self) -> Result<bool, String> {
        self.lock()?.access(false, store::integrity)
    }

    pub fn backup(&self, path: &Path) -> Result<PathBuf, String> {
        let state = self.lock()?;
        store::backup(state.db.as_ref().ok_or(NO_DB)?, path)?;
        Ok(path.to_path_buf())
    }

    pub fn close(&self) {
        if let Ok(mut state) = self.lock() {
            state.focus = None;
            state.db.take();
        }
    }
}

mod alerts;
#[cfg(test)]
mod tests;
