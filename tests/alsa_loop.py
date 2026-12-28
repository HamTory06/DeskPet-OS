"""Offline Linux check: NativeAudio + real arecord/aplay, no physical sound card.

Run python3 -B tests/alsa_loop.py from the source package or the ARM test guest.
The only PCM in each child's private configuration uses ALSA file + null.
No system ALSA configuration, user audio, mixer, external service or Qt is needed.
"""
from __future__ import annotations

import base64
import contextlib
import json
import os
from pathlib import Path
import platform
import struct
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from deskpet.native_audio import NativeAudio, PACKET
from deskpet.native_audio_devices import AlsaBackend, BLOCK, FRAMES, RATE


def check(ok, message):
    if not ok:
        raise AssertionError(message)


def block(number, scale=25):
    """Non-speech PCM whose samples identify the block and are divisible by five."""
    return struct.pack("<480h", *(
        (((i * 71 + number * 37) % 201) - 100) * scale for i in range(480)
    ))


# Intentionally do not load /usr/share/alsa/alsa.conf or ~/.asoundrc.
# This replaces the plughw definition with an isolated file PCM.
CONFIG = """pcm.plughw {
 @args [ CARD DEV ]
 @args.CARD { type string }
 @args.DEV { type integer }
 type file
 slave.pcm { type null }
 format "raw"
"""


