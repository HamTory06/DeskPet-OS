"""Offline wake-phrase comparison using Vosk's C API and synthetic files only."""
from __future__ import annotations

import csv
import ctypes as ct
import hashlib
import json
import math
import os
import random
import statistics
import sys
import time
import warnings
import wave
from collections import Counter, defaultdict
from pathlib import Path

from prepare import MODEL, RATES, SOURCES, UTTERANCES, digest, scratch

if sys.version_info[:2] != (3, 11) or os.name != "nt" or ct.sizeof(ct.c_void_p) != 8:
    raise SystemExit("Use 64-bit Python 3.11 on Windows.")
with warnings.catch_warnings():
    warnings.simplefilter("ignore", DeprecationWarning)
    import audioop  # Python 3.11 standard library

RATE = 16000
BLOCK = RATE // 10 * 2
LEAD_MS = 200
TAIL_MS = 500
NOISE = ("clean", "20", "10", "0")
TARGET = "모모야"
PHRASES = ("모모야", "모모 야", "모 모야", "모 모 야")
MODES = ("free", "grammar")


def _bind(library, name, returns, *parameters):
    fn = getattr(library, "vosk_" + name)
    fn.argtypes = list(parameters)
    fn.restype = returns
    return fn


class Recognition:
    """The verified Windows wheel already ships all DLL dependencies."""

    def __init__(self):
        dll_dir = Path("vosk").resolve()
        self.search_path = os.add_dll_directory(str(dll_dir))
        self.lib = ct.CDLL(str(dll_dir / "libvosk.dll"))
        p, s, i, f = ct.c_void_p, ct.c_char_p, ct.c_int, ct.c_float
        _bind(self.lib, "set_log_level", None, i)(-1)
        self.model = _bind(self.lib, "model_new", p, s)(MODEL.encode("ascii"))
        if not self.model:
            raise RuntimeError("Could not load the Korean model.")
        self.new = _bind(self.lib, "recognizer_new", p, p, f)
        self.new_grammar = _bind(self.lib, "recognizer_new_grm", p, p, f, s)
        self.push = _bind(self.lib, "recognizer_accept_waveform", i, p, s, i)
        self.result = _bind(self.lib, "recognizer_result", s, p)
        self.partial = _bind(self.lib, "recognizer_partial_result", s, p)
        self.final = _bind(self.lib, "recognizer_final_result", s, p)
        self.free = _bind(self.lib, "recognizer_free", None, p)
        word = _bind(self.lib, "model_find_word", i, p, s)
        terms = sorted(set(" ".join(PHRASES).split()) | {"[unk]", "<unk>"})
        self.lexicon = {t: word(self.model, t.encode("utf-8")) for t in terms}
        self.grammar = [phrase for phrase in PHRASES if all(self.lexicon[t] >= 0 for t in phrase.split())]
        if not self.grammar:
            raise RuntimeError("No candidate can be composed from the model vocabulary.")
        if self.lexicon["[unk]"] >= 0:
            self.grammar.append("[unk]")

    def close(self):
        _bind(self.lib, "model_free", None, ct.c_void_p)(self.model)
        self.search_path.close()

    def decode(self, mode, pcm):
        if mode == "free":
            recognizer = self.new(self.model, RATE)
        else:
            grammar = json.dumps(self.grammar, ensure_ascii=False).encode()
            recognizer = self.new_grammar(self.model, RATE, grammar)
        if not recognizer:
            raise RuntimeError("Vosk recognizer setup failed.")
        finalized = []
        stable_ms, repeats = None, 0
        try:
            for pos in range(0, len(pcm), BLOCK):
                buf = pcm[pos:pos + BLOCK]
                done = self.push(recognizer, buf, len(buf))
                if done < 0:
                    raise RuntimeError("Vosk decoding failed.")
                if done:
                    finalized.append(json.loads(self.result(recognizer)).get("text", ""))
                    partial = ""
                else:
                    partial = json.loads(self.partial(recognizer)).get("partial", "")
                matches = prefix(" ".join([*finalized, partial]))
                repeats = repeats + 1 if matches else 0
                if repeats >= 2 and stable_ms is None:
                    stable_ms = int((pos + len(buf)) * 500 / RATE) - LEAD_MS
            finalized.append(json.loads(self.final(recognizer)).get("text", ""))
            words = " ".join(w for w in finalized if w).strip()
            return {"transcript": words, "final": prefix(words), "stream": stable_ms is not None,
                    "stream_ms": stable_ms}
        finally:
            self.free(recognizer)


def prefix(text):
    return "".join(text.split()).startswith(TARGET)


def load_wave(path):
    with wave.open(str(path), "rb") as audio:
        if (audio.getnchannels(), audio.getsampwidth(), audio.getframerate(), audio.getcomptype()) != (1, 2, RATE, "NONE"):
            raise RuntimeError("Expected mono PCM16 at 16 kHz")
        original = audio.readframes(audio.getnframes())
    peak = audioop.max(original, 2)
    if not peak or not 0.2 <= len(original) / (2 * RATE) <= 10:
        raise RuntimeError("Missing or unexpected speech data")
    return original


