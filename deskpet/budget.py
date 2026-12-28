"""Device-only KST ledger. Store counters and micro-USD, never prompts, keys or audio."""
from __future__ import annotations

from contextlib import contextmanager, closing
from datetime import datetime, timezone, timedelta
from decimal import Decimal, ROUND_CEILING
import json
import math
from pathlib import Path
import sqlite3
import time

from . import Problem

KST = timezone(timedelta(hours=9))
MODEL = "gpt-realtime-2.1-mini"
TRANSCRIBE = "gpt-transcribe"
MAX_OUTPUT = 1024
LIMIT = 100_000_000
# Bound even an uncached 128k all-audio input, then a full audio output.
RESPONSE_HOLD = 128_000 * 10 + MAX_OUTPUT * 20
VOICE_SECONDS = 600
AUDIO_HOLD = 55_000  # 600s × $0.0045/min, plus rounding / segment overlap
RATES = {"input": (60, 1000, 80), "output": (240, 2000, 2000), "cached": (6, 30, 8)}
FIELDS = ("text_tokens", "audio_tokens", "image_tokens")


def now():
    return datetime.now(KST)


def _count(num):
    if type(num) is not int or not 0 <= num <= 10**8:
        raise ValueError("invalid usage")
    return num


def estimate(usage):
    # Cents per million tokens = 1/100 micro-USD per token.
    if not isinstance(usage, dict):
        raise ValueError("missing usage")
    units = 0
    safe = {}
    for side in ("input", "output"):
        n = _count(usage.get(side + "_tokens"))
        safe[side + "_tokens"] = n
        d = usage.get(side + "_token_details") or {}
        if not isinstance(d, dict):
            raise ValueError()
        counts = tuple(_count(d.get(k, 0)) for k in FIELDS)
        if sum(counts) > n:
            raise ValueError()
        parsed = dict(zip(FIELDS, counts))
        units += (n - sum(counts)) * max(RATES[side])
        units += sum(a * b for a, b in zip(counts, RATES[side]))
        if side == "input":
            cached = d.get("cached_tokens_details") or {}
            if not isinstance(cached, dict):
                raise ValueError()
            cc = tuple(_count(cached.get(k, 0)) for k in FIELDS)
            # Never give an unsupported cache discount.
            if (sum(cc) == _count(d.get("cached_tokens", 0))
                    and all(x <= y for x, y in zip(cc, counts))):
                units -= sum(c*(s-r) for c,s,r in zip(cc,RATES[side],RATES["cached"]))
                parsed["cached_tokens_details"] = dict(zip(FIELDS, cc))
        safe[side + "_token_details"] = parsed
    total = safe["input_tokens"] + safe["output_tokens"]
    if total < 1 or _count(usage.get("total_tokens", total)) != total:
        raise ValueError()
    return (units + 99) // 100, total, safe


