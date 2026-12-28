//! All SQL failures are mapped to messages safe for the device display.
//! DPLN v1 and the two partial indexes are shared with the original planner.
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags, TransactionBehavior,
};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

const APP_ID: i64 = 0x44504c4e;
const WRONG_FORMAT: &str = "다른 형식의 수첩이에요. 새 파일을 선택해 주세요.";
const OPEN_ERROR: &str = "기존 수첩을 열지 못했어요. 저장공간과 백업을 확인해 주세요.";
const BACKUP_ERROR: &str = "새 수첩 백업을 만들 수 없어요. 저장 위치를 확인해 주세요.";
const BAD_FILE: &str = "수첩은 일반 파일에만 저장할 수 있어요.";
const BAD_INTEGRITY: &str = "수첩 무결성 검사가 실패했어요. 백업을 확인해 주세요.";
pub(crate) const DB_ERROR: &str = "수첩을 처리하지 못했어요. 저장공간과 무결성을 확인해 주세요.";

const SCHEMA: &str = r#"
CREATE TABLE items(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL CHECK(kind IN ('event','task','note','memory','alarm','timer','briefing')),
    title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 240),
    title_key TEXT NOT NULL, at TEXT NOT NULL, exact_at TEXT NOT NULL,
    lead INTEGER NOT NULL CHECK(lead BETWEEN -1 AND 10080),
    repeat TEXT NOT NULL CHECK(repeat IN ('none','daily','weekdays','weekly','monthly')),
    next_notice TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0 CHECK(done IN (0,1)),
    rev INTEGER NOT NULL DEFAULT 1 CHECK(rev > 0)
);
CREATE UNIQUE INDEX active_item ON items(kind,title_key,at,exact_at) WHERE done=0;
CREATE INDEX next_notice ON items(next_notice) WHERE next_notice<>'' AND done=0;
CREATE TABLE alerts(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id INTEGER UNIQUE NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    scheduled TEXT NOT NULL, occurrence TEXT NOT NULL
);
"#;

pub(crate) trait Safe<T> {
    fn safe(self) -> Result<T, String>;
}

impl<T> Safe<T> for rusqlite::Result<T> {
    fn safe(self) -> Result<T, String> {
        self.map_err(|err| {
            if matches!(err,rusqlite::Error::SqliteFailure(ref codes,_) if codes.extended_code==rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE){
                "같은 항목이 이미 있어요. 기존 항목을 확인해 주세요.".to_owned()
            } else {
                DB_ERROR.to_owned()
            }
        })
    }
}

fn prepare_file(path: &Path, exclusive: bool) -> Result<(), String> {
    #[cfg(unix)]
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if !exclusive {
        if let Some(parent) = path.parent().filter(|x| !x.as_os_str().is_empty()) {
            let mut dir = DirBuilder::new();
            dir.recursive(true);
            #[cfg(unix)]
            dir.mode(0o700);
            dir.create(parent).map_err(|_| OPEN_ERROR)?;
        }
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    match options.open(path) {
        Ok(file) => drop(file),
        Err(err) if !exclusive && err.kind() == ErrorKind::AlreadyExists => (),
        Err(_) => return Err(OPEN_ERROR.into()),
    }
    if !fs::symlink_metadata(path).map_err(|_| BAD_FILE)?.is_file() {
        return Err(BAD_FILE.into());
    }
    Ok(())
}

fn connect(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    Connection::open_with_flags(path, flags).map_err(|_| OPEN_ERROR.into())
}

/// Check ownership before changing journal mode, and again under a writer lock.
/// Reject unrelated SQLite databases instead of creating an extra set of tables in them.
fn schema_version(db: &Connection) -> Result<i64, String> {
    let app: i64 = db
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .safe()?;
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .safe()?;
    match (app, version) {
        (0, 0) => {
            let occupied: bool = db
                .query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master)", [], |r| {
                    r.get(0)
                })
                .safe()?;
            if occupied {
                return Err(WRONG_FORMAT.into());
            }
        }
        (APP_ID, 1) => {
            let valid:bool=db.query_row(
                "SELECT (SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('items','alerts'))=2
                 AND (SELECT count(*) FROM sqlite_master WHERE type='index' AND name IN ('active_item','next_notice'))=2
                 AND NOT EXISTS(SELECT 1 FROM sqlite_master WHERE type='trigger')
                 AND EXISTS(SELECT 1 FROM pragma_foreign_key_list('alerts')
                     WHERE [table]='items' AND [from]='item_id' AND [to]='id' AND on_delete='CASCADE')",
                [],|r|r.get(0)).safe()?;
            if !valid {
                return Err(WRONG_FORMAT.into());
            }
            db.prepare("SELECT id,kind,title,title_key,at,exact_at,lead,repeat,next_notice,done,rev FROM items LIMIT 0").safe()?;
            db.prepare("SELECT id,item_id,scheduled,occurrence FROM alerts LIMIT 0")
                .safe()?;
        }
        _ => return Err(WRONG_FORMAT.into()),
    }
    Ok(version)
}

pub(crate) fn integrity(db: &Connection) -> Result<bool, String> {
    let database: String = db
        .query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))
        .safe()?;
    let broken: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get(0),
        )
        .safe()?;
    Ok(database == "ok" && !broken)
}

pub(crate) fn open(path: &Path) -> Result<Connection, String> {
    let memory = path == Path::new(":memory:");
    let mut db = if memory {
        Connection::open_in_memory().safe()?
    } else {
        prepare_file(path, false)?;
        connect(path)?
    };
    db.busy_timeout(Duration::from_secs(5)).safe()?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")
        .safe()?;
    {
        let tx = db.transaction().safe()?;
        if schema_version(&tx)? == 1 && !integrity(&tx)? {
            return Err(BAD_INTEGRITY.into());
        }
        tx.commit().safe()?;
    }
    let journal: String = db
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .safe()?;
    if !memory && journal != "wal" {
        return Err(OPEN_ERROR.into());
    }
    db.execute_batch("PRAGMA synchronous=FULL;").safe()?;
    {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .safe()?;
        if schema_version(&tx)? == 0 {
            tx.execute_batch(SCHEMA).safe()?;
            tx.pragma_update(None, "application_id", APP_ID).safe()?;
            tx.pragma_update(None, "user_version", 1).safe()?;
            if schema_version(&tx)? != 1 || !integrity(&tx)? {
                return Err(BAD_INTEGRITY.into());
            }
        }
        tx.commit().safe()?;
    }
    Ok(db)
}

pub(crate) fn backup(db: &Connection, path: &Path) -> Result<(), String> {
    if path == Path::new(":memory:") {
        return Err(BACKUP_ERROR.into());
    }
    prepare_file(path, true).map_err(|_| BACKUP_ERROR)?;
    let mut output = connect(path).map_err(|_| BACKUP_ERROR)?;
    output
        .execute_batch("PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL;")
        .safe()?;
    {
        let job = Backup::new(db, &mut output).map_err(|_| BACKUP_ERROR)?;
        if !matches!(job.step(-1), Ok(StepResult::Done)) {
            return Err(BACKUP_ERROR.into());
        }
    }
    if schema_version(&output)? != 1 || !integrity(&output)? {
        return Err("수첩 백업 검사가 실패했어요.".into());
    }
    Ok(())
}
