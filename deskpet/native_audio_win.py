"""Small WinMM PCM adapter. CALLBACK_NULL polling avoids native callbacks into Python."""
from __future__ import annotations

import ctypes as ct
import sys
import time
from collections import deque

from .native_audio_devices import AudioError, BLOCK, FRAMES, RATE, convert_block

WORD, DWORD = ct.c_uint16, ct.c_uint32
HANDLE, PTR = ct.c_void_p, ct.c_size_t
MAPPER = 0xFFFFFFFF
BAD_FORMAT = 32
DONE = 1
TIME_MS, TIME_SAMPLES, TIME_BYTES = 1, 2, 4


class Format(ct.Structure):
    _layout_ = "ms"
    _pack_ = 1
    _fields_ = [
        ("wFormatTag", WORD), ("nChannels", WORD), ("nSamplesPerSec", DWORD),
        ("nAvgBytesPerSec", DWORD), ("nBlockAlign", WORD),
        ("wBitsPerSample", WORD), ("cbSize", WORD),
    ]


class Header(ct.Structure):
    _fields_ = [
        ("lpData", ct.c_void_p), ("dwBufferLength", DWORD), ("dwBytesRecorded", DWORD),
        ("dwUser", PTR), ("dwFlags", DWORD), ("dwLoops", DWORD),
        ("lpNext", ct.c_void_p), ("reserved", PTR),
    ]


class WaveTime(ct.Structure):
    # The union is 8 bytes, with ms, sample and cb sharing its first DWORD.
    _fields_ = [("wType", DWORD), ("value", DWORD), ("padding", DWORD)]


def _load():
    if sys.platform != "win32":
        raise AudioError("Windows 오디오 드라이버를 사용할 수 없어요.")
    api = ct.WinDLL("winmm.dll", winmode=0x800)  # LOAD_LIBRARY_SEARCH_SYSTEM32
    for direction in ("In", "Out"):
        for action, args in {
            "GetNumDevs": [],
            "Open": [ct.POINTER(HANDLE), DWORD, ct.POINTER(Format), PTR, PTR, DWORD],
            "Reset": [HANDLE], "Close": [HANDLE],
            "PrepareHeader": [HANDLE, ct.POINTER(Header), DWORD],
            "UnprepareHeader": [HANDLE, ct.POINTER(Header), DWORD],
            "AddBuffer" if direction == "In" else "Write": [HANDLE, ct.POINTER(Header), DWORD],
            **({"Start": [HANDLE]} if direction == "In" else
               {"GetPosition": [HANDLE, ct.POINTER(WaveTime), DWORD]}),
        }.items():
            fn = getattr(api, "wave" + direction + action)
            fn.argtypes, fn.restype = args, DWORD
    return api


def _require(code):
    if code:
        raise AudioError("Windows 오디오 장치가 응답하지 않아요. 연결과 권한을 확인하세요.")


class _Block:
    def __init__(self, size):
        self.data = ct.create_string_buffer(size)
        self.header = Header(lpData=ct.addressof(self.data), dwBufferLength=size)
        self.prepared = False

    @property
    def done(self):
        return bool(self.header.dwFlags & DONE)


# A broken driver may refuse to release a header even after Reset. Never let
# Python free memory still owned by that driver. Retry before a later open.
_retained = []