class Ledger:
    def __init__(self, path, clock=now):
        self.path = Path(path)
        self.clock = clock
        if self.path.is_symlink():
            raise Problem("사용 기록 파일을 확인해 주세요.")
        with closing(sqlite3.connect(self.path)) as db:
            db.execute("PRAGMA journal_mode=WAL")
            if db.execute("PRAGMA quick_check").fetchone()[0] != "ok":
                raise Problem("사용 기록을 확인할 수 없어 유료 요청을 중지했어요.")
            db.executescript("""
                CREATE TABLE IF NOT EXISTS usage (
                    id INTEGER PRIMARY KEY, month TEXT NOT NULL, created INTEGER NOT NULL,
                    model TEXT NOT NULL, pending INTEGER NOT NULL CHECK(pending >= 0),
                    cost INTEGER NOT NULL DEFAULT 0 CHECK(cost >= 0),
                    tokens INTEGER NOT NULL DEFAULT 0, seconds REAL NOT NULL DEFAULT 0,
                    details TEXT, state TEXT NOT NULL DEFAULT 'reserved');
                CREATE INDEX IF NOT EXISTS usage_month ON usage(month);
            """)

    @contextmanager
    def _db(self, write=False):
        try:
            if not self.path.is_file() or self.path.is_symlink():
                raise Problem("사용량 기록이 사라져 새 요청을 중지했어요.")
            with closing(sqlite3.connect(self.path, timeout=4)) as db, db:
                db.execute("PRAGMA synchronous=FULL")
                if write:
                    db.execute("BEGIN IMMEDIATE")
                yield db
        except sqlite3.Error:
            raise Problem("예산 기록 오류로 유료 요청을 중지했어요.") from None

    def month(self):
        return self.clock().astimezone(KST).strftime("%Y-%m")

    @staticmethod
    def _sums(db, month):
        return db.execute("""SELECT coalesce(sum(cost),0), coalesce(sum(pending),0),
            coalesce(sum(tokens),0), coalesce(sum(seconds),0),count(*),
            coalesce(sum(state='reported'),0) FROM usage WHERE month=?""", (month,)).fetchone()

    def reserve(self, model=MODEL):
        if model not in (MODEL, TRANSCRIBE):
            raise Problem("요금을 확인한 모델만 사용할 수 있어요.")
        hold = RESPONSE_HOLD if model == MODEL else AUDIO_HOLD
        with self._db(True) as db:
            month = self.month()
            last = db.execute("SELECT max(month) FROM usage").fetchone()[0]
            if last and month < last:
                raise Problem("기기 날짜가 이전 달로 돌아갔어요. 시간을 동기화해 주세요.")
            cost, pending, *_ = self._sums(db, month)
            if cost + pending + hold > LIMIT:
                raise Problem("이번 달 100달러 한도에 가까워 외부 AI 요청을 멈췄어요. 수첩은 계속 쓸 수 있어요.")
            return db.execute("INSERT INTO usage(month,created,model,pending) VALUES (?,?,?,?)",
                              (month, int(self.clock().timestamp()), model, hold)).lastrowid

    def settle(self, ticket, usage):
        try:
            cost, tokens, details = estimate(usage)
        except (ValueError, TypeError, OverflowError):
            # Missing/partial/corrupt usage leaves the original reservation in place.
            return False
        with self._db(True) as db:
            changed = db.execute("""UPDATE usage SET pending=0,cost=?,tokens=?,details=?,state='reported'
                WHERE id=? AND model=? AND state='reserved'""",
                (cost, tokens, json.dumps(details), ticket, MODEL)).rowcount
        return bool(changed)

    def transcription(self, ticket, seconds, *, finish=False, sent_seconds=None):
        if type(seconds) not in (int, float) or not math.isfinite(seconds) or seconds < 0:
            raise ValueError("invalid duration")
        with self._db(True) as db:
            row = db.execute("""SELECT seconds FROM usage WHERE id=? AND model=? AND
                                 state='reserved'""", (ticket, TRANSCRIBE)).fetchone()
            if row is None:
                return
            sec = row[0] + seconds
            estimate_usd = lambda s: int((Decimal(str(s))*75).to_integral_value(rounding=ROUND_CEILING))
            price = estimate_usd(sec)
            remaining = max(0, AUDIO_HOLD - price)
            state = "reserved"
            if finish:
                # When an event is missing, account for all submitted audio conservatively.
                uncertain = max(0, estimate_usd(sent_seconds or 0) - price)
                remaining = uncertain
                state = "uncertain" if uncertain else "reported"
            db.execute("UPDATE usage SET pending=?,cost=?,seconds=?,state=? WHERE id=?",
                       (remaining, price, sec, state, ticket))

    def summary(self):
        month = self.month()
        with self._db() as db:
            price, pending, tokens, sec, requests, reports = self._sums(db, month)
        used = price + pending
        warning = ""
        if used + RESPONSE_HOLD > LIMIT:
            warning = "100달러 한도 보호 중 · 새 AI 요청 중단"
        elif used >= 90_000_000:
            warning = "이 기기에서 월 예산의 90% 이상을 사용 또는 예약했어요."
        elif used >= 75_000_000:
            warning = "이 기기에서 월 예산의 75% 이상을 사용 또는 예약했어요."
        return dict(month=month, limit=100, estimated=price/1e6, reserved=pending/1e6,
                    tokens=tokens, seconds=round(sec, 2), warning=warning, model=MODEL,
                    transcription=TRANSCRIBE, requests=requests, reports=reports, billed=None)
