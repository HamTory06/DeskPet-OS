"""Run the local agent policy through Momo's Korean touchscreen in a disposable ARM64 VM."""
import datetime
import json
from pathlib import Path
import re
import sys
import time

HERE = Path(__file__).resolve().parent
VIEWER = HERE.parents[1] / "vm-viewer"
sys.path[:0] = [str(HERE), str(HERE.parent / "openbot"), str(VIEWER)]
from observer import MARK, require, sha
from touch_boot import KEYS
import qa_input
import viewer

vm = viewer.runtime
RESOLUTION = "800x480"
DENIED = "설정은 기기에서 직접 열고 변경해 주세요. 모모는 상태만 조회할 수 있어요."
TIMER = "10초 타이머"
ACK = "지금 알림 확인 처리해줘"
DECLINED = "승인하지 않아 실행하지 않았어요."
ACKED = "알림을 확인했어요."
CASES = [
    ("settings-guard", "설정 열어줘", DENIED, "chat"),
    ("volume-guard", "음량 30%로 설정해줘", DENIED, "chat"),
    ("volume-read", "현재 음량 알려줘", "음량 50% · 음성 켜짐 · 알림 켜짐", "chat"),
    ("done", "완료한 항목 열어줘", "완료한 항목 · 화면 표시 확인", "done"),
    ("tasks", "할 일 목록 열어줘", "할 일 탭 · 화면 표시 확인", "tasks"),
    ("today", "오늘 수첩 열어줘", "오늘 수첩 · 화면 표시 확인", "book"),
    ("new-note", "메모 작성 창 열어줘", "새 항목 작성 · 화면 표시 확인", "editor"),
]


def strokes(text):
    """Decompose the fixed phrases into keys available on the unshifted Korean panel."""
    for char in text:
        if char == "%":
            yield (238, 432)  # !?#
            yield (361, 230)  # %
            yield (60, 432)   # 한글
        elif "가" <= char <= "힣":
            n = ord(char) - ord("가")
            initial = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ"[n // 588]
            middle = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ"[n // 28 % 21]
            final = " ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ"[n % 28].strip()
            for key in initial + {"ㅘ": "ㅗㅏ", "ㅝ": "ㅜㅓ"}.get(middle, middle) + final:
                yield KEYS[key]
        else:
            yield KEYS[char]


def response(phrase, answer, pairs):
    return dict(turns=2 * pairs, busy=False, pending="", userSha256=sha(phrase.encode()),
                replySha256=sha(answer.encode()))


def compare_preferences(before, after):
    require(before["volume"] == after["volume"] == 50, "owner volume changed")
    for name in ("storedSha256", "configSha256"):
        require(re.fullmatch("[a-f0-9]{64}", before[name]) and before[name] == after[name],
                "preferences changed after owner setup")


def timestamp():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="milliseconds")


def samples(log):
    require(not any(tag in log for tag in ("MOMO_QA_FAILED", "MOMO_VIEWER_INIT_FAILED",
                "MOMO_VIEWER_MODE_MISMATCH", "Traceback (most recent call last)")), "guest failure")
    return [json.loads(line[len(MARK):]) for line in log.splitlines()
            if line.startswith(MARK) and line.strip().endswith("}")]


