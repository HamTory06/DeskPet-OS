"""Validate ARM64 Rust display selection in a fresh, offline QEMU guest."""
from __future__ import annotations

import argparse
import base64
import datetime
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import struct
import sys
import tarfile
import tempfile
import time

HERE = Path(__file__).resolve().parent
VIEWER = HERE.parents[1] / "vm-viewer"
sys.path.insert(0, str(VIEWER))
import vm_runtime as vm


TOUCH_CHECKS = ("tap", "aspect", "aspect-agent")


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def command(args, **kwargs):
    return subprocess.run(args, stdin=subprocess.DEVNULL, check=True, **kwargs)


def elf(path):
    require(path.is_file() and not path.is_symlink() and 4096 < path.stat().st_size < 64 << 20,
            "Use a locally built regular Linux arm64 executable")
    raw = path.read_bytes()
    require(raw[:6] == b"\x7fELF\x02\x01" and raw[18:20] == b"\xb7\0", "Wrong architecture")
    return raw


def prepare(work, options, result):
    verified = []
    for package in json.loads((VIEWER / "packages.json").read_text(encoding="utf8")):
        if package["scope"] != "guest":
            continue
        path = options.packages / package["name"]
        require(path.is_file() and not path.is_symlink() and path.stat().st_size == package["size"]
                and vm.digest(path) == package["sha256"], "Offline package lock mismatch")
        command(["dpkg-deb", "-x", path, work / "guest"])
        verified.append(path.name)
    require(len(verified) == 2, "Unexpected guest package set")
    (work / "guest-init").write_bytes((HERE / "guest.sh").read_bytes())
    (work / "viewer-qa").write_bytes(b"#\n" if options.check == "unit" else (HERE / "inside.py").read_bytes())
    with tarfile.open(work / "qa.tar", mode="w", format=tarfile.GNU_FORMAT) as tar:
        for item, origin in (("session-unit", options.device_tests), ("momo", options.preview)):
            if not origin:
                continue
            data = elf(origin)
            result[item + "_sha256"] = hashlib.sha256(data).hexdigest()
            if item == "momo" and options.preview_sha256:
                require(result[item + "_sha256"] == options.preview_sha256, "Unexpected preview digest")
            entry = tarfile.TarInfo(item)
            entry.size = len(data)
            entry.mode = 0o755
            tar.addfile(entry, io.BytesIO(data))
        fixtures = {} if options.check == "unit" else {"ratios-qa.py": "ratios.py"}
        if options.check == "routes":
            fixtures["wlr-randr"] = "connectors.py"
        if options.check in TOUCH_CHECKS:
            fixtures["tap-qa.py"] = "tap.py"
        for name, source in fixtures.items():
            data = (HERE / source).read_bytes().replace(b"\r\n", b"\n")
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            entry.mode = 0o755
            tar.addfile(entry, io.BytesIO(data))
    old, modules = vm.HERE, vm.MODULES
    try:
        vm.HERE = work
        if options.check in TOUCH_CHECKS:
            vm.MODULES = (*modules, "uinput")
        return vm.initramfs(work)
    finally:
        vm.HERE, vm.MODULES = old, modules


