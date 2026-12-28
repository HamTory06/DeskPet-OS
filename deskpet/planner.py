"""모모의 한국 시각 수첩. 네트워크, 음성, 사용자 승인 정책은 호출자가 관리한다.

DeskPet PC 0.4.0의 수첩 도구, 조회 범위와 변경 버전 검증을 계승한다.
모든 공개 메서드는 한 기기에서 여러 HTTP 작업 스레드가 함께 쓸 수 있다.
"""
from __future__ import annotations

import calendar
import os
import re
import sqlite3
import threading
import time
import unicodedata
from contextlib import closing, contextmanager
from datetime import date, datetime, timedelta, timezone
from pathlib import Path

from .planner_text import parse_request

KST = timezone(timedelta(hours=9), "KST")
KINDS = {"event": "일정", "task": "할 일", "note": "메모", "memory": "기억",
         "alarm": "알람", "timer": "타이머", "briefing": "브리핑"}
REPEATS = {"none": "", "daily": "매일", "weekdays": "평일마다",
           "weekly": "매주", "monthly": "매월"}
SCOPES = ("all", "today", "tomorrow", "upcoming", "overdue", "open", "done")
MAX_LEAD = 7 * 24 * 60
MAX_SECONDS = MAX_LEAD * 60
MAX_ITEMS = 5000
RESULT_LIMIT = 20
APP_ID = 0x44504C4E  # DPLN
ALERT_OFFSET = 1_000_000_000
_SECRET = re.compile(
    r"(?i)(?:(?<![a-z0-9])(?:sk-|tvly-|exa-)[\w.-]{6,}|bearer\s+\S{6,}|"
    r"(?:api[_ -]?key|password|비밀번호|비번|인증\s*키)\s*[:=]\s*\S+)"
)


class PlannerError(ValueError):
    """사용자에게 표시해도 되는 오류. SQL, 경로, 원문은 포함하지 않는다."""


def _tool(name, description, properties, required=()):
    return {"type": "function", "name": name, "description": description,
            "parameters": {"type": "object", "properties": properties,
                           "required": list(required), "additionalProperties": False}}


def _int(lo, hi=2**53 - 1):
    return {"type": "integer", "minimum": lo, "maximum": hi}


def _choice(values):
    return {"type": "string", "enum": list(values)}


_FIELDS = {
    "kind": _choice(KINDS),
    "title": {"type": "string", "minLength": 1, "maxLength": 240},
    "at": {"type": "string", "description": "한국 시각 YYYY-MM-DDTHH:MM, 종일 YYYY-MM-DD, 날짜 없음은 빈 문자열"},
    "lead": {**_int(-1, MAX_LEAD), "description": "미리 알릴 분, 끄기 -1, 정각 0. 알람과 브리핑은 0"},
    "repeat": _choice(REPEATS),
}
_IDENTITY = {"id": _int(1), "rev": {**_int(1), "description": "조회한 항목의 버전"}}
TOOLS = [
    _tool("desk_list", "수첩 조회. 변경 전 대상을 조회하고 여러 후보가 있으면 물어보세요. 불필요한 개인정보 조회 금지.",
          {"scope": _choice(SCOPES), "kind": _choice(["", *KINDS]),
           "query": {"type": "string", "maxLength": 80},
           "day": {"type": "string", "description": "특정 날짜 YYYY-MM-DD 또는 빈 문자열. scope=all과 사용"}}),
    _tool("desk_add", "명시적으로 요청한 항목 한 개 등록. 날짜 없는 note, memory는 알림 없음. "
          "event는 날짜 필수, alarm과 briefing은 시각 필수. 반복은 첫 날짜 기준. 카운트다운은 timer 사용.",
          _FIELDS, ("kind", "title")),
    _tool("desk_edit", "조회한 항목 수정. 바꿀 필드만 전달. 반복 일정은 시리즈 전체에 적용.",
          {**_IDENTITY, **_FIELDS}, ("id",)),
    _tool("desk_action", "조회한 항목 완료, 다시 열기, 삭제. 반복 일정 전체에 적용. 사용자 확인 필요.",
          {**_IDENTITY, "action": _choice(("done", "reopen", "delete"))}, ("id", "action")),
    _tool("briefing", "오늘이나 내일의 일정과 할 일 요약. 날씨와 뉴스는 별도 검색 필요.",
          {"scope": _choice(("today", "tomorrow"))}),
    _tool("timer", "지금부터 초 단위 타이머 시작. 1초에서 7일까지.",
          {"seconds": _int(1, MAX_SECONDS), "title": _FIELDS["title"]}, ("seconds",)),
]
_TOOL_FIELDS = {t["name"]: set(t["parameters"]["properties"]) for t in TOOLS}


