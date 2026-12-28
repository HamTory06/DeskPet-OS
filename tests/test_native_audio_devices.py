"""WinMM ABI and ALSA command tests. No real audio device or child process."""
from __future__ import annotations

import ctypes as ct
import math
import re
import subprocess
import tempfile
import unittest
from collections import deque
from pathlib import Path
from unittest.mock import patch

from deskpet import native_audio_win as win
from deskpet.native_audio import AudioError, NativeAudio
from deskpet.native_audio_devices import (
    AlsaBackend, BLOCK, FRAMES, RATE, convert_block, pcm16, respeaker_device, samples,
)


class FormatTests(unittest.TestCase):
    def test_16_24_44_48_khz_mono_stereo_conversions_are_frame_exact(self):
        for rate in (16000, 24000, 44100, 48000):
            for chans in (1, 2):
                with self.subTest(rate=rate, chans=chans):
                    values = [round(8000*math.sin(2*math.pi*500*i/rate)) for i in range(rate//50)]
                    source = pcm16(x for x in values for _ in range(chans))
                    wire = convert_block(source, rate, chans, RATE, 1)
                    self.assertEqual(len(wire), BLOCK)
                    data = samples(wire)
                    # Count the wrap boundary too. Area filtering shifts the
                    # zero crossing at the start of this exact 10-cycle block.
                    self.assertEqual(sum(x <= 0 < y for x, y in zip(data[-1:] + data[:-1], data)), 10)
                    restored = convert_block(wire, RATE, 1, rate, chans)
                    self.assertEqual(len(restored), len(source))
                    result = samples(restored)
                    if chans == 2:
                        self.assertEqual(result[::2], result[1::2])
                    error = sum(abs(a-b) for a,b in zip(values, result[::chans])) / len(values)
                    self.assertLess(error, 220)

    def test_float_free_native_passthrough_downmix_and_invalid_input(self):
        source = b"\x00\x80\xff\x7f" * (FRAMES//2)
        self.assertIs(convert_block(source, RATE, 1, RATE, 1), source)
        self.assertEqual(convert_block(source*2, RATE, 2, RATE, 1), b"\xff\xff"*FRAMES)
        self.assertEqual(convert_block(source*2, 48000, 1, RATE, 1), bytes(BLOCK))
        for args in [(source[:-1], RATE, 1, RATE, 1), (source, 9999, 1, RATE, 1),
                     (source, RATE, 0, RATE, 1), (source, RATE, 1, 16000, 3)]:
            with self.assertRaises(AudioError):
                convert_block(*args)


class FakePipe:
    def __init__(self):
        self.input = deque()
        self.writes = []
        self.closed = False

    def fileno(self):
        return 2000

    def read(self, maximum):
        if not self.input:
            return None
        return self.input.popleft()

    def write(self, data):
        self.writes.append(data)
        return len(data)

    def close(self):
        self.closed = True


class FakeProc:
    def __init__(self, args, opts):
        self.args, self.opts = args, opts
        self.stdin = self.stdout = FakePipe()
        self.code = None
        self.stuck = self.killed = self.terminated = False

    def poll(self):
        return self.code

    def terminate(self):
        self.terminated = True
        if not self.stuck:
            self.code = -15

    def wait(self, timeout):
        if self.code is None:
            raise subprocess.TimeoutExpired("fixture", timeout)
        return self.code

    def kill(self):
        self.killed = True
        self.code = -9


class AlsaTests(unittest.TestCase):
    def setUp(self):
        test_dir = tempfile.TemporaryDirectory()
        self.addCleanup(test_dir.cleanup)
        self.asound = Path(test_dir.name)
        self.cards = self.asound / "cards"
        self.cards.write_text(" 0 [HDMI   ]: vc4 - vc4-hdmi-0\n"
                              " 1 [Array  ]: USB-Audio - reSpeaker Lite\n"
                              "             SEEED reSpeaker Lite at USB-001\n"
                              " 2 [Generic]: USB-Audio - Camera Microphone\n")
        self.children, self.flags = [], []
        self.now = 0
        def create(args, **opts):
            proc = FakeProc(args, opts)
            self.children.append(proc)
            return proc
        self.backend = AlsaBackend(asound=self.asound, clock=lambda: self.now,
                                   create=create, nonblocking=lambda fd, state: self.flags.append((fd, state)))

    def test_respeaker_card_id_follows_hotplug_no_default_fallback(self):
        self.assertEqual(respeaker_device(self.asound), "plughw:CARD=Array,DEV=0")
        self.cards.write_text(" 7 [USB2   ]: USB-Audio - reSpeakerLite\n")
        self.assertEqual(self.backend.probe_input(), "plughw:CARD=USB2,DEV=0")
        self.cards.write_text(" 7 [Generic]: USB-Audio - XMOS\n")
        with self.assertRaises(AudioError):
            self.backend.open_input()
        (self.asound / "card7").mkdir()
        (self.asound / "card7/usbid").write_text("2886:0019\n")
        self.assertEqual(self.backend.probe_input(), "plughw:CARD=Generic,DEV=0")
        self.assertEqual(self.children, [])

    def test_missing_ambiguous_and_untrusted_cards_do_not_open_anything(self):
        for value in ("", " 1 [HDMI]: vc4-hdmi\n 2 [Recorder]: USB Camera\n",
                      "  1 [A]: USB-Audio - reSpeaker Lite\n  2 [B]: USB-Audio - reSpeaker Lite\n",
                      " 1 [bad,dev=1]: USB-Audio - reSpeaker Lite\n",
                      " 1 [XVF3800]: USB-Audio - reSpeaker XVF3800\n"):
            with self.subTest(value=value):
                self.cards.write_text(value)
                with self.assertRaises(AudioError):
                    self.backend.open_input()
                with self.assertRaises(AudioError):
                    self.backend.open_output()
        self.cards.unlink()
        failures, requests = [], []
        audio = NativeAudio(lambda *args: requests.append(args), failures.append, backend=self.backend)
        audio.start()
        self.assertTrue(failures)
        self.assertFalse(requests or self.children)
        audio.close()

    def test_command_format_is_24k_raw_on_same_card(self):
        mic = self.backend.open_input()
        out = self.backend.open_output()
        self.assertEqual(self.flags, [(2000, False), (2000, False)])
        for proc, binary in zip(self.children, ("arecord", "aplay")):
            self.assertEqual(proc.args[0], "/usr/bin/" + binary)
            args = proc.args
            for name, value in (("-D", "plughw:CARD=Array,DEV=0"), ("-t", "raw"),
                                ("-f", "S16_LE"), ("-r", "24000"), ("-c", "1")):
                self.assertEqual(args[args.index(name)+1], value)
            self.assertIn("--period-time=20000", args)
            self.assertEqual(proc.opts["stderr"], subprocess.DEVNULL)
            self.assertNotIn("shell", proc.opts)
            self.assertTrue(proc.opts["close_fds"])
        self.assertIsNone(mic.read())
        self.children[0].stdout.input.append(bytes(BLOCK))
        self.assertEqual(mic.read(), bytes(BLOCK))
        out.write(bytes(BLOCK))
        self.now = 0.015
        self.assertEqual(out.position(), 0)
        self.now = 0.030
        self.assertEqual(out.position(), 240)
        self.now = 0.4
        self.assertEqual(out.position(), 480)
        out.write(bytes(BLOCK))
        self.assertEqual(out.position(), 480)
        self.now = 0.43
        self.assertEqual(out.position(), 720)
        self.children[0].stuck = True
        mic.close()
        mic.close()
        out.close()
        self.assertTrue(self.children[0].killed)
        self.assertTrue(all(p.terminated and p.stdout.closed for p in self.children))

    def test_nonblocking_short_reads_are_reframed_and_never_reused(self):
        packets = []
        def send(action, data, done, failed):
            if action == "pcm":
                import base64
                packets.append(base64.b64decode(data["pcm"]))
            done({"ok": True})
        audio = NativeAudio(send, backend=self.backend)
        audio.start()
        raw = bytes(range(256)) * 30
        self.children[0].stdout.input.extend(raw[i:i+751] for i in range(0, len(raw), 751))
        audio.poll()
        self.assertEqual(packets, [raw])
        self.children[0].stdout.input.append(b"stale")
        audio.pause(True)
        self.assertTrue(self.children[0].terminated)
        audio.pause(False)
        self.children[1].stdout.input.extend([bytes(BLOCK)]*8)
        audio.poll()
        self.assertEqual(packets[1], bytes(7680))
        audio.close()

    def test_nonblocking_write_retry_and_usb_failure(self):
        out = self.backend.open_output()
        pipe = self.children[0]
        with patch.object(pipe.stdin, "write", side_effect=BlockingIOError):
            self.assertFalse(out.write(bytes(BLOCK)))
        with patch.object(pipe.stdin, "write", return_value=4), self.assertRaises(AudioError):
            out.write(bytes(BLOCK))
        self.assertEqual(out.written, 0)
        pipe.code = 1
        with self.assertRaises(AudioError):
            out.position()
        out.close()
        self.assertTrue(pipe.stdin.closed)
        self.backend.nonblocking = lambda *_: (_ for _ in ()).throw(OSError())
        with self.assertRaises(OSError):
            self.backend.open_input()
        self.assertTrue(self.children[-1].stdout.closed)


class FakeWin:
    """Check actual ctypes pointer layout without loading a device library."""
    def __init__(self, accepted=(24000, 1)):
        self.accepted = accepted
        self.count = 1
        self.events = []
        self.queued = {"In": deque(), "Out": deque()}
        self.registered = {"In": {}, "Out": {}}
        self.requested = []
        self.position = (win.TIME_SAMPLES, 0)
        self.errors = {}
        self.busy_once = False

    def __getattr__(self, key):
        prefix, action = re.fullmatch(r"wave(In|Out)(\w+)", key).groups()
        return lambda *args: self.call(prefix, action, args)

    def call(self, prefix, action, args):
        self.events.append((prefix, action))
        table = self.registered[prefix]
        queue = self.queued[prefix]
        if self.errors.get(action):
            return self.errors[action]
        if action == "GetNumDevs":
            return self.count
        if action == "Open":
            ptr, mapper, fmt_ptr, cb, user, flags = args
            assert (mapper, cb, user, flags) == (win.MAPPER, 0, 0, 0)
            fmt = ct.cast(fmt_ptr, ct.POINTER(win.Format)).contents
            assert fmt.nBlockAlign == 2 * fmt.nChannels and fmt.wBitsPerSample == 16
            assert fmt.nAvgBytesPerSec == fmt.nBlockAlign * fmt.nSamplesPerSec
            self.requested.append((fmt.nSamplesPerSec, fmt.nChannels))
            if self.requested[-1] != self.accepted:
                return win.BAD_FORMAT
            ct.cast(ptr, ct.POINTER(win.HANDLE)).contents.value = 21 if prefix == "In" else 22
        elif action in ("PrepareHeader", "UnprepareHeader", "AddBuffer", "Write"):
            header = ct.cast(args[1], ct.POINTER(win.Header)).contents
            addr = ct.addressof(header)
            assert args[2] == ct.sizeof(win.Header)
            assert header.dwBufferLength == 2 * self.accepted[0] // 50 * self.accepted[1]
            if action == "PrepareHeader":
                assert addr not in table
                table[addr] = header
                header.dwFlags = 2
            elif action == "UnprepareHeader":
                if self.busy_once:
                    self.busy_once = False
                    return 33
                assert addr in table and not any(ct.addressof(h) == addr for h in queue)
                header.dwFlags = 0
                del table[addr]
            else:
                assert addr in table and header.dwFlags & 2 and not header.dwFlags & win.DONE
                queue.append(header)
        elif action == "Reset":
            while queue:
                queue.popleft().dwFlags |= win.DONE
        elif action == "Close":
            assert not table and not queue
        elif action == "GetPosition":
            stamp = ct.cast(args[1], ct.POINTER(win.WaveTime)).contents
            assert stamp.wType == win.TIME_SAMPLES
            stamp.wType, stamp.value = self.position
        elif action != "Start":
            raise AssertionError("unexpected WinMM call")
        return 0

    def deliver(self, data):
        head = self.queued["In"].popleft()
        assert len(data) <= head.dwBufferLength
        ct.memmove(head.lpData, data, len(data))
        head.dwBytesRecorded = len(data)
        head.dwFlags |= win.DONE

    def complete(self):
        head = self.queued["Out"].popleft()
        head.dwFlags |= win.DONE


class WinTests(unittest.TestCase):
    def setUp(self):
        no_load = patch.object(win, "_load", side_effect=AssertionError("unexpected native device access"))
        no_load.start()
        self.addCleanup(no_load.stop)
        self.api = FakeWin()
        self.backend = win.WinBackend(api=self.api)

    def test_abi_and_lazy_loading(self):
        self.assertEqual(ct.sizeof(win.Format), 18)
        self.assertEqual(ct.sizeof(win.WaveTime), 12)
        self.assertEqual(ct.sizeof(win.Header), 48 if ct.sizeof(ct.c_void_p) == 8 else 32)
        inactive = win.WinBackend()
        self.assertIsNone(inactive._api)
        self.assertEqual(self.api.events, [])

    def test_capture_ring_recycles_fresh_buffers_only_and_reset_unprepares(self):
        mic = self.backend.open_input()
        self.assertIsNone(mic.read())
        self.assertEqual(len(self.api.queued["In"]), 8)
        for i in range(20):
            block = bytes([i, i+1])*FRAMES
            self.api.deliver(block)
            self.assertEqual(mic.read(), block)
            self.assertIsNone(mic.read())
        self.api.deliver(b"\x02\x01")
        with self.assertRaises(AudioError):
            mic.read()
        self.api.busy_once = True
        mic.close()
        mic.close()
        self.assertTrue(mic.closed)
        self.assertFalse(self.api.registered["In"] or self.api.queued["In"])
        self.assertEqual(self.api.events[-1], ("In", "Close"))
        self.assertFalse(win._retained)

    def test_resume_opens_fresh_winmm_capture_and_drops_old_header(self):
        sent = []
        def call(name, payload, done, failed):
            if name == "pcm":
                sent.append(payload)
            done({"ok": True})
        engine = NativeAudio(call, backend=self.backend)
        engine.start()
        self.api.deliver(b"\x02\x01"*FRAMES)
        engine.pause(True)
        self.assertFalse(self.api.queued["In"])
        engine.pause(False)
        for _ in range(8):
            self.api.deliver(bytes(BLOCK))
        engine.poll()
        import base64
        self.assertEqual(base64.b64decode(sent[0]["pcm"]), bytes(7680))
        engine.close()
        self.assertEqual(self.api.events.count(("In", "Close")), 2)

    def test_48k_stereo_driver_fallback_and_input_downmix(self):
        self.api.accepted = (48000, 2)
        mic = self.backend.open_input()
        self.assertEqual((mic.rate, mic.channels), self.api.accepted)
        self.api.deliver(pcm16([2400, 1200]*960))
        self.assertEqual(mic.read(), pcm16([1800]*480))
        mic.close()
        self.assertEqual(self.api.requested[:2], [(24000, 1), (48000, 1)])

    def test_getposition_uses_actual_unit_and_never_exceeds_written_frames(self):
        self.api.accepted = (48000, 2)
        speaker = self.backend.open_output()
        speaker.write(pcm16([4300] * FRAMES))
        block = self.api.queued["Out"][0]
        self.assertEqual(ct.string_at(block.lpData, block.dwBufferLength), pcm16([4300]*1920))
        self.api.position = (win.TIME_SAMPLES, 120)
        self.assertEqual(speaker.position(), 60)
        self.api.position = (win.TIME_BYTES, 960)
        self.assertEqual(speaker.position(), 120)
        self.api.position = (win.TIME_MS, 10)
        self.assertEqual(speaker.position(), 240)
        self.api.position = (win.TIME_MS, 6)
        self.assertEqual(speaker.position(), 240)
        self.api.position = (win.TIME_MS, 200)
        self.assertEqual(speaker.position(), FRAMES)
        self.api.complete()
        self.assertEqual(speaker.position(), FRAMES)
        speaker.close()
        self.assertFalse(self.api.registered["Out"])

    def test_playhead_and_speaker_cleanup_when_position_query_unavailable(self):
        engine = NativeAudio(lambda *args: None, backend=self.backend)
        engine.play(b"\xea\x03"*RATE)
        engine.poll()
        self.assertEqual(len(self.api.queued["Out"]), 3)
        self.api.complete()
        self.api.errors["GetPosition"] = 8
        self.assertEqual(engine.interrupt(), 20)
        self.assertFalse(self.api.queued["Out"] or self.api.registered["Out"])
        self.assertLess(self.api.events.index(("Out", "Reset")), self.api.events.index(("Out", "Close")))

    def test_missing_devices_and_fallback_only_on_bad_format(self):
        self.api.count = 0
        with self.assertRaises(AudioError):
            self.backend.open_input()
        with self.assertRaises(AudioError):
            self.backend.open_output()
        self.assertNotIn(("In", "Open"), self.api.events)
        self.api.count = 1
        self.api.errors["Open"] = 5
        with self.assertRaises(AudioError):
            self.backend.open_input()
        self.assertEqual(self.api.events.count(("In", "Open")), 1)

    def test_failed_capture_or_output_is_released(self):
        for action in ("AddBuffer", "Start", "PrepareHeader"):
            self.api.errors = {action: 7}
            with self.assertRaises(AudioError):
                self.backend.open_input()
            self.assertFalse(self.api.registered["In"])
        self.api.errors = {"Write": 9}
        failed = []
        engine = NativeAudio(lambda *args: None, failed.append, backend=self.backend)
        engine.play(bytes(BLOCK))
        engine.poll()
        self.assertTrue(failed)
        self.assertFalse(self.api.registered["Out"])
        self.assertFalse(engine.playing)
        self.assertFalse(win._retained)

    def test_driver_keeps_header_until_unlock_or_next_retry(self):
        mic = self.backend.open_input()
        self.api.errors["UnprepareHeader"] = 33
        try:
            with self.assertRaises(AudioError):
                mic.close()
            self.assertIn(mic, win._retained)
            self.assertEqual(len(mic.pending), 8)
            self.assertFalse(self.api.queued["In"])
            with self.assertRaises(AudioError):
                self.backend.open_input()
            self.assertEqual(self.api.events.count(("In", "Open")), 1)
        finally:
            self.api.errors.clear()
            self.backend.probe_input()
        self.assertFalse(win._retained)
        self.assertFalse(self.api.registered["In"])
        self.assertFalse(mic.handle)

    def test_old_position_units_and_full_queue_do_not_overreport(self):
        output = self.backend.open_output()
        for _ in range(6):
            self.assertTrue(output.write(bytes(BLOCK)))
        self.assertFalse(output.write(bytes(BLOCK)))
        self.api.position = (8, 9000)  # unsupported SMPTE time
        self.assertEqual(output.position(), 0)
        self.api.complete()
        self.assertEqual(output.position(), FRAMES)
        self.assertTrue(output.write(bytes(BLOCK)))
        output.close()
        self.assertFalse(self.api.registered["Out"] or self.api.queued["Out"])