def perturb(raw, condition, seed):
    # Fixed peak avoids clipping at 0 dB. One seeded noise shape per source clip.
    signal = audioop.mul(raw, 2, 11000 / audioop.max(raw, 2))
    lead = bytes(2 * RATE * LEAD_MS // 1000)
    tail = bytes(2 * RATE * TAIL_MS // 1000)
    padded = lead + signal + tail
    if condition == "clean":
        return padded, None
    noise = random.Random(seed).randbytes(len(padded))
    interval = slice(len(lead), len(lead) + len(signal))
    gain = audioop.rms(signal, 2) / (10 ** (float(condition) / 20) * audioop.rms(noise[interval], 2))
    scaled = audioop.mul(noise, 2, gain)
    mixed = audioop.add(padded, scaled, 2)
    if audioop.max(mixed, 2) >= 32767:
        raise RuntimeError("Unexpected clipping")
    measured = 20 * math.log10(audioop.rms(signal, 2) / audioop.rms(scaled[interval], 2))
    return mixed, round(measured, 3)


def inputs():
    rows = json.loads(Path("utterances.json").read_text(encoding="utf-8"))
    expected = {(k, phrase, rate) for k in UTTERANCES for phrase in UTTERANCES[k] for rate in RATES}
    if {(r["category"], r["text"], r["rate"]) for r in rows} != expected or len(rows) != len(expected):
        raise RuntimeError("Unexpected trial set")
    unique = set()
    for n, row in enumerate(rows):
        source = Path("wav", row["name"])
        if not source.resolve().is_relative_to(Path("wav").resolve()):
            raise RuntimeError("Invalid scratch file path")
        original = load_wave(source)
        fingerprint = hashlib.sha256(original).hexdigest()
        unique.add(fingerprint)
        for condition in NOISE:
            mixed, measured = perturb(original, condition, 20261228 + n)
            yield {**row, "noise": condition, "measured_snr": measured, "sha256": fingerprint}, mixed
    if len(unique) != len(expected):
        raise RuntimeError("Duplicate source PCM. Check SAPI speech rate changes.")
    # Separate controls, excluded from speech-specific rates.
    for i in range(10):
        raw = bytes(2 * RATE * 2) if i == 0 else audioop.mul(
            random.Random(1100 + i).randbytes(2 * RATE * 2), 2, (0.03, 0.1, 0.3)[i % 3])
        yield {"category": "control", "text": "", "rate": None, "name": f"control-{i}",
               "noise": "silence" if i == 0 else "noise", "measured_snr": None,
               "sha256": hashlib.sha256(raw).hexdigest()}, raw


def counts(rows, flag):
    def group(key):
        return [r for r in rows if r["category"] == key]
    return {name: [sum(bool(r[flag]) for r in group(name)), len(group(name))]
            for name in (*UTTERANCES, "control")}


def summary(rows):
    result = {}
    for mode in MODES:
        part = [r for r in rows if r["mode"] == mode]
        detected = [r["stream_ms"] for r in part if r["category"] == "wake" and r["stream"]]
        audio = sum(r["seconds"] for r in part)
        elapsed = sum(r["elapsed"] for r in part)
        cpu = sum(r["cpu"] for r in part)
        result[mode] = {
            "audio_seconds": round(audio, 3), "elapsed_seconds": round(elapsed, 3),
            "cpu_seconds": round(cpu, 3), "wall_rtf": round(elapsed / audio, 5),
            "stream_median_ms_tp": statistics.median(detected) if detected else None,
            "wake_outputs": Counter(r["transcript"][:18] for r in part
                                    if r["category"] == "wake" and r["text"] == TARGET).most_common(8),
        }
        for flag in ("final", "stream"):
            false = [r["text"] for r in part if r["category"] in ("similar", "general") and r[flag]]
            result[mode][flag] = {
                "total": counts(part, flag),
                "by_noise": {noise: counts([r for r in part if r["noise"] == noise], flag) for noise in NOISE},
                "by_rate": {str(rate): counts([r for r in part if r["rate"] == rate], flag) for rate in RATES},
                "top_false": Counter(false).most_common(8),
            }
    return result


def main():
    root = scratch()
    for name, _, _, sha256, _, _ in SOURCES:
        if digest(root / name, "sha256") != sha256:
            raise RuntimeError("Archive changed")
    # Verify the extracted files against the exact archive before loading a DLL.
    import zipfile
    for name, *_ in SOURCES:
        with zipfile.ZipFile(name) as archive:
            for info in archive.infolist():
                if info.is_dir() or name.endswith("whl") and not info.filename.endswith(".dll"):
                    continue
                file = root / info.filename
                with archive.open(info) as member:
                    if not file.resolve().is_relative_to(root) or digest(file, "sha256") != hashlib.file_digest(member, "sha256").hexdigest():
                        raise RuntimeError("Extracted asset changed")
    start = time.perf_counter()
    model = Recognition()
    load_seconds = time.perf_counter() - start
    print("Vocabulary", model.lexicon, "grammar", model.grammar, flush=True)
    rows = []
    try:
        with Path("predictions.csv").open("x", newline="", encoding="utf-8-sig") as output:
            for trial, (description, pcm) in enumerate(inputs(), 1):
                for mode in MODES:
                    t, cpu = time.perf_counter(), time.process_time()
                    result = model.decode(mode, pcm)
                    row = {**description, "mode": mode, "seconds": len(pcm)/(2*RATE),
                           **result, "elapsed": time.perf_counter() - t, "cpu": time.process_time() - cpu}
                    if not rows:
                        writer = csv.DictWriter(output, fieldnames=list(row))
                        writer.writeheader()
                    writer.writerow(row)
                    rows.append(row)
                if trial % 50 == 0:
                    output.flush()
                    print(f"Trials: {trial}, wall seconds: {time.perf_counter() - start:.1f}", flush=True)
    finally:
        model.close()
    report = {"model_load_seconds": round(load_seconds, 3), "grammar": model.grammar,
              "lexicon": model.lexicon, "metrics": summary(rows)}
    with Path("wake-summary.json").open("x", encoding="utf-8") as output:
        json.dump(report, output, ensure_ascii=False, indent=2)
    for mode, data in report["metrics"].items():
        print(mode, "final", data["final"]["total"], "stream", data["stream"]["total"])
    print("Results in wake-summary.json and predictions.csv")


if __name__ == "__main__":
    main()