def _text(value, length=240, *, empty=False):
    if not isinstance(value, str) or len(value) > length:
        raise PlannerError(f"글자는 {length}자 이내로 입력해 주세요.")
    value = unicodedata.normalize("NFC", value).strip()
    if not value and not empty:
        raise PlannerError("내용을 입력해 주세요.")
    if any(unicodedata.category(c) in ("Cc", "Cs", "Cf") and c not in "\r\n\t\u200d"
           for c in value):
        raise PlannerError("내용에 사용할 수 없는 문자가 있어요.")
    if _SECRET.search(unicodedata.normalize("NFKC", value)):
        raise PlannerError("인증 정보는 수첩에 입력하지 마세요.")
    return value.replace("\r\n", "\n").replace("\r", "\n")


def _key(text):
    return " ".join(unicodedata.normalize("NFKC", text).casefold().split())


def _number(value, lo=1, hi=2**53 - 1, label="항목 번호"):
    if type(value) is not int or not lo <= value <= hi:
        raise PlannerError(f"{label}를 확인해 주세요.")
    return value


def _date_text(value):
    if not isinstance(value, str) or not re.fullmatch(
        r"[0-9]{4}-[0-9]{2}-[0-9]{2}(?:T[0-9]{2}:[0-9]{2})?", value
    ):
        raise PlannerError("한국 날짜와 시각을 확인해 주세요.")
    try:
        stamp = datetime.fromisoformat(value)
    except ValueError:
        raise PlannerError("달력에 없는 날짜나 시각이에요.") from None
    if not 1900 <= stamp.year <= 2200:
        raise PlannerError("연도를 확인해 주세요.")
    return stamp


def _iso(stamp):
    return stamp.isoformat(timespec="seconds") if stamp else ""


def _instant(stamp):
    # 초 단위 타이머가 0.9초 일찍 울리지 않도록 내부 마감 시각에는 소수 초를 둔다.
    return stamp.isoformat() if stamp else ""


def _month(start, number):
    year, month = divmod(number, 12)
    last = calendar.monthrange(year, month + 1)[1]
    return start.replace(year=year, month=month + 1, day=min(last, start.day))


