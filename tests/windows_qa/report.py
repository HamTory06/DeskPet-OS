"""Recalculate the Windows idle-soak measurements without starting the app."""
import argparse
from datetime import datetime
import hashlib
import json
import math
from pathlib import Path
from statistics import median


def verify(ok, detail):
    if not ok:
        raise ValueError(detail)


def read(source, active):
    # The counter log is flushed before summary.json is atomically replaced.
    info = json.loads((source / "summary.json").read_text(encoding="utf-8"))
    state = info["status"]
    verify(state == "passed" or (active and state == "running"), f"run status: {state}")
    if state == "passed":
        verify(info["exit_code"] == 0 and "finished_utc" in info, "unclean process exit")
    raw = (source / "samples.jsonl").read_bytes().splitlines()
    n = info["samples"]
    if state == "running":
        raw = raw[:n]
    verify(len(raw) == n and n >= 2, "need at least two complete samples")
    return info, [json.loads(row) for row in raw]


def geometry(source, info, samples):
    """Check the change log independently of liveness and sampling frequency."""
    count = info.get("geometry_records")
    if count is None:
        verify("last_geometry" not in info and "track_resizes" not in info, "missing geometry count")
        return None  # Older recordings have no geometry log.
    verify(type(count) is int and count >= 1, "invalid geometry count")
    data = (source / "geometry.jsonl").read_bytes().splitlines()
    if info["status"] == "running":
        data = data[:count]  # A change can precede the next summary.
    verify(len(data) == count, "missing or extra geometry record")
    entries = [json.loads(line) for line in data]
    verify(entries[-1] == info["last_geometry"], "inconsistent final geometry")
    origin = info["client_size"]
    if info.get("requested_size"):
        verify("x".join(map(str, origin)) == info["requested_size"], "wrong initial client")
    previous = -1
    last = None
    for row in entries:
        verify(row["from_start"] >= 0 and row["from_start"] >= previous, "unordered geometry log")
        previous = row["from_start"]
        for key in ("display", "client"):
            pair = row[key]
            verify(len(pair) == 2 and all(type(i) is int and i >= 0 for i in pair), "invalid dimensions")
        verify(all(type(row[key]) is bool for key in ("visible", "minimized", "same_window")),
               "invalid window state")
        current = {k: v for k, v in row.items() if k not in ("utc", "from_start")}
        verify(current != last, "duplicate geometry record")
        last = current
    sizes = {tuple(row["client"]) for row in entries}
    measured = {tuple(row["client_size"]) for row in samples}
    verify(measured <= sizes, "sample size missing from geometry")
    if not info["track_resizes"]:
        verify(measured == {tuple(origin)}, "client changed during fixed-size sample")
    return {
        "initial_client": origin, "last_client": entries[-1]["client"],
        "tracked_resizes": info["track_resizes"], "change_records": count - 1,
        "client_sizes": [list(size) for size in sorted(sizes)],
        "changed_size": sizes != {tuple(origin)},
        "continuously_visible_at_observations": all(
            row["visible"] and not row["minimized"] and row["same_window"] for row in entries),
        "dpi_values": sorted({row["dpi"] for row in entries}),
        "monitor_counts": sorted({row["monitors"] for row in entries}),
    }


