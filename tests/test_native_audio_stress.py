"""Opt-in accelerated PCM lifecycle test. The clock is synthetic, not wall time."""
import base64
import math
from pathlib import Path
import sys
import time


def main():
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from deskpet.native_audio import NativeAudio, MockBackend
    from deskpet.native_audio_devices import FRAMES, RATE, pcm16

    now = 0
    tone = pcm16(round(4470 * math.sin(2*math.pi*640*n/RATE)) for n in range(FRAMES))
    backend = MockBackend(clock=lambda: now/1000, signal=lambda first, n: tone)
    packets = sessions = interruptions = holds = held_at = 0
    errors = []

    def call(action, payload, done, failed):
        nonlocal packets, sessions
        if action == "pcm":
            if base64.b64decode(payload["pcm"], validate=True) != tone*8:
                raise ValueError("incorrect PCM framing")
            packets += 1
        elif action == "voice_start":
            sessions += 1
        done({"ok": True})

    engine = NativeAudio(call, on_failure=errors.append, backend=backend)
    engine.start()
    wall = time.perf_counter()
    cpu = time.process_time()
    try:
        for i in range(1, 90001):
            now = i * 20
            if i % 1000 == 250:
                engine.pause(True)
                holds += 1
                held_at = packets
            if i % 1000 == 300:
                assert packets == held_at and not engine.capturing and backend.inputs[-1].closed
                engine.pause(False)
            if i % 500 == 1:
                engine.start_turn()
                engine.play(tone*100)
            if i % 500 == 46:
                heard = engine.interrupt()
                assert heard == 900, (i, heard)
                interruptions += 1
            if i % 1000 == 550:
                engine.alert()
            if i % 5000 == 1800:
                engine.close_mic()
                engine.start()
            engine.poll()
            assert not errors, errors
    finally:
        engine.close()
    assert all(x.closed for x in backend.inputs+backend.outputs)
    assert (packets, sessions, holds, interruptions) == (10620, 19, 90, 180)
    assert (len(backend.inputs), len(backend.outputs)) == (109, 270)
    print({"simulated_seconds": now//1000, "wall_seconds": round(time.perf_counter()-wall, 2),
           "cpu_seconds": round(time.process_time()-cpu, 2), "packets": packets, "holds": holds,
           "sessions": sessions, "closed_inputs": len(backend.inputs), "closed_outputs": len(backend.outputs),
           "interruptions": interruptions, "ms_per_stop": 900, "errors": len(errors)})


if __name__ == "__main__":
    main()
