"""Nonblocking PCM endpoints. Import and construction never open hardware."""
from __future__ import annotations

import math
import os
import re
import subprocess
import sys
import time
from array import array
from pathlib import Path

RATE = 24_000
FRAMES = RATE // 50            # 20 ms
BLOCK = FRAMES * 2             # PCM16 mono


class AudioError(Exception):
    """Only locally generated descriptions may be displayed in the kiosk."""


def samples(pcm):
    out = array("h")
    out.frombytes(pcm)
    if sys.byteorder != "little":
        out.byteswap()
    return out


def pcm16(values):
    out = array("h", values)
    if sys.byteorder != "little":
        out.byteswap()
    return out.tobytes()


def amplitude(pcm, gain):
    if not pcm:
        return 0.0
    values = samples(pcm)
    return min(1.0, gain * math.sqrt(sum(x*x for x in values) / len(values)) / 32768)


def convert_block(pcm, from_rate, from_channels, to_rate, to_channels):
    """Convert exactly 20 ms. Integer frame counts avoid cumulative clock drift."""
    if (from_rate not in (16000, 24000, 44100, 48000) or to_rate not in (16000, 24000, 44100, 48000)
            or from_channels not in (1, 2) or to_channels not in (1, 2)
            or len(pcm) != from_rate // 50 * from_channels * 2):
        raise AudioError("음성 장치의 오디오 형식을 확인하세요.")
    if from_rate == to_rate and from_channels == to_channels:
        return pcm
    src = samples(pcm)
    if from_channels == 2:
        src = [(left + right) // 2 for left, right in zip(src[::2], src[1::2])]
    count = to_rate // 50
    if from_rate > to_rate:
        # Area-weighted downsampling over the exact input sample intervals.
        out = []
        pos = acc = 0
        for value in src:
            left = to_rate
            while left:
                take = min(left, from_rate - pos)
                acc += value * take
                left -= take
                pos += take
                if pos == from_rate:
                    out.append(round(acc / from_rate))
                    pos = acc = 0
    elif from_rate < to_rate:
        out = []
        for index in range(count):
            i, fraction = divmod(index * from_rate, to_rate)
            other = src[min(i + 1, len(src)-1)]
            out.append(round((src[i] * (to_rate - fraction) + other * fraction) / to_rate))
    else:
        out = src
    return pcm16(out if to_channels == 1 else (value for value in out for _ in (0, 1)))


def respeaker_device(asound=Path("/proc/asound")):
    """Require a unique reSpeaker Lite card. No default or HDMI fallback."""
    try:
        cards = (asound / "cards").read_text(encoding="utf-8", errors="replace")
    except OSError:
        raise AudioError("reSpeaker Lite USB 오디오를 찾지 못했어요.") from None
    options = []
    pattern = (r"(?m)^[ \t]*(\d+)[ \t]+\[([A-Za-z0-9_-]+)[ \t]*\][ \t]*:[ \t]*([^\n]+)"
               r"(?:\n(?![ \t]*\d+[ \t]+\[)[ \t]+[^\n]*)?")
    for match in re.finditer(pattern, cards):
        number, name, description = match.groups()
        ident = f"{name} {description} {match[0]}"
        try:
            usb = (asound / ("card" + number) / "usbid").read_text(encoding="ascii").strip().lower()
        except (OSError, UnicodeError):
            usb = ""
        named = re.search(r"re[\s_-]*speaker[\s_-]*lite\b", ident, re.I)
        known = usb == "2886:0019" and re.search(r"respeaker|seeed|xmos", ident, re.I)
        if named or known:
            options.append(f"plughw:CARD={name},DEV=0")
    if len(options) != 1:
        raise AudioError("reSpeaker Lite USB 오디오 한 대를 연결해 주세요.")
    return options[0]


class ClockOutput:
    """Bound elapsed playback to submitted frames, including real write gaps."""

    def __init__(self, clock, delay=0.0):
        self.clock = clock
        self.delay = delay
        self.written = 0
        self.closed = False
        self._base = 0
        self._start = 0.0

    def _submitted(self):
        now = self.clock()
        if self.written == 0 or now > self._start + (self.written-self._base)/RATE:
            self._base = self.written
            self._start = now + self.delay
        self.written += FRAMES

    def position(self):
        offset = max(0, int((self.clock()-self._start)*RATE + 1e-6))
        return min(self.written, self._base + offset)


class _Pipe:
    def __init__(self, card, capture, create, nonblocking):
        program = "/usr/bin/arecord" if capture else "/usr/bin/aplay"
        args = [program, "-q", "-D", card, "-t", "raw", "-f", "S16_LE", "-r", str(RATE),
                "-c", "1", "--period-time=20000", "--buffer-time=80000"]
        if not capture:
            args.append("--start-delay=20000")
        self.closed = False
        self.process = create(args, bufsize=0, close_fds=True, stderr=subprocess.DEVNULL,
                              stdin=subprocess.DEVNULL if capture else subprocess.PIPE,
                              stdout=subprocess.PIPE if capture else subprocess.DEVNULL)
        self.stream = self.process.stdout if capture else self.process.stdin
        try:
            nonblocking(self.stream.fileno(), False)
        except Exception:
            self.close()
            raise

    def check(self):
        if self.closed or self.process.poll() is not None:
            raise AudioError("USB 오디오 장치가 응답하지 않아요. 연결을 확인해 주세요.")

    def close(self):
        if self.closed:
            return
        self.closed = True
        try:
            if self.process.poll() is None:
                try:
                    self.process.terminate()
                    self.process.wait(timeout=0.10)
                except subprocess.TimeoutExpired:
                    self.process.kill()
                    self.process.wait(timeout=0.25)
                except ProcessLookupError:
                    self.process.wait(timeout=0.10)
        finally:
            self.stream.close()


class _AlsaInput:
    def __init__(self, pipe):
        self.pipe = pipe

    def read(self):
        self.pipe.check()
        try:
            data = self.pipe.stream.read(BLOCK)
        except BlockingIOError:
            return None
        if data == b"":
            raise AudioError("마이크 연결이 끊겼어요.")
        return data

    def close(self):
        self.pipe.close()


class _AlsaOutput(ClockOutput):
    def __init__(self, clock, pipe):
        super().__init__(clock, delay=0.020)
        self.pipe = pipe

    def position(self):
        self.pipe.check()
        return super().position()

    def write(self, pcm):
        self.pipe.check()
        try:
            written = self.pipe.stream.write(pcm)
        except BlockingIOError:
            return False
        if written is None:
            return False
        if written != BLOCK:
            raise AudioError("스피커 전송이 끊겼어요.")
        self._submitted()
        return True

    def close(self):
        self.closed = True
        self.pipe.close()


class AlsaBackend:
    def __init__(self, *, asound=Path("/proc/asound"), clock=time.monotonic,
                 create=subprocess.Popen, nonblocking=None):
        self.asound = asound
        self.clock = clock
        self.create = create
        # Windows Python 3.11 doesn't expose os.set_blocking. Keep this
        # Linux-only dependency out of module import on the simulator.
        self.nonblocking = nonblocking or getattr(os, "set_blocking", None)

    def probe_input(self):
        return respeaker_device(self.asound)

    def _pipe(self, capture):
        if self.nonblocking is None:
            raise AudioError("이 시스템에서는 ALSA를 사용할 수 없어요.")
        return _Pipe(respeaker_device(self.asound), capture, self.create, self.nonblocking)

    def open_input(self):
        return _AlsaInput(self._pipe(True))

    def open_output(self):
        return _AlsaOutput(self.clock, self._pipe(False))


class _MockInput:
    def __init__(self, clock, signal):
        self.clock = clock
        self.signal = signal
        self.opened = clock()
        self.frames = 0
        self.closed = False

    def read(self):
        if self.closed:
            raise AudioError("모의 입력 장치가 닫혔어요.")
        if (self.clock()-self.opened)*RATE + 1e-6 < self.frames + FRAMES:
            return None
        result = self.signal(self.frames, FRAMES)
        self.frames += FRAMES
        return result

    def close(self):
        self.closed = True


class _MockOutput(ClockOutput):
    def __init__(self, clock, retain):
        super().__init__(clock)
        self.chunks = [] if retain else None

    def write(self, pcm):
        if self.closed or len(pcm) != BLOCK:
            raise AudioError("모의 출력이 중단됐어요.")
        if self.chunks is not None:
            self.chunks.append(pcm)
        self._submitted()
        return True

    def close(self):
        self.closed = True


class MockBackend:
    """Fileless, silent test double. Only explicit selection can enable it."""

    def __init__(self, *, clock=time.monotonic, signal=None, retain=False):
        self.clock = clock
        self.signal = signal or (lambda frame, n: bytes(2*n))
        self.retain = retain
        self.inputs = []
        self.outputs = []

    def probe_input(self):
        return "mock"

    def open_input(self):
        self.inputs.append(_MockInput(self.clock, self.signal))
        return self.inputs[-1]

    def open_output(self):
        self.outputs.append(_MockOutput(self.clock, self.retain))
        return self.outputs[-1]
