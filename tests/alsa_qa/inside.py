"""Measure the deployed NativeAudio path using a single kernel loopback card inside QEMU."""
from __future__ import annotations

from array import array
import base64
import contextlib
import itertools
import json
import os
from pathlib import Path
import pwd
import re
import struct
import subprocess
import sys
import tempfile
import time

CARD = Path("/proc/asound/card0")
PINS = ("0c", "0p", "1c", "1p")
# Deterministic numerical plateaus, with independent L/R values and cancellation.
# These are measurement inputs, not recordings. PCM never leaves guest RAM.
INPUT = ((4608, 0), (-8448, 0), (0, 6144), (0, -12288),
         (8192, 8192), (-3072, -3072), (3072, -3072), (4096, 6144))
OUTPUT = (4096, -8192, 12288, -16384, 6144, -4096, 8192, -12288)
DEVICE_BLOCK = 1280   # 80 ms at 16 kHz
APP_BLOCK = 1920      # 80 ms at 24 kHz
COPIES = 4
DURATION = 80 * len(OUTPUT) * COPIES
CLOCK = time.monotonic


class TestFailure(Exception):
    pass


def require(ok, reason):
    if not ok:
        raise TestFailure(reason)


def emit(event, **fields):
    print("PCM_QA", json.dumps(dict(event=event, **fields), sort_keys=True), flush=True)


def guard():
    require(sys.platform.startswith("linux") and os.uname().machine == "aarch64", "arm64_only")
    require("deskpet.alsa_qa=1" in Path("/proc/cmdline").read_text().split(), "guest_only")
    require(b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes(), "virt_only")
    require(os.geteuid() == pwd.getpwnam("deskpet-display").pw_uid and os.geteuid() != 0, "display_user")
    require(os.listdir("/sys/class/net") == ["lo"], "no_network")
    require([p.name for p in Path("/sys/class/sound").glob("card*")] == ["card0"], "one_card_only")
    require(Path("/sys/class/sound/card0/device/driver/module").resolve() == Path("/sys/module/snd_aloop"),
            "virtual_driver_only")
    require((CARD/"id").read_text().strip() == "Loopback", "virtual_card_only")
    require(all(os.access("/dev/snd/pcmC0D"+p, os.R_OK | os.W_OK) for p in PINS), "no_access")


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=.35)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=1)


def read(pin, name):
    return (CARD/("pcm"+pin)/"sub0"/name).read_text().strip()


def running(*pins):
    return all("state: RUNNING" in read(pin, "status") for pin in pins)


def closed(*pins):
    return all(read(pin, "hw_params") == "closed" and read(pin, "status") == "closed" for pin in pins)


def hardware():
    info = {}
    for pin in PINS:
        entries = dict(line.split(": ", 1) for line in read(pin, "hw_params").splitlines())
        shape = dict(rate=int(entries["rate"].split()[0]), channels=int(entries["channels"]),
                     format=entries["format"], period_frames=int(entries["period_size"]),
                     buffer_frames=int(entries["buffer_size"]))
        require((shape["rate"], shape["channels"], shape["format"]) == (16000, 2, "S16_LE"),
                "device_not_16k_stereo")
        info[pin] = shape
    return info


