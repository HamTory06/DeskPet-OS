#!/usr/bin/env python3
"""Keep only status markers, counters and the test-only guest display captures."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import re
import struct


def collect(work, out, snapshots=True):
    out.mkdir(parents=True,exist_ok=True)
    summary={}
    identities={}
    for stage in ("prepare","check","install","probe","reboot","imager","arm-tests"):
        p=work/(stage+".log")
        if not p.is_file():
            continue
        raw=p.read_bytes()
        s=raw.decode("utf8","replace")
        s=re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]|\x1b\]104\x07","",s)
        shot=re.search(r"ARM_SCREENSHOT_BEGIN\s*(.*?)\s*ARM_SCREENSHOT_END",s,re.DOTALL)
        if shot:
            image=base64.b64decode("".join(shot[1].split()),validate=True)
            if not image.startswith(b"\x89PNG") or struct.unpack(">2I",image[16:24])!=(800,480):
                raise ValueError("Capture format error")
            if snapshots and stage in ("probe","reboot","imager"):
                name={"probe":"arm-initial.png","reboot":"arm-after-reboot.png","imager":"arm-imager.png"}[stage]
                (out/name).write_bytes(image)
            s=s.replace(shot[0],"")
        key=re.findall(r"MACHINE_ID_CHECK ([a-f0-9]{64})",s)
        if key:identities[stage]=key[0]
        reports=[]
        for line in s.splitlines():
            if re.match(r"^(DESKPET_|EXISTING_|TEST (?:START|FAILURE)|ARM_|KIOSK_OK|REBOOT_READBACK|"
                        r"ALSA_LOOP_OK|QT_DEVICE_OK|Ran [0-9]+ tests|OK$|DOCTOR_OK|POWER_|IMAGER_|UNITS_OK|REMOTE_SERVICE|"
                        r"ActiveState=|SubState=|MainPID=|NRestarts=|MemoryCurrent=|CPUUsageNSec=|"
                        r"status: |extended_status:|errors: \[\]|recoverable_errors: \{\}|0 loaded units|"
                        r"NO_BROWSER_|NATIVE_QT_|QT_WIDGETS|NATIVE_BASE|Native Qt |QA |SOAK_BEGIN |SOAK_SAMPLE |SOAK_SUMMARY |  Transform:|    480x800 |"
                        r"/boot/firmware/.*: OK$|/etc/.*: OK$|Noto Sans CJK KR|"
                        r"imagerfixture:1000:|\[ *[0-9.]+\] reboot: Power down)",line):
                reports.append(line.strip())
        summary[stage]={"events":reports,"log_sha256":hashlib.sha256(raw).hexdigest()}
        if stage in ("probe","reboot","imager"):
            if f"DESKPET_TEST_OK {stage}" not in reports:
                raise ValueError("Incomplete guest "+stage)
        if stage in ("prepare","check","install") and "DESKPET_VM_OK "+stage not in reports:
            raise ValueError("Missing VM status "+stage)
    if all(k in identities for k in ("probe","reboot","imager")):
        summary["identity"]={"same_after_reboot":identities["probe"]==identities["reboot"],
                             "distinct_first_boot":identities["probe"]!=identities["imager"]}
        if not all(summary["identity"].values()):
            raise ValueError("Bad first boot identity state")
    (out/"arm64-checks.json").write_text(json.dumps(summary,indent=2)+"\n",encoding="utf8")
    print("Collected",list(summary))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("work",type=Path)
    p.add_argument("out",type=Path)
    p.add_argument("--no-screens",action="store_true")
    a=p.parse_args()
    collect(a.work,a.out,not a.no_screens)
