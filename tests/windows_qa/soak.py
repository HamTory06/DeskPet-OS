"""Measure the shipped Windows simulator on a private, inactive desktop.

This host-side acceptance utility requires 64-bit Windows Python only. It never
switches desktops, injects input, reads a screen, or opens the regular profile.
"""
import argparse
import collections
import contextlib
import ctypes as c
import ctypes.wintypes as w
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import secrets
import shutil
import statistics
import subprocess
import sys
import time

if sys.platform != "win32" or c.sizeof(c.c_void_p) != 8:
    raise SystemExit("64-bit Windows Python required")

kernel = c.WinDLL("kernel32", use_last_error=True)
user = c.WinDLL("user32", use_last_error=True)
HANDLE, DWORD, PTR = w.HANDLE, w.DWORD, c.c_void_p
SIZE, U64 = c.c_size_t, c.c_uint64
ENUM = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)


def api(dll, name, result, *args):
    proc = getattr(dll, name)
    proc.restype, proc.argtypes = result, args
    return proc


class Start(c.Structure):
    _fields_ = [
        ("size", DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR),
        ("title", w.LPWSTR), ("fields", DWORD * 8), ("show", w.WORD),
        ("padding", w.WORD), ("reserved2", PTR), ("in_", HANDLE),
        ("out", HANDLE), ("err", HANDLE),
    ]


class Process(c.Structure):
    _fields_ = [("process", HANDLE), ("thread", HANDLE), ("pid", DWORD), ("tid", DWORD)]


class IO(c.Structure):
    _fields_ = [(n, U64) for n in ("reads", "writes", "other", "read_bytes", "write_bytes", "other_bytes")]


class JobLimits(c.Structure):
    _fields_ = [
        ("user_time", U64), ("job_time", U64), ("flags", DWORD),
        ("min", SIZE), ("max", SIZE), ("process_limit", DWORD),
        ("affinity", SIZE), ("priority", DWORD), ("scheduling", DWORD),
        ("io", IO), ("memory", SIZE), ("limit", SIZE), ("peak", SIZE), ("peak_job", SIZE),
    ]


class Memory(c.Structure):
    _fields_ = [("size", DWORD), ("faults", DWORD)] + [
        (n, SIZE) for n in ("peak", "working", "p1", "p2", "p3", "p4", "file", "file_peak", "private")
    ]