class _Device:
    def __init__(self, api, direction):
        self.api = api
        self.direction = direction
        self.handle = HANDLE()
        self.pending = deque()
        self.closed = False
        for rate, channels in ((RATE, 1), (48000, 1), (44100, 1), (48000, 2), (44100, 2), (16000, 1), (16000, 2)):
            fmt = Format(1, channels, rate, 2*rate*channels, 2*channels, 16, 0)
            error = self.fn("Open")(ct.byref(self.handle), MAPPER, ct.byref(fmt), 0, 0, 0)
            if error == BAD_FORMAT:
                continue
            _require(error)
            if not self.handle:
                raise AudioError("Windows 오디오를 열 수 없어요.")
            self.rate, self.channels = rate, channels
            self.size = 2 * rate // 50 * channels
            return
        raise AudioError("지원되는 PCM 형식으로 오디오 장치를 열 수 없어요.")

    def fn(self, action):
        return getattr(self.api, "wave" + self.direction + action)

    def _header(self, action, block):
        return self.fn(action)(self.handle, ct.byref(block.header), ct.sizeof(Header))

    def _new_block(self):
        block = _Block(self.size)
        _require(self._header("PrepareHeader", block))
        block.prepared = True
        self.pending.append(block)
        return block

    def _release(self, block):
        if block.prepared:
            _require(self._header("UnprepareHeader", block))
            block.prepared = False
            ct.memset(block.header.lpData, 0, self.size)

    def close(self):
        if not self.handle:
            return
        self.closed = True
        for attempt in range(3):
            self.fn("Reset")(self.handle)
            for block in self.pending:
                try:
                    self._release(block)
                except AudioError:
                    # Prepare/unprepare pairs must survive delayed driver teardown.
                    pass
            if not any(b.prepared for b in self.pending) and not self.fn("Close")(self.handle):
                self.handle = HANDLE()
                self.pending.clear()
                if self in _retained:
                    _retained.remove(self)
                return
            if attempt < 2:
                time.sleep(0.005)
        if self not in _retained:
            _retained.append(self)
        raise AudioError("Windows 오디오를 안전하게 닫지 못했어요. 장치를 확인하세요.")


class _Input(_Device):
    def __init__(self, api):
        super().__init__(api, "In")
        try:
            for _ in range(8):
                _require(self._header("AddBuffer", self._new_block()))
            _require(self.fn("Start")(self.handle))
        except Exception:
            self.close()
            raise

    def read(self):
        if self.closed:
            raise AudioError("닫힌 마이크에서 읽을 수 없어요.")
        block = self.pending[0]
        if not block.done:
            return None
        if block.header.dwBytesRecorded != self.size:
            raise AudioError("마이크 입력이 중단됐어요.")
        raw = ct.string_at(block.header.lpData, self.size)
        block.header.dwBytesRecorded = 0
        block.header.dwFlags &= ~DONE
        _require(self._header("AddBuffer", block))
        self.pending.rotate(-1)
        return convert_block(raw, self.rate, self.channels, RATE, 1)


class _Output(_Device):
    def __init__(self, api):
        super().__init__(api, "Out")
        self.written = self.finished = self.cursor = 0

    def _reap(self):
        if self.closed:
            raise AudioError("스피커가 이미 닫혔어요.")
        while self.pending and self.pending[0].done:
            self._release(self.pending[0])
            self.pending.popleft()
            self.finished += FRAMES

    def position(self):
        self._reap()
        stamp = WaveTime(wType=TIME_SAMPLES)
        frames = self.finished
        if not self.fn("GetPosition")(self.handle, ct.byref(stamp), ct.sizeof(stamp)):
            if stamp.wType == TIME_MS:
                frames = stamp.value * RATE // 1000
            elif stamp.wType == TIME_BYTES:
                frames = stamp.value // (2*self.channels) * RATE // self.rate
            elif stamp.wType == TIME_SAMPLES:
                frames = stamp.value * RATE // self.rate
        self.cursor = max(self.cursor, self.finished, min(self.written, frames))
        return self.cursor

    def write(self, pcm):
        self._reap()
        if len(self.pending) >= 6:
            return False
        if len(pcm) != BLOCK:
            raise AudioError("재생 블록 길이가 올바르지 않아요.")
        converted = convert_block(pcm, RATE, 1, self.rate, self.channels)
        block = self._new_block()
        ct.memmove(block.header.lpData, converted, self.size)
        _require(self._header("Write", block))
        self.written += FRAMES
        return True


class WinBackend:
    def __init__(self, *, api=None, clock=time.monotonic):
        self._api = api
        self.clock = clock

    def _driver(self):
        for busy in list(_retained):
            busy.close()
        if self._api is None:
            self._api = _load()
        return self._api

    def probe_input(self):
        if self._driver().waveInGetNumDevs() < 1:
            raise AudioError("Windows 마이크가 없어요. 장치 연결을 확인하세요.")

    def open_input(self):
        self.probe_input()
        return _Input(self._driver())

    def open_output(self):
        if self._driver().waveOutGetNumDevs() < 1:
            raise AudioError("Windows 스피커가 없어요. 장치 연결을 확인하세요.")
        return _Output(self._driver())