def _occurrence(start, repeat, edge, *, forward=True):
    """첫 회 기준으로 edge 이상 첫 회 또는 이하 마지막 회를 상수 시간에 찾는다."""
    if forward and start >= edge:
        return start
    if not forward and start > edge:
        return None
    if repeat == "none":
        return None if forward else start
    direction = 1 if forward else -1
    if repeat == "monthly":
        month = edge.year * 12 + edge.month - 1
        candidate = _month(start, month)
        if (candidate < edge if forward else candidate > edge):
            candidate = _month(start, month + direction)
    else:
        step = 7 if repeat == "weekly" else 1
        delta = (edge.date() - start.date()).days
        candidate = start + timedelta(days=delta // step * step)
        if (candidate < edge if forward else candidate > edge):
            candidate += timedelta(days=direction * step)
        if repeat == "weekdays" and candidate.weekday() >= 5:
            candidate += timedelta(days=(7 if forward else 4) - candidate.weekday())
    return candidate if candidate >= start else None


def _time_words(stamp):
    hour = stamp.hour % 12 or 12
    return (("오전 " if stamp.hour < 12 else "오후 ") + f"{hour}시" +
            (f" {stamp.minute}분" if stamp.minute else "") +
            (f" {stamp.second}초" if stamp.second else ""))


def _when(text, today):
    if not text:
        return ""
    stamp = datetime.fromisoformat(text)
    offset = (stamp.date() - today).days
    day = {0: "오늘", 1: "내일", 2: "모레", -1: "어제"}.get(offset)
    if not day:
        year = f"{stamp.year}년 " if stamp.year != today.year else ""
        day = f"{year}{stamp.month}월 {stamp.day}일"
    return day if len(text) == 10 else f"{day} {_time_words(stamp)}"


def _next_notice(start, repeat, lead, now):
    if lead == -1:
        return ""
    ahead = timedelta(minutes=lead)
    occurrence = _occurrence(start, repeat, now + ahead)
    return _instant(occurrence - ahead) if occurrence else ""


def _public(row, day, *, edge=None):
    item = {k: row[k] for k in ("id", "kind", "title", "at", "lead", "repeat", "rev")}
    item.update(done=bool(row["done"]), starts_at=row["at"], exact_at=row["exact_at"][:19],
                notify_at=row["next_notice"][:19])
    if row["repeat"] != "none" and not row["done"]:
        start = datetime.fromisoformat(row["at"])
        current = _occurrence(start, row["repeat"], edge or datetime.combine(day, datetime.min.time()))
        item["at"] = _iso(current)[:len(row["at"])]
    return item


def _summary(items, today, *, intro="", limit=5):
    if not items:
        return intro + "해당하는 항목이 없어요."
    examples = []
    for item in items[:limit]:
        when = _when(item["exact_at"] or item["at"], today)
        title = item["title"]
        if len(title) > 55:
            title = title[:54] + "…"
        examples.append(" ".join(x for x in (when, title) if x))
    extra = f" 외 {len(items) - limit}건" if len(items) > limit else ""
    return intro + " · ".join(examples) + extra


def _receipt(op, item, now):
    action = {"add": "등록했어요", "edit": "수정했어요", "delete": "삭제했어요",
              "done": "완료했어요", "reopen": "다시 열었어요"}[op]
    when = _when(item["exact_at"] or item["at"], now.date())
    title = item["title"]
    if op == "add" and item["kind"] == "event":
        last = ord(title[-1]) - 0xAC00
        obj = ("을" if last % 28 else "를") if 0 <= last < 11172 else ""
        message = f"{REPEATS[item['repeat']]} {when}에 {title}{obj} 등록했어요.".strip()
    else:
        body = " ".join(s for s in (REPEATS[item["repeat"]], when, title) if s)
        message = f"{body} · {KINDS[item['kind']]} {action}."
    if op in ("add", "edit", "reopen") and item["notify_at"] and item["lead"] > 0:
        message += f" {_when(item['notify_at'], now.date())}에 알려드릴게요."
    return {"ok": True, "message": message, "item": item, "operation": op}


_SCHEMA = (
    """CREATE TABLE items(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        kind TEXT NOT NULL CHECK(kind IN ('event','task','note','memory','alarm','timer','briefing')),
        title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 240),
        title_key TEXT NOT NULL, at TEXT NOT NULL, exact_at TEXT NOT NULL,
        lead INTEGER NOT NULL CHECK(lead BETWEEN -1 AND 10080),
        repeat TEXT NOT NULL CHECK(repeat IN ('none','daily','weekdays','weekly','monthly')),
        next_notice TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0 CHECK(done IN (0,1)),
        rev INTEGER NOT NULL DEFAULT 1 CHECK(rev > 0)
    )""",
    "CREATE UNIQUE INDEX active_item ON items(kind,title_key,at,exact_at) WHERE done=0",
    "CREATE INDEX next_notice ON items(next_notice) WHERE next_notice<>'' AND done=0",
    """CREATE TABLE alerts(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        item_id INTEGER UNIQUE NOT NULL REFERENCES items(id) ON DELETE CASCADE,
        scheduled TEXT NOT NULL, occurrence TEXT NOT NULL
    )""",
)


class Planner:
    """KST 기준 SQLite 수첩. clock이 반환하는 naive datetime은 한국 시각으로 본다."""

    def __init__(self, path, *, clock=None):
        self.path = Path(path)
        self._clock = clock or (lambda: datetime.now(KST))
        self._lock = threading.RLock()
        self._focus = None
        self._db = None
        try:
            if str(path) != ":memory:":
                self.path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
                if self.path.is_symlink():
                    raise PlannerError("수첩은 일반 파일에만 저장할 수 있어요.")
                try:
                    os.close(os.open(self.path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600))
                except FileExistsError:
                    pass
            db = self._db = sqlite3.connect(path, timeout=5, isolation_level=None, check_same_thread=False)
            db.row_factory = sqlite3.Row
            db.execute("PRAGMA trusted_schema=OFF")
            db.execute("PRAGMA foreign_keys=ON")
            db.execute("PRAGMA secure_delete=ON")
            app = db.execute("PRAGMA application_id").fetchone()[0]
            version = db.execute("PRAGMA user_version").fetchone()[0]
            if ((app, version) not in ((0, 0), (APP_ID, 1)) or
                    (app == 0 and db.execute("SELECT 1 FROM sqlite_master LIMIT 1").fetchone())):
                raise PlannerError("다른 형식의 수첩이에요. 새 파일을 선택해 주세요.")
            db.execute("PRAGMA journal_mode=WAL")
            db.execute("PRAGMA synchronous=FULL")
            with self._transaction(write=True):
                if db.execute("PRAGMA user_version").fetchone()[0] == 0:
                    for statement in _SCHEMA:
                        db.execute(statement)
                    db.execute(f"PRAGMA application_id={APP_ID}")
                    db.execute("PRAGMA user_version=1")
                db.execute("SELECT id,at,next_notice,exact_at,rev FROM items LIMIT 0")
                db.execute("SELECT id,scheduled,occurrence FROM alerts LIMIT 0")
            if not self.integrity_check():
                raise PlannerError("수첩 무결성 검사가 실패했어요. 백업을 확인해 주세요.")
        except (sqlite3.Error, OSError, PlannerError) as exc:
            self.close()
            if isinstance(exc, PlannerError):
                raise
            raise PlannerError("기존 수첩을 열지 못했어요. 저장공간과 백업을 확인해 주세요.") from None

    def _now(self):
        stamp = self._clock()
        if stamp.tzinfo:
            stamp = stamp.astimezone(KST).replace(tzinfo=None)
        return stamp

    @contextmanager
    def _transaction(self, write=False):
        with self._lock:
            db = self._db
            if db is None:
                raise PlannerError("수첩이 닫혀 있어요.")
            try:
                db.execute("BEGIN IMMEDIATE" if write else "BEGIN")
                yield db
                db.commit()
            except sqlite3.IntegrityError:
                raise PlannerError("같은 항목이 이미 있어요. 기존 항목을 확인해 주세요.") from None
            except sqlite3.Error:
                raise PlannerError("수첩을 처리하지 못했어요. 저장공간과 무결성을 확인해 주세요.") from None
            finally:
                if db.in_transaction:
                    db.rollback()

    def close(self):
        with self._lock:
            if self._db is not None:
                self._db.close()
                self._db = None
            self._focus = None

    def integrity_check(self):
        with self._transaction() as db:
            return (db.execute("PRAGMA integrity_check(1)").fetchone()[0] == "ok"
                    and not db.execute("PRAGMA foreign_key_check").fetchone())

    def backup(self, path):
        """WAL까지 포함하는 일관된 사본. 기존 파일은 덮어쓰지 않는다."""
        output = Path(path)
        with self._lock:
            if self._db is None:
                raise PlannerError("수첩이 닫혀 있어요.")
            try:
                os.close(os.open(output, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600))
                with closing(sqlite3.connect(output)) as dest:
                    self._db.backup(dest)
                    if dest.execute("PRAGMA integrity_check(1)").fetchone()[0] != "ok":
                        raise PlannerError("수첩 백업 검사가 실패했어요.")
            except (OSError, sqlite3.Error):
                raise PlannerError("새 수첩 백업을 만들 수 없어요. 저장 위치를 확인해 주세요.") from None
        return output

    @staticmethod
    def _read(db, ident):
        row = db.execute("SELECT * FROM items WHERE id=?", (_number(ident),)).fetchone()
        if not row:
            raise PlannerError("항목을 찾지 못했어요. 새 목록을 확인해 주세요.")
        return row

    def get(self, ident):
        with self._transaction() as db:
            return _public(self._read(db, ident), self._now().date())

    def _rows(self, db, now, scope="all", kind="", query="", day="", *, for_briefing=False):
        if (scope not in SCOPES or not isinstance(kind, str) or (kind and kind not in KINDS)
                or not isinstance(day, str)):
            raise PlannerError("조회 범위를 확인해 주세요.")
        keyword = _key(_text(query, 80, empty=True))
        today = now.date()
        if day:
            if len(day) != 10 or scope != "all":
                raise PlannerError("특정 날짜 조회는 전체 범위에서 날짜만 지정해 주세요.")
            target = _date_text(day).date()
        else:
            target = today + timedelta(days=int(scope == "tomorrow"))
        calendar_view = bool(day) or scope in ("today", "tomorrow")
        rows = []
        if for_briefing:
            selected = db.execute("SELECT * FROM items WHERE done=0 AND kind IN ('event','task')")
        elif kind:
            selected = db.execute("SELECT * FROM items WHERE kind=?", (kind,))
        else:
            selected = db.execute("SELECT * FROM items")
        for row in selected:
            if keyword and keyword not in row["title_key"]:
                continue
            if scope == "done" and not row["done"] or scope not in ("done", "all") and row["done"]:
                continue
            edge = now if scope == "upcoming" and len(row["at"]) > 10 else None
            item = _public(row, target, edge=edge)
            due = item["exact_at"] or item["at"]
            if calendar_view and due[:10] != target.isoformat():
                if not (scope == "today" and row["kind"] == "task" and due[:10] < target.isoformat()):
                    continue
            if scope in ("overdue", "upcoming"):
                if not due:
                    continue
                late = due < _iso(now)[:len(due)]
                if scope == "overdue" and (not late or item["kind"] != "task"):
                    continue
                if scope == "upcoming" and late:
                    continue
            rows.append(item)
        rows.sort(key=lambda x: (x["done"], not x["at"], x["exact_at"] or x["at"], -x["id"]))
        return rows

    def list(self, scope="all", kind="", query="", day=""):
        with self._transaction() as db:
            return self._rows(db, self._now(), scope, kind, query, day)

    def _brief(self, db, now, scope="today"):
        if scope not in ("today", "tomorrow"):
            raise PlannerError("브리핑은 오늘 또는 내일을 선택해 주세요.")
        items = self._rows(db, now, scope, for_briefing=True)
        # 밀린 할 일이 많아도 오늘 약속이 잘린 답변 뒤에 숨지 않도록 한다.
        items.sort(key=lambda item: item["kind"] != "event")
        events = sum(r["kind"] == "event" for r in items)
        label = "오늘" if scope == "today" else "내일"
        message = (_summary(items, now.date(), intro=f"{label} 일정 {events}건, 할 일 {len(items)-events}건이에요. ")
                   if items else f"{label}은 등록된 일정과 할 일이 없어요.")
        return items, message

    @staticmethod
    def _values(args, old, now, *, timer_at=None):
        kind = args.get("kind", old["kind"] if old else None)
        if not isinstance(kind, str) or kind not in KINDS:
            raise PlannerError("항목 종류를 선택해 주세요.")
        if old and kind != old["kind"]:
            raise PlannerError("수정할 때 항목 종류를 바꿀 수 없어요.")
        title = _text(args.get("title", old["title"] if old else ""))
        at = args.get("at", old["at"] if old else "")
        repeat = args.get("repeat", old["repeat"] if old else "none")
        if not isinstance(repeat, str) or repeat not in REPEATS:
            raise PlannerError("반복 주기를 확인해 주세요.")
        if (old and repeat != "none" and repeat == old["repeat"] and isinstance(at, str)
                and at[:10] == _public(old, now.date())["at"][:10]):
            # 다음 회차의 제목이나 시간만 바꿔도 월말 등 첫 회 기준을 유지한다.
            at = old["at"][:10] + at[10:]
        start = _date_text(at) if at != "" else None
        timed = len(at) == 16
        default_lead = old["lead"] if old and timed and len(old["at"]) == 16 else (0 if timed else -1)
        lead = _number(args.get("lead", default_lead), -1, MAX_LEAD, "알림 분 수")
        if kind in ("memory", "note") and at:
            raise PlannerError("메모와 기억에는 날짜를 넣을 수 없어요.")
        if not at and (kind == "event" or repeat != "none"):
            raise PlannerError("일정과 반복 항목에는 날짜가 필요해요.")
        if kind in ("timer", "alarm", "briefing") and (not timed or lead != 0):
            raise PlannerError("타이머, 알람, 브리핑은 시각과 정각 알림이 필요해요.")
        if kind == "timer" and repeat != "none":
            raise PlannerError("반복하려면 알람을 사용해 주세요.")
        if lead >= 0 and not timed:
            raise PlannerError("알림을 받으려면 날짜와 시각을 지정해 주세요.")
        if repeat == "weekdays" and start.weekday() >= 5:
            raise PlannerError("평일 반복은 월요일부터 금요일 사이에 시작해 주세요.")
        if ((repeat in ("daily", "weekdays") and lead >= 1440) or
                (repeat == "weekly" and lead >= MAX_LEAD)):
            raise PlannerError("미리 알릴 시간은 반복 주기보다 짧게 설정해 주세요.")
        exact = ""
        if kind == "timer":
            if timer_at:
                start = timer_at
            elif old and at == old["at"] and old["exact_at"]:
                start = datetime.fromisoformat(old["exact_at"])
            exact = _instant(start)
        values = dict(kind=kind, title=title, title_key=_key(title), at=at, exact_at=exact,
                      lead=lead, repeat=repeat)
        changed = not old or any(old[k] != values[k] for k in ("at", "exact_at", "lead", "repeat"))
        if changed:
            notice = _next_notice(start, repeat, lead, now)
            if lead >= 0 and not notice and not (old and old["done"]):
                raise PlannerError("알림 시각이 지났어요. 미래 시각을 지정하거나 알림을 꺼 주세요.")
            values["next_notice"] = "" if old and old["done"] else notice
        else:
            values["next_notice"] = old["next_notice"]
        return values, changed

    def _change(self, db, name, args, now):
        old = None
        if name in ("desk_edit", "desk_action"):
            old = self._read(db, args.get("id"))
            if "rev" in args and _number(args["rev"], label="변경 번호") != old["rev"]:
                raise PlannerError("목록이 변경됐어요. 다시 확인해 주세요.")
        if name == "desk_action":
            ident = old["id"]
            op = args.get("action")
            if op not in ("delete", "done", "reopen"):
                raise PlannerError("처리 방법을 확인해 주세요.")
            if op == "delete":
                # 이 호출은 상위 계층에서 사용자 확인을 받은 뒤에만 허용한다.
                db.execute("DELETE FROM items WHERE id=?", (ident,))
                if db.execute("SELECT 1 FROM items WHERE id=?", (ident,)).fetchone():
                    raise PlannerError("삭제 여부를 확인하지 못했어요.")
                return _receipt(op, _public(old, now.date()), now)
            done = op == "done"
            if bool(old["done"]) == done:
                raise PlannerError("이미 처리된 항목이에요.")
            notice = ""
            if not done and old["lead"] >= 0:
                start = datetime.fromisoformat(old["exact_at"] or old["at"])
                notice = _next_notice(start, old["repeat"], old["lead"], now)
                if not notice and old["kind"] in ("timer", "alarm", "briefing"):
                    raise PlannerError("시각이 지났어요. 먼저 미래 시각으로 수정해 주세요.")
            db.execute("DELETE FROM alerts WHERE item_id=?", (ident,))
            db.execute("UPDATE items SET done=?,next_notice=?,rev=rev+1 WHERE id=?", (done, notice, ident))
        else:
            timer_at = None
            if name == "timer":
                seconds = _number(args.get("seconds"), 1, MAX_SECONDS, "타이머 초 수")
                timer_at = now + timedelta(seconds=seconds)
                args = {"kind": "timer", "title": args.get("title", "타이머"), "at": _iso(timer_at)[:16]}
            if old and not set(args).intersection(_FIELDS):
                raise PlannerError("수정할 내용을 지정해 주세요.")
            values, changed = self._values(args, old, now, timer_at=timer_at)
            if old:
                op, ident = "edit", old["id"]
                if not changed and old["title"] == values["title"]:
                    raise PlannerError("기존 내용과 같아요.")
                if changed:
                    db.execute("DELETE FROM alerts WHERE item_id=?", (ident,))
                db.execute("""UPDATE items SET title=:title,title_key=:title_key,at=:at,
                           exact_at=:exact_at,lead=:lead,repeat=:repeat,next_notice=:next_notice,
                           rev=rev+1 WHERE id=:id""", dict(values, id=ident))
            else:
                if db.execute("SELECT count(*) FROM items").fetchone()[0] >= MAX_ITEMS:
                    raise PlannerError(f"수첩에는 {MAX_ITEMS}개까지 저장할 수 있어요.")
                op = "add"
                ident = db.execute("""INSERT INTO items(kind,title,title_key,at,exact_at,lead,repeat,next_notice)
                                   VALUES(:kind,:title,:title_key,:at,:exact_at,:lead,:repeat,:next_notice)""",
                                   values).lastrowid
        return _receipt(op, _public(self._read(db, ident), now.date()), now)

    def execute(self, name, args):
        """허용된 도구 한 건만 실행하고 커밋이 끝난 뒤 읽어 본 결과를 반환한다."""
        if (not isinstance(name, str) or name not in _TOOL_FIELDS or not isinstance(args, dict)
                or set(args) - _TOOL_FIELDS[name]):
            raise PlannerError("수첩 명령이나 입력 항목을 확인해 주세요.")
        write = name not in ("desk_list", "briefing")
        with self._lock:
            with self._transaction(write) as db:
                now = self._now()
                if write:
                    result = self._change(db, name, args, now)
                    focus = None if result["operation"] == "delete" else result["item"]
                else:
                    if name == "briefing":
                        items, message = self._brief(db, now, **args)
                    else:
                        items = self._rows(db, now, **args)
                        message = _summary(items, now.date())
                    result = {"ok": True, "message": message, "items": items[:RESULT_LIMIT],
                              "count": len(items), "truncated": len(items) > RESULT_LIMIT}
                    focus = items[0] if len(items) == 1 else None
            self._focus = (focus["id"], focus["rev"], time.monotonic()) if focus else None
            return result

    def clear_context(self):
        """대화 지우기와 함께 ‘그거’가 가리키는 대상을 잊는다."""
        with self._lock:
            self._focus = None

    def parse(self, text):
        """확정적 한국어 명령만 구조화한다. 승인이나 DB 변경은 하지 않는다."""
        if not isinstance(text, str) or not 1 <= len(text) <= 500:
            return []
        with self._transaction() as db:
            now = self._now()
            focus = None
            if self._focus and time.monotonic() - self._focus[2] <= 900:
                row = db.execute("SELECT * FROM items WHERE id=? AND rev=?", self._focus[:2]).fetchone()
                if row:
                    focus = _public(row, now.date())
            return parse_request(text, now, focus,
                                 lambda q: self._rows(db, now, "all", query=q))

    def _advance(self, db, now):
        # 한 시리즈의 미확인 알림은 최신 한 건으로 합친다. 같은 트랜잭션 안에서
        # 다음 회차까지 기록해야 정전 후에도 확인한 알림이 다시 생성되지 않는다.
        ready = list(db.execute("""SELECT * FROM items WHERE next_notice<>'' AND done=0
                                AND next_notice<=? ORDER BY next_notice,id""", (_instant(now),)))
        for row in ready:
            start = datetime.fromisoformat(row["exact_at"] or row["at"])
            ahead = timedelta(minutes=row["lead"])
            stamp = _occurrence(start, row["repeat"], now + ahead, forward=False)
            if not stamp:
                raise PlannerError("알림 날짜와 수첩 상태를 확인해 주세요.")
            db.execute("DELETE FROM alerts WHERE item_id=?", (row["id"],))
            db.execute("INSERT INTO alerts(item_id,scheduled,occurrence) VALUES(?,?,?)",
                       (row["id"], _instant(stamp - ahead), _instant(stamp)))
            following = _next_notice(start, row["repeat"], row["lead"], now + timedelta(microseconds=1))
            db.execute("UPDATE items SET next_notice=? WHERE id=?", (following, row["id"]))

    def due(self):
        """미확인 알림을 반환한다. 표시만 해서는 사라지지 않으며 ack가 필요하다."""
        with self._lock:
            now = self._now()
            with self._transaction() as db:
                ready = db.execute("""SELECT 1 FROM items WHERE next_notice<>'' AND done=0
                                    AND next_notice<=? LIMIT 1""", (_instant(now),)).fetchone()
            with self._transaction(write=bool(ready)) as db:
                if ready:
                    self._advance(db, now)
                # 부팅 직후 시계가 잠시 과거로 돌아가도 이미 발행한 미확인 건은 보인다.
                pending = db.execute("""SELECT a.*,i.kind,i.title,i.lead FROM alerts AS a
                                     JOIN items AS i ON a.item_id=i.id ORDER BY a.scheduled,a.id""")
                alerts, briefing = [], None
                for row in pending:
                    occurrence = row["occurrence"]
                    if row["kind"] == "briefing":
                        if briefing is None:
                            briefing = self._brief(db, now)[1]
                        message = briefing
                    elif row["kind"] == "timer":
                        message = f"{row['title']} 시간이 다 됐어요."
                    else:
                        message = f"{_when(occurrence, now.date())} · {row['title']}"
                    alerts.append({"id": ALERT_OFFSET + row["id"], "item_id": row["item_id"],
                                   "kind": row["kind"], "title": row["title"], "message": message,
                                   "at": occurrence[:16], "exact_at": occurrence[:19],
                                   "scheduled": row["scheduled"][:19], "lead": row["lead"]})
                return alerts

    def ack(self, ident):
        """확인한 알림 ID 한 건만 처리한다. 옛 알림을 눌러도 다음 회차는 그대로다."""
        ident = _number(ident, label="알림 번호") - ALERT_OFFSET
        with self._transaction(write=True) as db:
            row = db.execute("""SELECT item_id,kind,repeat FROM alerts JOIN items
                             ON alerts.item_id=items.id WHERE alerts.id=?""", (ident,)).fetchone()
            if not row:
                return False
            db.execute("DELETE FROM alerts WHERE id=?", (ident,))
            if row["kind"] in ("alarm", "timer", "briefing") and row["repeat"] == "none":
                db.execute("UPDATE items SET done=1,rev=rev+1 WHERE id=?", (row["item_id"],))
            return True
