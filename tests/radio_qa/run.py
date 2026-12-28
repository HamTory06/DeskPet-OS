"""Check DeskPet's Wi-Fi settings and recovery on a synthetic network in a disposable ARM VM.

The guest only has mac80211_hwsim. No external NICs, host devices or shares.
Run as an unprivileged Linux user against an unconfigured DeskPet OS raw image.
"""
from __future__ import annotations

import argparse
import datetime
import json
import os
from pathlib import Path
import re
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


def prepare(work, packages):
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
    (work / "viewer-qa").write_bytes((HERE / "inside.py").read_bytes())
    old_directory, old_modules = vm.HERE, vm.MODULES
    try:
        vm.HERE = work
        vm.MODULES = (*old_modules, "libarc4", "cfg80211", "mac80211", "cmac", "ccm", "mac80211_hwsim")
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


def boot(work, kernel, rd, overlay, restore):
    free = next(int(row.split()[1]) for row in Path("/proc/meminfo").read_text().splitlines()
                if row.startswith("MemAvailable:"))
    need(free > 8*1024*1024, "Require more than 8 GiB available RAM")
    # -nodefaults and -nic none apply on both boots. Only a private qcow2 volume is writable.
    cmdline = ("console=ttyAMA0 panic=1 loglevel=3 root=/dev/vda2 rw deskpet.radio_qa=1 "
               "systemd.unit=deskpet.target systemd.show_status=no net.ifnames=0")
    if restore:
        cmdline += " deskpet.radio_restore=1"
    args = ["qemu-system-aarch64", "-machine", "virt,gic-version=3", "-cpu", "cortex-a76",
            "-accel", "tcg,thread=multi", "-smp", "4", "-m", "2048", "-nodefaults", "-no-user-config",
            "-nic", "none", "-audiodev", "none,id=silent", "-monitor", "none", "-display", "none",
            "-serial", "stdio", "-no-reboot",
            "-sandbox", "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny",
            "-object", "rng-builtin,id=random", "-device", "virtio-rng-pci,rng=random",
            "-kernel", kernel, "-initrd", rd, "-drive", f"if=virtio,format=qcow2,file={overlay.name},cache=writeback",
            "-append", cmdline]
    start = time.monotonic()
    print("ARM64 guest", 2 if restore else 1, "starting", flush=True)
    # Keep the serial console transient. Only explicit numeric and status fields are retained.
    output = run(args, cwd=work, capture_output=True, timeout=720).stdout
    events = []
    for raw in output.splitlines():
        if not raw.startswith(b"RADIO_EVENT "):
            continue
        event = json.loads(raw[12:])
        need(all(isinstance(v, (bool, int, float)) or k in {"event", "reason", "network_manager", "mode"}
                 and isinstance(v, str) and re.fullmatch(r"[a-zA-Z_0-9.-]{1,64}", v)
                 for k, v in event.items()), "Unrecognised serial data")
        print(json.dumps(event, sort_keys=True), flush=True)
        events.append(event)
    passed = bool(events and events[-1]["event"] == "passed")
    return dict(guest_boot=2 if restore else 1, elapsed_s=round(time.monotonic()-start, 2),
                events=events, passed=passed)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--image", type=Path, required=True, help="Unconfigured raw DeskPet OS 1.0 image")
    p.add_argument("--packages", type=Path, default=VIEWER / "packages", help="Viewer's offline guest packages")
    p.add_argument("--work", type=Path, required=True, help="Private Linux scratch directory")
    p.add_argument("--report", type=Path, required=True, help="New, sanitised JSON report")
    p.add_argument("--require-first-list", action="store_true",
                   help="Report a failure if the first app request needed a manual refresh")
    a = p.parse_args()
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
    digest = vm.digest(base)
    result = dict(started=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  arch="aarch64", guest_kernel=vm.KERNEL, external_nics=0, ram_mib=2048,
                  backend="mac80211_hwsim", implementation="Rust", physical_wifi=False,
                  input_sha256=digest, boots=[])
    try:
        with tempfile.TemporaryDirectory(prefix="netqa-", dir=a.work.resolve()) as temp:
            work = Path(temp)
            kernel, rd = prepare(work, a.packages)
            overlay = make_overlay(work, base)
            for restore in (False, True):
                result["boots"].append(boot(work, kernel, rd, overlay, restore))
                run(["qemu-img", "check", "-q", "-f", "qcow2", overlay])
                if not result["boots"][-1]["passed"]:
                    break
    finally:
        need(vm.digest(base) == digest, "Base image changed")
    listing = next((e for e in result["boots"][0]["events"] if e.get("event") == "settings_list"), {})
    first_ok = listing.get("seen") is True and listing.get("protected") is True
    passed = (len(result["boots"]) == 2 and all(v["passed"] for v in result["boots"])
              and (first_ok or not a.require_first_list))
    result.update(unchanged=True, passed=passed, first_list_ready=first_ok,
                  require_first_list=a.require_first_list,
                  completed=datetime.datetime.now(datetime.timezone.utc).isoformat())
    with a.report.open("x", encoding="utf8") as out:
        json.dump(result, out, ensure_ascii=False, indent=2, sort_keys=True)
        out.write("\n")
    if not passed:
        raise SystemExit("ARM_RADIO_QA_FAILED: review the sanitised report")
    print("ARM_RADIO_QA_OK")


if __name__ == "__main__":
    main()
