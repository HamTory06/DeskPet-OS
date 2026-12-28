"""Non-neural enrollment baseline. Uses only the same file-based PCM corpus.

No test phrase tunes the threshold. All variants of the standalone activation
phrase, including the three enrollment recordings, are excluded from scoring.
"""
from __future__ import annotations

import csv
import json
import math
import statistics
import time
from pathlib import Path

from evaluate import NOISE, RATE, TARGET, audioop, counts, inputs, scratch
from prepare import RATES

ORDER = 12
ENROLL = (-2, 0, 2)
LIMIT_MS = 2200


def features(raw):
    # First 2.2 seconds only, including a controlled 0.2 s quiet/noise lead.
    # 25 ms frames, 20 ms hop. The moving signal is decimated to 8 kHz.
    audio, _ = audioop.ratecv(raw[:RATE * LIMIT_MS // 500], 2, 1, RATE, 8000, None, 1, 2)
    frames = [audio[i:i+400] for i in range(0, len(audio)-399, 320)]
    energy = [audioop.rms(frame, 2) for frame in frames]
    floor = statistics.median(energy[:8])
    cutoff = max(15, 1.55 * floor, 0.07 * max(energy))
    active = [i for i in range(len(energy)-1) if min(energy[i:i+2]) >= cutoff]
    if not active or len(active) < 6:
        return []
    result = []
    for index in range(active[0], active[-1] + 2):
        frame = frames[index]
        # findfactor(delayed, reference) computes the inner product divided
        # by reference energy. Zero padding leaves this denominator constant.
        reference = frame + bytes(2 * ORDER)
        if energy[index]:
            acf = tuple(audioop.findfactor(bytes(2 * lag) + frame + bytes(2 * (ORDER - lag)),
                                           reference) for lag in range(1, ORDER + 1))
        else:
            acf = (0.0,) * ORDER
        level = max(0, energy[index] - floor) / max(1, max(energy) - floor)
        result.append((*acf, level))
    return result


def distance(template, utterance):
    """Slope-bounded prefix DTW with length-normalised symmetric step costs."""
    n, m = len(template), len(utterance)
    if n == 0 or m < 0.55*n:
        return math.inf
    m = min(m, math.floor(1.8*n))
    previous = [0.0] + [math.inf] * m
    for i, ref in enumerate(template, 1):
        current = [math.inf] * (m+1)
        for j in range(max(1, math.floor(i/2)), min(2*i, m)+1):
            cost = math.dist(ref, utterance[j-1])
            current[j] = cost + min(previous[j], current[j-1], previous[j-1]+cost)
        previous = current
    return min(previous[j] / (n+j) for j in range(math.ceil(0.55*n), m+1))


def main():
    scratch()
    # Calibration consists solely of the standalone wake item at three speeds,
    # held out from target commands, confusable names and general speech.
    calibration = {}
    for info, pcm in inputs():
        if info["text"] != TARGET:
            break
        if info["rate"] in ENROLL and info["noise"] in ("clean", "10"):
            calibration[info["rate"], info["noise"]] = features(pcm)
    references = {r: calibration[r, "clean"] for r in ENROLL}
    calibration_scores = [
        min(distance(reference, example) for other_rate, reference in references.items()
            if other_rate != rate)
        for (rate, _), example in calibration.items()
    ]
    if not all(math.isfinite(x) for x in calibration_scores):
        raise RuntimeError("Enrollment failed")
    threshold = max(calibration_scores)
    print("Enrollment threshold", round(threshold, 6), flush=True)
    rows = []
    with Path("template-trials.csv").open("x", encoding="utf-8-sig", newline="") as output:
        for info, pcm in inputs():
            if info["text"] == TARGET:
                continue
            start = time.perf_counter()
            frames = features(pcm)
            score = min(distance(ref, frames) for ref in references.values())
            elapsed = time.perf_counter() - start
            row = {**info, "score": score, "detected": score <= threshold, "seconds": len(pcm)/(2*RATE),
                   "elapsed": elapsed}
            if not rows:
                writer = csv.DictWriter(output, fieldnames=list(row))
                writer.writeheader()
            writer.writerow(row)
            rows.append(row)
    report = {
        "threshold": threshold, "calibration_scores": calibration_scores,
        "elapsed_seconds": sum(r["elapsed"] for r in rows),
        "audio_seconds": sum(r["seconds"] for r in rows),
        "total": counts(rows, "detected"),
        "by_noise": {noise: counts([r for r in rows if r["noise"] == noise], "detected") for noise in NOISE},
        "by_rate": {str(rate): counts([r for r in rows if r["rate"] == rate], "detected") for rate in RATES},
    }
    with Path("template-summary.json").open("x", encoding="utf-8") as out:
        json.dump(report, out, ensure_ascii=False, indent=2, allow_nan=False)
    print("Held-out detections", report["total"])


if __name__ == "__main__":
    main()
