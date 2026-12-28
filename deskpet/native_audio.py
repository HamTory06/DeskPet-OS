"""Native kiosk speech. Call all public methods (including poll) on the GUI thread.

No input/output device is opened by importing or constructing this class. A
capture session starts only after explicit UI consent and voice_start success.
"""
from __future__ import annotations

import base64
import math
import sys
import time
from collections import deque

from .native_audio_devices import (
    BLOCK, FRAMES, RATE, AlsaBackend, AudioError, MockBackend, amplitude, pcm16, samples,
)

__all__ = ["AudioError", "MockBackend", "NativeAudio"]
PACKET = 8 * BLOCK  # 160 ms, 3,840 samples, 7,680 bytes
MAX_AUDIO = RATE * 2 * 70
MAX_DELTA = RATE * 2 * 30
LOOKAHEAD = FRAMES * 3


def _device(name, clock=None):
    if name == "mock":
        return MockBackend(clock=clock or time.monotonic)
    if name != "auto":
        raise AudioError("오디오 장치 선택을 확인하세요.")
    if sys.platform == "win32":
        from .native_audio_win import WinBackend
        return WinBackend()
    if sys.platform == "linux":
        return AlsaBackend()
    raise AudioError("이 시스템에는 네이티브 오디오 드라이버가 없어요.")


def _chime():
    # Short, non-musical alert with soft edges. No global mixer changes.
    count = RATE // 5
    return pcm16(round(6900 * math.sin(2*math.pi*780*t/RATE)
                       * min(1, t/240) * min(1, (count-1-t)/1440)) for t in range(count))


