#!/usr/bin/env python3
"""Boot the actual installed graph and language model on a private ARM64 overlay."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

import build
import vm


def run(work, report):
    image = work/"pi.img"
    build.verify_layout(image)
    if image.is_symlink() or report.exists() or report.is_symlink():
        raise ValueError("Use a regular image and new evidence path")
    report.parent.mkdir(exist_ok=True, parents=True)
    live = report.with_suffix(".uart.log")
    if live.exists():
        raise ValueError("Preserve the previous serial log")
    before=build.sha(image)
    with tempfile.TemporaryDirectory(prefix="agent-qa-",dir=work) as w:
        w=Path(w)
        os.link(image,w/"guest.img")
        (w/"kernel").symlink_to(work/"kernel",target_is_directory=True)
        src=build.HERE
        injection=(src/"inject.sh").read_text()
        if injection.count("RuntimeMaxSec=660")!=1:
            raise ValueError("Guest guard has changed")
        (w/"inject.sh").write_text(injection.replace("RuntimeMaxSec=660","RuntimeMaxSec=1550"))
        version,=(work/"kernel/usr/lib/modules").iterdir()
        if not (version/"modules.dep").is_file():
            raise ValueError("Build kernel modules have not been indexed")
        archive=w/"qemu-modules.tar"
        subprocess.run(["tar","-cf",str(archive),"-C",str(work/"kernel"),
                        "usr/lib/modules/"+version.name],check=True)
        start=time.monotonic()
        files={"qemu-modules.tar":archive, "check.sh":src/"check.sh", "inject.sh":w/"inject.sh",
               "probe.sh":src/"openbot_guest.sh", "guest_client.py":src/"guest_client.py"}
        log=vm.vm(w,w/"guest.img","smoke",files,snapshot=True,mem=3584,timeout=1900,live_log=live,
                  extra="systemd.unit=deskpet.target systemd.show_status=false systemd.default_timeout_start_sec=140s",
                  marker="DESKPET_TEST_OK smoke")
        if build.sha(image)!=before:
            raise RuntimeError("Reference image changed")
        steps=[json.loads(row.removeprefix("MOMO_LAB ")) for row in log.splitlines() if row.startswith("MOMO_LAB ")]
        if [v["step"] for v in steps]!=["dormant","pair-denied","paired","chat","manual-only","ack-current","ack-current","active","released"]:
            raise ValueError("Missing steps in guest log")
        out={"imageSha256":before,"guest":"ARM64 cortex-a76 QEMU 3584 MiB, no NIC, snapshot",
             "engine":"OpenBot / LangGraph","model":"Qwen3-0.6B-Q8_0","hardware":False,
             "logSha256":hashlib.sha256(live.read_bytes()).hexdigest(),
             "hostSecondsIncludingBoot":round(time.monotonic()-start,3),"steps":steps}
        with report.open("x",encoding="utf8") as f:
            f.write(json.dumps(out,indent=2,ensure_ascii=False)+"\n")
        print("PASS",before,[v["step"] for v in steps])


if __name__=="__main__":
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--work",type=Path,required=True)
    ap.add_argument("--report",type=Path,required=True)
    args=ap.parse_args()
    run(args.work.resolve(),args.report.absolute())
