"""Screen API and process checks. Invoked only in a sealed test guest."""
import base64
import hashlib
import json
import os
from pathlib import Path
import platform
import pwd
import re
import runpy
import socket
import subprocess
import time
import xml.etree.ElementTree as ET


def need(test, reason):
    if not test:
        raise RuntimeError(reason)


def emit(event, **values):
    print("DISPLAY_QA", json.dumps(dict(event=event, **values), separators=(",", ":")), flush=True)


def guard():
    need(platform.machine() == "aarch64" and os.geteuid() == 0, "guest")
    need(b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes().split(b"\0"), "dt")
    words = Path("/proc/cmdline").read_text().split()
    need("deskpet.display_qa=1" in words and "root=/dev/vda2" in words, "boot")
    need(subprocess.check_output(["findmnt", "-n", "-o", "SOURCE", "/"]).strip() == b"/dev/vda2", "root")
    need(Path("/sys/block/vdb/ro").read_text().strip() == "1" and not Path("/dev/vdc").exists(), "payload")
    need([x.name for x in Path("/sys/class/net").iterdir()] == ["lo"], "network")
    need(not Path("/dev/snd").exists() and not list(Path("/dev").glob("video*")), "sensors")
    need(not list(Path("/dev/input").glob("event*")), "inputs")
    return words


def request(op, body=None):
    message = {"op": op}
    if body is not None:
        message["body"] = body
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
        client.settimeout(12)
        client.connect("/run/deskpet-session/momo.sock")
        client.sendall(json.dumps(message).encode() + b"\n")
        with client.makefile("rb") as stream:
            data = stream.readline(262145)
    need(data.endswith(b"\n") and len(data) <= 262144, "frame")
    reply = json.loads(data)
    need(isinstance(reply, dict), "message")
    return reply


def command(*args):
    return subprocess.check_output(["runuser", "-u", "deskpet-display", "--", "env", f"XDG_RUNTIME_DIR={RUNTIME}",
                                    "WAYLAND_DISPLAY=wayland-0", *args], stderr=subprocess.DEVNULL, timeout=18)


def inventory():
    tool = "/usr/bin/wlr-randr.qa" if PATH_FIXTURE else "wlr-randr"
    rows = json.loads(command(tool, "--json"))
    if isinstance(rows, dict):
        rows = rows["outputs"]
    need(isinstance(rows, list) and len(rows) == 1, "one virtual connector required")
    head = rows[0]
    need(re.fullmatch(r"(?:HEADLESS|Virtual|Unknown|VGA)-[0-9]+", head["name"]), "virtual output")
    # Never emit EDID, serials, make, model, raw environment, session IDs or user data.
    return {k: head.get(k) for k in ("name", "enabled", "position", "scale", "transform", "modes")}


