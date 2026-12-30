"""Runs only in the transient ARM64 QA overlay through the isolated boot harness."""
from pathlib import Path
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import tempfile
import time

from guest_client import Client


def need(value, message):
    if not value:
        raise RuntimeError(message)


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def event(label, **data):
    print("MOMO_TRANSITION " + json.dumps(dict(step=label, **data), separators=(",", ":")), flush=True)


def action(operation, **fields):
    reply = client.request("action", dict(action=operation, **fields))
    need(reply.get("ok"), "local operation failed: " + operation)
    return reply


def stable(limit=55):
    until = time.monotonic() + limit
    while time.monotonic() < until:
        state = client.request("state")
        if state.get("pending") or not state.get("busy", True):
            return state
        time.sleep(.4)
    raise RuntimeError("no idle or pending state")


def check_session(version, prior=None):
    deadline = time.monotonic() + 215
    while time.monotonic() < deadline:
        try:
            health = client.request("health")
            if (health["version"] == version and health["display"] and health["instance"] != prior
                    and current.resolve() == releases / version):
                info = json.loads(command(ota, "status"))
                if info["ok"] and info["active"] == version and info["pending"] is None:
                    pids = command("pgrep", "-u", "deskpet-display", "-f", "^/opt/deskpet/current/momo --panel$").split()
                    program = current.resolve() / "momo"
                    pid = command("systemctl", "show", "--value", "-p", "MainPID", "deskpet.service")
                    if (len(pids) == 1 and Path("/proc", pids[0], "exe").resolve() == program
                            and Path("/proc", pid, "exe").resolve() == program):
                        need(digest(program) == binaries[version], "active binary hash")
                        s = client.request("state")
                        need(s["native"] == "rust" and not s["simulator"] and not s["online"], "guest type")
                        need(s["version"] == version and len(s["capabilities"]) == (116 if version=="1.0.5" else 89), "assistant version")
                        return health["instance"]
        except (OSError, subprocess.CalledProcessError, KeyError, ValueError):
            pass
        time.sleep(.5)
    raise RuntimeError("service, panel and transaction not healthy: " + version)


def ask(text):
    action("chat", text=text)
    s = stable()
    need(not s["busy"] and not s.get("pending") and s["history"][-1]["role"] == "assistant", "local reply")
    return s


def assert_data(label, version, moved=False):
    s = stable()
    cfg = s["config"]
    need(s["setup"] and cfg["volume"] == 36 and cfg["language"] == "ko", "user settings")
    need(not any(cfg[key] for key in ("share", "mic", "camera")), "privacy preference")
    need(cfg["embeddedAssistant"] and cfg["ai"]["provider"] == "openbot"
         and cfg["ai"]["on_device"] and cfg["ai"]["key_set"], "saved embedded profile")
    need(s["version"] == version and s["notebookAvailable"] and len(s["items"]) == 1, "notebook")
    row = s["items"][0]
    expected = ("16:00", "15:30:00", 3) if moved else ("15:00", "14:30:00", 2)
    need(row["title"] == "거래처 미팅" and row["kind"] == "event" and row["lead"] == 30, "appointment")
    need(row["at"].endswith("T" + expected[0]) and row["notify_at"].endswith("T" + expected[1])
         and row["rev"] == expected[2] and row["at"][:10] == row["notify_at"][:10], "reminder")
    event(label, version=version, executable=binaries[version], item=row["id"], at=row["at"],
          reminder=row["notify_at"], rev=row["rev"], volume=cfg["volume"], private=True,
          embedded=True, serviceAndPanel=True)


def change(text, origin, target, allow, label):
    instance = check_session(origin)
    action("chat", text=text)
    review = stable()["pending"]
    need(review and review["kind"] == "update" and target in review["detail"], "review target")
    need(current.resolve() == releases / origin, "app changed before approval")
    action("confirm", id=review["id"], allow=allow)
    if allow:
        check_session(target, instance)
    else:
        need(not stable().get("pending"), "dismissed review")
        need(check_session(origin) == instance, "rejection restarted the program")
    event(label, accepted=allow, active=target if allow else origin)


