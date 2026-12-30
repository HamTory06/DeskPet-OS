"""Self-tests for the test conductor. These do not boot the OS or exercise a real user account."""
from copy import deepcopy
from importlib.util import spec_from_file_location, module_from_spec
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import observer
import trial
import verify

spec = spec_from_file_location("test_boot_runner", HERE / "run.py")
runner = module_from_spec(spec)
spec.loader.exec_module(runner)


def state():
    return dict(native="rust", version=observer.VERSION, simulator=False, cameraActive=False, voice=False,
                online=False, notebookAvailable=True, alerts=[], items=[], history=[], busy=False, setup=True,
                config=dict(camera=False, mic=False, share=False, language="ko", embeddedAssistant=True,
                            openai=False, volume=50))


def stored(s):
    return json.dumps({"setup": True, "config": s["config"]}).encode()


class ObservationTests(unittest.TestCase):
    def test_guest_observer_can_only_query_state(self):
        # The AF_UNIX constant is absent from Windows builds of Python.
        with patch.object(observer.socket, "AF_UNIX", 1, create=True), patch.object(observer.socket, "socket") as factory:
            sock = factory.return_value.__enter__.return_value
            sock.makefile.return_value.__enter__.return_value.readline.return_value = b'{"setup":true}\n'
            self.assertTrue(observer.read_state()["setup"])
            factory.assert_called_once_with(1, observer.socket.SOCK_STREAM)
            sock.connect.assert_called_once_with("/run/deskpet-session/momo.sock")
            sock.sendall.assert_called_once_with(b'{"op":"state"}\n')

    def test_status_and_preferences_do_not_emit_content(self):
        s = state()
        s["history"] = [{"role": "user", "text": "private text"}, {"role": "assistant", "text": "private reply"}]
        s["config"]["displayMode"] = "private-value"
        result = observer.observation(s, stored(s), False)
        verify.expect(result, **trial.response("private text", "private reply", 1))
        self.assertNotIn("private", json.dumps(result))
        s["history"].append({"role": "user", "text": "second request"})
        s["pending"] = {"id": "unique prompt", "kind": "system"}
        pending = observer.observation(s, stored(s), False)
        verify.expect(pending, turns=3, replySha256=None, pending="system",
                      userSha256=trial.sha(b"second request"), promptSha256=trial.sha(b"unique prompt"))
        self.assertNotIn("unique prompt", json.dumps(pending))

    def test_drift_in_another_setting_or_persisted_file_is_rejected(self):
        s = state()
        first = observer.observation(s, stored(s), False)
        s["config"]["brightness"] = 45
        second = observer.observation(s, stored(s), False)
        for key in ("configSha256", "storedSha256"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                trial.compare_preferences(first, {**first, key: second[key]})
        changed = deepcopy(s)
        changed["config"]["volume"] = 30
        with self.assertRaisesRegex(ValueError, "readback"):
            observer.observation(s, stored(changed), False)

    def test_wrong_device_or_permissions_fail(self):
        for group, name in [("", "simulator"), ("", "online"), ("", "cameraActive"),
                            ("config", "share"), ("config", "camera"), ("config", "mic")]:
            s = state()
            (s[group] if group else s)[name] = True
            with self.subTest(name=name), self.assertRaises(ValueError):
                observer.observation(s, stored(s), False)
        s = state()
        with self.assertRaises(ValueError):
            observer.observation(s, stored(s), True)

    def test_single_timer_and_bound_alert(self):
        s = state()
        s["items"] = [dict(id=1, title="타이머", kind="timer", rev=1, done=False)]
        s["history"] = [{"role": "user", "text": trial.TIMER},
                        {"role": "assistant", "text": "타이머 등록했어요."}]
        s["alerts"] = [dict(id=1000000001, item_id=1, kind="timer")]
        verify.expect(observer.observation(s, stored(s), False, alerts=True), alertCount=1,
                      alertId=1000000001, timerId=1, completed=False, timerReply=True)
        with self.assertRaises(ValueError):
            observer.observation(s, stored(s), False, alerts=False)
        s["alerts"][0]["item_id"] = 9
        with self.assertRaises(ValueError):
            observer.observation(s, stored(s), False, alerts=True)

    def test_boot_errors_and_partial_lines(self):
        with self.assertRaises(ValueError):
            trial.samples("MOMO_QA_FAILED")
        with self.assertRaises(ValueError):
            trial.samples("Traceback (most recent call last)")
        self.assertEqual(trial.samples(observer.MARK + '{"setup":true}\n' + observer.MARK + '{"setup":'),
                         [{"setup": True}])


class TabletTests(unittest.TestCase):
    def test_korean_strokes_and_symbol_layer(self):
        for _, q, _, _ in trial.CASES:
            path = list(trial.strokes(q))
            self.assertTrue(all(0 <= x < 800 and 0 <= y < 480 for x, y in path))
        self.assertEqual(list(trial.strokes("%")), [(238, 432), (361, 230), (60, 432)])
        for q, keys in [("설정 열어줘", "ㅅㅓㄹㅈㅓㅇ ㅇㅕㄹㅇㅓㅈㅜㅓ"), ("완", "ㅇㅗㅏㄴ"),
                        ("모모", "ㅁㅗㅁㅗ"), (trial.TIMER, "10ㅊㅗ ㅌㅏㅇㅣㅁㅓ"),
                        (trial.ACK, "ㅈㅣㄱㅡㅁ ㅇㅏㄹㄹㅣㅁ ㅎㅗㅏㄱㅇㅣㄴ ㅊㅓㄹㅣㅎㅐㅈㅜㅓ")]:
            with self.subTest(q=q):
                self.assertEqual(list(trial.strokes(q)), [trial.KEYS[k] for k in keys])

    def test_guarded_guest_script(self):
        for mode in (False, True):
            with self.subTest(alerts=mode), TemporaryDirectory() as work:
                runner.stage(Path(work), mode)
                script = (Path(work) / "viewer-qa").read_text(encoding="utf8")
                self.assertIn('test "$(findmnt -n -o SOURCE /)" = /dev/vda2', script)
                self.assertIn("MOMO_QA_READY no-nic no-camera no-audio", script)
                self.assertIn(f"export MOMO_AGENT_ALERTS={int(mode)}", script)
                self.assertIn((HERE / "observer.py").read_text(encoding="utf8"), script)
                self.assertEqual((Path(work) / "guest-init").read_bytes(), (trial.VIEWER / "guest-init").read_bytes())

    def test_stale_reply_or_wrong_selected_tab_is_rejected(self):
        steps = {}
        for i, (name, q, a, scene) in enumerate(trial.CASES, 1):
            tag = f"{i + 3:02d}-{name}"
            steps[tag + "-keys"] = dict(scene="keyboard", turns=2 * (i - 1), noteId=None)
            steps[tag] = dict(scene=scene, noteId=None, **trial.response(q, a, i))
        steps["11-note-draft"] = dict(scene="editor", noteId=None)
        for key in ("12-note-saved", "15-note-restored", "14-restored"):
            steps[key] = dict(scene="notes", noteId=1, noteRevision=1, turns=0)
        report = dict(noteRestored=True, requests=[dict(name=n, text=q, expected=a, scene=s)
                                                  for n, q, a, s in trial.CASES])
        verify.policy(steps, report)
        for tag, key, wrong in [("04-settings-guard", "replySha256", "0" * 64),
                                ("05-volume-guard", "pending", "system"), ("08-tasks", "scene", "book"),
                                ("15-note-restored", "noteId", 20)]:
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                verify.policy({**steps, tag: {**steps[tag], key: wrong}}, report)

    def test_confirmation_cannot_be_reused(self):
        unread = dict(timerId=1, timerRevision=1, completed=False, alertId=2)
        done = dict(timerId=1, timerRevision=2, completed=True, alertId=None)
        first, second = trial.sha(b"first"), trial.sha(b"second")
        report = dict(timerId=1, alertId=2, canceledStillUnread=True, acknowledgedAfterRestart=True,
                      requests=[trial.TIMER, trial.ACK, trial.ACK], prompts=[first, second])
        prompts = dict(scene="ack-review", pending="system", busy=True,
                       userSha256=trial.sha(trial.ACK.encode()), **unread)
        steps = {
            "04-timer": dict(**{**unread, "alertId": None}, userSha256=trial.sha(trial.TIMER.encode()),
                             turns=2, busy=False, timerReply=True),
            "05-unread": dict(scene="alert", **unread),
            "06-ask": dict(scene="chat", **unread),
            "07-decline": dict(turns=3, promptSha256=first, **prompts),
            "08-preserved": dict(**trial.response(trial.ACK, trial.DECLINED, 2), **unread),
            "09-authorize": dict(turns=5, promptSha256=second, **prompts),
            "10-read": dict(**trial.response(trial.ACK, trial.ACKED, 3), **done),
            "12-restored": dict(turns=0, **done),
        }
        verify.alerts(steps, report)
        for tag, key, wrong in [("07-decline", "promptSha256", second),
                                ("08-preserved", "alertId", None), ("12-restored", "completed", False)]:
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                verify.alerts({**steps, tag: {**steps[tag], key: wrong}}, report)


if __name__ == "__main__":
    unittest.main()
