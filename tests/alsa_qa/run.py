"""Check app PCM conversion inside an offline, audio-less QEMU guest with snd-aloop."""
from __future__ import annotations

import argparse
import base64
import datetime
import json
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
VIEWER = HERE.parents[1] / "vm-viewer"
sys.path.insert(0, str(VIEWER))
import vm_runtime as vm


def need(valid, message):
    if not valid:
        raise RuntimeError(message)


def run(args, **kw):
    return subprocess.run(args, check=True, stdin=subprocess.DEVNULL, **kw)


def prepare(work, packages, binary):
    """Reuse the viewer's pinned ARM64 kernel, BusyBox and user-space initramfs builder."""
    verified = []
    for package in json.loads((VIEWER / "packages.json").read_text(encoding="utf-8")):
        if package["scope"] != "guest":
            continue
        path = packages / package["name"]
        need(path.is_file() and not path.is_symlink(), "Missing regular guest package")
        need(path.stat().st_size == package["size"] and vm.digest(path) == package["sha256"],
             "Guest package verification failed")
        run(["dpkg-deb", "-x", path, work / "guest"])
        verified.append(path.name)
    need(len(verified) == 2, "Unexpected list of guest packages")
    # Only this invocation uses a different init and QA payload. There is no desktop viewer.
    (work / "guest-init").write_bytes((HERE / "guest.sh").read_bytes())
    # The initramfs text packer normalises CRLF. Preserve ELF bytes as base64.
    fixture = (HERE / "inside.py").read_bytes() if binary is None else base64.b64encode(binary)
    (work / "viewer-qa").write_bytes(fixture)
    old_directory, old_modules = vm.HERE, vm.MODULES
    try:
        vm.HERE = work
        vm.MODULES = (*old_modules, "soundcore", "snd", "snd-timer", "snd-pcm", "snd-aloop")
        return vm.initramfs(work)
    finally:
        vm.HERE, vm.MODULES = old_directory, old_modules


def make_overlay(work, base):
    overlay = work / "state.qcow2"
    need(not os.path.lexists(overlay), "New overlay required")
    run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", base, overlay])
    info = json.loads(subprocess.check_output(["qemu-img", "info", "-f", "qcow2", "--output=json", overlay]))
    need(info["format"] == "qcow2" and info["full-backing-filename"] == str(base)
         and info["backing-filename-format"] == "raw" and info["virtual-size"] == vm.IMAGE_BYTES,
         "Unexpected backing file")
    return overlay


def boot(work, kernel, rd, overlay, rust, compare):
    free = next(int(x.split()[1]) for x in Path("/proc/meminfo").read_text().splitlines() if x.startswith("MemAvailable:"))
    need(free > 8*1024*1024, "Require more than 8 GiB available RAM")
    cmdline = "console=ttyAMA0 panic=1 loglevel=3 root=/dev/vda2 ro deskpet.alsa_qa=1 quiet"
    if rust:
        cmdline += " deskpet.alsa_rust=1"
        if compare:
            cmdline += " deskpet.alsa_compare=1"
    args = ["qemu-system-aarch64", "-machine", "virt,gic-version=3", "-cpu", "cortex-a76",
            "-accel", "tcg,thread=multi", "-smp", "3", "-m", "1536", "-nodefaults", "-no-user-config",
            "-nic", "none", "-audiodev", "none,id=silent", "-monitor", "none", "-display", "none",
            "-serial", "stdio", "-no-reboot",
            "-sandbox", "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny",
            "-object", "rng-builtin,id=random", "-device", "virtio-rng-pci,rng=random",
            "-kernel", kernel, "-initrd", rd, "-drive", f"if=virtio,format=qcow2,file={overlay.name},cache=writeback",
            "-append", cmdline]
    start = time.monotonic()
    output = run(args, cwd=work, capture_output=True, timeout=130).stdout
    events = []
    for raw in output.splitlines():
        if raw.startswith(b"PCM_QA "):
            event = json.loads(raw[7:])
            print(json.dumps(event), flush=True)
            events.append(event)
    runs = [event for event in events if event["event"] == "cycle"]
    passed = (len(runs) == 3 and events[-1]["event"] == "passed"
              and all(event.get("verified") is True for event in runs))
    if compare:
        comparisons = [v for v in events if v["event"] == "guarded_cycle"]
        passed = passed and len(comparisons)==3 and all(v.get("verified") is True for v in comparisons)
    return dict(elapsed_s=round(time.monotonic()-start, 2), passed=passed, events=events)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--image", type=Path, required=True, help="Unconfigured raw DeskPet OS 1.0 image")
    p.add_argument("--packages", type=Path, default=VIEWER / "packages", help="Viewer's offline guest packages")
    p.add_argument("--work", type=Path, required=True, help="Private Linux scratch directory")
    p.add_argument("--rust-binary", type=Path,
                   help="Trusted ARM64 Linux alsa_qa from rust/device/examples. Omit only for old Python images.")
    p.add_argument("--compare-edges", action="store_true", help="Also test the identical pattern between silent intervals")
    p.add_argument("--report", type=Path, required=True, help="New, sanitised JSON report")
    a = p.parse_args()
    need(not a.compare_edges or a.rust_binary is not None, "Rust binary required for the additional comparison")
    need(sys.platform == "linux" and os.geteuid() != 0, "Use an unprivileged Linux account")
    os.umask(0o077)
    if os.nice(0) < 19:
        os.nice(19-os.nice(0))
    need(not os.path.lexists(a.report), "Choose a new report file")
    a.work.mkdir(mode=0o700, parents=True, exist_ok=True)
    need(not a.work.is_symlink() and a.work.stat().st_uid == os.getuid()
         and not a.work.stat().st_mode & 0o077, "Use a private scratch directory")
    vm.verify_raw(a.image)
    base = a.image.resolve()
    binary = None
    if a.rust_binary is not None:
        src = a.rust_binary
        need(src.is_file() and not src.is_symlink() and 4096 < src.stat().st_size < 32 << 20,
             "Expected a regular ARM64 test binary")
        binary = src.read_bytes()
        need(binary[:6] == b"\x7fELF\x02\x01" and binary[18:20] == b"\xb7\0", "Wrong test ABI")
    digest = vm.digest(base)
    result = dict(started=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  arch="aarch64", guest_kernel=vm.KERNEL, external_nics=0, ram_mib=1536,
                  backend="snd-aloop", physical_audio=False, input_sha256=digest)
    if binary is not None:
        result.update(implementation="Rust", test_binary_sha256=hashlib.sha256(binary).hexdigest())
    else:
        result.update(implementation="Python")
    try:
        with tempfile.TemporaryDirectory(prefix="pcmqa-", dir=a.work.resolve()) as temp:
            work = Path(temp)
            kernel, rd = prepare(work, a.packages, binary)
            overlay = make_overlay(work, base)
            result["test"] = boot(work, kernel, rd, overlay, binary is not None, a.compare_edges)
            run(["qemu-img", "check", "-q", "-f", "qcow2", overlay])
    finally:
        need(vm.digest(base) == digest, "Base image changed")
    result.update(unchanged=True, completed=datetime.datetime.now(datetime.timezone.utc).isoformat())
    with a.report.open("x", encoding="utf8") as out:
        json.dump(result, out, ensure_ascii=False, indent=2, sort_keys=True)
        out.write("\n")
    if not result["test"]["passed"]:
        raise SystemExit("ARM_ALSA_QA_FAILED: review the numeric report before accepting this build")
    print("ARM_ALSA_QA_OK")


if __name__ == "__main__":
    main()
