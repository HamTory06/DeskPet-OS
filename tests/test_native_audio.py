"""Deterministic native voice tests. All endpoints are in memory."""
import base64
import unittest
from unittest.mock import patch

from deskpet.native_audio import AudioError, MockBackend, NativeAudio
from deskpet.native_audio_devices import BLOCK, FRAMES, RATE, pcm16, samples


class Clock:
    def __init__(self):
        self.ms = 0

    def __call__(self):
        return self.ms / 1000


class UI:
    def __init__(self):
        self.events = []
        self.hold = set()
        self.replies = []

    def __call__(self, action, data, done=None, failed=None):
        self.events.append((action, data))
        if action in self.hold:
            self.replies.append((done, failed))
        elif done:
            done({"ok": True})

    @property
    def packets(self):
        return [base64.b64decode(data["pcm"], validate=True)
                for action, data in self.events if action == "pcm"]


def signal(first, count):
    return pcm16(((first + i) % 5000) + 500 for i in range(count))


class NativeTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.ui = UI()
        self.backend = MockBackend(clock=self.clock, signal=signal, retain=True)
        self.failures, self.playing = [], []
        self.audio = NativeAudio(self.ui, self.failures.append, self.playing.append,
                                 backend=self.backend)
        self.addCleanup(self.audio.close)

    def advance(self, ms, interval=20):
        while ms > 0:
            step = min(interval, ms)
            self.clock.ms += step
            self.audio.poll()
            ms -= step

    def test_no_access_on_import_or_idle_and_no_capture_until_ack(self):
        self.advance(2000)
        self.assertFalse(self.audio.active)
        self.assertEqual((self.backend.inputs, self.backend.outputs), ([], []))
        self.ui.hold.add("voice_start")
        self.audio.start()
        self.audio.start()
        self.assertTrue(self.audio.active and self.audio.preparing)
        self.assertFalse(self.audio.capturing)
        self.assertEqual(len(self.ui.events), 1)
        self.advance(500)
        self.assertFalse(self.backend.inputs)
        self.ui.replies.pop()[0]({"ok": True})
        self.assertTrue(self.audio.capturing)
        self.assertFalse(self.audio.preparing)
        self.assertEqual(len(self.backend.inputs), 1)

    def test_stream_24k_mono_160ms_exact_payload_and_order(self):
        self.audio.start()
        self.advance(159, 15)
        self.assertEqual(self.ui.packets, [])
        self.assertGreater(self.audio.amplitude(input=True), 0)
        self.advance(1)
        self.advance(1440, 15)
        self.assertEqual(len(self.ui.packets), 10)
        for i, chunk in enumerate(self.ui.packets):
            self.assertEqual(len(chunk), 7680)
            self.assertEqual(chunk, signal(i*3840, 3840))
        self.assertFalse(self.failures)
        self.assertFalse(self.backend.outputs)

    def test_pause_clears_partial_and_queued_pcm_and_closes_hardware(self):
        self.ui.hold.add("pcm")
        self.audio.start()
        self.advance(400)
        self.assertEqual(len(self.ui.packets), 1)
        stale_done, stale_fail = self.ui.replies.pop()
        self.audio.pause(True)
        self.assertTrue(self.audio.active and self.audio.paused)
        self.assertFalse(self.audio.capturing)
        self.assertTrue(self.backend.inputs[0].closed)
        self.assertEqual(self.audio.amplitude(True), 0)
        self.advance(2500)
        self.assertEqual(len(self.ui.packets), 1)
        self.backend.signal = lambda _, n: b"\x04\x01"*n
        self.audio.pause(False)
        self.audio.pause(False)
        self.assertEqual(len(self.backend.inputs), 2)
        self.advance(159)
        self.assertEqual(len(self.ui.packets), 1)
        self.advance(1)
        self.assertEqual(self.ui.packets[1], b"\x04\x01"*3840)
        stale_done({"ok": True})
        stale_fail("old reply with private data")
        self.advance(160)
        self.assertEqual(len(self.ui.packets), 2)
        self.assertTrue(self.audio.capturing)
        self.assertFalse(self.failures)
        self.ui.replies.pop()[0]({"ok": True})
        self.advance(20)
        self.assertEqual(len(self.ui.packets), 3)

    def test_pending_approval_before_start_response(self):
        self.ui.hold.add("voice_start")
        self.audio.start()
        self.audio.pause(True)
        self.ui.replies.pop()[0]({"ok": True})
        self.assertFalse(self.audio.preparing)
        self.assertFalse(self.audio.capturing)
        self.assertFalse(self.backend.inputs)
        self.audio.pause(False)
        self.advance(160)
        self.assertEqual(len(self.ui.packets), 1)

    def test_stop_crosses_start_and_old_ack_cannot_cancel_new_capture(self):
        self.ui.hold.add("voice_start")
        self.audio.start()
        old = self.ui.replies.pop()[0]
        self.audio.close_mic()
        old({"ok": True})
        self.assertEqual(self.ui.events[-1], ("voice_stop", {}))
        self.assertFalse(self.backend.inputs)
        self.audio.start()
        old = self.ui.replies.pop()[0]
        self.audio.close_mic()
        self.audio.start()
        current = self.ui.replies.pop()[0]
        current({"ok": True})
        old({"ok": True})
        self.assertTrue(self.audio.capturing)
        self.assertEqual(len(self.backend.inputs), 1)
        self.assertEqual(self.ui.events[-1][0], "voice_start")

    def test_late_failure_does_not_transmit_more_audio(self):
        self.ui.hold.add("pcm")
        self.audio.start()
        self.advance(160)
        self.ui.replies.pop()[1]("private network detail")
        self.assertFalse(self.audio.active)
        self.assertTrue(self.backend.inputs[-1].closed)
        self.assertNotIn("private", self.failures[0])
        self.advance(500)
        self.assertEqual(len(self.ui.packets), 1)

    def test_disconnect_or_rejected_permission_fails_closed(self):
        self.ui.hold.add("voice_start")
        self.audio.start()
        self.ui.replies.pop()[0]({"ok": False})
        self.assertFalse(self.backend.inputs)
        self.assertFalse(self.audio.active)
        self.ui.hold.clear()
        self.audio.start()
        self.audio.play(bytes(BLOCK*10))
        self.advance(20)
        with patch.object(self.backend.inputs[0], "read", side_effect=OSError("secret path")):
            self.advance(20)
        self.assertTrue(self.backend.inputs[0].closed)
        self.assertTrue(self.backend.outputs[0].closed)
        self.assertNotIn("secret", str(self.failures))
        self.assertFalse(self.audio.active or self.audio.playing)

    def test_timeout_stalled_capture_and_bounded_send_queue(self):
        self.ui.hold.add("voice_start")
        self.audio.start()
        self.advance(15500)
        self.assertFalse(self.audio.active)
        self.ui.hold.clear()
        self.audio.start()
        with patch.object(self.backend.inputs[0], "read", return_value=None):
            self.advance(1700)
        self.assertTrue(self.backend.inputs[0].closed)
        self.ui.hold.add("pcm")
        self.audio.start()
        self.advance(2000)
        self.assertFalse(self.audio.capturing)
        self.assertEqual(len(self.ui.packets), 1)
        self.assertEqual(len(self.failures), 3)

    def test_gui_stall_drops_old_capture_instead_of_dumping_audio(self):
        self.audio.start()
        self.clock.ms += 2000
        self.audio.poll()
        self.assertFalse(self.audio.active)
        self.assertFalse(self.ui.packets)
        self.assertTrue(self.backend.inputs[0].closed)

    def test_barge_in_reports_heard_samples_only(self):
        self.audio.start()
        self.audio.start_turn()
        self.audio.play(base64.b64encode(b"\x20\x18"*RATE).decode())
        self.audio.poll()
        sink = self.backend.outputs[0]
        self.assertEqual(sink.written, 3*FRAMES)
        self.advance(95, 15)
        self.assertGreater(self.audio.amplitude(), 0)
        self.assertEqual(self.audio.interrupt(), 95)
        self.assertTrue(sink.closed)
        self.assertEqual(self.audio.interrupt(), 0)
        self.assertEqual(self.playing, [True, False])
        self.assertEqual(self.audio.amplitude(), 0)
        self.assertTrue(self.audio.capturing)
        self.advance(1000)
        self.assertEqual(len(self.backend.outputs), 1)
        self.assertFalse(self.failures)

    def test_partial_tail_padding_silence_and_multiple_turns(self):
        self.audio.play(b"\x00\x10" * 24 * 37)
        self.audio.poll()
        self.advance(350)
        self.assertFalse(self.audio.playing)
        self.assertTrue(self.backend.outputs[-1].closed)
        self.audio.play(b"\x00\x10" * 24 * 64)
        self.advance(400)
        self.assertEqual(self.audio.interrupt(), 37 + 64)
        self.audio.start_turn()
        self.assertEqual(self.audio.interrupt(), 0)

    def test_playhead_excludes_underrun_time_and_alerts(self):
        self.audio.play(b"\x00\x10" * 24 * 500)
        self.audio.poll()
        self.clock.ms += 1000
        self.assertEqual(self.audio.interrupt(), 60)
        self.audio.alert()
        self.advance(300)
        self.assertFalse(self.audio.playing)
        self.assertEqual(self.audio.interrupt(), 0)
        self.assertTrue(any(samples(block).count(0) < FRAMES
                            for block in self.backend.outputs[-1].chunks))
        self.assertEqual(self.audio.amplitude(), 0)

    def test_app_only_gain_mix_no_clipping_and_mute_flush(self):
        self.audio.set_volume(100)
        self.audio.alert()
        self.audio.play(pcm16([32767, -32768] * RATE))
        self.audio.poll()
        self.advance(80)
        sink = self.backend.outputs[-1]
        values = samples(b"".join(sink.chunks))
        self.assertLessEqual(max(abs(s) for s in values), 31735)
        self.assertGreater(max(abs(s) for s in values), 26000)
        self.audio.set_volume(0)
        self.assertTrue(sink.closed)
        self.assertFalse(self.audio.playing)
        self.audio.play(bytes(BLOCK))
        self.audio.alert()
        self.audio.poll()
        self.assertEqual(len(self.backend.outputs), 1)
        self.assertEqual(self.audio.interrupt(), 80)

    def test_no_synchronous_device_io_in_play_or_alert(self):
        self.audio.play(bytes(BLOCK))
        self.audio.alert()
        self.assertFalse(self.backend.outputs)
        self.audio.interrupt()
        self.assertFalse(self.backend.outputs)
        with self.assertRaises(AudioError):
            self.audio.set_volume(float("nan"))
        for bad in (b"a", b"", None, "?", "not base64", "over한글", bytes(1440002)):
            with self.subTest(kind=type(bad).__name__), self.assertRaises(AudioError):
                self.audio.play(bad)

    def test_unresponsive_speaker_fails_and_device_is_released(self):
        self.audio.play(bytes(BLOCK * 60))
        self.audio.poll()
        with patch.object(self.backend.outputs[0], "position", return_value=0):
            self.advance(1600)
        self.assertTrue(self.backend.outputs[0].closed)
        self.assertFalse(self.audio.playing)
        self.assertEqual(len(self.failures), 1)

    def test_close_idempotent_and_cannot_restart(self):
        self.audio.start()
        self.audio.play(bytes(BLOCK * 3))
        self.audio.poll()
        self.audio.close()
        self.audio.close()
        self.audio.start()
        self.audio.alert()
        self.audio.play(bytes(BLOCK))
        self.advance(500)
        self.assertFalse(self.audio.active or self.audio.playing)
        self.assertEqual(len(self.backend.inputs), 1)
        self.assertEqual(len(self.backend.outputs), 1)
        self.assertTrue(self.backend.inputs[0].closed)
        self.assertTrue(self.backend.outputs[0].closed)

    def test_explicit_mock_is_silent_and_no_fallback(self):
        with patch("deskpet.native_audio_win._load", side_effect=AssertionError("No hardware")):
            fake = NativeAudio(self.ui, device="mock", clock=self.clock)
            fake.start()
            self.clock.ms += 160
            fake.poll()
            self.assertEqual(self.ui.packets, [bytes(7680)])
            self.assertIsInstance(fake.backend, MockBackend)
            fake.close()
            with self.assertRaises(AudioError):
                NativeAudio(self.ui, device="unknown")
