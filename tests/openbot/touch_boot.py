"""Verify first-run local chat or the offline planner via 800x480 ARM64 virtual tablet taps."""
from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
VIEWER = HERE.parents[1] / "vm-viewer"
sys.path.insert(0, str(VIEWER))
import qa_input
import viewer

vm = viewer.runtime
MARK = "MOMO_ONLY_READ "


def need(ok, message):
    if not ok:
        raise ValueError(message)


def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="milliseconds")


# Fixed synthetic Korean phrases. Every key is pressed on the guest touchscreen.
KEYS = {" ": (519, 432), ".": (675, 433)}
for y, labels, coords in (
    (164, "1234567890", (55, 131, 208, 284, 361, 438, 514, 590, 667, 744)),
    (230, "ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ", (55, 131, 208, 284, 361, 438, 514, 590, 667, 744)),
    (298, "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", (59, 143, 229, 314, 400, 484, 569, 653, 739)),
    (365, "ㅋㅌㅊㅍㅠㅜㅡ", (161, 240, 319, 399, 478, 558, 637)),
):
    KEYS.update({key: (x, y) for key, x in zip(labels, coords, strict=True)})


def exercise(work, process, output, record, planner=False, shortcuts=None):
    serial = work / "console.log"
    viewport = qa_input.Viewport("800x480")
    path = qa_input.Journey(viewport)
    steps = record["steps"] = []

    def log():
        data = serial.read_bytes().decode("utf8", "replace") if serial.is_file() else ""
        need(not any(flag in data for flag in ("MOMO_QA_FAILED", "MOMO_VIEWER_INIT_FAILED",
                 "MOMO_VIEWER_MODE_MISMATCH", "Traceback (most recent call last)")), "Guest preflight failed")
        return data

    def reads():
        return [json.loads(row[len(MARK):]) for row in log().splitlines()
                if row.startswith(MARK) and row.strip().endswith("}")]

    def wait(predicate, label, limit=24):
        deadline = time.monotonic() + limit
        while process.poll() is None and time.monotonic() < deadline:
            result = predicate()
            if result:
                return result
            time.sleep(.3)
        raise RuntimeError("Guest timeout: " + label)

    def marker(text, times=1, limit=24):
        wait(lambda: log().count(text) >= times, text, limit)

    def state(limit=24, **wanted):
        def matches():
            items = reads()
            return items and all(items[-1].get(k) == v for k, v in wanted.items())
        wait(matches, "state " + str(wanted), limit)
        return reads()[-1]

    marker("MOMO_VIEWER_HANDOFF", limit=90)
    m = qa_input.Monitor(work, output, viewport)

    def tap(*where):
        m.click(*where)
        time.sleep(.62)

    def type_keys(keys):
        for key in keys:
            m.click(*KEYS[key])
            time.sleep(.31)

    def shot(name, scene=None, *checks):
        if scene:
            m.until("", *path.probes[scene])
        if checks:
            m.until("", *checks)
        time.sleep(.8)
        m.capture(name)
        steps.append(dict(name=name, utc=now(), touches=m.clicks, **reads()[-1]))

    def home():
        m.command("screendump", filename="idle.ppm", format="ppm")
        pix = (work / "idle.ppm").read_bytes()
        if not pix.startswith(viewport.header):
            return False
        start = len(viewport.header)
        # Only a selected and allowed on-device profile retains the mint idle
        # face. The unconnected fallback uses a shorter, muted pair of eyes.
        def mint(area):
            count = 0
            for y in range(60, 295, 4):
                for x in range(area[0], area[1], 4):
                    i = start + 3 * (800 * y + x)
                    r, g, b = pix[i:i+3]
                    count += int(r < 158 and g > 225 and 185 < b < 245)
            return count
        counts = [mint((75, 315)), mint((485, 725))]
        return counts if min(counts) > 600 else False

    def booted(times):
        marker("MOMO_QA_READY no-nic no-camera no-audio", times, 265)
        marker("MOMO_QA_RELEASE " + record["momoSha256"], times)
        marker("MOMO_QA_MODEL_FILES", times)
        marker("MOMO_QA_OUTPUT 800x480", times)
        wait(lambda: len(log().split("MOMO_QA_MODEL_FILES")[-1].split(MARK)) > 1, "state observer")

    def shortcuts_walk(lang):
        """Follow the actual translated chat buttons with no account or external interface."""
        cases = {
            "ko": ("오늘 일정 알려줘", "해당하는 항목이 없어요.", "5분 타이머 맞춰줘"),
            "en": ("Show my schedule today", "No matching items.", "Set a 5 minute timer"),
            "ja": ("今日の予定を教えて", "該当する項目はありません。", "5分のタイマーをセットして"),
            "zh-CN": ("查看今天的日程", "没有匹配的记录。", "设置5分钟计时器"),
        }
        query, answer, set_timer = cases[lang]

        def digest(text):
            return hashlib.sha256(text.encode("utf8")).hexdigest()

        def local(**wanted):
            return state(language=lang, sharing=False, paired=False, graph=False, model=False, **wanted)

        if lang != "ko":
            choice = next(pos for code, *pos in path.lang_choices if code == lang)
            tap(*path.language)
            m.until("", *path.probes["languages"])
            tap(*choice)
        local(setup=False, has_timer=False, has_meeting=False)
        shot("01-localized", "welcome")
        tap(543, 335)
        local(setup=True, turns=0)
        shot("02-face", "dock")
        tap(296, 402)
        shot("03-prompts", "chat")
        tap(294, 274)
        local(turns=0, has_timer=False)
        shot("04-schedule-draft", "chat")
        tap(703, 430)
        local(turns=2, busy=False, has_timer=False, has_meeting=False,
              user_sha256=digest(query), reply_sha256=digest(answer))
        shot("05-schedule", "chat")
        tap(743, 40)
        local(pending=True, clear_review=True, turns=2)
        shot("06-clear-review", "power-review")
        tap(655, 390)
        local(pending=False, busy=False, turns=0)
        m.until("", *path.probes["chat"])
        time.sleep(.55)
        tap(513, 277)
        local(turns=0, has_timer=False)
        shot("07-timer-draft", "chat")
        tap(704, 430)
        local(turns=2, busy=False, has_timer=True, timer_done=False, five_minutes=True,
              timer_reply=True, alerts=0, user_sha256=digest(set_timer))
        shot("08-timer", "chat")
        tap(54, 40)
        m.until("", *path.probes["dock"])
        tap(*path.settings_button)
        time.sleep(.8)
        tap(*path.system_tab)
        m.until("", *path.probes["system"])
        tap(*path.shutdown)
        local(power=True, pending=True)
        shot("09-power", "power-review")
        tap(652, 390)
        m.wait_shutdown()
        need(process.wait(timeout=55) == 0 and m.shutdown and m.guest_resets == 0, "shortcut guest exit")
        samples = reads()
        for sample in samples:
            need(not any(sample[k] for k in ("graph", "model", "paired", "sharing", "mic", "camera")),
                 "shortcut activity outside local mode")
        record.update(scenario="offline-shortcuts", language=lang, guestShutdown=m.shutdown,
                      reboots=m.guest_resets, tabletTouches=m.clicks, escapeKeys=m.keys,
                      bootChecks=log().count("MOMO_QA_MODEL_FILES"), statusReadings=samples,
                      screens=m.pictures, logSha256=vm.digest(serial))

    def planner_walk():
        """Enter the handoff's planner examples with the keyboard of an offline guest."""
        def ready(**wanted):
            return state(sharing=False, paired=False, graph=False, model=False, **wanted)

        def submit(name, message, keys, **wanted):
            tap(603, 429)
            m.until("", *path.probes["keyboard"])
            type_keys(keys)
            shot(name + "-keys", "keyboard")
            tap(737, 45)
            m.until("", *path.probes["chat"])
            tap(703, 430)
            answer = ready(user_sha256=hashlib.sha256(message.encode()).hexdigest(), **wanted)
            if wanted.get("asked_delete"):
                shot(name, "power-review")
            else:
                shot(name, "chat")
            return answer

        def power(name, restart=None):
            tap(54, 40)
            m.until("", *path.probes["dock"])
            tap(*path.settings_button)
            time.sleep(.8)
            tap(*path.system_tab)
            m.until("", *path.probes["system"])
            tap(*(path.restart if restart else path.shutdown))
            ready(power=True)
            shot(name, "power-review")
            tap(657, 390)
            if restart:
                marker("MOMO_VIEWER_HANDOFF", restart, 140)
                booted(restart)

        tap(543, 335)
        ready(setup=True, turns=0, has_meeting=False, has_timer=False)
        shot("01-offline", "dock")
        tap(296, 402)
        shot("02-chat", "chat")
        row = submit("03-create", "내일 오후 3시에 거래처 미팅 등록해줘.",
                     "ㄴㅐㅇㅣㄹ ㅇㅗㅎㅜ 3ㅅㅣㅇㅔ ㄱㅓㄹㅐㅊㅓ ㅁㅣㅌㅣㅇ ㄷㅡㅇㄹㅗㄱㅎㅐㅈㅜㅓ.",
                     has_meeting=True, revision=1, busy=False, fifteen=True)
        target, item_id = row["tomorrow"], row["meeting_id"]
        need(item_id is not None and row["meeting_time"] == target + "T15:00", "meeting creation")
        expected = dict(meeting_id=item_id, revision=2, meeting_lead=30,
                        meeting_time=target + "T15:00", notify_at=target + "T14:30:00")
        submit("04-remind", "그거 30분 전에 알려줘.", "ㄱㅡㄱㅓ 30ㅂㅜㄴ ㅈㅓㄴㅇㅔ ㅇㅏㄹㄹㅕㅈㅜㅓ.",
               busy=False, reminder=True, **expected)
        power("05-restart", 2)
        ready(setup=True, turns=0, busy=False, **expected)
        tap(401, 221)
        m.until("", *path.probes["dock"])
        tap(297, 402)
        shot("06-reopened", "chat")
        lookup = ("내일 거래처 미팅 시간 알려줘", "ㄴㅐㅇㅣㄹ ㄱㅓㄹㅐㅊㅓ ㅁㅣㅌㅣㅇ ㅅㅣㄱㅏㄴ ㅇㅏㄹㄹㅕㅈㅜㅓ")
        submit("07-read", *lookup, busy=False, fifteen=True, **expected)
        expected.update(revision=3, meeting_time=target + "T16:00", notify_at=target + "T15:30:00")
        submit("08-move", "그 미팅을 오후 4시로 옮겨줘.", "ㄱㅡ ㅁㅣㅌㅣㅇㅇㅡㄹ ㅇㅗㅎㅜ 4ㅅㅣㄹㅗ ㅇㅗㄹㅁㄱㅕㅈㅜㅓ.",
               busy=False, sixteen=True, **expected)
        remove = ("그거 삭제해줘", "ㄱㅡㄱㅓ ㅅㅏㄱㅈㅔㅎㅐㅈㅜㅓ")
        submit("09-delete", *remove, asked_delete=True, pending=True, **expected)
        tap(517, 390)
        ready(pending=False, busy=False, canceled=True, **expected)
        shot("10-canceled", "chat")
        submit("11-still-present", *lookup, busy=False, sixteen=True, **expected)
        submit("12-delete-again", *remove, asked_delete=True, pending=True, **expected)
        tap(656, 389)
        ready(pending=False, busy=False, has_meeting=False, has_timer=False)
        shot("13-deleted", "chat")
        timer = submit("14-timer", "1분 타이머", "1ㅂㅜㄴ ㅌㅏㅇㅣㅁㅓ",
                       busy=False, has_timer=True, timer_done=False, alerts=0)
        timer_id = timer["timer_id"]
        need(timer_id is not None, "timer identifier")
        power("15-restart", 3)
        ready(limit=115, setup=True, turns=0, alerts=1, timer_id=timer_id,
              timer_done=False, has_meeting=False)
        shot("16-alert", None, (549, 356, blue), (679, 356, blue))
        tap(606, 357)
        ready(alerts=0, timer_id=timer_id, timer_done=True, has_meeting=False)
        time.sleep(2)
        shot("17-acknowledged")
        tap(401, 220)
        m.until("", *path.probes["dock"])
        tap(297, 402)
        m.until("", *path.probes["chat"])
        power("18-shutdown")
        m.wait_shutdown()
        need(process.wait(timeout=55) == 0 and m.shutdown and m.guest_resets == 2, "planner guest exit")
        samples = reads()
        for sample in samples:
            need(not any(sample[k] for k in ("graph", "model", "paired", "sharing", "mic", "camera")),
                 "planner activity outside local mode")
        record.update(scenario="offline-planner", guestShutdown=m.shutdown, reboots=m.guest_resets,
                      tabletTouches=m.clicks, escapeKeys=m.keys, bootChecks=log().count("MOMO_QA_MODEL_FILES"),
                      statusReadings=samples, screens=m.pictures, logSha256=vm.digest(serial))

    blue = "0e6bdb"
    try:
        record["splash"] = m.watch_boot(serial)
        booted(1)
        state(setup=False, paired=False, sharing=False, graph=False, model=False)
        shot("00-welcome", "welcome")
        if shortcuts:
            return shortcuts_walk(shortcuts)
        if planner:
            return planner_walk()
        tap(*path.start)
        shot("01-wifi", "wifi")
        tap(706, 54)
        shot("02-provider", "api")
        tap(354, 55)
        state(setup=False, paired=False, sharing=False, turns=0)
        shot("03-builtin", None, (708, 198, blue))
        tap(224, 412)
        state(limit=70, graph=True, model=True, turns=0, paired=False)
        shot("04-connected", None, (639, 417, blue), (427, 67, "ffffff"))
        tap(676, 418)
        tap(573, 416)
        state(pending=True, paired=False)
        shot("05-review", None, (607, 390, blue))
        tap(519, 391)
        state(pending=False, paired=False, sharing=False)
        shot("06-pair-canceled")
        tap(573, 416)
        state(pending=True, paired=False)
        m.until("", (607, 390, blue))
        time.sleep(.55)
        tap(652, 389)
        state(pending=False, paired=True, sharing=False)
        shot("07-paired")
        tap(704, 318)
        shot("08-sharing-review", None, (548, 355, blue), (467, 345, "fafbfd"))
        tap(450, 356)
        state(paired=True, sharing=False)
        shot("09-sharing-canceled")
        tap(704, 318)
        m.until("", (548, 355, blue))
        time.sleep(.55)
        tap(615, 353)
        state(sharing=True, paired=True, turns=0)
        shot("10-allowed", None, (694, 318, "22b05a"))
        tap(688, 55)
        state(setup=True, sharing=True, paired=True)
        record["homeEyeSamples"] = wait(home, "local idle face")
        shot("11-home")
        tap(296, 402)
        shot("12-chat", "chat")
        tap(603, 429)
        m.until("", *path.probes["keyboard"])
        type_keys("ㅁㅗㅁㅗㅇㅑ")
        for point in ((238, 432), (346, 365), KEYS[" "], (58, 434)):
            tap(*point)
        type_keys("ㅇㅏㄴㄴㅕㅇ")
        tap(238, 432)
        tap(53, 231)
        # The last key was an exclamation mark, so the symbol tab is selected.
        shot("13-keyboard", None, (707, 42, blue), (211, 432, blue))
        tap(737, 45)
        state(turns=0)
        shot("14-draft", "chat")
        t = time.monotonic()
        tap(703, 430)
        state(limit=35, turns=1, busy=True, greeting=True, graph=True, model=True)
        shot("15-request")
        state(limit=265, turns=2, busy=False, greeting=True, reply_ok=True)
        record["replyObservedSeconds"] = round(time.monotonic() - t, 3)
        shot("16-reply")
        tap(54, 40)
        m.until("", *path.probes["dock"])
        tap(*path.settings_button)
        shot("17-settings")
        tap(*path.system_tab)
        shot("18-system", "system")
        tap(*path.restart)
        state(power=True)
        shot("19-restart", "power-review")
        tap(657, 390)
        marker("MOMO_VIEWER_HANDOFF", 2, 140)
        booted(2)
        state(setup=True, paired=True, sharing=True, busy=False, turns=0, graph=False, model=False)
        record["restartEyeSamples"] = wait(home, "restarted local idle face")
        shot("20-booted")
        tap(401, 221)
        m.until("", *path.probes["dock"])
        tap(*path.settings_button)
        shot("21-reopened")
        tap(54, 41)
        m.until("", *path.probes["dock"])
        tap(297, 402)
        m.until("", *path.probes["chat"])
        tap(605, 432)
        m.until("", *path.probes["keyboard"])
        type_keys("ㅎㅕㄴㅈㅐ ㅎㅗㅏㅁㅕㄴ ㅂㅣㅇㅠㄹ ㅇㅏㄹㄹㅕㅈㅜㅓ")
        shot("22-screen-question", "keyboard")
        tap(735, 45)
        m.until("", *path.probes["chat"])
        tap(705, 428)
        state(ratio_ok=True, turns=2, busy=False, graph=False, model=False)
        shot("23-screen-reply")
        tap(598, 431)
        m.until("", *path.probes["keyboard"])
        type_keys("ㅅㅓㄹㅈㅓㅇ ㅇㅕㄹㅇㅓㅈㅜㅓ")
        tap(736, 42)
        m.until("", *path.probes["chat"])
        tap(701, 429)
        state(settings_request=True, turns=4, busy=False, graph=False, model=False)
        shot("24-manual-only", "chat")
        tap(54, 41)
        m.until("", *path.probes["dock"])
        tap(*path.settings_button)
        shot("24-opened", "ai-local-ready")
        tap(*path.system_tab)
        m.until("", *path.probes["system"])
        tap(337, 195)
        shot("25-backup")
        tap(625, 181)
        state(pending=True, sharing=True)
        shot("26-restore-review", "power-review")
        tap(652, 386)
        state(pending=False, sharing=False, paired=True)
        tap(110, 96)
        shot("27-restored")
        tap(*path.system_tab)
        m.until("", *path.probes["system"])
        tap(*path.shutdown)
        state(pending=True, power=True, paired=True, sharing=False)
        shot("28-shutdown", "power-review")
        tap(654, 389)
        m.wait_shutdown()
        need(process.wait(timeout=55) == 0 and m.shutdown and m.guest_resets == 1, "guest exit")
        need(all(not v["mic"] and not v["camera"] for v in reads()), "privacy")
        need(all(not v["graph"] and not v["model"] for v in steps if v["name"] >= "20-"), "local commands")
        record.update(guestShutdown=m.shutdown, reboots=m.guest_resets, tabletTouches=m.clicks,
                      escapeKeys=m.keys, bootChecks=log().count("MOMO_QA_MODEL_FILES"),
                      statusReadings=reads(), screens=m.pictures, logSha256=vm.digest(serial))
    except Exception:
        if process.poll() is None:
            try:
                m.capture("incomplete")
            except Exception:
                pass
        if reads():
            print("Last observer state", reads()[-1], flush=True)
        raise
    finally:
        m.close()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--image", type=Path, required=True)
    p.add_argument("--sha256", required=True)
    p.add_argument("--raw-sha256", required=True)
    p.add_argument("--momo-sha256", required=True)
    p.add_argument("--packages", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--tmp", type=Path, default=Path("/dev/shm"))
    tasks = p.add_mutually_exclusive_group()
    tasks.add_argument("--shortcuts", choices=("ko", "en", "ja", "zh-CN"), help="test both translated offline suggestions")
    tasks.add_argument("--planner", action="store_true", help="offline calendar, contextual edits and timer across three boots")
    a = p.parse_args()
    os.umask(0o077)
    need(sys.platform == "linux" and os.getuid() != 0, "use an unprivileged Linux user")
    need(all(re.fullmatch(r"[a-f0-9]{64}", k) for k in (a.sha256, a.raw_sha256, a.momo_sha256)), "expected hashes")
    need(shutil.disk_usage(a.tmp).free > (7 if a.image.name.endswith(".xz") else 1) << 30, "RAM directory capacity")
    output = a.out.resolve()
    output.mkdir(parents=True, exist_ok=False)
    record = dict(startUtc=now(), resolution="800x480", inputSha256=a.sha256, rawSha256=a.raw_sha256,
                  momoSha256=a.momo_sha256, memoryMiB=3584, physicalDevices=False, externalInterfaces=0,
                  input="Virtual tablet in QEMU with the installed ARM64 image. Read-only session observer.")
    with tempfile.TemporaryDirectory(dir=a.tmp, prefix="momo-setup-") as w:
        work = Path(w)
        base, compressed, raw = viewer.prepare(work, a.packages.resolve(), a.image.resolve(), a.sha256)
        need(raw == a.raw_sha256 and compressed == a.sha256, "input hash")
        prefix, sep, _ = (VIEWER / "viewer-qa").read_text().partition("# A synthetic, empty profile")
        need(sep and "MOMO_QA_MODEL_FILES" in prefix and "MOMO_QA_READY" in prefix, "guest guards")
        mode = "export MOMO_PLANNER_QA=" + ("1" if a.planner else "0") + "\n"
        mode += "export MOMO_SHORTCUTS_QA=" + ("1" if a.shortcuts else "0") + "\n"
        (work / "viewer-qa").write_text(prefix + mode + (HERE / "observe_boot.sh").read_text())
        shutil.copyfile(VIEWER / "guest-init", work / "guest-init")
        vm.HERE = work
        guest = vm.boot(work, base, hidden=True, memory=3584, resolution="800x480")
        try:
            exercise(work, guest, output, record, a.planner, a.shortcuts)
        finally:
            if guest.poll() is None:
                guest.terminate()
                try:
                    guest.wait(timeout=20)
                except subprocess.TimeoutExpired:
                    guest.kill()
                    guest.wait()
        subprocess.run(["qemu-img", "check", "-q", "-f", "qcow2", "changes.qcow2"],
                       check=True, cwd=work, env=vm.qemu_environment(work, True))
        need(vm.digest(base) == raw and (base == a.image.resolve() or vm.digest(a.image) == compressed), "input changed")
    record.update(endUtc=now(), originalUnchanged=True, overlayConsistent=True)
    (output / "receipt.json").write_text(json.dumps(record, indent=2, ensure_ascii=False) + "\n", encoding="utf8")
    print("TOUCH_SETUP_PASSED", record["tabletTouches"], len(record["screens"]), flush=True)


if __name__ == "__main__":
    main()
