BEGIN TRANSACTION;
CREATE TABLE alerts(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        item_id INTEGER UNIQUE NOT NULL REFERENCES items(id) ON DELETE CASCADE,
        scheduled TEXT NOT NULL, occurrence TEXT NOT NULL
    );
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
INSERT INTO "items" VALUES(1,'event','거래처 미팅','거래처 미팅','2026-12-29T15:00','',30,'none','2026-12-29T14:30:00',0,1);
INSERT INTO "items" VALUES(2,'memory','ＡＢＣ  커피','abc 커피','','',-1,'none','',0,1);
INSERT INTO "items" VALUES(3,'timer','빵','빵','2026-12-28T10:31','2026-12-28T10:31:00',0,'none','',0,1);
CREATE UNIQUE INDEX active_item ON items(kind,title_key,at,exact_at) WHERE done=0;
CREATE INDEX next_notice ON items(next_notice) WHERE next_notice<>'' AND done=0;
INSERT INTO "alerts" VALUES(1,3,'2026-12-28T10:31:00','2026-12-28T10:31:00');
DELETE FROM "sqlite_sequence";
INSERT INTO "sqlite_sequence" VALUES('items',3);
INSERT INTO "sqlite_sequence" VALUES('alerts',1);
COMMIT;
PRAGMA application_id=1146113102;
PRAGMA user_version=1;