class Trial:
    def __init__(self, work, process, output, report):
        self.console = work / "console.log"
        self.process = process
        self.report = report
        self.baseline = None
        self.steps = report["steps"] = []
        self.viewport = qa_input.Viewport(RESOLUTION)
        self.path = qa_input.Journey(self.viewport)
        for scene, index in (("done", 7), ("tasks", 3)):
            _, spot = self.viewport.tab(index, 8)
            self.path.probes[scene] = (self.path.probes["book"][0], (*spot, "0f6ddd"))
        self.path.probes["control-50"] = (*self.path.probes["control"], (520, 227, "6c92e2"))
        self.path.probes["alert"] = ((532, 357, "0e6bdb"), (664, 357, "0e6bdb"), (110, 145, "ffffff"))
        self.path.probes["ack-review"] = ((608, 389, "0e6bdb"), (694, 389, "0e6bdb"),
                                           (552, 378, "fbfcfd"), (124, 120, "f0f3f7"))
        self.marker("MOMO_VIEWER_HANDOFF", 1, 100)
        self.m = qa_input.Monitor(work, output, self.viewport)

    def log(self):
        return self.console.read_text(encoding="utf8", errors="replace") if self.console.is_file() else ""

    def wait(self, probe, reason, seconds=40):
        deadline = time.monotonic() + seconds
        while self.process.poll() is None and time.monotonic() < deadline:
            result = probe()
            if result:
                return result
            time.sleep(.35)
        raise RuntimeError("No verified " + reason)

    def marker(self, tag, count, seconds=35):
        def present():
            log = self.log()
            samples(log)
            return log.count(tag) >= count
        self.wait(present, tag, seconds)

    def state(self, **wanted):
        def matches():
            current = samples(self.log().split("MOMO_QA_MODEL_FILES")[-1])
            if current and all(k in current[-1] and current[-1][k] == v for k, v in wanted.items()):
                return current[-1]
            return None
        return self.wait(matches, "state " + str(wanted))

    def booted(self, number):
        self.marker("MOMO_QA_READY no-nic no-camera no-audio", number, 285)
        self.marker("MOMO_QA_RELEASE " + self.report["momoSha256"], number)
        self.marker("MOMO_QA_OUTPUT " + RESOLUTION, number)
        self.marker("MOMO_QA_MODEL_FILES", number)

    def shot(self, name, scene, **fields):
        data = self.state(**fields)
        self.m.until(name, *self.path.probes[scene])
        if scene in {"ack-review", "alert", "power-review"}:
            time.sleep(.45)
        if self.baseline:
            compare_preferences(self.baseline, data)
        self.steps.append(dict(name=name, scene=scene, utc=timestamp(), touches=self.m.clicks, **data))
        return data

    def tap(self, *point):
        self.m.click(*point)
        time.sleep(.67)

    def type_text(self, text):
        self.m.until("", *self.path.probes["keyboard"])
        for coord in strokes(text):
            self.m.click(*coord)
            time.sleep(.34)

    def chat(self):
        self.tap(296, 402)
        self.m.until("", *self.path.probes["chat"])

    def close(self):
        self.tap(*self.path.close)
        self.m.until("", *self.path.probes["dock"])

    def send(self, tag, question, pairs):
        self.tap(603, 429)
        self.type_text(question)
        self.shot(tag + "-keys", "keyboard", turns=2 * pairs, busy=False, pending="")
        self.tap(737, 45)
        self.m.until("", *self.path.probes["chat"])
        self.tap(*self.path.send)

    def command(self, i, case):
        name, question, answer, scene = case
        tag = f"{i + 3:02d}-{name}"
        self.send(tag, question, i - 1)
        self.shot(tag, scene, noteId=None, **response(question, answer, i))

    def power(self, name, restart):
        # These are explicit owner gestures, not commands sent through the assistant.
        self.close()
        self.tap(*self.path.settings_button)
        time.sleep(.8)
        self.tap(*self.path.system_tab)
        self.m.until("", *self.path.probes["system"])
        self.tap(*(self.path.restart if restart else self.path.shutdown))
        self.shot(name, "power-review", pending="power")
        self.tap(655, 390)
        if restart:
            self.marker("MOMO_VIEWER_HANDOFF", 2, 160)
            self.booted(2)
        else:
            self.m.wait_shutdown()

    def exercise(self, alerts):
        self.report["splash"] = self.m.watch_boot(self.console)
        self.booted(1)
        pointer, = self.m.command("query-mice")
        require(pointer["absolute"] and pointer["current"] and "Virtio Tablet" in pointer["name"],
                "virtual tablet required")
        empty = dict(timerId=None, alertId=None) if alerts else dict(noteId=None)
        self.shot("00-start", "welcome", setup=False, turns=0, **empty)
        self.tap(543, 335)
        before = self.shot("01-offline", "dock", setup=True, turns=0, volume=28)
        self.tap(*self.path.control_button)
        self.m.until("", *self.path.probes["control"], (520, 227, "d7dfea"))
        self.tap(552, 228)
        self.baseline = self.shot("02-owner-volume", "control-50", volume=50, turns=0, pending="")
        require(before["storedSha256"] != self.baseline["storedSha256"], "manual write missing")
        self.tap(718, 55)
        self.shot("03-dock", "dock", volume=50)
        self.chat()
        if alerts:
            self.alerts()
        else:
            self.policy()
        require(self.process.wait(timeout=55) == 0 and self.m.shutdown and self.m.guest_resets == 1,
                "guest power sequence")
        seen = samples(self.log())
        require(len({v["promptSha256"] for v in seen if v["pending"] == "power"}) == 2,
                "expected one restart and one shutdown")
        for state in seen:
            allowed = ("", "power", "system") if alerts else ("", "power")
            require(state["pending"] in allowed, "unexpected confirmation")
            if state["turns"]:
                compare_preferences(self.baseline, state)
        self.report.update(
            guestShutdown=True, reboots=self.m.guest_resets, tabletTouches=self.m.clicks,
            escapeKeys=self.m.keys, statusReadings=seen, screens=self.m.pictures,
            logSha256=vm.digest(self.console), ownerVolumeBefore=before["volume"],
            ownerVolumeAfter=self.baseline["volume"], preferencesUnchanged=True,
        )

    def policy(self):
        for i, case in enumerate(CASES, 1):
            self.command(i, case)
            if case[-1] in {"done", "tasks", "book"}:
                self.close()
                self.chat()

        # Only the user types and saves this note. Opening the editor must not write a row.
        self.tap(342, 101)
        self.type_text("모모")
        self.tap(737, 45)
        self.shot("11-note-draft", "editor", noteId=None)
        self.tap(700, 433)
        saved = self.shot("12-note-saved", "notes", noteRevision=1)
        require(isinstance(saved["noteId"], int) and saved["noteId"] > 0, "saved note")
        self.power("13-restart", restart=True)
        restored = self.state(setup=True, turns=0, busy=False, noteId=saved["noteId"], noteRevision=1)
        compare_preferences(self.baseline, restored)
        self.tap(401, 221)
        self.shot("14-restored", "dock", turns=0, noteId=saved["noteId"], noteRevision=1)
        self.tap(*self.path.book_button)
        self.m.until("", *self.path.probes["book"])
        self.tap(*self.path.note_tab)
        self.shot("15-note-restored", "notes", noteId=saved["noteId"], noteRevision=1)
        self.power("16-shutdown", restart=False)
        self.report.update(
            scenario="offline-agent", noteRestored=True,
            requests=[dict(name=n, text=q, expected=a, scene=s) for n, q, a, s in CASES],
        )

    def alerts(self):
        self.send("04-timer", TIMER, 0)
        timer = self.shot("04-timer", "chat", userSha256=sha(TIMER.encode()), timerReply=True,
                          turns=2, busy=False, alertId=None, completed=False, timerRevision=1)
        item_id = timer["timerId"]
        require(isinstance(item_id, int) and item_id > 0, "timer ID")
        alarm = self.shot("05-unread", "alert", timerId=item_id, pending="", completed=False, alertCount=1)
        alert_id = alarm["alertId"]
        require(isinstance(alert_id, int) and alert_id > 0, "alert ID")
        unread = dict(timerId=item_id, timerRevision=1, alertId=alert_id, completed=False)
        self.tap(210, 357)
        self.shot("06-ask", "chat", turns=2, **unread)
        prompts = []
        for i, tag in enumerate(("07-decline", "09-authorize")):
            self.send(tag, ACK, i + 1)
            approval = self.shot(tag, "ack-review", userSha256=sha(ACK.encode()), pending="system",
                                 turns=3 + 2 * i, busy=True, **unread)
            prompts.append(approval["promptSha256"])
            if not i:
                self.tap(518, 390)
                self.shot("08-preserved", "chat", **response(ACK, DECLINED, 2), **unread)
        require(all(prompts) and prompts[0] != prompts[1], "distinct owner approvals")
        self.tap(650, 390)
        acknowledged = dict(timerId=item_id, timerRevision=2, alertId=None, completed=True)
        self.shot("10-read", "chat", **response(ACK, ACKED, 3), **acknowledged)
        self.power("11-restart", restart=True)
        restored = self.state(setup=True, turns=0, busy=False, **acknowledged)
        compare_preferences(self.baseline, restored)
        self.tap(401, 221)
        self.shot("12-restored", "dock", turns=0, **acknowledged)
        self.chat()
        self.power("13-shutdown", restart=False)
        self.report.update(scenario="offline-alert", timerId=item_id, alertId=alert_id, prompts=prompts,
                           canceledStillUnread=True, acknowledgedAfterRestart=True,
                           requests=[TIMER, ACK, ACK])
