"""Run in the isolated guest only. The driver supplies CASES from owner_cases.json."""
import hashlib
import json
from pathlib import Path
import subprocess
import time

from guest_client import Client

DENIED = {
    "ko": "설정은 기기에서 직접 열고 변경해 주세요. 모모는 상태만 조회할 수 있어요.",
    "en": "Open and change settings on the device. Momo can only read their status.",
    "ja": "設定は端末で直接開いて変更してください。モモは状態の確認だけができます。",
    "zh-CN": "请在设备上亲自打开和更改设置。莫莫只能查看状态。",
}
SHOWN = {"ko":"화면 표시 확인", "en":"Shown on device", "ja":"表示を確認しました", "zh-CN":"已在设备上显示"}
SHORTCUTS = (
    "home", "dock", "control_center", "capabilities", "chat", "search_chat", "planner",
    "today", "events", "tasks", "notes", "memory", "alarms", "timers", "briefings", "done", "touch_check",
)
ACTIONS = ("wake", "greet", "mood", "find_entries", "view_day", "find_capability",
           "maximize", "restore_window", "minimize", "close_window")
APPROVALS = ("clear_chat", "sleep", "reboot", "poweroff", "copy_source", "ack_current", "ack_all")
PREFS = Path("/var/lib/deskpet/settings.json")


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


def service(unit):
    return subprocess.check_output(["systemctl", "show", "--value", "-p", "ActiveState", unit],
                                   timeout=8).strip()


def fingerprint():
    return hashlib.sha256(PREFS.read_bytes()).hexdigest()


def main(cases):
    check("deskpet.owner_check=1" in Path("/proc/cmdline").read_text().split(), "not a fixture")
    check([p.name for p in Path("/sys/class/net").iterdir()]==["lo"], "external interface")
    check(not Path("/dev/snd").exists() and not any(Path("/dev").glob("video*")), "real devices")
    client = Client()

    def action(op, **kw):
        reply = client.request("action", {"action":op, **kw})
        check(reply.get("ok") is True and not reply.get("pending"), op)

    def state():
        current = client.request("state")
        check(current["version"]=="1.0.5" and not current["simulator"] and not current["online"], "build")
        check(not any(current[k] for k in ("voice","cameraActive","items","alerts","pending")), "unexpected effect")
        return current

    for _ in range(150):
        if Path("/run/deskpet-session/momo.sock").is_socket() and client.request("health").get("display"):
            break
        time.sleep(.75)
    else:
        raise RuntimeError("display not ready")
    first = state()
    check(not first["history"] and not first["setup"], "expected blank guest")
    initial = client.request("health")["instance"]
    action("setup")
    for lang, questions in cases.items():
        action("settings", values={"language":lang, "volume":50})
        current = state()
        settings = current["config"]
        original = fingerprint()
        check(settings["language"]==lang and settings["volume"]==50, "manual write")
        check(not any(settings[k] for k in ("camera","mic","share","openai")), "profile permissions")
        rows = {row["id"]:row for row in current["capabilities"]}
        locked = {key for key,row in rows.items() if row["permission"]=="local_only"}
        protected = {key for key in locked if key.startswith("local.")}
        check(len(rows)==116 and len(locked)==36 and len(protected)==5 and set(questions)==locked-protected,
              "manual coverage")
        check(all(not rows[k]["available"] and not rows[k]["example"] and rows[k]["operation"]=="local_only"
                  for k in locked), "manual option advertised")
        check(all(rows["os_control."+op]["permission"]=="confirm" for op in APPROVALS),"approval classification")

        def send(key, question):
            action("chat", text=question)
            deadline=time.monotonic()+22
            while time.monotonic()<deadline:
                result=state()
                check(result["config"]==settings and fingerprint()==original, "settings changed "+key)
                if not result["busy"]:
                    sent, reply=result["history"][-2:]
                    check(sent["role"]=="user" and sent["text"]==question, "wrong request "+key)
                    check(reply["role"]=="assistant" and reply["text"] and not reply["sources"],"response "+key)
                    return reply["text"]
                time.sleep(.12)
            raise RuntimeError("timeout "+key)

        for key,question in questions.items():
            check(send(key,question)==DENIED[lang], lang+" unexpected response "+key)
        reads = {key for key,r in rows.items() if r["operation"]=="os_status"}
        check(len(reads)==15,"status count")
        for key in sorted(reads):
            reply = send(key,rows[key]["example"])
            check(reply != DENIED[lang],lang+" reading refused "+key)
            if key=="os_status.audio":
                check("50%" in reply, "manual volume not read")
            if key=="os_status.display":
                check("800" in reply and "480" in reply, "display size missing")
        views = ["os_control.open."+name for name in SHORTCUTS] + ["os_control."+name for name in ACTIONS]
        for key in views:
            reply=send(key, rows[key]["example"])
            check(SHOWN[lang] in reply,lang+" missing panel receipt "+key)
        check(service("deskpet-openbot.service")==service("deskpet-model.service")==b"inactive",
              "inference service activated")
        check(initial==client.request("health")["instance"],"service restarted")
        print("RULES_OK "+json.dumps(dict(language=lang, refused=list(questions), protected=sorted(protected),
              reads=sorted(reads), displayed=views, manualVolume=50, settingsBefore=original,
              settingsAfter=fingerprint(), inference=False, userVotes=0), separators=(",",":")),flush=True)