def stage():
    # Only the guest's RAM holds the temporary signing key. No host key is read.
    need(not trust.exists() and not trust.is_symlink(), "expected an unprovisioned guest")
    candidate = Path("/usr/local/share/deskpet-probe/next-momo")
    need(digest(candidate) == binaries[new], "candidate hash")
    with tempfile.TemporaryDirectory(dir="/run", prefix="momo-ota-") as td:
        work = Path(td)
        copy = work / "release"
        shutil.copytree(current.resolve(), copy)
        (copy / "VERSION").write_text(new + "\n")
        shutil.copyfile(candidate, copy / "momo")
        (copy / "momo").chmod(0o755)
        key = work / "trial.key"
        command("openssl", "genpkey", "-algorithm", "ED25519", "-out", str(key))
        command("openssl", "pkey", "-in", str(key), "-pubout", "-out", str(trust))
        trust.chmod(0o644)
        package = work / "upgrade.zip"
        command(ota, "build", str(copy), new, str(package), "--key", str(key))
        key.unlink()
        command(ota, "verify", str(package))
        for suffix in ("", ".sig"):
            dest = Path("/var/lib/deskpet-updates/next.zip" + suffix)
            need(not dest.exists() and not dest.is_symlink(), "unexpected staged file")
            command("install", "-m", "0600", str(package) + suffix, str(dest))
        event("verified", fromVersion=old, toVersion=new, privateKeyRetained=key.exists())


def run():
    need(os.geteuid() == 0 and stat.S_ISBLK(os.stat("/dev/vda2").st_mode), "virtual appliance only")
    need(b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes(), "QEMU only")
    need({x.name for x in Path("/sys/class/net").iterdir()} == {"lo"}, "guest must be offline")
    args = Path("/proc/cmdline").read_text().split()
    need("deskpet.mode=smoke" in args, "test boot only")
    phase, = [x.split("=")[1] for x in args if re.fullmatch(r"momo\.transition=(apply|return|verify)", x)]
    os.umask(0o077)
    check_session(new if phase == "return" else old)
    event("boot", phase=phase)
    if phase == "apply":
        state = stable()
        need(not state["setup"] and not state["items"] and not state["history"], "blank prior release")
        action("setup")
        action("settings", values={"volume": 36})
        request = action("ai_apply", ai={"provider": "openbot", "local_pair": True, "model": "auto",
                                        "base_url": "http://127.0.0.1:4215"})["pending"]
        action("confirm", id=request["id"], allow=True)
        ask("내일 오후 3시에 거래처 미팅 등록해줘.")
        ask("그거 30분 전에 알려줘.")
        assert_data("before", old)
        stage()
        message = "서명된 업데이트 적용해줘"
        change(message, old, new, False, "declined-upgrade")
        assert_data("still-original", old)
        change(message, old, new, True, "accepted-upgrade")
        assert_data("upgraded", new)
    elif phase == "return":
        assert_data("upgraded-reboot", new)
        for question in ["설정 열어줘","음량 55%로 설정해줘"]:
            guard=ask(question)
            need(guard["history"][-1]["text"]=="설정은 기기에서 직접 열고 변경해 주세요. 모모는 상태만 조회할 수 있어요."
                 and guard["config"]["volume"]==36 and not guard.get("pending"), "owner-only settings after update")
        readback=ask("현재 음량 알려줘")
        need("36%" in readback["history"][-1]["text"], "read status after update")
        event("user-only", priorVolume=36, denied=2, read=True)
        reply = action("ai_test", ai={"provider": "openbot"})
        need(reply["models"] == ["auto", "qwen3-momo"], "local engine handshake")
        event("engine-check", models=reply["models"])
        s = ask("내일 거래처 미팅 시간 알려줘")
        need("거래처 미팅" in s["history"][-1]["text"], "saved meeting not found")
        ask("그 미팅을 오후 4시로 옮겨줘.")
        assert_data("edited", new, True)
        message = "이전 버전으로 돌려줘"
        change(message, new, old, False, "declined-rollback")
        assert_data("still-upgraded", new, True)
        change(message, new, old, True, "accepted-rollback")
        assert_data("rolled-back", old, True)
    else:
        assert_data("rollback-reboot", old, True)
        need(command("systemctl", "--failed", "--no-legend", "--plain") == "", "failed units")
    print("DESKPET_TRANSITION_OK " + phase, flush=True)


if __name__ == "__main__":
    old, new = "1.0.4", "1.0.5"
    binaries = {old: "5d2f189ac570a6164c121ae36ce02521429b7600101d3e5b2574ff904e6f57e9",
                new: "72614affa7ad9452426d94be2e0724a05820128f99aeae878533ef6feed32417"}
    client = Client()
    current = Path("/opt/deskpet/current")
    releases = Path("/opt/deskpet/releases")
    trust = Path("/etc/deskpet/update-public.pem")
    ota = "/usr/local/lib/deskpet/deskpet-update"
    run()
