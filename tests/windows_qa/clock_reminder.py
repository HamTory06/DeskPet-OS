"""Observe the stock Windows simulator's local clock. Only an isolated synthetic profile is used."""
import argparse
import datetime as dt
import json
import os
from pathlib import Path
import shutil
import subprocess
import sqlite3
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import resize
import soak


KST = dt.timezone(dt.timedelta(hours=9))
PROG = "6e9ad6c55056d32199aeb2f1f6344229474967e2b9a0ae5a4119adc8266ed8e5"
SIZE = (800, 480)


def need(value, issue):
    if not value:
        raise RuntimeError(issue)


def now():
    return dt.datetime.now(KST)


def stamp():
    return now().isoformat(timespec="milliseconds")


def write(p, record):
    with p.open("x", encoding="utf8", newline="\n") as f:
        json.dump(record, f, indent=2, ensure_ascii=False)
        f.write("\n")


def storage(profile):
    db = profile / "notebook.sqlite3"
    need(db.is_file() and not db.is_symlink() and db.resolve().parent == profile, "test database path")
    return sqlite3.connect(db.as_uri() + "?mode=ro", uri=True, timeout=2)


def read_appointment(profile, start, due, revision, ready=True):
    database = storage(profile)
    try:
        need(database.execute("pragma quick_check").fetchall() == [("ok",)], "database integrity")
        items = database.execute("select id, kind, title, at, lead, rev, next_notice from items").fetchall()
        need(len(items) == 1, "one appointment expected")
        ident, kind, title, at, lead, rev, target = items[0]
        need(kind == "event" and title == "거래처 미팅" and at == start.strftime("%Y-%m-%dT%H:%M"), "wrong appointment")
        need(rev == revision and (revision == 1 or lead == 30), "unexpected revision")
        if ready and revision == 2:
            need(target[:19] == due.strftime("%Y-%m-%dT%H:%M:%S"), "wrong notification")
        count = database.execute("select count(*) from alerts").fetchone()[0]
        return dict(item=ident, at=at, revision=rev, lead=lead, notice=target[:19], unread=count)
    finally:
        database.close()


def enter(seed_program, profile, start, due):
    # Populate an empty synthetic profile using the local Rust assistant API.
    need(seed_program and seed_program.is_file() and not seed_program.is_symlink(), "local fixture program required")
    need(seed_program.name == "clock-seed.exe" and not profile.exists(), "fresh test fixture")
    result = subprocess.run([seed_program, profile], check=True, capture_output=True, timeout=40,
                            stdin=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW)
    need(result.stdout.strip() == b"NATIVE_APPOINTMENT_OK", "appointment creation")
    saved = read_appointment(profile, start, due, 2)
    need(not saved["unread"], "expected a future appointment")
    return dict(saved=saved, finished=stamp(), input="isolated local Rust assistant API",
                helperSha256=soak.checksum(seed_program), helperSource=soak.checksum(Path(__file__).with_name("clock_seed.rs")))


def watch(app, profile, start, due, seed):
    report = dict(started=stamp(), privateDesktop=True, mockAudio=True, executableSha256=PROG)
    need(40 < (due-now()).total_seconds() <= 3600, "observe in the final hour before 14:30 KST")
    with soak.isolated(app, profile, window_size="800x480") as (desk, proc):
        hwnd, _, _ = resize.stable(desk, proc, SIZE, 20)
        need(read_appointment(profile, start, due, 2) == seed["saved"], "reloaded appointment")
        report["restored"] = stamp()
        time.sleep(max(0, (due-now()).total_seconds()-15))
        log = []
        db = storage(profile)
        try:
            while now() < due + dt.timedelta(seconds=30):
                rows = db.execute("select item_id, scheduled, occurrence from alerts").fetchall()
                observed = now()
                log.append(dict(at=observed.isoformat(timespec="milliseconds"), count=len(rows)))
                if rows:
                    need(len(rows) == 1 and rows[0][0] == seed["saved"]["item"], "single matching alert")
                    need(rows[0][1][:19] == due.strftime("%Y-%m-%dT%H:%M:%S") and
                         rows[0][2][:16] == start.strftime("%Y-%m-%dT%H:%M"), "alert timestamp")
                    break
                time.sleep(.2)
            else:
                raise RuntimeError("no local alert before observation deadline")
        finally:
            db.close()
        need(len(log)>1 and not log[-2]["count"] and dt.datetime.fromisoformat(log[0]["at"])<due, "no negative control")
        need(observed >= due, "notification recorded early")
        report.update(lastAbsent=log[-2]["at"], firstPresent=log[-1]["at"], rowsRead=len(log),
                      offsetSeconds=round((observed-due).total_seconds(), 3), due=due.isoformat())
        time.sleep(3)
        resize.stable(desk, proc, SIZE)
        # A private desktop can drop synthetic pointer messages. Only retry
        # while that same test alarm is still pending.
        for attempt in range(1, 4):
            resize.logical_click(hwnd, proc, SIZE, (606,357))
            time.sleep(1)
            after = read_appointment(profile, start, due, 2, ready=False)
            if not after["unread"]:
                break
        report["dismissAttempts"] = attempt
        need(after["unread"] == 0 and after["item"] == seed["saved"]["item"], "acknowledgement")
        report["acknowledged"] = stamp()
        resize.close_own(hwnd, proc)
    with soak.isolated(app, profile, window_size="800x480") as (desk, proc):
        hwnd, _, _ = resize.stable(desk, proc, SIZE, 20)
        time.sleep(3)
        final = read_appointment(profile, start, due, 2, ready=False)
        need(final == after, "duplicate alert after reopening")
        resize.close_own(hwnd, proc)
    report.update(savedAfterRestart=final, closed=stamp(), seed=seed, status="passed")
    return report


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("phase", choices=("create", "watch"))
    p.add_argument("--exe", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--seed-program", type=Path, help="locally built clock-seed.exe for create only")
    a = p.parse_args()
    need(os.name == "nt" and not a.exe.is_symlink() and soak.checksum(a.exe) == PROG, "test copy of 1.0.4 required")
    root = a.out.resolve()
    app = root / "DeskPet-Simulator.exe"
    profile = root / "private-profile"
    need(not a.out.is_symlink() and not profile.is_symlink() and not app.is_symlink(), "no links")
    soak.checked(soak.set_dpi(-4))
    clock = now()
    start = clock.replace(hour=15, minute=0, second=0, microsecond=0)
    due = start - dt.timedelta(minutes=30)
    identity = root / "fixture.json"
    if a.phase == "create":
        need((due-now()).total_seconds() > 120, "create before 14:28 KST")
        root.mkdir(exist_ok=False, parents=True)
        shutil.copyfile(a.exe, app)
        need(soak.checksum(app) == PROG, "wrong copy")
        summary = enter(a.seed_program, profile, start, due)
        summary.update(executableSha256=PROG, due=due.isoformat())
        write(identity, summary)
    else:
        summary = json.loads(identity.read_bytes())
        need(summary["due"] == due.isoformat() and summary["executableSha256"] == PROG
             and soak.checksum(app) == PROG, "different fixture")
        summary = watch(app, profile, start, due, summary)
        write(root / "watch.json", summary)
    print(a.phase, summary, flush=True)


if __name__ == "__main__":
    main()
