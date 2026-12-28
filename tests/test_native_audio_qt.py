"""Opt-in headless Qt + NativeBridge + Direct integration. No cloud or audio device."""
import base64
import copy
from contextlib import contextmanager
import os
from pathlib import Path
import queue
import sys
import threading
import time
from unittest.mock import patch


class SyntheticService:
    def __init__(self):
        self.hub = self
        self.events = queue.Queue()
        self.shutdown = threading.Event()
        self.pending = None
        self.voice = False
        self.packets = []
        self.played = []
        self.confirmed = False

    @contextmanager
    def subscribe(self):
        yield self.events

    def state(self):
        return {"setup": True, "online": True, "busy": self.voice, "voice": self.voice,
                "phase": "listening" if self.voice else "idle",
                "config": {"share": True, "mic": True, "audio": True, "openai": True,
                           "volume": 28, "alerts": True},
                "alerts": [], "budget": {"estimated": 0.0}, "pending": copy.deepcopy(self.pending)}

    def do_action(self, data):
        op = data["action"]
        if op == "voice_start":
            self.voice = True
            self.events.put({"type": "voice", "active": True})
        elif op == "pcm":
            self.packets.append(base64.b64decode(data["pcm"], validate=True))
        elif op == "played":
            self.played.append(data["ms"])
        elif op == "confirm":
            self.pending = None
            self.confirmed = data.get("allow") is True
        elif op == "voice_stop":
            self.voice = False
            self.events.put({"type": "voice", "active": False})
        else:
            raise AssertionError("unexpected command")
        return {}


def main():
    os.environ["QT_QPA_PLATFORM"] = "offscreen"
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from PySide6.QtWidgets import QApplication
    from PySide6.QtTest import QTest
    from deskpet.ipc import Direct
    from deskpet.native_audio import NativeAudio, MockBackend
    from deskpet.native_bridge import NativeBridge
    from deskpet.native_ui import MomoWindow

    qt = QApplication([])
    service = SyntheticService()
    bridge = NativeBridge(Direct(service))
    backend = MockBackend(signal=lambda i, n: b"\x21\x02" * n)
    def fake_audio(call, **options):
        return NativeAudio(call, backend=backend, **options)
    window = MomoWindow(bridge, simulator=True, audio_device="mock", audio_factory=fake_audio)
    errors = []
    old_hook = sys.excepthook
    sys.excepthook = lambda kind, e, tb: errors.append(e)

    def until(condition, label, timeout=4):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            qt.processEvents()
            if errors:
                raise errors[0]
            if condition():
                return
            QTest.qWait(5)
        raise AssertionError("Timed out: " + label)

    try:
        window.show()
        bridge.start()
        until(lambda: bridge.connected and window.state.get("setup"), "state")
        assert not backend.inputs and not backend.outputs
        window.voice()
        until(lambda: len(service.packets) >= 2, "two PCM packets")
        assert window.speech.amplitude(True) > 0
        service.events.put({"type": "input_hold", "active": True})
        service.pending = {"id": "fixture", "kind": "search", "detail": "로컬 장치 시험",
                           "title": "전송 대기 중"}
        service.events.put({"type": "confirm", "pending": service.pending})
        until(lambda: window.speech.paused and window.notices.pending is not None, "approval overlay")
        assert backend.inputs[0].closed and not window.speech.capturing
        held = len(service.packets)
        until(lambda: window.notices.pending.accept.isEnabled(), "approval delay")
        window.notices.pending.accept.click()
        until(lambda: service.confirmed and window.notices.pending is None, "approval callback")
        QTest.qWait(210)
        assert len(service.packets) == held and not window.speech.capturing
        service.events.put({"type": "input_hold", "active": False})
        until(lambda: len(service.packets) >= held+2, "new capture after approval")
        assert len(backend.inputs) == 2 and all(p == b"\x21\x02"*3840 for p in service.packets)
        service.events.put({"type": "phase", "phase": "speaking"})
        service.events.put({"type": "audio", "pcm": base64.b64encode(b"\x32\x16"*24000).decode()})
        until(lambda: window.speech.playing and window.speech.amplitude() > 0, "output level")
        QTest.qWait(200)
        service.events.put({"type": "interrupt"})
        until(lambda: bool(service.played), "playhead acknowledgement")
        assert 100 <= service.played[-1] < 1000 and backend.outputs[0].closed
        assert window.speech.active and not window.speech.playing
        window.hide()
        until(lambda: not service.voice and not window.speech.active, "hidden window stops device")
        last = len(service.packets)
        QTest.qWait(210)
        assert len(service.packets) == last and all(device.closed for device in backend.inputs)
        assert not errors
        print(f"Qt audio OK: {last} packets x 7680 bytes, 0 during hold, "
              f"{len(backend.inputs)} closed captures, interrupt={service.played[-1]} ms, hide=closed")
    finally:
        window.close()
        service.shutdown.set()
        bridge.close()
        sys.excepthook = old_hook


if __name__ == "__main__":
    # Catch unintended native access even if the test fixture is changed.
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    with patch("deskpet.native_audio_win._load", side_effect=AssertionError("WinMM disabled")), \
            patch("deskpet.native_audio_devices.AlsaBackend._pipe", side_effect=AssertionError("ALSA disabled")):
        main()