class Loop:
    def __init__(self, directory, bin_dir, cleanup):
        self.dir = directory
        self.bin = bin_dir
        self.cleanup = cleanup
        self.children = []
        self.sinks = []
        self.capture = None
        self.fd = None
        self.captures = 0
        self.packets = []
        self.gates = []
        self.sent = bytearray()
        self.index = self.received = 0
        self.errors, self.transitions = [], []
        self.next_input = 0
        (directory / "cards").write_text(" 2 [Fixture]: USB-Audio - reSpeaker Lite\n")
        backend = AlsaBackend(asound=directory, create=self.child)
        self.audio = NativeAudio(self.request, self.errors.append,
                                 self.transitions.append, backend=backend)
        cleanup.callback(self.audio.close)

    def child(self, args, **opts):
        name = Path(args[0]).name
        check(args[0] in ("/usr/bin/arecord", "/usr/bin/aplay"), "unexpected program")
        for key, value in (("-D", "plughw:CARD=Fixture,DEV=0"), ("-t", "raw"),
                           ("-c", "1"), ("-f", "S16_LE"), ("-r", "24000")):
            check(args[args.index(key)+1] == value, "unexpected format " + key)
        for value in ("--period-time=20000", "--buffer-time=80000"):
            check(value in args, "unexpected period or buffer")
        capture = name == "arecord"
        cfg = self.dir / f"private-{len(self.children)}.conf"
        if capture:
            self.captures += 1
            path = self.dir / f"input-{self.captures}"
            os.mkfifo(path, mode=0o600)
            self.fd = os.open(path, os.O_RDWR | os.O_NONBLOCK)
            self.cleanup.callback(os.close, self.fd)
            self.next_input = time.monotonic()
            self.sent.clear()
            self.received = 0
            config = f' file "/dev/null"\n infile "{path.name}"\n'
        else:
            check("--start-delay=20000" in args, "unexpected playback threshold")
            path = self.dir / f"output-{len(self.sinks)}.raw"
            self.sinks.append(path)
            config = f' file "{path.name}"\n'
        cfg.write_text(CONFIG + config + "}\n")
        env = {"LC_ALL": "C", "ALSA_CONFIG_PATH": str(cfg), "HOME": str(self.dir)}
        if self.bin != Path("/usr/bin") and "LD_LIBRARY_PATH" in os.environ:
            env["LD_LIBRARY_PATH"] = os.environ["LD_LIBRARY_PATH"]
        proc = subprocess.Popen(args, executable=self.bin / name, cwd=self.dir, env=env, **opts)
        self.children.append(proc)
        if capture:
            self.capture = proc
        return proc

    def request(self, op, data, done, failed):
        if op == "voice_start":
            self.gates.append(done)
            return
        check(op == "pcm", "unexpected request")
        packet = base64.b64decode(data["pcm"], validate=True)
        check(len(packet) == 7680, "wrong packet size")
        check(packet == self.sent[self.received:self.received+PACKET], "capture changed or mixed epochs")
        self.received += PACKET
        self.packets.append((self.captures, time.monotonic()))
        done({"ok": True})

    def step(self):
        now = time.monotonic()
        if self.audio.capturing and now >= self.next_input:
            data = block(self.index)
            check(os.write(self.fd, data) == BLOCK, "incomplete FIFO write")
            self.index += 1
            self.sent.extend(data)
            self.next_input = now + 0.020
        self.audio.poll()
        check(not self.errors, "audio failure: " + str(self.errors))
        time.sleep(.010)

    def until(self, condition, timeout=4.0):
        deadline = time.monotonic() + timeout
        while not condition():
            check(time.monotonic() < deadline, "PCM stream timed out")
            self.step()

    def start(self):
        count = len(self.children)
        self.audio.start()
        check(self.audio.preparing and not self.audio.capturing, "opened before voice_start ack")
        check(len(self.children) == count, "spawned before consent")
        self.gates.pop()({"ok": True})
        check(self.audio.capturing and self.capture.poll() is None, "capture failed to start")

    def run(self):
        check((RATE, FRAMES, BLOCK, PACKET) == (24000, 480, 960, 7680), "format contract changed")
        first = time.monotonic()
        self.start()
        self.until(lambda: len(self.packets) >= 3)
        # Stop with an incomplete packet. A new source must start from its own first byte.
        self.until(lambda: len(self.audio._partial) >= BLOCK)
        self.audio.pause(True)
        check(not self.audio.capturing and self.capture.poll() is not None, "capture alive after pause")
        held = len(self.packets)
        start = time.monotonic()
        self.until(lambda: time.monotonic() - start >= .34)
        check(len(self.packets) == held and not self.audio.capturing, "PCM leaked while waiting")
        self.audio.pause(False)
        self.until(lambda: len(self.packets) >= held + 2)
        check(self.captures == 2 and self.packets[-1][0] == 2, "capture not reopened")

        # Use the application volume only. At 25%, gain = .20 including headroom.
        self.audio.set_volume(25)
        data = b"".join(block(i) for i in range(75))
        expected = b"".join(block(i, 5) for i in range(75))
        before = len(self.packets)
        self.audio.play(data)
        self.until(lambda: self.sinks and self.sinks[0].exists() and
                   self.sinks[0].stat().st_size >= BLOCK * 12 and len(self.packets) > before)
        check(self.audio.playing and self.audio.capturing, "duplex failed")
        interrupted = self.audio.interrupt()
        check(0 < interrupted < 1500 and not self.audio.playing, "interrupt estimate outside turn")
        partial = self.sinks[0].read_bytes()
        check(BLOCK * 12 <= len(partial) < len(expected) and expected.startswith(partial),
              "wrong or incomplete interrupted PCM prefix")
        check(self.children[-1].poll() is not None, "aplay not released on interrupt")

        self.audio.close_mic()
        check(not self.audio.active and self.capture.poll() is not None, "mic not closed")
        self.audio.play(data[:16*BLOCK])
        self.until(lambda: len(self.sinks) == 2 and self.children[-1].poll() is not None)
        complete = self.sinks[-1].read_bytes()
        reference = expected[:16*BLOCK]
        check(complete.startswith(reference) and not any(complete[len(reference):]),
              "normal playback lost payload or appended non-silence")
        check(self.audio.interrupt() == 320, "padding counted as speech")
        check(self.transitions == [True, False, True, False], "playback callback mismatch")

        # Simulate a capture subprocess that disappears during a call.
        self.start()
        self.until(lambda: self.received >= PACKET)
        self.capture.kill()
        self.capture.wait(timeout=2)
        self.audio.poll()
        check(len(self.errors) == 1 and not self.audio.capturing and not self.audio.active,
              "lost input did not close the session")
        self.errors.clear()
        self.start()
        self.until(lambda: self.received >= PACKET)
        self.audio.close()
        check(all(p.poll() is not None for p in self.children), "orphan ALSA child")
        check(all((p.stdout or p.stdin).closed for p in self.children), "open ALSA pipe")
        check(not self.errors and not self.gates, "unexpected error or outstanding consent")
        return {
            "arch": platform.machine(), "platform": sys.platform, "pcm": "file+null",
            "packet_bytes": PACKET, "pcm_packets": len(self.packets), "hold_packets": 0,
            "capture_processes": self.captures, "playback_processes": len(self.sinks),
            "duplex": True, "interrupt_estimate_ms": interrupted,
            "interrupted_file_prefix_bytes": len(partial), "full_playback_ms": 320,
            "full_verified_bytes": len(reference), "lost_input_recovered": True,
            "open_children": 0, "open_pipes": 0,
            "elapsed_s": round(time.monotonic()-first, 3),
        }


def run_test(bin_dir=Path("/usr/bin")):
    check(sys.platform.startswith("linux"), "use a Linux guest with alsa-utils")
    for program in ("arecord", "aplay"):
        check((bin_dir / program).is_file(), f"missing {program}")
    with tempfile.TemporaryDirectory(prefix="momo-alsa-") as tmp, contextlib.ExitStack() as cleanup:
        test = Loop(Path(tmp).resolve(), bin_dir.resolve(), cleanup)
        try:
            return test.run()
        finally:
            test.audio.close()
            for proc in test.children:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait(timeout=2)


if __name__ == "__main__":
    print("ALSA_LOOP_OK", json.dumps(run_test(), sort_keys=True))