class NativeAudio:
    def __init__(self, call, on_failure=None, on_playback=None, *, device="auto",
                 backend=None, clock=None):
        self.call = call
        self.on_failure = on_failure or (lambda message: None)
        self.on_playback = on_playback or (lambda playing: None)
        self.backend = _device(device, clock) if backend is None else backend
        self.clock = clock or getattr(self.backend, "clock", time.monotonic)
        self._closed = False
        self._active = self._preparing = self._paused = False
        self._session = self._epoch = self._sequence = 0
        self._source = self._sink = None
        self._partial = bytearray()
        self._ready = deque()
        self._inflight = None
        self._sent_time = self._startup = self._last_poll = self._last_input = 0.0
        self._input_level = self._output_level = 0.0
        self._volume = 28
        self._speech = bytearray()
        self._tone = bytearray()
        self._blocks = deque()
        self._playing = False
        self._submitted = self._heard = self._part_heard = 0
        self._cursor = 0
        self._last_progress = self._last_append = self._last_payload = 0.0

    @property
    def active(self):
        return self._active

    @property
    def preparing(self):
        return self._preparing

    @property
    def capturing(self):
        return self._source is not None

    @property
    def paused(self):
        return self._paused

    @property
    def playing(self):
        return self._playing

    def amplitude(self, input=False):
        return self._input_level if input else self._output_level

    def set_volume(self, percent):
        if type(percent) not in (int, float) or not math.isfinite(percent):
            raise AudioError("음량을 확인하세요.")
        self._volume = max(0, min(100, int(percent)))
        if not self._volume:
            self._stop_output(reset=False)

    def _playing_changed(self, value):
        if self._playing != value:
            self._playing = value
            self.on_playback(value)

    def _fail(self, message):
        self._active = self._preparing = False
        self._session += 1
        try:
            self._drop_capture()
        except Exception:
            message = "마이크를 닫지 못했어요. USB 오디오 연결을 확인하세요."
        try:
            self._stop_output(reset=True)
        except Exception:
            message = "오디오 장치를 해제하지 못했어요. USB 연결을 확인하세요."
        if not self._closed:
            self.on_failure(message)

    def start(self):
        if self._closed or self._active:
            return
        self._session += 1
        session = self._session
        self._active = self._preparing = True
        self._startup = self.clock()

        def ready(result):
            if session != self._session or self._closed:
                if not self.active and not self._closed:
                    # The UI's stop may have crossed an outstanding start.
                    self.call("voice_stop", {})
                return
            if not self._preparing:
                return
            if not isinstance(result, dict) or result.get("ok") is not True:
                failed("")
                return
            self._preparing = False
            if not self.paused:
                self._open_capture()

        def failed(_reason):
            if session == self._session and self._preparing:
                self._fail("음성 대화를 시작할 수 없어요. 연결과 권한을 확인하세요.")

        try:
            probe = getattr(self.backend, "probe_input", None)
            if probe:
                probe()
            self.call("voice_start", {}, ready, failed)
        except AudioError as exc:
            self._fail(str(exc))
        except Exception:
            self._fail("마이크를 찾을 수 없어요. 장치 연결을 확인하세요.")

    def _open_capture(self):
        try:
            self._source = self.backend.open_input()
            self._last_poll = self._last_input = self.clock()
        except AudioError as exc:
            self._fail(str(exc))
        except Exception:
            self._fail("마이크를 열 수 없어요. 권한과 장치 연결을 확인하세요.")

    def _drop_capture(self):
        self._epoch += 1
        self._partial.clear()
        self._ready.clear()
        self._inflight = None
        self._input_level = 0.0
        source, self._source = self._source, None
        if source is not None:
            source.close()

    def pause(self, value):
        """While a tool or a person is deciding, do not keep a device open."""
        if self._closed or self.paused == bool(value):
            return
        self._paused = bool(value)
        if self.paused:
            try:
                self._drop_capture()
            except Exception:
                self._fail("마이크를 닫지 못했어요. USB 연결을 확인하세요.")
        elif self.active and not self.preparing:
            self._open_capture()

    def close_mic(self):
        self._session += 1
        self._active = self._preparing = False
        try:
            self._drop_capture()
        except Exception:
            self._fail("마이크를 닫지 못했어요. USB 연결을 확인하세요.")

    def _send_pcm(self):
        if not self._ready or self._inflight is not None or not self.capturing or self.paused:
            return
        self._sequence += 1
        token = (self._session, self._epoch, self._sequence)
        self._inflight = token
        self._sent_time = self.clock()
        encoded = base64.b64encode(self._ready.popleft()).decode("ascii")

        def sent(result):
            if self._inflight != token:
                return
            if not isinstance(result, dict) or result.get("ok") is not True:
                failed("")
                return
            self._inflight = None

        def failed(_reason):
            if self._inflight == token:
                self._fail("음성 전송이 끊겨 마이크를 껐어요.")

        self.call("pcm", {"pcm": encoded}, sent, failed)

    def _read(self, now):
        if now - self._last_poll > 0.32 or (self._inflight and now - self._sent_time > 1.0):
            raise AudioError("음성 처리가 지연돼 마이크를 껐어요.")
        self._last_poll = now
        for _ in range(16):
            data = self._source.read()
            if data is None:
                break
            if not isinstance(data, bytes) or not 0 < len(data) <= BLOCK:
                raise AudioError("마이크 신호를 읽을 수 없어요.")
            self._last_input = now
            self._partial.extend(data)
            if len(self._partial) >= BLOCK:
                end = len(self._partial) & ~1
                self._input_level = amplitude(self._partial[end-BLOCK:end], 9)
            if len(self._partial) >= PACKET:
                if len(self._ready) >= 4:
                    raise AudioError("음성 전송이 지연돼 마이크를 껐어요.")
                self._ready.append(bytes(self._partial[:PACKET]))
                del self._partial[:PACKET]
        if now - self._last_input > 1.5:
            raise AudioError("마이크에서 오디오가 들어오지 않아요.")
        self._send_pcm()

    def play(self, pcm):
        if self._closed or not self._volume:
            return
        if isinstance(pcm, str):
            if len(pcm) > MAX_DELTA * 4 // 3:
                raise AudioError("음성 데이터가 너무 길어요.")
            try:
                pcm = base64.b64decode(pcm, validate=True)
            except ValueError:
                raise AudioError("음성 응답 형식을 확인하세요.") from None
        if not isinstance(pcm, bytes) or len(pcm) % 2 or not 0 < len(pcm) <= MAX_DELTA:
            raise AudioError("음성 응답을 재생할 수 없어요.")
        if len(self._speech) + len(pcm) > MAX_AUDIO:
            self.interrupt()
            raise AudioError("음성 재생이 지연되어 멈췄어요.")
        self._speech.extend(pcm)
        self._last_append = self.clock()
        self._playing_changed(True)

    def start_turn(self):
        self.interrupt()

    def alert(self):
        if not self._closed and self._volume:
            self._tone[:] = _chime()

    def _position(self):
        if self._sink is None:
            return
        cursor = max(self._cursor, min(self._submitted, int(self._sink.position())))
        if cursor > self._cursor:
            self._last_progress = self.clock()
        self._cursor = cursor
        self._part_heard = 0
        self._output_level = 0.0
        while self._blocks and cursor >= self._blocks[0][0] + FRAMES:
            self._heard += self._blocks.popleft()[1]
        if self._blocks:
            start, size, level = self._blocks[0]
            self._part_heard = min(size, max(0, cursor-start))
            if start <= cursor < start + size:
                self._output_level = level

    def _write(self, now):
        if self._sink is None:
            if not (self._speech or self._tone):
                return
            self._sink = self.backend.open_output()
            self._last_progress = self.clock()
        self._position()
        if now - self._last_progress > 1.5:
            raise AudioError("스피커가 응답하지 않아요.")
        while self._submitted - self._cursor <= LOOKAHEAD - FRAMES:
            # Coalesce a partial final packet briefly to avoid repeated padding.
            if 0 < len(self._speech) < BLOCK and now - self._last_append < 0.025:
                break
            n, t = min(BLOCK, len(self._speech)), min(BLOCK, len(self._tone))
            if not n and not t and now - self._last_payload > 0.10:
                break
            gain = self._volume * 0.008
            raw = self._speech[:n].ljust(BLOCK, b"\0")
            speech = samples(raw)
            tone = samples(self._tone[:t].ljust(BLOCK, b"\0"))
            # Reserve headroom. The application never modifies an OS mixer.
            outgoing = pcm16(round((a+b)*gain) for a, b in zip(speech, tone))
            if not self._sink.write(outgoing):
                break
            if n or t:
                self._last_payload = now
            del self._speech[:n]
            del self._tone[:t]
            level = amplitude(raw, 13*gain) if n else 0.0
            self._blocks.append((self._submitted, n//2, level))
            self._submitted += FRAMES
        if not self._speech and not any(n for _, n, _ in self._blocks):
            self._playing_changed(False)
        if not self._blocks and not self._speech and not self._tone:
            self._close_sink()

    def _close_sink(self):
        sink, self._sink = self._sink, None
        self._blocks.clear()
        self._cursor = self._submitted = self._part_heard = 0
        self._output_level = 0.0
        if sink is not None:
            sink.close()

    def _stop_output(self, *, reset):
        try:
            self._position()
        except Exception:
            pass
        played = self._heard + self._part_heard
        self._heard = 0 if reset else played
        self._speech.clear()
        self._tone.clear()
        try:
            self._close_sink()
        finally:
            self._playing_changed(False)
        return played * 1000 // RATE

    def interrupt(self):
        try:
            return self._stop_output(reset=True)
        except Exception:
            self._fail("스피커 재생을 멈출 수 없어요. 연결을 확인하세요.")
            return 0

    def poll(self):
        """Call every 15–20 ms from the GUI event loop."""
        if self._closed:
            return
        try:
            now = self.clock()
            if self.preparing and now - self._startup > 15:
                raise AudioError("음성 연결에 시간이 오래 걸려 중단했어요.")
            if self.capturing and not self.paused:
                self._read(now)
            self._write(now)
        except AudioError as exc:
            self._fail(str(exc))
        except Exception:
            self._fail("오디오 연결이 끊겼어요. 마이크와 스피커를 확인하세요.")

    def close(self):
        if not self._closed:
            self._closed = True
            self.close_mic()
            self.interrupt()