assert (c.sizeof(Start), c.sizeof(JobLimits), c.sizeof(Memory)) == (104, 144, 80)
create_desktop = api(user, "CreateDesktopW", HANDLE, w.LPCWSTR, PTR, PTR, DWORD, DWORD, PTR)
close_desktop = api(user, "CloseDesktop", w.BOOL, HANDLE)
enum_windows = api(user, "EnumDesktopWindows", w.BOOL, HANDLE, ENUM, w.LPARAM)
owner = api(user, "GetWindowThreadProcessId", DWORD, w.HWND, PTR)
visible = api(user, "IsWindowVisible", w.BOOL, w.HWND)
iconic = api(user, "IsIconic", w.BOOL, w.HWND)
dpi = api(user, "GetDpiForWindow", w.UINT, w.HWND)
set_dpi = api(user, "SetThreadDpiAwarenessContext", PTR, PTR)
metric = api(user, "GetSystemMetrics", c.c_int, c.c_int)
client = api(user, "GetClientRect", w.BOOL, w.HWND, PTR)
ping_window = api(user, "SendMessageTimeoutW", SIZE, w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, PTR)
post = api(user, "PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
gui_objects = api(user, "GetGuiResources", DWORD, HANDLE, DWORD)
create_job = api(kernel, "CreateJobObjectW", HANDLE, PTR, w.LPCWSTR)
set_job = api(kernel, "SetInformationJobObject", w.BOOL, HANDLE, DWORD, PTR, DWORD)
assign = api(kernel, "AssignProcessToJobObject", w.BOOL, HANDLE, HANDLE)
start = api(kernel, "CreateProcessW", w.BOOL, w.LPCWSTR, w.LPWSTR, PTR, PTR, w.BOOL, DWORD, PTR, w.LPCWSTR, PTR, PTR)
resume = api(kernel, "ResumeThread", DWORD, HANDLE)
terminate = api(kernel, "TerminateProcess", w.BOOL, HANDLE, w.UINT)
wait = api(kernel, "WaitForSingleObject", DWORD, HANDLE, DWORD)
get_code = api(kernel, "GetExitCodeProcess", w.BOOL, HANDLE, PTR)
close = api(kernel, "CloseHandle", w.BOOL, HANDLE)
get_times = api(kernel, "GetProcessTimes", w.BOOL, HANDLE, PTR, PTR, PTR, PTR)
get_handles = api(kernel, "GetProcessHandleCount", w.BOOL, HANDLE, PTR)
get_memory = api(kernel, "K32GetProcessMemoryInfo", w.BOOL, HANDLE, PTR, DWORD)
get_io = api(kernel, "GetProcessIoCounters", w.BOOL, HANDLE, PTR)
get_working_set = api(kernel, "K32QueryWorkingSet", w.BOOL, HANDLE, PTR, DWORD)
sysinfo = (DWORD * 20)()
api(kernel, "GetNativeSystemInfo", None, PTR)(sysinfo)
PAGE = sysinfo[1]


def checked(value):
    if not value:
        raise c.WinError(c.get_last_error())
    return value


def now():
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds")


def save(path, data):
    temp = path.with_suffix(".new")
    temp.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    os.replace(temp, path)


def checksum(path):
    with path.open("rb") as fh:
        return hashlib.file_digest(fh, "sha256").hexdigest()


def profile_env(home):
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "SystemDrive", "ComSpec") if k in os.environ}
    for key, sub in (("USERPROFILE", ""), ("HOME", ""), ("LOCALAPPDATA", "local"), ("APPDATA", "roaming"),
                     ("TEMP", "temp"), ("TMP", "temp")):
        (home / sub).mkdir(exist_ok=True)
        env[key] = str(home / sub)
    env["PATH"] = str(Path(os.environ["SystemRoot"]) / "System32")
    # Windows expects an ordered double-NUL-terminated Unicode environment.
    return c.create_unicode_buffer("".join(f"{k}={v}\0" for k, v in sorted(env.items(), key=lambda pair: pair[0].upper())))


@contextlib.contextmanager
def isolated(exe, profile, *, window_size=None):
    name = "DeskPetQA-" + secrets.token_hex(16)
    # DESKTOP_READOBJECTS | CREATEWINDOW | CREATEMENU | ENUMERATE | WRITEOBJECTS.
    # No switch or hook rights. Only this new desktop is ever enumerated.
    desk = checked(create_desktop(name, None, None, 0, 0x00C7, None))
    job = None
    proc, assigned = Process(), False
    try:
        c.set_last_error(0)
        job = checked(create_job(None, "Local\\" + name + "-job"))
        if c.get_last_error() == 183:  # ERROR_ALREADY_EXISTS
            raise RuntimeError("private job name is already in use")
        limits = JobLimits()
        limits.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        checked(set_job(job, 9, c.byref(limits), c.sizeof(limits)))
        si = Start()
        si.size, si.desktop = c.sizeof(si), "WinSta0\\" + name
        args = [str(exe), "--home", str(profile), "--mock-audio"]
        if window_size:
            args.extend(["--size", window_size])
        cmd = c.create_unicode_buffer(subprocess.list2cmdline(args))
        env = profile_env(profile)
        # CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED
        checked(start(str(exe), cmd, None, None, False, 0x08000404, env, str(exe.parent), c.byref(si), c.byref(proc)))
        checked(assign(job, proc.process))
        assigned = True
        if resume(proc.thread) == 0xFFFFFFFF:
            raise c.WinError(c.get_last_error())
        yield desk, proc
    finally:
        if proc.process and not assigned:
            terminate(proc.process, 99)  # never resumed if the job assignment failed
        if job:
            close(job)
        if proc.thread:
            close(proc.thread)
        if proc.process:
            wait(proc.process, 5000)
            close(proc.process)
        close_desktop(desk)