def series(rows, key):
    # Keep first/last for the raw observations. Also compare equally sized
    # windows near each end so one transient does not drive the interpretation.
    elapsed = (rows[-1]["elapsed_s"] - rows[0]["elapsed_s"]) / 3600
    window = min(12, max(1, len(rows) // 4))
    values = [r[key] for r in rows]
    first = median(values[:window])
    last = median(values[-window:])
    return {
        "window_samples": window, "start_median": first, "end_median": last,
        "delta_medians": last - first, "min": min(values), "max": max(values),
        "endpoint_change_per_hour": round((values[-1] - values[0]) / elapsed, 3),
    }


def analyze(source, warmup=900, active=False):
    info, samples = read(source, active)
    interval = info["sample_interval_s"]
    target = info["requested_s"]
    done = info["status"] == "passed"
    verify(interval > 0 and target >= interval, "invalid timing parameters")
    t = [r["elapsed_s"] for r in samples]
    seconds = t[-1] - t[0]
    jitter = [abs(instant - min(i * interval, target)) for i, instant in enumerate(t)]
    pings = sum(r["pings"] for r in samples)
    verify(pings == info["pings"], "inconsistent ping totals")
    verify(info["ping_timeouts"] == sum(r["ping_timeouts"] for r in samples) == 0, "timeout")
    verify(info["ping_max_ms"] == max(r["ping_max_ms"] for r in samples if r["pings"]), "ping maximum changed")
    expected = 1 + math.ceil(target / interval)
    expected_pings = 1 + math.ceil(target / info["ping_interval_s"])
    if done:
        verify(t[-1] >= target and len(samples) == expected, "duration or sample count mismatch")
        verify(pings == expected_pings, "lost or duplicated heartbeat")
    for i, r in enumerate(samples):
        if not i:
            continue
        prior = samples[i-1]
        delta = t[i] - t[i-1]
        verify(delta > 0, "non-monotonic observation")
        for key in ("cpu_ms", "io_read_bytes", "io_write_bytes", "peak_working_bytes"):
            verify(r[key] >= prior[key], f"counter went backwards at {i}: {key}")
        busy = (r["cpu_ms"] - prior["cpu_ms"]) / 10. / delta
        verify(abs(busy - r["cpu_pct_one_core"]) < 1e-5, "CPU interval does not match")
        verify(r["resident_private_bytes"] <= r["pss_est_bytes"] <= r["sampled_resident_bytes"],
               f"inconsistent proportional memory at {i}")
    cpu = (samples[-1]["cpu_ms"] - samples[0]["cpu_ms"]) / 10. / seconds
    verify(abs(cpu - info["cpu_pct_one_core"]) < 1e-5, "total CPU does not match")
    counters = ["handles", "gdi", "user", "working_bytes", "private_commit_bytes", "pss_est_bytes",
                "resident_private_bytes", "shared_sat_pages", "shared_no_count_pages"]
    for key in counters:
        values = [r[key] for r in samples]
        verify(info[key] == {"first": values[0], "last": values[-1], "delta": values[-1]-values[0],
                             "min": min(values), "max": max(values)}, f"summary mismatch: {key}")
    stamp = [datetime.fromisoformat(r["utc"]) for r in samples]
    result = {
        "status": info["status"], "simulator_sha256": info["simulator_sha256"],
        "time_start_utc": info["started_utc"], "last_sample_utc": samples[-1]["utc"],
        "duration_s": round(seconds, 4), "sample_count": len(samples), "expected_count": expected,
        "max_absolute_sample_offset_s": round(max(jitter), 4),
        "wall_clock_drift_s": round((stamp[-1] - stamp[0]).total_seconds() - seconds, 4),
        "cpu_pct_one_core": round(cpu, 5), "pings": pings, "expected_pings": expected_pings,
        "ping_timeouts": 0, "ping_median_ms": info["ping_median_ms"],
        "ping_p95_ms": info["ping_p95_ms"], "ping_max_ms": info["ping_max_ms"],
        "warmup_s": warmup, "measurements_after_warmup": None,
        "pss_method": info["pss_method"], "response_method": info["responsiveness"],
    }
    display = geometry(source, info, samples)
    if display is not None:
        result["geometry"] = display
    if done:
        result["evidence_sha256"] = {name: hashlib.sha256((source / name).read_bytes()).hexdigest()
                                     for name in ("samples.jsonl", "summary.json")}
        if display is not None:
            result["evidence_sha256"]["geometry.jsonl"] = hashlib.sha256((source / "geometry.jsonl").read_bytes()).hexdigest()
        result["exit_code"] = info["exit_code"]
    steady = [r for r in samples if r["elapsed_s"] >= warmup]
    if len(steady) >= 2:
        data = result["measurements_after_warmup"] = {key: series(steady, key) for key in counters}
        elapsed = steady[-1]["elapsed_s"] - steady[0]["elapsed_s"]
        data["cpu_pct_one_core"] = round((steady[-1]["cpu_ms"] - steady[0]["cpu_ms"]) / 10. / elapsed, 5)
        data["sample_count"] = len(steady)
        data["first_utc"] = steady[0]["utc"]
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--allow-active", action="store_true")
    parser.add_argument("--warmup", type=int, default=900, help="initial seconds to exclude in the second analysis")
    opts = parser.parse_args()
    if opts.warmup < 0:
        parser.error("warmup cannot be negative")
    print(json.dumps(analyze(opts.directory, opts.warmup, opts.allow_active), indent=2))
