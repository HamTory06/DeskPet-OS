"""Recalculate the DeskPet OS 1.0.2 paired guest and renderer measurements, offline."""
import argparse
import hashlib
import json
from pathlib import Path
from statistics import median

from verify_endurance import calculate, require


def digest(data):
    return hashlib.sha256(data).hexdigest()


def load(root, filename):
    return json.loads((root / filename).read_bytes())


def check_pair(root, condition, report):
    active = condition == "active"
    file = root / ("rapid.json" if active else "idle.json")
    guest = json.loads(file.read_bytes())
    evidence = report[condition]
    require(digest(file.read_bytes()) == evidence["reportSha256"], "measurement digest")
    require(guest["imageSha256"] == report["imageSha256"], "guest image")
    rows = guest["samples"]
    first, end = guest["started"], guest["finished"]
    require(first["seconds"] == 3600 and first["interval"] == 10, "duration or interval")
    require(end["seconds"] >= first["seconds"], "short trial")
    require(len(rows) == end["cycles"] == end["integrityTests"] == 361, "missed database check")
    require(end["modelRequests"] == end["restarts"] == 0, "AI call or restart")
    require(end["notificationsAcknowledged"] == end["statusQueries"] == (361 if active else 0), "wrong workload")
    if active:
        calculate(file, warmup=600)
    else:
        require(first.get("condition") == end.get("condition") == "idle", "idle marker")
    for i, row in enumerate(rows):
        require(row["cycles"] == i + 1 and 0 <= row["seconds"] - 10*i < 10, "bad sample order")
    for i, key in enumerate(("service", "panel")):
        values = [row["pssMiB"][i] for row in rows]
        medians = [round(median(values[j:j+60]), 3) for j in range(0, 360, 60)]
        metrics = evidence["metrics"][key]
        require(medians == metrics["medianPssMiBBy10min"], "ten-minute PSS")
        require(max(values) == metrics["peakPssMiB"] == end["peakPssMiB"][i], "peak PSS")
        require(round(medians[-1] - medians[1], 3) == metrics["changeAfterWarmupMiB"], "steady change")
    return evidence["metrics"]["panel"]["medianPssMiBBy10min"][-1]


def check_renderer(root, provenance):
    evidence = load(root, "renderer.json")
    require(evidence["test_extension"] == digest(provenance["sprite_test"].encode()), "renderer test")
    rows = evidence["runs"]
    require(len(rows) == 23 and len({(r["width"], r["height"]) for r in rows}) == 22, "coverage")
    require(rows[0] == rows[-1] and rows[0]["bytes"][0] == 11255808, "return to native size")
    for row in rows:
        phases = 2 if row["scale"] > 3 else 4 if row["scale"] > 1.5 else 8
        require(row["steps"] == phases and row["empty_on_start"], "resolution transition")
        require(row["entries"] == [2 * phases * phases] * 3, "sprite count")
        require(row["bytes"][0] > 0 and len(set(row["bytes"])) == 1, "uncapped pixels")
    return max(row["bytes"][0] for row in rows)


def check_trace(root, image, sources):
    trace = root / "trace.json"
    guest = json.loads(trace.read_bytes())
    proof = load(root, "trace-analysis.json")
    require(guest["imageSha256"] == image and guest["production_binary"] is False, "diagnostic identity")
    require(proof["profile_sha256"] == digest(trace.read_bytes()), "trace digest")
    require(proof["instrumented_sha256"] == guest["diagnostic_binary_sha256"], "counter build")
    require(proof["testOnlyChanges"] == [digest(sources[k].encode()) for k in ("renderer_profile", "vm_profile")],
            "test sources")
    require(calculate(trace, warmup=900) == proof["summary"], "trace totals")
    rows = guest["samples"]
    require(len(rows) == 121 and guest["finished"]["seconds"] >= 7200, "trace length")
    for row in rows:
        buffers = row["render"]
        require(buffers["sprite_count"] <= 128 and buffers["sprite_bytes"] <= 11255808,
                "800x480 sprite limit")
        require(row["dialogTurnRows"] <= 32, "history limit")
    steady = [row for row in rows if row["seconds"] >= 900]
    for label, samples in (("start", steady[:12]), ("end", steady[-12:])):
        require(proof[label]["panelPssMiB"] == round(median(s["pssMiB"][1] for s in samples), 5), "process PSS")
        require(proof[label]["facePixmapMiB"] == round(median(s["render"]["sprite_bytes"] / 1048576
                                                               for s in samples), 5), "sprite payload")
    for name in ("panelPssMiB", "facePixmapMiB"):
        require(round(proof["end"][name]-proof["start"][name], 5) == proof["change"][name], "median change")
    return proof["change"]


def verify(root):
    result = load(root, "pair.json")
    metadata = load(root, "instrumentation.json")
    require(metadata["baseImage"] == result["imageSha256"], "base image")
    key = "panelMedianDifferenceMiB"
    delta = round(check_pair(root, "active", result) - check_pair(root, "control", result), 3)
    require(delta == result[key], "panel median difference")
    mods = metadata["modifications"]
    return {key: delta, "maxRendererPixelBytesObserved": check_renderer(root, mods),
            "traceChange": check_trace(root, result["imageSha256"], mods)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path)
    print(json.dumps(verify(parser.parse_args().evidence), indent=2))