def window(desk, proc):
    found = []

    @ENUM
    def visit(h, unused):
        pid, rect = DWORD(), w.RECT()
        if owner(h, c.byref(pid)) and pid.value == proc.pid and visible(h) and client(h, c.byref(rect)):
            if rect.right >= 320 and rect.bottom >= 192:
                found.append((rect.right * rect.bottom, h, rect.right, rect.bottom))
        return True

    # A brand-new desktop has no windows until the renderer starts.
    c.set_last_error(0)
    if not enum_windows(desk, visit, 0) and c.get_last_error():
        raise c.WinError(c.get_last_error())
    return max(found)[1:] if found else None


def assert_running(proc):
    if wait(proc.process, 0) != 258:  # WAIT_TIMEOUT
        code = DWORD()
        checked(get_code(proc.process, c.byref(code)))
        raise RuntimeError(f"simulator exited early with code {code.value}")


def ensure_owner(h, proc):
    assert_running(proc)
    pid = DWORD()
    if not owner(h, c.byref(pid)) or pid.value != proc.pid:
        raise RuntimeError("test window no longer belongs to the isolated process")


def ping(h, proc):
    # WM_NULL. No input injection, window activation or screen reads.
    ensure_owner(h, proc)
    before = time.perf_counter_ns()
    ok = ping_window(h, 0, 0, 0, 0x23, 1800, c.byref(SIZE()))
    return round((time.perf_counter_ns() - before) / 1e6, 4) if ok else None


