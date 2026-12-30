"""Exercise the release-to-release app upgrade, rejection and rollback in a temporary VM."""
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
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "builder"))
import build
import vm

PRIOR = "69c31c8a0c8d295111fbf4543cf7162739a731b4bb788cc6d89801a7815cbd6e"
CURRENT = "72614affa7ad9452426d94be2e0724a05820128f99aeae878533ef6feed32417"
STEPS = [
    "boot", "before", "verified", "declined-upgrade", "still-original", "accepted-upgrade", "upgraded",
    "boot", "upgraded-reboot", "user-only", "engine-check", "edited", "declined-rollback", "still-upgraded",
    "accepted-rollback", "rolled-back", "boot", "rollback-reboot",
]


def need(value, detail):
    if not value:
        raise ValueError(detail)


def run(a):
    os.umask(0o077)
    source = a.previous.resolve(strict=True)
    app = a.install.resolve(strict=True) / "payload/momo"
    need(os.getuid() != 0 and source.is_file() and not a.previous.is_symlink(), "ordinary user and raw image required")
    need(source.stat().st_size == 4831838208 and build.sha(source) == PRIOR, "use the original 1.0.4 raw image")
    need(app.is_file() and not app.is_symlink() and build.sha(app) == CURRENT, "use the 1.0.5 installer")
    need(not a.out.exists() and not a.out.is_symlink(), "choose an unused output folder")
    build.verify_layout(source)
    kernel = a.kernel.resolve(strict=True)
    version, = (kernel / "usr/lib/modules").iterdir()
    need((version / "modules.dep").is_file(), "use a completed offline builder kernel directory")
    a.out.mkdir(parents=True)
    start = datetime.datetime.now(datetime.timezone.utc).isoformat()
    rows, boots = [], []
    with tempfile.TemporaryDirectory(dir=source.parent, prefix="upgrade-qa-") as tmp:
        work = Path(tmp)
        (work / "kernel").symlink_to(kernel, target_is_directory=True)
        os.link(source, work / "original.img")
        overlay = work / "qa-state.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw",
                        "-b", "original.img", overlay.name], cwd=work, check=True)
        modules = work / "modules.tar"
        subprocess.run(["tar", "-cf", str(modules), "-C", str(kernel),
                        "usr/lib/modules/" + version.name], check=True)
        script = work / "probe.sh"
        script.write_text(
            "#!/bin/bash\nset -euo pipefail\n"
            "export LANG=C.UTF-8 LC_ALL=C.UTF-8 PYTHONDONTWRITEBYTECODE=1\n"
            "export SYSTEMD_PAGER=cat SYSTEMD_COLORS=0\n"
            "cd /usr/local/share/deskpet-probe\npython3 -Bu - <<'QA_GUEST'\n"
            + (HERE / "guest.py").read_text(encoding="utf8") + "\nQA_GUEST\n", encoding="utf8")
        files = {"inject.sh": build.HERE / "inject.sh", "probe.sh": script,
                 "check.sh": build.HERE / "check.sh", "guest_client.py": build.HERE / "guest_client.py",
                 "qemu-modules.tar": modules, "next-momo": app}
        for phase in ("apply", "return", "verify"):
            log = a.out / (phase + ".uart.log")
            marker = "DESKPET_TRANSITION_OK " + phase
            t = time.monotonic()
            output = vm.vm(work, overlay, "smoke", files, live_log=log, mem=3584, timeout=900,
                           extra="systemd.unit=deskpet.target systemd.show_status=false "
                                 "systemd.default_timeout_start_sec=150s momo.transition=" + phase,
                           marker=marker)
            need(output.count(marker) == 1 and "reboot: Power down" in output, "missing shutdown")
            events = [json.loads(line) for line in re.findall(r"^MOMO_TRANSITION (\{.*\})", output, re.M)]
            need(events[0] == {"step": "boot", "phase": phase}, "wrong phase")
            rows.extend(events)
            subprocess.run(["qemu-img", "check", "-q", "-f", "qcow2", overlay.name], cwd=work, check=True)
            boots.append(dict(phase=phase, elapsed_s=round(time.monotonic()-t, 2),
                              consoleSha256=build.sha(log), guestPoweroff=True, overlayClean=True))
            print("Completed", phase, [v["step"] for v in events], flush=True)
        need([e["step"] for e in rows] == STEPS, "missing result")
        need(len({e["item"] for e in rows if "item" in e}) == 1, "the meeting identifier changed")
        need(len({e["at"][:10] for e in rows if "at" in e}) == 1, "the meeting date changed")
        need(build.sha(source) == PRIOR and build.sha(app) == CURRENT, "input changed")
    result = dict(startUtc=start, endUtc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  previousRawSha256=PRIOR, candidateMomoSha256=CURRENT, inputUnchanged=True,
                  scope="QEMU AArch64 disposable app-only update with an ephemeral signing key",
                  externalNICs=0, physicalDevices=0, boots=boots, observations=rows)
    with (a.out / "result.json").open("x", encoding="utf8") as f:
        json.dump(result, f, indent=2, ensure_ascii=False)
        f.write("\n")
    print("RELEASE_TRANSITION_PASSED")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("previous", "install", "kernel", "out"):
        parser.add_argument("--" + key, type=Path, required=True)
    run(parser.parse_args())