def verify_input(data):
    """Measure pre-roll and end truncation separately from complete 80 ms runs."""
    levels = [(left+right)//2 for left, right in INPUT]
    samples = array("h", data)
    runs = []
    offset = 0
    for value, values in itertools.groupby(samples):
        frames = sum(1 for _ in values)
        if frames >= 16:
            runs.append((value, offset, frames))
        offset += frames
    require(len(runs) >= 20, "too_few_capture_intervals")
    # Opening the microphone in the middle of the source sequence can leave a
    # partial interval at either end. One interpolated sample at a step is normal.
    useful = runs[1:-1]
    ordered = all(value in levels and following == levels[(levels.index(value)+1) % len(levels)]
                  for (value, _, _), (following, _, _) in zip(useful, useful[1:]))
    periods = [b[1]-a[1] for a, b in zip(useful, useful[1:])]
    measured = dict(application_frames=len(samples), whole_steps=len(useful),
                    all_stereo_means={r[0] for r in useful} == set(levels),
                    observed_min_step_frames=min(periods), observed_max_step_frames=max(periods),
                    expected_step_frames=APP_BLOCK, source_step_frames=DEVICE_BLOCK,
                    ordered=ordered, min_stable_frames=min(r[2] for r in useful))
    return measured, (ordered and measured["all_stereo_means"] and measured["min_stable_frames"] >= APP_BLOCK-4
                      and all(abs(n-APP_BLOCK) <= 2 for n in periods))


def verify_output(data):
    # Unmodified app default of 28 percent with 0.8 headroom. No mixer is called.
    expected = b"".join(struct.pack("<hh", *([round(x * (28*.008))]*2))*DEVICE_BLOCK
                        for x in OUTPUT) * COPIES
    require(len(data) % 4 == 0, "unaligned_stereo_output")
    frames = array("h", data)
    start = data.find(expected)
    full = start >= 0 and start % 4 == 0 and not any(data[:start]) and not any(data[start+len(expected):])
    measured = dict(mono_source_frames=APP_BLOCK*len(OUTPUT)*COPIES,
                    expected_device_frames=len(expected)//4, matching_device_frames=len(expected)//4 if full else 0,
                    exact_content=full, stereo_equal=frames[::2] == frames[1::2],
                    source_step_frames=APP_BLOCK, expected_step_frames=DEVICE_BLOCK)
    return measured, full and measured["stereo_equal"]


def start_peer(stack, capture, fd):
    """Pin both halves of device 1 in hw mode before the application opens plughw on device 0."""
    program = "/usr/bin/arecord" if capture else "/usr/bin/aplay"
    args = [program, "-q", "-D", "hw:CARD=Loopback,DEV=1,SUBDEV=0",
            "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "2",
            "--period-time=20000", "--buffer-time=160000"]
    if not capture:
        args.append("--start-delay=20000")
    peer = subprocess.Popen(args, stdin=subprocess.DEVNULL if capture else fd,
                            stdout=fd if capture else subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    stack.callback(stop, peer)
    return peer


def cycle(number, NativeAudio, AlsaBackend):
    start = CLOCK()
    with tempfile.TemporaryDirectory() as tmp, contextlib.ExitStack() as stack:
        # Only the product-name lookup is injected. The Linux PCM definition,
        # ALSA libraries, commands and kernel sound devices are untouched.
        cards = Path(tmp)
        (cards/"cards").write_text(" 0 [Loopback]: USB-Audio - reSpeaker Lite\n")
        source, sink = os.memfd_create("input"), os.memfd_create("output")
        stack.callback(os.close, source)
        stack.callback(os.close, sink)
        code = b"".join(struct.pack("<hh", left, right)*DEVICE_BLOCK for left, right in INPUT)*24
        require(os.write(source, code) == len(code), "feed_setup")
        os.lseek(source, 0, 0)
        monitor = start_peer(stack, True, sink)
        generator = start_peer(stack, False, source)
        while not running("1c", "1p"):
            require(CLOCK()-start < 3, "peer_not_ready")
            time.sleep(.02)
        children = []
        errors, levels = [], []
        captured = bytearray()

        def create(args, **kwargs):
            require(args[0] in ("/usr/bin/arecord", "/usr/bin/aplay"), "unknown_command")
            for key, expected in (("-D", "plughw:CARD=Loopback,DEV=0"), ("-t", "raw"),
                                  ("-f", "S16_LE"), ("-c", "1"), ("-r", "24000")):
                require(args[args.index(key)+1] == expected, "application_format")
            proc = subprocess.Popen(args, **kwargs)
            children.append(proc)
            stack.callback(stop, proc)
            return proc

        def client(action, data, done, failed):
            if action == "pcm":
                packet = base64.b64decode(data["pcm"], validate=True)
                require(len(packet) == 7680, "packet_size")
                captured.extend(packet)
            else:
                require(action == "voice_start", "external_calls_forbidden")
            done({"ok": True})

        app = NativeAudio(client, errors.append, levels.append,
                          backend=AlsaBackend(asound=cards, create=create))
        stack.callback(app.close)

        def pump():
            app.poll()
            require(not errors, "native_audio_error")
            require(CLOCK()-start < 12, "audio_timeout")
            require(generator.poll() is None and monitor.poll() is None, "peer_terminated")
            time.sleep(.006)

        app.start()
        while not captured:
            pump()
        voice = b"".join(struct.pack("<h", level)*APP_BLOCK for level in OUTPUT)*COPIES
        app.play(voice)
        first = CLOCK()
        overlap_start = overlap_end = None
        state = None
        while app.playing or app._sink is not None:
            pump()
            elapsed = CLOCK()-first
            if state is None and elapsed > .25 and running(*PINS):
                state = hardware()
                overlap_start = len(captured)
            if state is not None and overlap_end is None and elapsed > 1.85 and running(*PINS):
                overlap_end = len(captured)
        require(state and overlap_end is not None, "no_duplex")
        require(overlap_end-overlap_start >= 6*7680, "capture_stopped_while_playing")
        require(app.interrupt() == DURATION and levels == [True, False], "playback_position")
        require(closed("0p") and running("0c"), "playback_not_released")
        app.pause(True)
        require(closed("0c") and not app.capturing, "mic_still_open")
        held = len(captured)
        for _ in range(30):
            pump()
        require(len(captured) == held, "capture_during_pause")
        app.pause(False)
        while len(captured)-held < 3*7680:
            pump()
        app.close_mic()
        app.close()
        require(closed("0c", "0p"), "application_stream_open")
        stop(generator)
        stop(monitor)
        require(closed(*PINS), "loopback_not_released")
        require(all(p.poll() is not None and (p.stdout or p.stdin).closed for p in children),
                "unreleased_application_child")
        require(len(children) == 3, "unexpected_child_count")
        data = os.pread(sink, os.fstat(sink).st_size, 0)
        capture, input_ok = verify_input(captured[:held])
        output, output_ok = verify_output(data)
        emit("cycle", iteration=number, elapsed_s=round(CLOCK()-start, 3),
             simultaneous_capture_packets=(overlap_end-overlap_start)//7680,
             packets_before_pause=held//7680, paused_packets=0, packets_after_resume=(len(captured)-held)//7680,
             packet_bytes=7680, duration_ms=DURATION, all_streams_closed=True, live_children=0,
             application_exit_codes=[p.returncode for p in children],
             kernel=state, capture=capture, output=output,
             verified=input_ok and output_ok)
        return input_ok and output_ok


def main():
    guard()
    sys.path.insert(0, "/opt/deskpet/current")
    from deskpet.native_audio import NativeAudio
    from deskpet.native_audio_devices import AlsaBackend, AudioError
    try:
        AlsaBackend().probe_input()
    except AudioError:
        pass
    else:
        raise TestFailure("non_product_card_accepted")
    if "deskpet.alsa_full=1" in Path("/proc/cmdline").read_text().split():
        from deskpet.ipc import Client
        client = Client()
        deadline = CLOCK()+100
        while CLOCK()<deadline:
            try:
                if client.request("health").get("display"):
                    break
            except Exception:
                pass
            time.sleep(1)
        else:
            raise TestFailure("native_panel_not_ready")
        emit("headless_native_panel_ready")
    emit("environment", kernel=os.uname().release, network_devices=0, module="snd_aloop",
         real_devices=0, access="deskpet-display", hardware_alias_fixture=True,
         ordinary_loopback_rejected=True, app_rate=24000, app_channels=1, format="S16_LE")
    ok = True
    for number in range(1, 4):
        ok = cycle(number, NativeAudio, AlsaBackend) and ok
    require(ok, "digital_conversion")
    emit("passed")


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        emit("failed", reason=str(e) if isinstance(e, TestFailure) else type(e).__name__)
        raise SystemExit(1)