def proportional(proc, working):
    # The 3-bit ShareCount field saturates at seven. Keep the count of
    # saturated pages so the estimate is never mistaken for exact RSS or PSS.
    n = max(4096, working // PAGE + 2048)
    for _ in range(6):
        data = (SIZE * (n + 1))()
        if get_working_set(proc, data, c.sizeof(data)):
            count = data[0]
            if count > n:
                n = count + 2048
                continue
            hist = collections.Counter()
            for j in range(1, count + 1):
                record = data[j]
                hist[(record >> 5) & 7 if record & 0x100 else -1] += 1
            return {
                "pss_est_bytes": round(PAGE * sum(v / max(k, 1) for k, v in hist.items())),
                "resident_private_bytes": PAGE * hist[-1],
                "shared_sat_pages": hist[7], "shared_no_count_pages": hist[0],
                "sampled_resident_bytes": PAGE * count,
            }
        if c.get_last_error() != 24:  # ERROR_BAD_LENGTH
            raise c.WinError(c.get_last_error())
        n *= 2
    raise RuntimeError("working set changed too quickly to sample")


def measure(proc):
    checked_time = [U64() for _ in range(4)]
    handles, mem, io = DWORD(), Memory(), IO()
    mem.size = c.sizeof(mem)
    checked(get_times(proc, *(c.byref(n) for n in checked_time)))
    checked(get_handles(proc, c.byref(handles)))
    checked(get_memory(proc, c.byref(mem), mem.size))
    checked(get_io(proc, c.byref(io)))
    row = {
        "utc": now(), "cpu_ms": (checked_time[2].value + checked_time[3].value) / 1e4,
        "handles": handles.value, "gdi": gui_objects(proc, 0), "user": gui_objects(proc, 1),
        "working_bytes": mem.working, "peak_working_bytes": mem.peak,
        "private_commit_bytes": mem.private, "page_faults": mem.faults,
        "io_read_bytes": io.read_bytes, "io_write_bytes": io.write_bytes,
    }
    row.update(proportional(proc, mem.working))
    return row


def timings(delays):
    good = sorted(n for n in delays if n is not None)
    return {
        "pings": len(delays), "ping_timeouts": len(delays) - len(good),
        "ping_median_ms": statistics.median(good) if good else None,
        "ping_p95_ms": good[math.ceil(0.95 * len(good)) - 1] if good else None,
        "ping_max_ms": max(good, default=None),
    }


def summary(samples, all_pings):
    report = {"samples": len(samples), **timings(all_pings)}
    if not samples:
        return report
    first, last = samples[0], samples[-1]
    report["elapsed_s"] = last["elapsed_s"]
    if last["elapsed_s"] > first["elapsed_s"]:
        report["cpu_pct_one_core"] = round((last["cpu_ms"] - first["cpu_ms"])
                                           / (last["elapsed_s"] - first["elapsed_s"]) / 10., 5)
    for key in ("handles", "gdi", "user", "working_bytes", "pss_est_bytes", "resident_private_bytes",
                "private_commit_bytes", "shared_sat_pages", "shared_no_count_pages"):
        values = [v[key] for v in samples]
        report[key] = {"first": values[0], "last": values[-1], "delta": values[-1] - values[0],
                       "max": max(values), "min": min(values)}
    return report


def resize_test_client(found, proc, size):
    # Only the simulator copy on the test desktop. Leave all display modes alone.
    hwnd, old_width, old_height = found
    ensure_owner(hwnd, proc)
    get_rect = api(user, "GetWindowRect", w.BOOL, w.HWND, PTR)
    move = api(user, "SetWindowPos", w.BOOL, w.HWND, w.HWND, c.c_int, c.c_int,
               c.c_int, c.c_int, w.UINT)
    rect = w.RECT()
    checked(get_rect(hwnd, c.byref(rect)))
    width, height = map(int, size.split("x"))
    checked(move(hwnd, None, 0, 0, width + rect.right - rect.left - old_width,
                 height + rect.bottom - rect.top - old_height, 0x0216))


def monitor(args, dest, desk, proc, launch, report):
    found = None
    consecutive = 0
    while time.monotonic() - launch < 20:
        assert_running(proc)
        current = window(desk, proc)
        if current:
            report.setdefault("window_created_ms", round((time.monotonic() - launch) * 1000, 2))
        # Winit may initially create a window with the OS default bounds before
        # setting the requested 800x480 logical size on a scaled display.
        consecutive = consecutive + 1 if current and current == found else 0
        found = current
        if consecutive >= 4 and found:
            if args.resize_after_launch and "pre_resize_client" not in report:
                report["pre_resize_client"] = list(found[1:])
                resize_test_client(found, proc, args.resize_after_launch)
                consecutive = 0
            elif not report["requested_size"] or "%dx%d" % found[1:] == report["requested_size"]:
                break
        time.sleep(0.05)
    if not found or consecutive < 4:
        raise RuntimeError("no simulator window on the private desktop")
    hwnd, width, height = found
    if report["requested_size"] and "%dx%d" % (width,height) != report["requested_size"]:
        raise RuntimeError("requested client size was not applied")
    report.update(window_ready_ms=round((time.monotonic() - launch) * 1000, 2),
                  client_size=[width, height], first_ping_ms=ping(hwnd, proc))
    if report["first_ping_ms"] is None:
        raise RuntimeError("simulator window did not respond")
    last_geometry=None
    def observe():
        nonlocal last_geometry
        ensure_owner(hwnd,proc)
        rect=w.RECT()
        checked(client(hwnd,c.byref(rect)))
        current=window(desk,proc)
        geometry={"client":[rect.right,rect.bottom],"visible":bool(visible(hwnd)),
                  "minimized":bool(iconic(hwnd)),"same_window":bool(current and current[0]==hwnd),
                  "dpi":dpi(hwnd),"display":[metric(0),metric(1)],"monitors":metric(80)}
        if geometry!=last_geometry:
            last_geometry=geometry
            entry={"utc":now(),"from_start":round(time.monotonic()-launch,3),**geometry}
            with (dest/"geometry.jsonl").open("a",encoding="utf8") as f:
                f.write(json.dumps(entry)+"\n")
            report["last_geometry"]=entry
            report["geometry_records"]=report.get("geometry_records",0)+1
        return current
    observe()
    print(json.dumps(report), flush=True)
    rows, all_pings, pending = [], [], []
    origin = time.monotonic()
    next_sample, next_ping, end = origin, origin, origin + args.seconds
    with (dest / "samples.jsonl").open("x", encoding="utf-8") as fh:
        while True:
            due = min(next_sample, next_ping, end)
            delay = max(0, due - time.monotonic())
            if wait(proc.process, math.ceil(delay * 1000)) != 258:
                assert_running(proc)
            at = time.monotonic()
            final = at >= end
            if at >= next_ping or final:
                ms = ping(hwnd, proc)
                observe()
                all_pings.append(ms)
                pending.append(ms)
                next_ping += args.ping
            if at >= next_sample or final:
                observed=observe()
                if not observed or observed[0]!=hwnd:
                    raise RuntimeError("private simulator window unavailable")
                if observed != found and not args.track_resizes:
                    raise RuntimeError("client size changed during fixed-size trial")
                row = measure(proc.process)
                row["client_size"]=list(observed[1:])
                row.update(elapsed_s=round(time.monotonic() - origin, 4), **timings(pending))
                if rows:
                    previous = rows[-1]
                    delta = row["elapsed_s"] - previous["elapsed_s"]
                    row["cpu_pct_one_core"] = round((row["cpu_ms"] - previous["cpu_ms"]) / delta / 10., 5)
                rows.append(row)
                pending.clear()
                fh.write(json.dumps(row) + "\n")
                fh.flush()
                os.fsync(fh.fileno())
                report.update(summary(rows, all_pings))
                save(dest / "summary.json", report)
                print(json.dumps(row), flush=True)
                next_sample += args.sample
            if final:
                break
    ensure_owner(hwnd, proc)
    checked(post(hwnd, 0x0010, 0, 0))  # WM_CLOSE only to our simulator
    if wait(proc.process, 12000) != 0:
        raise RuntimeError("test simulator did not shut down within 12 seconds")
    result = DWORD()
    checked(get_code(proc.process, c.byref(result)))
    report["exit_code"] = result.value
    if result.value or report["ping_timeouts"]:
        raise RuntimeError("one or more responsiveness or shutdown checks failed")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", required=True, type=Path)
    ap.add_argument("--sha256", required=True, type=str.lower)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("--track-resizes",action="store_true",
                    help="Track size changes of the same visible HWND, retaining the exact launch check")
    ap.add_argument("--seconds", type=int, default=90)
    size_options = ap.add_mutually_exclusive_group()
    size_options.add_argument("--resize-after-launch", choices=("5120x1440", "1440x5120", "5120x1728"),
                              help="Resize only the test window before measuring a large client area")
    size_options.add_argument("--size", choices=("800x480","1024x600","1024x768","1280x720","1280x800","1920x1080","480x800"),
                    help="Require an exact native client size at launch and for every sample")
    ap.add_argument("--sample", type=int, default=15)
    ap.add_argument("--ping", type=int, default=5)
    args = ap.parse_args()
    checked(set_dpi(-4))
    if not 1 <= args.ping <= args.sample <= args.seconds <= 7 * 86400:
        raise SystemExit("require 1 <= ping <= sample <= seconds <= 604800")
    if args.exe.name.lower() != "deskpet-simulator.exe" or checksum(args.exe) != args.sha256:
        raise SystemExit("simulator name or SHA-256 mismatch")
    dest = args.out.resolve()
    dest.mkdir(exist_ok=False, parents=True)
    exe = dest / "DeskPet-Simulator.exe"
    shutil.copyfile(args.exe, exe)
    if checksum(exe) != args.sha256:
        raise SystemExit("copied simulator SHA-256 mismatch")
    profile = dest / "test-home"
    profile.mkdir()
    # Simulate completed local-only onboarding. No credentials, external services or input.
    config = {"setup": True, "config": {"mic": False, "camera": False, "share": False, "audio": False}}
    save(profile / "settings.json", config)
    report = {
        "started_utc": now(), "simulator_sha256": args.sha256, "status": "running",
        "requested_size": args.size or args.resize_after_launch,
        "resized_after_launch": bool(args.resize_after_launch),
        "track_resizes":args.track_resizes,
        "script_sha256": checksum(Path(__file__)), "requested_s": args.seconds,
        "sample_interval_s": args.sample, "ping_interval_s": args.ping,
        "mode": "inactive private desktop, mock audio, isolated idle profile",
        "os_build": sys.getwindowsversion().build, "page_size": PAGE,
        "pss_method": "resident private + shared pages / max(1, ShareCount), capped at 7",
        "responsiveness": "WM_NULL only; not frames or input-to-paint latency",
    }
    save(dest / "summary.json", report)
    try:
        launch = time.monotonic()
        with isolated(exe, profile, window_size=args.size) as (desk, proc):
            monitor(args, dest, desk, proc, launch, report)
        report["status"] = "passed"
    except BaseException as exc:
        report.update(status="failed", error_type=type(exc).__name__, winerror=getattr(exc, "winerror", None))
        raise
    finally:
        report["finished_utc"] = now()
        save(dest / "summary.json", report)
        print(json.dumps(report), flush=True)


if __name__ == "__main__":
    main()