def create_overlay(work, base):
    drive = work / "qa.qcow2"
    require(not os.path.lexists(drive), "Overlay already exists")
    command(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", base, drive])
    info = json.loads(subprocess.check_output(["qemu-img", "info", "--output=json", "-f", "qcow2", drive]))
    require(info["full-backing-filename"] == str(base) and info["backing-filename-format"] == "raw"
            and info["virtual-size"] == vm.IMAGE_BYTES and info["format"] == "qcow2", "Check raw backing")
    return drive


def boot(work, kernel, archive, drive, options):
    memory = next(int(l.split()[1]) for l in Path("/proc/meminfo").read_text().splitlines()
                  if l.startswith("MemAvailable:"))
    require(memory > 10 * 1024 * 1024, "Need 10 GiB available memory")
    flags = ("console=ttyAMA0 root=/dev/vda2 rw panic=1 loglevel=3 quiet "
             "systemd.show_status=no systemd.unit=deskpet.target vt.global_cursor_default=0 "
             f"deskpet.display_qa=1 deskpet.check={options.check}")
    args = ["qemu-system-aarch64", "-machine", "virt,gic-version=3", "-cpu", "cortex-a76",
            "-accel", "tcg,thread=multi", "-smp", "3", "-m", str(options.ram_mib), "-nodefaults", "-no-user-config",
            "-nic", "none", "-audiodev", "none,id=silent", "-display", "none", "-monitor", "none",
            "-serial", "file:display.log", "-no-reboot",
            "-sandbox", "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny",
            "-object", "rng-builtin,id=random", "-device", "virtio-rng-pci,rng=random",
            "-kernel", kernel, "-initrd", archive, "-drive", f"if=virtio,format=qcow2,file={drive.name}",
            "-drive", "if=virtio,format=raw,file=qa.tar,readonly=on"]
    if options.with_openbot:
        flags += " deskpet.with_openbot=1"
    if options.capture:
        flags += " deskpet.capture=1"
    if options.inventory_only:
        flags += " deskpet.inventory=1"
    if options.preview:
        flags += " deskpet.preview=1"
    if options.hold_minutes:
        flags += " deskpet.hold_minutes=" + str(options.hold_minutes)
    if options.viewport:
        flags += " deskpet.viewport=" + options.viewport
    if options.check in ("kms", "routes", *TOUCH_CHECKS):
        size = "480x800" if options.check == "routes" else options.kms_native or options.viewport or "800x480"
        w, h = size.split("x")
        if mod := os.environ.get("QEMU_MODULE_DIR"):
            data = Path(mod).parents[2] / "share/qemu"
            if data.is_dir():
                args += ["-L", str(data)]
        args += ["-device", f"virtio-gpu-pci,xres={w},yres={h},max_outputs=1"]
    args += ["-append", flags]
    start = time.monotonic()
    try:
        base_timeout = 120 if options.check == "unit" else (950 if options.with_openbot else 560)
        command(args, cwd=work, capture_output=True, timeout=base_timeout + 90 * options.hold_minutes)
        success = True
    except (subprocess.TimeoutExpired, subprocess.CalledProcessError) as error:
        success = False
        print(type(error).__name__, (error.stderr or b"")[-400:].decode(errors="replace"))
    log = work / "display.log"
    stdout = log.read_bytes() if log.is_file() else b""
    events = []
    lines = stdout.decode(errors="replace").splitlines()
    frames = 0
    for line in lines:
        if options.capture and line.startswith("DISPLAY_PNG "):
            require(events and events[-1].get("event") == "frame", "Missing screenshot header")
            frame = events[-1]
            png = base64.b64decode(line[12:], validate=True)
            require(png.startswith(b"\x89PNG\r\n\x1a\n") and 128 < len(png) < 2 << 20
                    and hashlib.sha256(png).hexdigest() == frame["sha256"], "Damaged screenshot")
            w, h = struct.unpack_from(">II", png, 16)
            angle = frame["rotation"]
            require(f"{w}x{h}" == frame["size"] and angle in (0, 90, 270), "Image dimensions")
            frames += 1
            path = options.report.with_suffix(".frames") / f"{frames:02}-{w}x{h}-{angle}.png"
            with path.open("xb") as output:
                output.write(png)
            frame["file"] = path.name
        elif line.startswith("DISPLAY_QA "):
            events.append(json.loads(line[11:]))
            print(line, flush=True)
        elif line.startswith(("DISPLAY_", "test session::", "test result:")):
            print(line[:240], flush=True)
    if options.check == "unit":
        passed = [m[1] for line in lines if (m := re.fullmatch(r"test (session::[a-z_:0-9]+) \.\.\. ok", line))]
        ok = success and "DISPLAY_UNIT_OK" in lines and len(passed) >= 14
        ok = ok and any(l.startswith(f"test result: ok. {len(passed)} passed; 0 failed;") for l in lines)
        events.append(dict(event="unit", passed=len(passed), tests=passed))
    else:
        ok = success and bool(events) and events[-1].get("event") == "passed"
    if (options.check == "kms" and options.viewport in ("5120x1440", "1440x5120")
            and not options.inventory_only and options.kms_native in (None, options.viewport)):
        ok = ok and all(any(e.get("event") == label for e in events)
                        for label in ("superwide_agent_blocked", "superwide_confirmed", "os_status_display"))
    if options.hold_minutes:
        sample = [e for e in events if e["event"] == "hold_observation"]
        end = [e for e in events if e["event"] == "hold_end"]
        ok = ok and len(end) == 1 and end[0]["samePanel"] and end[0]["seconds"] >= options.hold_minutes * 60
        ok = ok and len(sample) == options.hold_minutes + 1 and all(
            s["mode"] == options.viewport and s["settingsUnchanged"] and s["elapsed"] >= i * 60
            for i, s in enumerate(sample))
    if options.check in TOUCH_CHECKS:
        ok = ok and any(e.get("event") == "touch_flow" and e.get("flow") == options.check for e in events)
    if options.with_openbot:
        ok = ok and any(e.get("event") == "greeting_on_device" and e.get("greeting") for e in events)
    if options.capture:
        ok = ok and frames > 0 and frames == sum(1 for v in events if v["event"] == "frame")
    if not ok and not events:
        print("No result, guest markers:", [l for l in lines if l.startswith("DISPLAY_")][-4:])
    return dict(elapsed_s=round(time.monotonic() - start, 2), events=events, passed=ok)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--image", type=Path, required=True)
    cli.add_argument("--sha256", required=True, help="Digest from the trusted local image build")
    cli.add_argument("--packages", type=Path, default=VIEWER / "packages")
    cli.add_argument("--work", type=Path, required=True, help="Private Linux scratch directory")
    cli.add_argument("--report", type=Path, required=True, help="A new JSON file outside the image")
    cli.add_argument("--check", choices=["unit", "headless", "kms", "routes", *TOUCH_CHECKS], required=True)
    cli.add_argument("--device-tests", type=Path, help="ARM64 device test ELF, required in unit mode only")
    cli.add_argument("--preview", type=Path, help="Optional ARM64 momo binary on a disposable overlay")
    cli.add_argument("--preview-sha256", help="Expected preview ELF digest")
    cli.add_argument("--capture", action="store_true", help="Clean guest greeting PNGs, one per orientation and size")
    cli.add_argument("--inventory-only", action="store_true", help="Check stock compositor API without changing settings")
    cli.add_argument("--kms-native", help="Optional virtual EDID native size differing from the requested viewport")
    cli.add_argument("--viewport", help="Optional virtual screen size, such as 1280x720")
    cli.add_argument("--with-openbot", action="store_true", help="Pair the installed AI, test on-device chat during a ratio change")
    cli.add_argument("--hold-minutes", type=int, default=0, help="Repeat superwide KMS checks each minute (1 to 30)")
    options = cli.parse_args()
    if options.hold_minutes:
        require(1 <= options.hold_minutes <= 30 and options.check == "kms"
                and options.viewport in ("5120x1440", "1440x5120")
                and not any((options.kms_native, options.inventory_only, options.with_openbot)),
                "Use a superwide KMS profile for the timed checks")
    options.ram_mib = 3584 if options.with_openbot else 2048
    if options.with_openbot:
        require(options.check == "aspect-agent" and not options.preview and not options.capture,
                "On-device inference needs the installed aspect-agent fixture without capture")
    require(sys.platform == "linux" and os.geteuid() != 0, "Use a non-root Linux user")
    if os.nice(0) < 19:
        os.nice(19 - os.nice(0))
    os.umask(0o077)
    require(not os.path.lexists(options.report), "Choose a new report filename")
    require(bool(options.preview) == bool(options.preview_sha256), "Supply a preview ELF and its trusted digest together")
    require(re.fullmatch(r"[0-9a-f]{64}", options.sha256), "A trusted raw SHA-256 is required")
    if options.capture:
        require(options.check != "unit" and not options.inventory_only, "Capture requires a full session test")
        options.report.with_suffix(".frames").mkdir(mode=0o700, exist_ok=False)
    if options.check == "unit":
        require(options.device_tests and not options.preview and not options.viewport and not options.inventory_only, "Only a test ELF is allowed")
    else:
        require(not options.device_tests, "Use --check unit for Rust test ELFs")
    require(options.check not in ("routes", *TOUCH_CHECKS) or not (options.viewport or options.inventory_only), "Fixed fixture size")
    require(not options.kms_native or options.check == "kms", "KMS required for a virtual EDID")
    for size in filter(None, (options.viewport, options.kms_native)):
        require(re.fullmatch(r"[1-9][0-9]{2,3}x[1-9][0-9]{2,3}", size), "Invalid size")
        w, h = map(int, size.split("x"))
        require(320 <= w <= 5120 and 240 <= h <= 5120 and w * h <= 4096 * 2160, "Viewport out of range")
    options.work.mkdir(mode=0o700, parents=True, exist_ok=True)
    require(not options.work.is_symlink() and options.work.stat().st_uid == os.getuid()
            and not options.work.stat().st_mode & 0o077, "Private scratch required")
    vm.verify_raw(options.image)
    base = options.image.resolve()
    require(vm.digest(base) == options.sha256, "Raw image digest mismatch")
    result = dict(started=datetime.datetime.now(datetime.timezone.utc).isoformat(), arch="aarch64",
                  guest_kernel=vm.KERNEL, external_nics=0, ram_mib=options.ram_mib, backend=options.check, with_openbot=options.with_openbot,
                  virtual_mode=options.viewport, kms_native=options.kms_native, preview=bool(options.preview), inventory_only=options.inventory_only, input_sha256=options.sha256)
    try:
        with tempfile.TemporaryDirectory(prefix="display-check-", dir=options.work.resolve()) as name:
            work = Path(name)
            kernel, archive = prepare(work, options, result)
            drive = create_overlay(work, base)
            result["test"] = boot(work, kernel, archive, drive, options)
            command(["qemu-img", "check", "-q", "-f", "qcow2", drive])
    finally:
        require(vm.digest(base) == options.sha256, "Backing image changed")
    result["unchanged"] = True
    result["completed"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
    with options.report.open("x", encoding="utf8") as handle:
        json.dump(result, handle, ensure_ascii=False, sort_keys=True, indent=2)
        handle.write("\n")
    if not result["test"]["passed"]:
        raise SystemExit("ARM_DISPLAY_QA_FAILED")
    print("ARM_DISPLAY_QA_OK")


if __name__ == "__main__":
    main()
