"""Read-only state observer embedded into the viewer's disposable AArch64 guest."""
import hashlib
import json
import os
from pathlib import Path
import socket
import time

MARK = "AGENT_QA_STATE "
VERSION = "1.0.5"
SETTINGS = Path("/var/lib/deskpet/settings.json")
NOTE = "모모"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def require(ok, message):
    if not ok:
        raise ValueError(message)


def active(service):
    procs = Path("/sys/fs/cgroup/system.slice/deskpet-" + service + ".service/cgroup.procs")
    try:
        return bool(procs.read_text().strip())
    except FileNotFoundError:
        return False


def read_state():
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
        client.settimeout(12)
        client.connect("/run/deskpet-session/momo.sock")
        client.sendall(b'{"op":"state"}\n')
        with client.makefile("rb") as stream:
            return json.loads(stream.readline(262145))


def observation(row, saved, running, alerts=False):
    """Keep only test metadata, flags and digests. Never log a history entry or configuration."""
    cfg = row["config"]
    require(row["native"] == "rust" and row["version"] == VERSION and not row["simulator"],
            "unexpected installed build")
    require(cfg["embeddedAssistant"] and not cfg["openai"] and cfg["language"] == "ko",
            "expected unconfigured Korean offline profile")
    require(not any((row["cameraActive"], row["voice"], row["online"], cfg["mic"],
                     cfg["camera"], cfg["share"], running)), "unexpected service or permission")
    require(row["notebookAvailable"], "unavailable notebook")
    fields = {}
    if row["setup"]:
        state = json.loads(saved)
        require(state["setup"] and state["config"]["volume"] == cfg["volume"], "settings readback")
        fields["storedSha256"] = sha(saved)
    history = row["history"]
    for index, message in enumerate(history):
        require(message["role"] == ("user", "assistant")[index % 2] and not message.get("sources"),
                "unexpected conversation")
    user = history[-1 if len(history) % 2 else -2] if history else None
    reply = history[-1] if history and len(history) % 2 == 0 else None
    items = row["items"]
    unread = row["alerts"]
    require(len(items) <= 1 and len(unread) <= 1, "nonempty fixture")
    item = items[0] if items else {}
    if alerts:
        require(not item or (item["kind"] == "timer" and item["title"] == "타이머"), "unexpected timer")
        require(not unread or (item and not item["done"] and unread[0]["item_id"] == item["id"]
                               and unread[0]["kind"] == "timer"), "unexpected alert")
        fields.update(alertCount=len(unread), alertId=unread[0]["id"] if unread else None,
                      timerId=item.get("id"), completed=item.get("done"),
                      timerRevision=item.get("rev"), timerReply=bool(reply and "타이머 등록했어요" in reply["text"]))
    else:
        require(not unread and (not item or item["kind"] == "note" and item["title"] == NOTE
                                and not item["done"]), "unexpected notebook data")
        fields.update(noteId=item.get("id"), noteRevision=item.get("rev"))
    cfg_bytes = json.dumps(cfg, sort_keys=True, separators=(",", ":")).encode()
    pending = row.get("pending") or {}
    return dict(setup=row["setup"], pending=pending.get("kind", ""),
                promptSha256=sha(pending["id"].encode()) if pending else None,
                busy=row["busy"], volume=cfg["volume"], configSha256=sha(cfg_bytes),
                turns=len(history), userSha256=sha(user["text"].encode()) if user else None,
                replySha256=sha(reply["text"].encode()) if reply else None,
                **fields)


def main():
    require(os.uname().machine == "aarch64" and "deskpet.qa=1" in Path("/proc/cmdline").read_text().split()
            and b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes(),
            "use the virtual guest")
    alerts = os.environ.get("MOMO_AGENT_ALERTS") == "1"
    last = None
    power_prompt_seen = False
    while True:
        try:
            row = read_state()
        except (OSError, ValueError):
            if power_prompt_seen:
                break
            raise
        saved = b""
        if row["setup"]:
            require(SETTINGS.is_file() and not SETTINGS.is_symlink(), "settings file")
            saved = SETTINGS.read_bytes()
            # The manual slider may commit between the socket read and file read.
            if json.loads(saved)["config"]["volume"] != row["config"]["volume"]:
                row = read_state()
        flags = observation(row, saved, active("model") or active("openbot"), alerts)
        power_prompt_seen |= flags["pending"] == "power"
        if flags != last:
            print(MARK + json.dumps(flags, separators=(",", ":")), flush=True)
            last = flags
        time.sleep(.5)


if __name__ == "__main__":
    main()
