# Appended to the viewer's guarded preflight inside a private test overlay.
# The test conductor uses virtual input. This observer can only ask for state.
python3 -I -B -u - <<'PY'
import datetime
import hashlib
import os
import json
from pathlib import Path
import re
import socket
import time


def active(service):
    path = Path("/sys/fs/cgroup/system.slice/deskpet-" + service + ".service/cgroup.procs")
    try:
        return bool(path.read_text().strip())
    except OSError:
        return False


def read_state():
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
        client.settimeout(12)
        client.connect("/run/deskpet-session/momo.sock")
        client.sendall(b'{"op":"state"}\n')
        with client.makefile("rb") as stream:
            return json.loads(stream.readline(262145))


shortcuts = os.environ.get("MOMO_SHORTCUTS_QA") == "1"
planner = os.environ.get("MOMO_PLANNER_QA") == "1" or shortcuts
remaining = None
last = None
while True:
    try:
        row = read_state()
    except (OSError, ValueError):
        break
    cfg = row["config"]
    ai = cfg["ai"]
    assert cfg["embeddedAssistant"] and not row["simulator"] and row["version"] == "1.0.5"
    assert not cfg["mic"] and not cfg["camera"] and not row["voice"] and not row["online"]
    assert (planner or not row["items"]) and len(row["capabilities"]) == 116
    history = row["history"]
    item = history[-1] if history else {}
    user = next((v.get("text", "") for v in reversed(history) if v["role"] == "user"), "")
    reply = item["text"] if item.get("role") == "assistant" else ""
    first_line = re.sub(r"\s+", "", reply.split("\n")[0]).replace("×", "x")
    pending = row.get("pending") or {}
    flags = dict(
        setup=bool(row["setup"]), paired=ai.get("provider") == "openbot" and bool(ai.get("on_device")),
        sharing=bool(cfg["share"]), mic=bool(cfg["mic"]), camera=bool(cfg["camera"]),
        pending=bool(pending), power=pending.get("kind") == "power", busy=bool(row.get("busy")),
        turns=len(history), greeting=user == "모모야, 안녕!",
        reply_ok=reply == "안녕하세요!",
        ratio_ok=user == "현재 화면 비율 알려줘" and "800x480" in first_line and "5:3" in first_line,
        settings_request=user == "설정 열어줘" and reply == "설정은 기기에서 직접 열고 변경해 주세요. 모모는 상태만 조회할 수 있어요.",
        reply_length=len(reply), reply_sha256=hashlib.sha256(reply.encode()).hexdigest() if reply else None,
        graph=active("openbot"), model=active("model"), catalogue=len(row["capabilities"]),
    )
    if planner:
        items = row["items"]
        meetings = [v for v in items if v.get("kind") == "event"]
        timers = [v for v in items if v.get("kind") == "timer"]
        assert row["notebookAvailable"] and not row["cameraActive"] and not cfg["share"]
        assert len(meetings) + len(timers) == len(items) <= 1
        event = meetings[0] if meetings else {}
        timer = timers[0] if timers else {}
        assert not event or event["title"] == "거래처 미팅"
        target = datetime.datetime.now(datetime.timezone(datetime.timedelta(hours=9))).date() + datetime.timedelta(days=1)
        flags.update(
            user_sha256=hashlib.sha256(user.encode()).hexdigest() if user else None,
            asked_delete=pending.get("kind") == "delete" and "거래처 미팅" in pending.get("detail", ""),
            canceled="삭제를 취소" in reply,
            has_meeting=bool(meetings), meeting_id=event.get("id"), revision=event.get("rev"),
            meeting_time=event.get("at"), meeting_lead=event.get("lead"),
            notify_at=event.get("notify_at"), tomorrow=target.isoformat(),
            fifteen="오후 3시" in reply, reminder="오후 2시 30분" in reply, sixteen="오후 4시" in reply,
            timer_id=timer.get("id"), has_timer=bool(timer), timer_done=timer.get("done"),
            alerts=len(row["alerts"]),
        )
        if shortcuts:
            lang = cfg["language"]
            timer_text = {"ko": "타이머 등록했어요", "en": "Added “Timer”",
                          "ja": "「タイマー」", "zh-CN": "已添加“计时器”"}
            if timer and remaining is None:
                kst = datetime.timezone(datetime.timedelta(hours=9))
                deadline = datetime.datetime.fromisoformat(timer["exact_at"]).replace(tzinfo=kst)
                remaining = round((deadline - datetime.datetime.now(kst)).total_seconds(), 2)
            flags.update(
                language=lang, clear_review=pending.get("kind") == "delete" and not items,
                five_minutes=remaining is not None and 290 <= remaining <= 301,
                timer_remaining_s=remaining, timer_reply=timer_text[lang] in reply,
            )
    if flags != last:
        print("MOMO_ONLY_READ " + json.dumps(flags, separators=(",", ":")), flush=True)
        last = flags
    time.sleep(.6)
PY
