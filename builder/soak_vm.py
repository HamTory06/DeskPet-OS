#!/usr/bin/env python3
"""Exercise the installed native assistant, database and Rust display on a throwaway VM overlay."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import build
import vm


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--work",type=Path,required=True)
    p.add_argument("--seconds",type=int,default=3600)
    p.add_argument("--interval",type=int,default=300)
    p.add_argument("--report",type=Path,required=True)
    a=p.parse_args()
    if not 15<=a.seconds<=86400 or not 10<=a.interval<=1800:
        p.error("Duration 15–86400 and interval 10–1800 seconds")
    work=a.work.resolve()
    img=work/"pi.img"
    build.verify_layout(img)
    base_sha=build.sha(img)
    out=a.report.resolve()
    if out.exists():
        p.error("Please preserve the existing report and choose another name")
    out.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=work,prefix="endurance-") as path:
        tmp=Path(path)
        os.link(img,tmp/"guest.img")
        (tmp/"kernel").symlink_to(work/"kernel",target_is_directory=True)
        header,sep,_=(build.HERE/"probe.sh").read_text().partition("# Native service acceptance.")
        if not sep:
            raise ValueError("Probe preflight missing")
        (tmp/"probe.sh").write_text(header+f"\nduration={a.seconds}\ninterval={a.interval}\n"+
                                    (build.HERE/"soak_guest.sh").read_text())
        inject=(build.HERE/"inject.sh").read_text()
        if inject.count("RuntimeMaxSec=660")!=1:
            raise ValueError("Unknown guest deadline")
        (tmp/"inject.sh").write_text(inject.replace("RuntimeMaxSec=660",f"RuntimeMaxSec={a.seconds+690}"))
        version,=(work/"kernel/usr/lib/modules").iterdir()
        if not (version/"modules.dep").is_file():
            raise ValueError("Complete the standard build and virtual boot checks first")
        archive=tmp/"qemu-modules.tar"
        subprocess.run(["tar","-cf",str(archive),"-C",str(work/"kernel"),
                        "usr/lib/modules/"+version.name],check=True)
        files={"inject.sh":tmp/"inject.sh","probe.sh":tmp/"probe.sh",
               "check.sh":build.HERE/"check.sh","guest_client.py":build.HERE/"guest_client.py","qemu-modules.tar":archive}
        start=time.monotonic()
        live=out.with_suffix(".uart.log")
        log=vm.vm(tmp,tmp/"guest.img","smoke",files,timeout=a.seconds+1000,snapshot=True,live_log=live,mem=2304,
                      extra="systemd.unit=deskpet.target systemd.show_status=false systemd.default_timeout_start_sec=150s",
                      marker="DESKPET_TEST_OK smoke")
        rows=re.findall(r"^SOAK_(BEGIN|SAMPLE|SUMMARY) (\{.*\})",log,re.M)
        records=[json.loads(s) for kind,s in rows if kind=="SAMPLE"]
        end,=[json.loads(s) for kind,s in rows if kind=="SUMMARY"]
        first,=[json.loads(s) for kind,s in rows if kind=="BEGIN"]
        if (end["seconds"]<a.seconds or end["cycles"]!=len(records) or
                end["restarts"] or "ARM_RUST_END_FRAME_OK" not in log):
            raise ValueError("Incomplete endurance evidence")
        image=re.search(r"ARM_SOAK_SCREEN_BEGIN\s+(.*?)\s+ARM_SOAK_SCREEN_END",log,re.S)
        shot=base64.b64decode("".join(image.group(1).split()),validate=True)
        out.with_suffix(".png").write_bytes(shot)
        if build.sha(img)!=base_sha:raise ValueError("Reference image changed")
        result=dict(guest="QEMU AArch64, no NIC or hardware devices",monitor="Rust + Wayland + AF_UNIX",
                    hostSecondsIncludingBoot=round(time.monotonic()-start,2),imageSha256=base_sha,
                    logSha256=hashlib.sha256(live.read_bytes()).hexdigest(),
                    started=first,finished=end,samples=records)
        out.write_text(json.dumps(result,indent=2)+"\n")
        print("PASS",end)


if __name__=="__main__":
    main()
