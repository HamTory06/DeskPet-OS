"""Test private Windows gesture ordering and cleanup. All UI operations are mocked."""
import sys
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

if sys.platform == "win32":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import resize


@unittest.skipUnless(sys.platform == "win32", "Windows test harness")
class PointerTests(unittest.TestCase):
    def setUp(self):
        self.child = SimpleNamespace(pid=10, tid=21, thread=32)
        self.order = []

        def intercept(module, name, **kw):
            cm = patch.object(module, name, **kw)
            self.addCleanup(cm.stop)
            return cm.start()

        self.ensure = intercept(resize.soak, "ensure_owner")
        self.thread = intercept(resize, "main_thread_id", return_value=21)
        self.process = intercept(resize, "main_thread_process", return_value=10)
        self.owner = intercept(resize.soak, "owner", return_value=21)
        self.pause = intercept(resize, "pause_test_thread",
                               side_effect=lambda h: self.order.append(("pause", h)) or 0)
        self.post = intercept(resize.soak, "post",
                              side_effect=lambda *args: self.order.append(args) or 1)
        self.resume = intercept(resize.soak, "resume",
                                side_effect=lambda h: self.order.append(("resume", h)) or 1)

    def send(self):
        resize.click(43, self.child, 22, 30)

    def test_message_order(self):
        self.send()
        self.ensure.assert_called_once_with(43, self.child)
        point = (30 << 16) | 22
        self.assertEqual(self.order, [("pause", 32), (43, 0x200, 0, point), (43, 0x201, 1, point),
                                      (43, 0x202, 0, point), ("resume", 32)])

    def test_unexpected_owner_never_queues(self):
        for query in (self.thread, self.process, self.owner):
            with self.subTest(query=query):
                default = query.return_value
                query.return_value = 54
                with self.assertRaises(RuntimeError):
                    self.send()
                self.assertEqual(self.order, [])
                query.return_value = default

    def test_exit_before_gesture(self):
        self.ensure.side_effect = RuntimeError("window gone")
        with self.assertRaises(RuntimeError):
            self.send()
        self.assertEqual(self.order, [])

    def test_error_while_queuing_releases_own_pause(self):
        self.post.side_effect = [True, OSError("synthetic failure")]
        with self.assertRaises(OSError):
            self.send()
        self.assertEqual(self.order, [("pause", 32), ("resume", 32)])

    def test_preserve_prior_state(self):
        self.pause.side_effect = None
        self.pause.return_value = 1
        with self.assertRaises(RuntimeError):
            self.send()
        self.post.assert_not_called()
        self.resume.assert_called_once_with(32)

    def test_no_resume_when_pause_fails(self):
        self.pause.side_effect = None
        self.pause.return_value = 0xffffffff
        with self.assertRaises(OSError):
            self.send()
        self.post.assert_not_called()
        self.resume.assert_not_called()


if __name__ == "__main__":
    unittest.main()
