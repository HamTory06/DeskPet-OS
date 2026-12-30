"""Create or resume a disposable calendar QA overlay. No clock changes or physical devices."""
from __future__ import annotations

import argparse
import base64
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "builder"))
import build
import vm

IMAGE = "18a869510641b96117d8d0b5ed5039b7284b4e96b912a6720e96691d388e55ed"
KST = dt.timezone(dt.timedelta(hours=9))
FRAMES = {"create": [], "watch": ["before", "notified"], "dismiss": ["reopened", "dismissed"], "check": ["final"]}


def need(value, detail):
    if not value:
        raise ValueError(detail)


def now():
    return dt.datetime.now(KST)


def write(path, data):
    with path.open("x", encoding="utf8") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
        f.write("\n")


def verify_overlay(path, size):
    result = subprocess.check_output(["qemu-img", "info", "--output=json", "-f", "qcow2", path.name], cwd=path.parent)
    info = json.loads(result)
    need(info["format"] == "qcow2" and info["virtual-size"] == size and info["backing-filename"] == "original.img"
         and info["backing-filename-format"] == "raw", "overlay must use the original guest-only image")
    subprocess.run(["qemu-img", "check", "-q", "-f", "qcow2", path.name], cwd=path.parent, check=True)


def phase(args, name, due, work, folder, files, previous=None):
    overlay = work / "qa-state.qcow2"
    if previous:
        saved = folder / "created.qcow2"
        need(saved.is_file() and not saved.is_symlink() and previous["savedOverlaySha256"] == build.sha(saved),
             "saved overlay hash")
        shutil.copyfile(saved, overlay)
    verify_overlay(overlay, (work / "original.img").stat().st_size)
    log = folder / (name + ".uart.log")
    start = now()
    print("Starting", name, start.isoformat(), "target", due.isoformat(), flush=True)
    console = vm.vm(work, overlay, "smoke", files, timeout=4650 if name == "watch" else 680, mem=2304,
                    extra="systemd.unit=deskpet.target systemd.show_status=false systemd.default_timeout_start_sec=150s "
                          f"momo.day={name} momo.alarm={int(due.timestamp())} momo.practice={int(args.practice)}",
                    live_log=log, marker="DESKPET_DAY_OK " + name)
    finish = now()
    need("reboot: Power down" in console, "guest did not shut down")
    verify_overlay(overlay, (work / "original.img").stat().st_size)
    rows = [json.loads(v) for v in re.findall(r"^MOMO_DAY (\{.*\})", console, re.M)]
    need(rows[0]["phase"] == name and rows[0]["due"] == due.isoformat(), "wrong guest or date")
    guest_boot = dt.datetime.fromisoformat(rows[0]["observed"])
    need(start <= guest_boot <= finish, "guest date outside the real host interval")
    frames = {}
    for key, encoded in re.findall(r"DAY_FRAME_BEGIN ([a-z]+)\s+(.+?)\s+DAY_FRAME_END", console, re.S):
        need(key in FRAMES[name] and key not in frames, "unexpected screenshot")
        data = base64.b64decode("".join(encoded.split()), validate=True)
        need(data[:8] == b"\x89PNG\r\n\x1a\n" and struct.unpack(">II", data[16:24]) == (800,480), "frame geometry")
        target = folder / (key + ".png")
        with target.open("xb") as f:
            f.write(data)
        frames[key] = hashlib.sha256(data).hexdigest()
    need(list(frames) == FRAMES[name], "missing or reordered frames")
    result = dict(phase=name, started=start.isoformat(), finished=finish.isoformat(), events=rows, frames=frames,
                  logSha256=build.sha(log), checkedOverlay=True, guestShutdown=True)
    if name == "create":
        save = folder / "created.qcow2"
        need(not save.exists() and not save.is_symlink(), "use a fresh overlay")
        shutil.copyfile(overlay, save)
        result["savedOverlaySha256"] = build.sha(save)
        need(result["savedOverlaySha256"] == build.sha(overlay), "overlay copy")
    write(folder / (name + ".json"), result)
    print("Completed", name, finish.isoformat(), list(frames), flush=True)
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--work", type=Path, required=True, help="1.0.5 builder folder with pi.img and kernel")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--practice", action="store_true", help="use an appointment due in about seven minutes")
    p.add_argument("step", choices=("create", "watch", "catch-up"))
    a = p.parse_args()
    os.umask(0o077)
    base = a.work.resolve(strict=True)
    source = base / "pi.img"
    need(os.getuid() != 0 and source.is_file() and not source.is_symlink(), "expect an ordinary user and image")
    need(source.stat().st_size == 4831838208 and build.sha(source) == IMAGE, "expected 1.0.5 image")
    build.verify_layout(source)
    need(not a.out.is_symlink(), "output path")
    dest = a.out.resolve()
    if a.step == "create":
        dest.mkdir(parents=True, exist_ok=False)
        t = now()
        due = (t + dt.timedelta(minutes=7)).replace(second=0, microsecond=0) if a.practice else (
            t + dt.timedelta(days=1)).replace(hour=14, minute=30, second=0, microsecond=0)
        write(dest / "input.json", dict(practice=a.practice, source=IMAGE, due=due.isoformat()))
    else:
        spec = json.loads((dest / "input.json").read_bytes())
        need(spec["practice"] == a.practice and spec["source"] == IMAGE, "wrong test data")
        due = dt.datetime.fromisoformat(spec["due"])
        if a.step == "catch-up":
            need(now() > due, "an overdue card is required")
        else:
            need(145 <= (due-now()).total_seconds() <= 3600, "start in the final hour at least 145 seconds before the due time")
    with tempfile.TemporaryDirectory(dir=base, prefix="calendar-qa-") as temp:
        root = Path(temp)
        os.link(source, root / "original.img")
        kernel = base / "kernel"
        (root / "kernel").symlink_to(kernel, target_is_directory=True)
        version, = (kernel / "usr/lib/modules").iterdir()
        need((version/"modules.dep").is_file(), "incomplete QA kernel")
        modules = root / "modules.tar"
        subprocess.run(["tar", "-cf", str(modules), "-C", str(kernel), "usr/lib/modules/" + version.name], check=True)
        probe = root / "probe.sh"
        probe.write_text("#!/bin/bash\nset -euo pipefail\nexport LANG=C.UTF-8 LC_ALL=C.UTF-8 SYSTEMD_PAGER=cat\n"
                         "cd /usr/local/share/deskpet-probe\npython3 -Bu - <<'DAY_GUEST'\n"
                         + (HERE / "guest.py").read_text(encoding="utf8") + "\nDAY_GUEST\n", encoding="utf8")
        inject = root / "inject.sh"
        fixture = (build.HERE / "inject.sh").read_text()
        need(fixture.count("RuntimeMaxSec=660") == 1, "unknown guest service")
        inject.write_text(fixture.replace("RuntimeMaxSec=660", "RuntimeMaxSec=4320"))
        files = {"inject.sh": inject, "probe.sh": probe, "qemu-modules.tar": modules,
                 "check.sh": build.HERE / "check.sh", "guest_client.py": build.HERE / "guest_client.py"}
        if a.step == "create":
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", "original.img",
                            "qa-state.qcow2"], cwd=root, check=True)
            phase(a, "create", due, root, dest, files)
        else:
            create = json.loads((dest / "create.json").read_bytes())
            if a.step == "catch-up":
                # Never infer an on-time display from a late boot.
                dismiss = phase(a, "dismiss", due, root, dest, files, create)
                check = phase(a, "check", due, root, dest, files)
                rows = [r for step in (create, dismiss, check) for r in step["events"]]
                need(len({r["itemId"] for r in rows if "itemId" in r}) == 1, "different item")
                pending, = [r for r in rows if r["step"] == "unread"]
                ack, = [r for r in rows if r["step"] == "acknowledged"]
                need(pending["alertId"] == ack["alertId"], "not the persisted alert")
                need(rows[-1]["step"] == "complete" and rows[-1]["remaining"] == 0, "duplicate")
                need(build.sha(source) == IMAGE, "reference changed")
                write(dest / "catch-up.json", dict(practice=a.practice, due=due.isoformat(),
                      sourceSha256=IMAGE, originalUnchanged=True, boots=[create, dismiss, check],
                      virtualHardware=True, network=False, onTimeFrameConfirmed=False))
                print("CALENDAR_CATCH_UP_OK", due.isoformat())
                return
            watch = phase(a, "watch", due, root, dest, files, create)
            dismiss = phase(a, "dismiss", due, root, dest, files)
            check = phase(a, "check", due, root, dest, files)
            rows = [z for trial in (create, watch, dismiss, check) for z in trial["events"]]
            need(len({s["itemId"] for s in rows if "itemId" in s}) == 1, "meeting changed")
            unread = [s["alertId"] for s in rows if s["step"] == "unread"]
            need(len(unread) == 2 and len(set(unread)) == 1, "unread notification changed")
            need([s["alertId"] for s in rows if s["step"] == "acknowledged"] == unread[:1], "wrong acknowledgement")
            screens = {s["label"]:s for s in rows if s["step"] == "frame"}
            before = dt.datetime.fromisoformat(screens["before"]["frameEnd"])
            after = dt.datetime.fromisoformat(screens["notified"]["frameEnd"])
            need(before < due < after and (after - due).total_seconds() <= 25, "notification timing")
            need(build.sha(source) == IMAGE, "reference image changed")
            write(dest / "result.json", dict(practice=a.practice, due=due.isoformat(), sourceSha256=IMAGE,
                  originalUnchanged=True, boots=[create,watch,dismiss,check], virtualHardware=True, network=False,
                  lastNegativeFrame=(before-due).total_seconds(), firstPositiveFrame=(after-due).total_seconds()))
            print("CALENDAR_REBOOT_OK", before.isoformat(), due.isoformat(), after.isoformat())
    need(build.sha(source) == IMAGE, "image hash")


if __name__ == "__main__":
    main()