def pixels():
    raw = command("grim", "-t", "ppm", "-")
    kind, size, maxval, data = raw.split(b"\n", 3)
    w, h = map(int, size.split())
    need(kind == b"P6" and maxval == b"255" and len(data) == 3 * w * h, "screenshot")
    # The welcome screen has a broad gradient. The configured home screen
    # intentionally uses a black surface and two luminous eyes instead.
    stride = max(3, len(data) // 30000 * 3)
    samples = data[::stride]
    cyan = [0, 0]
    dark = 0
    if PATH_TAP:
        for offset in range(0, len(data), stride):
            r, g, b = data[offset:offset + 3]
            if max(r, g, b) < 28:
                dark += 1
            elif (abs(r - 97) <= 18 and abs(g - 248) <= 18 and abs(b - 231) <= 18) or (
                  abs(r - 135) <= 18 and abs(g - 215) <= 18 and abs(b - 204) <= 18):
                x, y = offset // 3 % w, offset // 3 // w
                if w // 8 < x < 7 * w // 8 and h // 6 < y < 3 * h // 4:
                    cyan[int(x >= w / 2)] += 1
    return dict(width=w, height=h, distinct=len(set(samples)), sha256=hashlib.sha256(data).hexdigest(),
                dark_fraction=round(dark / len(samples), 3) if PATH_TAP else None,
                eye_samples=cyan if PATH_TAP else None)


def settled():
    configured = bool(PATH_TAP and request("state")["setup"])
    for _ in range(10):
        time.sleep(.65)
        result = pixels()
        if not configured and result["distinct"] >= 120:
            return result
        if configured and result["dark_fraction"] > .50 and min(result["eye_samples"]) >= 4:
            return result
    emit("unsettled", **result)
    if PATH_TAP:
        capture(f"{result['width']}x{result['height']}", 0, "unsettled")
    raise RuntimeError("screen did not settle")


CAPTURED = set()
RATIO_COMMAND = "화면 비율을 16:9로 바꿔줘"
RATIO_STATUS = "현재 화면 비율 알려줘"
RATIO_RESET = "화면 비율을 자동으로 바꿔줘"
RATIO_UNAVAILABLE = "화면 비율을 9:16으로 바꿔줘"


def capture(size, rotation, stage="screen"):
    if not CAPTURE or (size, rotation, stage) in CAPTURED:
        return
    state = request("state")
    if PATH_TAP == "aspect-agent" and state.get("history"):
        # The only capture after a chat is the non-sensitive, synthetic
        # owner-only refusal; all later history stays in the guest.
        if stage!="owner only":
            return
        manual_only(state, RATIO_COMMAND, "auto")
        need(len(state["history"])==2, "unexpected history")
    else:
        need(not state.get("history") and not state.get("pending"), "clean history")
    need((not state["setup"] or PATH_TAP) and not any(state.get(k) for k in ("items", "alerts", "voice")),
         "capture requires a clean test profile")
    need(not any(state["config"].get(k) for k in ("openai", "mic", "camera", "share")), "capture consent")
    raw = command("grim", "-t", "png", "-")
    need(raw[:8] == b"\x89PNG\r\n\x1a\n" and 128 < len(raw) < 2 << 20, "invalid PNG")
    emit("frame", size=size, rotation=rotation, stage=stage, sha256=hashlib.sha256(raw).hexdigest())
    print("DISPLAY_PNG " + base64.b64encode(raw).decode("ascii"), flush=True)
    CAPTURED.add((size, rotation, stage))


def wait_boot():
    for _ in range(155):
        try:
            health = request("health")
            if health.get("display"):
                break
        except (OSError, ValueError):
            pass
        time.sleep(.7)
    else:
        raise RuntimeError("boot deadline")
    need(health.get("native") == "rust" and health.get("ok") is True, "rust health")
    state = request("state")
    need(not state["simulator"] and not state["setup"] and not state["items"] and not state["alerts"], "clean setup")
    need(not any(state["config"].get(k) for k in ("openai", "mic", "camera", "share")), "clean profile")
    return health["instance"]


def process(role):
    uid = pwd.getpwnam("deskpet").pw_uid if role == "service" else UID
    cmd = ["pgrep", "-u", str(uid)]
    if role == "labwc":
        cmd += ["-x", "labwc"]
    else:
        cmd += ["-f", "^/opt/deskpet/current/momo --" + role + "$"]
    ids = subprocess.run(cmd, capture_output=True, text=True, timeout=8).stdout.split()
    return int(ids[0]) if len(ids) == 1 else None


def metadata(pid):
    env = Path(f"/proc/{pid}/environ").read_bytes().split(b"\0")
    prefix = b"DESKPET_DISPLAY_INFO="
    info, = [json.loads(v[len(prefix):]) for v in env if v.startswith(prefix)]
    need(set(info) == {"width", "height", "output", "kind", "rotation", "modes", "outputs", "fallback"},
         "unexpected metadata keys")
    return info


def geometry(head):
    mode, = [m for m in head["modes"] if m["current"]]
    w, h = mode["width"], mode["height"]
    if head["transform"] in ("90", "270"):
        w, h = h, w
    return f"{w}x{h}"


def preferences():
    # Only a client with the unprivileged display UID can read this dedicated operation.
    script = ("import json,socket;s=socket.socket(socket.AF_UNIX);s.settimeout(5);"
              "s.connect('/run/deskpet-session/momo.sock');"
              "s.sendall(json.dumps(dict(op='display_config')).encode()+bytes([10]));"
              "print(s.makefile().readline(4096))")
    obj = json.loads(command("python3", "-IB", "-c", script))
    need(obj.get("ok") is True and obj.get("rotation") in (90, 270), "display preferences")
    return obj


def unchanged(tag, panel, seconds=4.5):
    time.sleep(seconds)
    need(process("panel") == panel and request("health")["display"], "unwanted panel restart")
    emit("stable", stage=tag, seconds=seconds)


def save(values, panel):
    started = time.monotonic()
    receipt = request("action", {"action": "settings", "values": values})
    need(receipt.get("ok") is True, "settings rejected")
    # A displayed receipt should still have its originating panel for at least 1.5 s.
    time.sleep(max(0, 1.1 - (time.monotonic() - started)))
    need(Path(f"/proc/{panel}").is_dir(), "panel exited before receipt")
    configured = preferences()
    for name, value in values.items():
        if name in ("displayMode", "displayOutput", "rotation"):
            need(configured[name] == value, "preference mismatch")
    emit("saved", values=values, receipt=True)


def confirm(tag, size, rotation, old=None, fallback=False, output=None, attached=False):
    started = time.monotonic()
    deadline = started + 55
    progress = []
    last = None
    while time.monotonic() < deadline:
        panel = process("panel")
        phase = "not running" if not panel else "previous panel"
        if panel and panel != old:
            try:
                info = metadata(panel)
                painted = request("health").get("display")
                expected = RATIOS["measured"](info)
                live = request("state").get("displayInfo")
                phase = ("painting" if not painted else "waiting for report" if not live else
                         "report differs" if live != expected else "ready")
            except (OSError, ValueError) as error:
                phase = type(error).__name__
        # Keep transitions and elapsed times only. No process IDs or user state.
        if phase != last:
            progress.append({"phase": phase, "seconds": round(time.monotonic()-started, 2)})
            last = phase
        if phase == "ready":
            break
        time.sleep(.45)
    else:
        emit("panel_wait", stage=tag, target=size, transitions=progress, success=False)
        raise RuntimeError("metadata or readiness deadline: " + tag)
    emit("panel_wait", stage=tag, target=size, transitions=progress, success=True)
    head = inventory()
    need(head["enabled"] and geometry(head) == size and head["transform"] == ("normal" if not rotation else str(rotation)),
         "wrong active mode")
    if output is None:
        need(head["name"] == info["output"] and info["kind"] == "virtual" and info["outputs"] == [],
             "virtual classification")
        need(RATIOS["catalogue"](head, rotation) == info["modes"], "physical mode catalogue mismatch")
    else:
        need(PATH_FIXTURE and info["output"] == output and info["kind"] == ("dsi" if rotation else "hdmi"),
             "simulated connector")
        need(info["outputs"] == (["dsi", "hdmi"] if attached else ["dsi"]), "connector availability")
    need(info["rotation"] == rotation and info["fallback"] is fallback, "rotation or fallback")
    need(f"{info['width']}x{info['height']}" == size and size in info["modes"], "metadata resolution")
    need(0 < len(info["modes"]) <= 256 and "auto" not in info["modes"], "mode list")
    xml = ET.parse(RUNTIME / "deskpet-labwc/rc.xml").getroot()
    cal = xml.findtext("./libinput/device[@category='touch']/calibrationMatrix")
    need(cal == {0: "1 0 0 0 1 0", 90: "0 -1 1 1 0 0", 270: "0 1 0 -1 0 1"}[rotation], "calibration")
    shot = settled()
    need(f"{shot['width']}x{shot['height']}" == size, "screen mismatch")
    capture(size, rotation)
    emit("verified", stage=tag, mode=size, angle=rotation, output=info["output"], physical_name=head["name"], fallback=fallback,
         distinct=shot["distinct"], eye_samples=shot["eye_samples"], dark_fraction=shot["dark_fraction"],
         screenshot_sha256=shot["sha256"], modes=info["modes"],
         aspect_ratio=live["aspectRatio"], supported_ratios=live["supportedRatios"],
         catalogue_matches_compositor=True if output is None else None,
         panel_replaced=old is not None, calibration=cal, state_matches_env=True)
    return panel


def check_session(words, instance, head):
    roles = ["service", "present", "labwc"]
    actors = [process(role) for role in roles]
    need(all(actors), "session processes")
    need(request("display_config").get("ok") is False, "restricted configuration socket")
    configured = preferences()
    need(configured == {"ok": True, "displayMode": "auto", "displayOutput": "auto", "rotation": 90}, "factory settings")
    if PATH_TAP:
        touch_menu()
        need([process(role) for role in roles] == actors, "service or compositor restarted")
        need(request("health")["instance"] == instance, "instance changed")
        emit("passed", scope="virtual-menu-touch", flow=PATH_TAP, stable_roles=roles)
        return
    if PATH_FIXTURE:
        routes()
        need([process(role) for role in roles] == actors, "service or compositor restarted")
        need(request("health")["instance"] == instance, "instance changed")
        emit("passed", scope="simulated-connectors", stable_roles=roles)
        return
    kms = "deskpet.check=kms" in words
    desired = next((v.split("=")[1] for v in words if v.startswith("deskpet.viewport=")), "800x480")
    modes = [f"{m['width']}x{m['height']}" for m in head["modes"]]
    fallback = kms and desired not in modes
    if fallback:
        native = next((m for m in head["modes"] if m["preferred"]), head["modes"][0])
        desired = f"{native['width']}x{native['height']}"
    panel = confirm("initial", desired, 0 if kms else 90, fallback=fallback)
    bad = next(v for v in ("1234x678", "1273x701", "401x251") if v not in modes)
    rejected = request("action", {"action": "settings", "values": {"displayMode": bad}})
    need(rejected.get("ok") is False and preferences() == configured, "unadvertised mode was saved")
    emit("unsupported_rejected")
    save({"displayMode": "auto"}, panel)
    save({"reduceMotion": not request("state")["config"]["reduceMotion"]}, panel)
    unchanged("no-op and unrelated changes", panel)
    save({"rotation": 270}, panel)
    if kms:
        unchanged("rotation on external display", panel)
        confirm("no external rotation", desired, 0, fallback=fallback)
        selected = [size for size in ("1024x768", "1280x720", "1280x800", "1920x1080", "800x480")
                    if size in modes and size != desired]
        need(selected, "no selectable timing available")
        for size in selected:
            save({"displayMode": size}, panel)
            panel = confirm("manual", size, 0, panel)
        save({"displayMode": "auto"}, panel)
        panel = confirm("return auto", desired, 0, panel, fallback=fallback)
        if not fallback and desired in ("5120x1440", "1440x5120"):
            panel = check_superwide_assistant(panel, desired, modes)
            hold = next((w.split("=", 1)[1] for w in words if w.startswith("deskpet.hold_minutes=")), "0")
            if int(hold):
                hold_display(panel, desired, RATIOS["aspect"](desired), int(hold))
    else:
        panel = confirm("rotation", desired, 270, panel)
        save({"rotation": 90}, panel)
        panel = confirm("return", desired, 90, panel)
    unchanged("final", panel, 5.5)
    need([process(role) for role in roles] == actors, "service or compositor restarted")
    need(request("health")["instance"] == instance, "instance changed")
    emit("passed", scope="runtime", stable_roles=roles)


def hold_display(panel, mode, ratio, minutes):
    """Keep the same installed kiosk and output while requesting actual daily views."""
    need(1 <= minutes <= 30, "time outside test range")
    prefs = Path("/var/lib/deskpet/settings.json")
    initial = prefs.read_bytes()
    baseline = request("state")
    config = baseline["config"]
    mode_revision = baseline["displayRevision"]
    need(config["displayMode"] == mode and not WITH_OPENBOT, "expected offline session")
    views = ("today", "tasks", "capabilities", "notes", "chat", "timers")
    examples = {row["id"]: row["example"] for row in baseline["capabilities"]}
    width, height = RATIOS["dimensions"](mode)
    # A session change starts a fresh Wayland panel. Give its initial paint
    # time to complete in software emulation before the first navigation.
    unchanged("before repeated view requests", panel, 16)
    started = time.monotonic()
    emit("hold_begin", minutes=minutes, mode=mode)
    hashes = set()
    for i in range(minutes + 1):
        time.sleep(max(0, started + i * 60 - time.monotonic()))
        name = views[i % len(views)]
        utterance = examples["os_control.open." + name]
        sent_at = time.monotonic()
        sent = request("action", {"action": "chat", "text": utterance})
        need(sent.get("ok") is True, "daily view request")
        result = wait_state(lambda s: s.get("pending") or finished(s), "daily view", 70)
        latency = time.monotonic() - sent_at
        expected = result["history"][-2]["text"] == utterance
        answer = result["history"][-1]["text"]
        confirmed = not result.get("pending") and expected and "화면 표시 확인" in answer
        reason = ("ok" if confirmed else "pending" if result.get("pending") else "different command"
                  if not expected else "no panel response" if "화면이 열렸는지" in answer else
                  "panel busy" if "입력이나 확인을" in answer else "other")
        emit("view_response", view=name, seconds=round(latency, 3), result=reason, confirmed=confirmed)
        need(confirmed, "missing view receipt: " + reason)
        check_chat_status(mode, ratio)
        verify_blocked(RATIO_COMMAND, mode)
        current = request("state")
        need(current["config"] == config and prefs.read_bytes() == initial
             and current["displayRevision"] == mode_revision, "changed output preferences")
        need(process("panel") == panel and geometry(inventory()) == mode, "window switched")
        frame = pixels()
        need((frame["width"], frame["height"]) == (width, height) and frame["distinct"] >= 4,
             "unexpected rendered frame")
        hashes.add(frame["sha256"])
        emit("hold_observation", elapsed=round(time.monotonic()-started, 3), mode=mode, view=name,
             frameSha256=frame["sha256"], distinct=frame["distinct"], settingsUnchanged=True)
    need(len(hashes) >= min(4, minutes + 1), "no visual change")
    emit("hold_end", seconds=round(time.monotonic()-started, 3), samples=minutes+1,
         frames=len(hashes), mode=mode, samePanel=True, settingsUnchanged=True)


def check_superwide_assistant(panel, native, modes):
    """A chat request cannot set a mode. Manual selection can, with actual status readback."""
    ratio = RATIOS["aspect"](native)
    need(ratio in ("32:9", "9:32"), "wrong superwide fixture")
    other = next((m for m in ("1920x1080", "1024x768", "800x480") if m in modes), None)
    need(other, "no alternate mode")
    save({"displayMode": other}, panel)
    prior_panel = confirm("before aspect command", other, 0, panel)
    need(request("action", {"action": "setup"}).get("ok") is True, "offline setup")
    baseline = request("state")
    need(not baseline.get("history") and not baseline.get("pending"), "synthetic empty history required")
    candidates = baseline["displayInfo"]["modes"]
    expected = RATIOS["nearest"](candidates, ratio, other)
    need(expected in modes and expected != other, "unknown display target")
    prompt = "화면 비율을 " + ratio + "로 바꿔줘"
    need(request("action",{"action":"chat","text":prompt}).get("ok") is True,"aspect prompt")
    blocked=wait_state(lambda s:s.get("pending") or finished(s),"manual-only result")
    manual_only(blocked,prompt,other)
    unchanged("manual-only superwide", prior_panel, 3)
    need(blocked["displayRevision"]==baseline["displayRevision"] and
         preferences()["displayMode"]==geometry(inventory())==other,"blocked command changed display")
    emit("superwide_agent_blocked",requested=ratio,retained=other,owner_target=expected)
    save({"displayMode":expected},prior_panel)
    result=request("state")
    need(result["config"]["displayMode"]==expected,"manual target not persisted")
    need(result["displayRevision"] == baseline["displayRevision"] + 1, "unexpected display writes")
    w, h = RATIOS["dimensions"](expected)
    def applied(s):
        info = s.get("displayInfo") or {}
        return (info.get("width"), info.get("height")) == (w, h) and info.get("aspectRatio") == ratio
    # The mode can be reported before the replacement panel presents its first frame.
    def ready(s):
        if not applied(s) or not request("health").get("display"):
            return False
        visible = process("panel")
        return visible and visible != prior_panel

    wait_state(ready, "reported and presented superwide", 65)
    panel = process("panel")
    need(panel and panel != prior_panel and geometry(inventory()) == expected, "KMS actual mode")
    need(request("health")["display"] and preferences()["displayMode"] == expected, "active display")
    check_chat_status(expected, ratio)
    shot = pixels()
    need((shot["width"], shot["height"]) == (w, h) and shot["distinct"] >= 8, "superwide output")
    emit("superwide_confirmed", requested=ratio, actual=expected, advertised=True,
         panel_replaced=True, permission="manual", controller="direct settings fixture", distinct=shot["distinct"])
    return panel


def wait_page(tag, test, mode="800x480"):
    for _ in range(14):
        time.sleep(.55)
        blob = command("grim", "-t", "ppm", "-")
        kind, size, limit, data = blob.split(b"\n", 3)
        w, h = map(int, size.split())
        need(kind == b"P6" and f"{w}x{h}" == mode and limit == b"255" and len(data) == w * h * 3,
             "fixture screen changed before selection")
        scale = min(w / 800, h / 480)

        def pixel(x, y):
            px = round(w / 2 + (x - 400) * scale)
            py = round(h / 2 + (y - 240) * scale)
            start = (py * w + px) * 3
            return data[start:start + 3]

        def blue(x, y):
            r, g, b = pixel(x, y)
            return r < 55 and 65 < g < 165 and b > 170

        if test(pixel, blue):
            emit("page", name=tag)
            return
    raise RuntimeError("missing page: " + tag)


def manual_only(state, prompt, saved):
    expected = "설정은 기기에서 직접 열고 변경해 주세요. 모모는 상태만 조회할 수 있어요."
    need(not state.get("pending") and not state.get("busy"), "a model cannot ask permission to change settings")
    need(state["config"]["displayMode"] == saved, "agent altered display preference")
    need(state["history"][-2:] == [{"role":"user","text":prompt,"sources":[]},
                                   {"role":"assistant","text":expected,"sources":[]}],
         "missing local/manual response")


def wait_state(predicate, label, timeout=22):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        state = request("state")
        if predicate(state):
            return state
        time.sleep(.35)
    raise RuntimeError("state deadline: " + label)


def chat(text):
    need(text in (RATIO_COMMAND, RATIO_STATUS, RATIO_RESET, RATIO_UNAVAILABLE), "synthetic screen prompts only")
    result = request("action", {"action": "chat", "text": text})
    need(result.get("ok") is True, "local command rejected")


def finished(state):
    history = state["history"]
    return not state["busy"] and not state["pending"] and history and history[-1]["role"] == "assistant"


def verify_blocked(prompt, saved):
    chat(prompt)
    result = wait_state(lambda s: s.get("pending") or finished(s), "manual-only response")
    manual_only(result, prompt, saved)
    need(preferences()["displayMode"] == saved, "unexpected saved mode")
    emit("manual_only", retained=saved, no_vote=True)
    return result


def embedded_command(kind, **params):
    result = request("action", {"action": kind, **params})
    need(result.get("ok") is True, "embedded assistant command failed")
    return result


def engine_state():
    def query(service):
        return subprocess.check_output(["systemctl", "show", "--value", "-p", "ActiveState",
                                        "deskpet-" + service + ".service"], timeout=12).strip()
    return query("openbot"), query("model")


def verify_pair(state):
    config = state["config"]
    need(config["ai"]["provider"] == "openbot" and config["ai"]["on_device"], "unexpected assistant")
    need(not any(config.get(k) for k in ("mic", "camera", "share")), "unexpected sharing")


def pair_device():
    before = request("state")
    need(before["config"]["embeddedAssistant"] and not before["simulator"] and not before["history"],
         "a fresh, embedded build is required")
    need(engine_state() == (b"inactive", b"inactive"), "unexpected service activation")
    ai = dict(provider="openbot", local_pair=True, model="auto", base_url="http://127.0.0.1:4215")
    pending = embedded_command("ai_apply", ai=ai)["pending"]
    need(pending["id"] and not before["pending"], "expected local pairing confirmation")
    embedded_command("confirm", id=pending["id"], allow=True)
    verify_pair(request("state"))
    emit("paired_on_device", sharing=False, personal_credentials=False)


def greet_in_mode(mode, display):
    # Manual changes and status requests require no inference.
    verify_pair(request("state"))
    need(engine_state() == (b"inactive", b"inactive"), "screen controls unexpectedly started inference")
    need(geometry(inventory()) == mode, "mode changed before inference")
    result = embedded_command("ai_test", ai={"provider": "openbot"})
    need(result["models"] == ["auto", "qwen3-momo"], "unexpected engine models")
    embedded_command("settings", values={"share": True})
    prompt = "모모야, 안녕!"
    start = time.monotonic()
    embedded_command("chat", text=prompt)
    response = wait_state(lambda s: finished(s) and s["history"][-2]["text"] == prompt,
                          "local greeting", timeout=260)
    answer = response["history"][-1]["text"].strip()
    need(engine_state() == (b"active", b"active"), "inference services not running")
    need(0 < len(answer) < 180 and answer != prompt and
         not any(x in answer for x in ("<think", "못했", "확인해", "모델", "연결", "오류", "다시 시도")),
         "unexpected greeting")
    need(geometry(inventory()) == mode and process("panel") == display,
         "panel did not retain new mode while answering")
    embedded_command("settings", values={"share": False})
    verify_pair(request("state"))
    # Keep chat content out of the guest serial log.
    emit("greeting_on_device", mode=mode, model="qwen3-momo", panel_stable=True,
         response_seconds=round(time.monotonic() - start, 2), reply_length=len(answer),
         reply_sha256=hashlib.sha256(answer.encode()).hexdigest(), greeting="안녕" in answer,
         settings_woke_model=False, sharing_after=False)


def check_chat_status(mode, ratio):
    chat(RATIO_STATUS)
    reply = wait_state(finished, "display readback")
    need(reply["history"][-2]["text"] == RATIO_STATUS, "display reply not received")
    text = re.sub(r"\s+", "", reply["history"][-1]["text"]).replace("×", "x")
    # Check the current value in the first line, not the list of supported modes.
    first = reply["history"][-1]["text"].splitlines()[0]
    first = re.sub(r"\s+", "", first).replace("×", "x")
    need(mode in first and ratio in first, "actual mode and ratio missing from status")
    if WITH_OPENBOT:
        verify_pair(reply)
    else:
        need(not any(reply["config"].get(k) for k in ("share", "mic", "camera", "openai")), "unexpected permission")
    emit("os_status_display", reported_mode=mode, reported_ratio=ratio, local_command=True,
         available_list="지원해상도" in text)


def touch_menu():
    """All mode changes in these branches are triggered by guest touch events."""
    display = confirm("offline welcome", "800x480", 0)
    info = metadata(display)
    helper = runpy.run_path("/usr/local/lib/deskpet/tap-qa.py")
    target, selected, choices = RATIOS["selection"](PATH_TAP, info["modes"])
    ratio = RATIOS["aspect"](selected)
    emit("selection", requested=target, expected=selected, ratio=ratio, choice_count=len(choices))
    with helper["touch"](PATH_TAP, info["modes"]) as touch:
        wait_page("welcome", lambda _, blue: all(blue(x, 272) for x in (507, 565, 620)))
        emit("tap", target="offline", position=touch())
        wait_page("dock", lambda pixel, _: max(pixel(326, 206)) < 20 and 20 < pixel(235, 431)[0] < 82)
        need(request("state")["setup"], "offline setup did not complete")
        if PATH_TAP == "aspect-agent":
            baseline = request("state")
            need(not baseline["history"] and not baseline["pending"], "empty synthetic history required")
            need(any(item.get("id") == "os_control.displayAspect" and item.get("permission") == "local_only"
                     and item.get("available") is False for item in baseline["capabilities"]), "aspect must be manual")
            if WITH_OPENBOT:
                pair_device()
            rejected=verify_blocked(RATIO_COMMAND,"auto")
            need(rejected["displayRevision"]==baseline["displayRevision"],"blocked command changed revision")
            capture("800x480",0,"owner only")
            embedded_command("chat",text="독 열어줘")
            wait_state(finished,"open dock")
            wait_page("dock after refusal", lambda pixel, _: max(pixel(326, 206)) < 20 and 20 < pixel(235, 431)[0] < 82)
        emit("tap", target="settings", position=touch())
        wait_page("settings", lambda _, blue: blue(168, 104))
        emit("tap", target="display", position=touch())
        wait_page("display", lambda _, blue: blue(168, 267))
        capture("800x480", 0, "display")
        picker = "aspect" if PATH_TAP in ("aspect","aspect-agent") else "resolution"
        emit("tap", target=picker, position=touch())
        y = RATIOS["button"](1, len(choices))[1]
        wait_page(picker + " menu", lambda _, blue: blue(145, y) and blue(351, y))
        capture("800x480", 0, picker + " menu")
        start = time.monotonic()
        emit("tap", target=target, position=touch())
        time.sleep(max(0, 1.1 - (time.monotonic() - start)))
        need(Path(f"/proc/{display}").is_dir(), "missing receipt interval")
        saved = wait_state(lambda s: s["config"]["displayMode"] == selected, "selected mode saved")
        need("displayAspect" not in saved["config"], "unexpected second preference")
        need(preferences()["displayMode"] == selected, "unverified saved mode")
        emit("selected_mode_saved", mode=selected, ratio=ratio)
        changed = confirm("touch selected", selected, 0, display)
        unchanged("after touch", changed, 5.5)
        need(request("state")["config"]["displayMode"] == selected, "persisted UI mode")
        if PATH_TAP == "aspect-agent":
            need(saved["displayRevision"] == baseline["displayRevision"] + 1, "duplicate ratio write")
            check_chat_status(selected, ratio)
            if WITH_OPENBOT:
                greet_in_mode(selected, changed)
            blocked=verify_blocked(RATIO_RESET,selected)
            need(blocked["displayRevision"]==baseline["displayRevision"]+1,"blocked reset changed revision")
            save({"displayMode":"auto"},changed)
            restored=confirm("manual return to auto","800x480",0,changed)
            check_chat_status("800x480","5:3")
            need("9:16" not in choices, "fixture unexpectedly supports portrait")
            unavailable=verify_blocked(RATIO_UNAVAILABLE,"auto")
            unchanged("unsupported portrait", restored)
            need(unavailable["displayRevision"] == baseline["displayRevision"] + 2, "unexpected setting write")
            emit("unsupported_ratio_rejected", ratio="9:16", settings_writes=2)
    emit("touch_flow", flow=PATH_TAP, mode=selected, ratio=ratio,
         method="agent denied, user touch and status readback" if PATH_TAP == "aspect-agent" else "touch menu")


def routes():
    marker = Path("/run/deskpet-connector-fixture")

    def cable(state):
        tmp = marker.with_suffix(".tmp")
        tmp.write_text(state + "\n")
        tmp.chmod(0o644)
        tmp.replace(marker)
        emit("fixture", cable=state)

    dsi, hdmi = "DSI-1", "HDMI-A-2"
    panel = confirm("boot dsi", "800x480", 90, output=dsi)
    cable("attached")
    panel = confirm("auto external", "1024x768", 0, panel, output=hdmi, attached=True)
    save({"rotation": 270}, panel)
    unchanged("external rotation setting", panel)
    cable("reject")
    save({"displayMode": "800x600"}, panel)
    panel = confirm("recovered native", "1024x768", 0, panel, fallback=True, output=hdmi, attached=True)
    unchanged("failed timing must not retry", panel, 6.5)
    rejected = (RUNTIME / "deskpet-rejected-video-mode").read_text().splitlines()
    need(rejected == ["rejected"], "retry count")
    emit("rejected_once")
    cable("detached")
    panel = confirm("unplug restores rotated dsi", "800x480", 270, panel, fallback=True, output=dsi)
    unchanged("disconnected", panel)
    cable("attached")
    panel = confirm("reconnect restores saved mode", "800x600", 0, panel, output=hdmi, attached=True)
    unchanged("reconnected", panel)
    save({"displayOutput": "dsi"}, panel)
    panel = confirm("explicit dsi", "800x480", 270, panel, output=dsi, attached=True)
    save({"rotation": 90}, panel)
    panel = confirm("dsi rotation", "800x480", 90, panel, output=dsi, attached=True)
    save({"displayOutput": "auto"}, panel)
    panel = confirm("select external again", "1024x768", 0, panel, output=hdmi, attached=True)
    cable("detached")
    panel = confirm("return dsi", "800x480", 90, panel, output=dsi)
    unchanged("final", panel)


def main():
    global UID, RUNTIME, PATH_FIXTURE, PATH_TAP, CAPTURE, RATIOS, WITH_OPENBOT
    words = guard()
    RATIOS = runpy.run_path("/usr/local/lib/deskpet/ratios-qa.py")
    CAPTURE = "deskpet.capture=1" in words
    PATH_FIXTURE = "deskpet.check=routes" in words
    PATH_TAP = next((kind for kind in ("tap", "aspect", "aspect-agent") if "deskpet.check=" + kind in words), None)
    WITH_OPENBOT = "deskpet.with_openbot=1" in words
    if WITH_OPENBOT:
        need(PATH_TAP == "aspect-agent" and not CAPTURE and "deskpet.preview=1" not in words, "opt-in fixture")
    UID = pwd.getpwnam("deskpet-display").pw_uid
    RUNTIME = Path("/run/user") / str(UID)
    emit("guard")
    instance = wait_boot()
    head = inventory()
    emit("inventory", **head)
    if head["name"].startswith(("Virtual-", "Unknown-", "VGA-")):
        files = list(Path("/sys/class/drm").glob("card*-" + head["name"] + "/modes"))
        need(len(files) == 1, "one virtual DRM source required")
        drm = list(dict.fromkeys(row for row in files[0].read_text().splitlines()
                                if re.fullmatch(r"[0-9]+x[0-9]+", row)))
        rows = [f"{m['width']}x{m['height']}" for m in head["modes"] if m["current"]]
        need(rows and rows[0] in drm, "DRM does not report the current timing")
        emit("drm", modes=drm, active=rows[0])
    shot = pixels()
    emit("screen", **shot)
    need(shot["distinct"] >= 12, "empty frame")
    if "deskpet.inventory=1" in words:
        need(request("health")["instance"] == instance, "service changed")
        emit("passed", scope="inventory")
        return
    check_session(words, instance, head)


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        emit("failed", error=type(exc).__name__, assertion=str(exc)[:80] if type(exc) is RuntimeError else "")
        if "RUNTIME" in globals():
            try:
                emit("roles", running={role: bool(process(role)) for role in ("service", "labwc", "present", "panel")})
                emit("last_inventory", **inventory())
            except Exception:
                pass
        raise
