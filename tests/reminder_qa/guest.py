"""Guest checks for an actual local-time reminder. This file is injected into a QA overlay only."""
import base64
import datetime as dt
import json
import os
from pathlib import Path
import pwd
import re
import subprocess
import time

from guest_client import Client

KST = dt.timezone(dt.timedelta(hours=9))
NAME = "거래처 미팅"
client = Client()


def need(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def now():
    return dt.datetime.now(KST)


def tick():
    return now().isoformat(timespec="milliseconds")


def emit(step, **data):
    print("MOMO_DAY " + json.dumps(dict(step=step, observed=tick(), **data), separators=(",", ":")), flush=True)


def action(operation, **params):
    result = client.request("action", dict(action=operation, **params))
    need(result.get("ok"), "operation failed: " + operation)


def state():
    s = client.request("state")
    cfg = s["config"]
    need(s["native"] == "rust" and s["version"] == "1.0.3" and not s["simulator"], "app identity")
    need(not any((s["online"], s["voice"], s["cameraActive"], cfg["camera"], cfg["mic"], cfg["share"])),
         "expected an offline synthetic notebook")
    need(s["notebookAvailable"] and not s.get("pending"), "planner not ready")
    return s


def chat(text):
    action("chat", text=text)
    end = time.monotonic() + 35
    while time.monotonic() < end:
        s = state()
        if not s["busy"] and s["history"][-1]["role"] == "assistant":
            return s["history"][-1]["text"]
        time.sleep(.25)
    raise RuntimeError("planner response missing")


def frame(label, expected, defer=False):
    uid = pwd.getpwnam("deskpet-display").pw_uid
    cmd = ["runuser", "-u", "deskpet-display", "--", "env", "XDG_RUNTIME_DIR=/run/user/" + str(uid),
           "WAYLAND_DISPLAY=wayland-0", "grim"]
    deadline = time.monotonic() + 18
    while True:
        start = tick()
        data = subprocess.check_output(cmd + ["-t", "ppm", "-"])
        read = tick()
        head, dim, span, pix = data.split(b"\n", 3)
        need((head, dim, span) == (b"P6", b"800 480", b"255") and len(pix) == 800 * 480 * 3,
             "800x480 frame expected")
        # Inspect the alert sheet and the blue acknowledgement button separately.
        light = sum(min(pix[i:i+3]) > 207 for y in range(111, 321, 5)
                    for i in range((800*y + 110)*3, (800*y + 690)*3, 15))
        blue = sum(pix[i] < 80 and pix[i+2] > 175 and pix[i+2] - pix[i+1] > 55
                   for y in range(341, 376, 2) for i in range((800*y + 528)*3, (800*y + 692)*3, 6))
        visible = light > 3000 and blue > 650
        if visible == expected:
            break
        need(time.monotonic() < deadline, "alert sheet visibility differs")
        time.sleep(.3)
    emit("frame", label=label, sheet=visible, lightSamples=light, buttonSamples=blue,
         frameStart=start, frameEnd=read)
    png = subprocess.check_output(cmd + ["-"])
    if defer:
        return dt.datetime.fromisoformat(read), png
    send_frame(label, png)


def send_frame(label, png):
    print("DAY_FRAME_BEGIN " + label, flush=True)
    print(base64.b64encode(png).decode("ascii"), flush=True)
    print("DAY_FRAME_END", flush=True)


def meeting(s, deadline):
    need(s["setup"] and len(s["items"]) == 1, "calendar count")
    row = s["items"][0]
    at = deadline + dt.timedelta(minutes=30)
    need(row["title"] == NAME and row["kind"] == "event" and row["lead"] == 30
         and row["at"] == at.strftime("%Y-%m-%dT%H:%M") and not row["done"], "appointment mismatch")
    return row


def reminder(s, deadline):
    row = meeting(s, deadline)
    need(len(s["alerts"]) == 1, "expected exactly one reminder")
    note = s["alerts"][0]
    need(note["scheduled"] == deadline.strftime("%Y-%m-%dT%H:%M:%S") and note["item_id"] == row["id"]
         and note["at"] == row["at"] and note["lead"] == 30 and note["title"] == NAME, "wrong reminder")
    emit("unread", itemId=row["id"], alertId=note["id"], scheduled=note["scheduled"], at=note["at"])
    return note["id"]


def test():
    cmdline = Path("/proc/cmdline").read_text().split()
    need(os.getuid() == 0 and "deskpet.mode=smoke" in cmdline
         and b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes()
         and {x.name for x in Path("/sys/class/net").iterdir()} == {"lo"}, "private VM only")
    mode, = [v.split("=")[1] for v in cmdline if re.fullmatch(r"momo\.day=(create|watch|dismiss|check)", v)]
    event_time, = [v.split("=")[1] for v in cmdline if re.fullmatch(r"momo\.alarm=\d{10}", v)]
    due = dt.datetime.fromtimestamp(int(event_time), KST)
    cutoff = time.monotonic() + 150
    while time.monotonic() < cutoff:
        try:
            if client.request("health").get("display"):
                break
        except (OSError, ValueError):
            pass
        time.sleep(.6)
    else:
        raise RuntimeError("display did not start")
    time.sleep(2)
    emit("boot", phase=mode, due=due.isoformat(), zone=time.strftime("%z"), appointment=(due+dt.timedelta(minutes=30)).isoformat())
    need(time.strftime("%z") == "+0900", "expected Seoul system timezone")
    s = state()
    if mode == "create":
        need(not s["items"] and not s["alerts"] and not s["setup"], "use an empty upper layer")
        action("setup")
        if "momo.practice=1" in cmdline:
            action("planner", name="desk_add", arguments=dict(kind="event", title=NAME, lead=30,
                   at=(due+dt.timedelta(minutes=30)).strftime("%Y-%m-%dT%H:%M")))
        else:
            need(due.date() == now().date()+dt.timedelta(days=1)
                 and (due.hour, due.minute) == (14, 30), "not tomorrow 14:30 KST")
            need(NAME in chat("내일 오후 3시에 거래처 미팅 등록해줘."), "meeting command")
            need("오후 2시 30분" in chat("그거 30분 전에 알려줘."), "reminder follow-up")
        s = state()
        item = meeting(s, due)
        need(not s["alerts"] and item["notify_at"] == due.strftime("%Y-%m-%dT%H:%M:%S"), "bad initial state")
        emit("saved", itemId=item["id"], revision=item["rev"], at=item["at"], scheduled=item["notify_at"])
    elif mode == "watch":
        item = meeting(s, due)
        need(not s["history"] and not s["alerts"] and item["notify_at"] == due.strftime("%Y-%m-%dT%H:%M:%S"),
             "wrong persisted schedule")
        need(20 <= (due-now()).total_seconds() <= 3600, "boot before the reminder within the final hour")
        emit("waiting", itemId=item["id"], revision=item["rev"], scheduled=item["notify_at"])
        # No planner or state request until the framebuffer itself has shown the alert.
        time.sleep(max(0, (due-now()).total_seconds()-8))
        # Hold both PNGs in memory until the timed observation has finished.
        # Console transmission can be slower than the interval to the deadline.
        baseline, before = frame("before", False, defer=True)
        need(baseline < due, "baseline capture late")
        time.sleep(max(0, (due-now()).total_seconds()+1.5))
        measured, after = frame("notified", True, defer=True)
        need(measured >= due, "observation before the requested time")
        reminder(state(), due)
        send_frame("before", before)
        send_frame("notified", after)
    elif mode == "dismiss":
        alert_id = reminder(s, due)
        frame("reopened", True)
        action("ack", id=alert_id)
        time.sleep(2)
        frame("dismissed", False)
        s = state()
        need(not s["alerts"], "reminder still pending")
        emit("acknowledged", itemId=meeting(s, due)["id"], alertId=alert_id)
    else:
        need(not s["alerts"], "duplicated alert after restart")
        frame("final", False)
        emit("complete", itemId=meeting(s, due)["id"], remaining=len(s["alerts"]))
    print("DESKPET_DAY_OK " + mode, flush=True)


if __name__ == "__main__":
    test()
