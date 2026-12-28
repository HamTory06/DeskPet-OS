#!/usr/bin/env python3
"""QA only. Crash one isolated QEMU child with a writable qcow2 overlay, then boot it again."""
import argparse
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
    p.add_argument("--report",type=Path,required=True)
    args=p.parse_args()
    work=args.work.resolve()
    output=args.report.resolve()
    if output.exists() or output.is_symlink():raise FileExistsError(output.name)
    output.parent.mkdir(parents=True,exist_ok=True)
    img=work/"pi.img"
    build.verify_layout(img)
    original=build.sha(img)
    first,_sep,_rest=(build.HERE/"probe.sh").read_text().partition("\ndisplay wlr-randr\n")
    if not _sep:raise RuntimeError("Guest preflight missing")
    candidate=build.SOURCE/"fixtures"/"next-momo"
    if not candidate.is_file() or candidate.is_symlink():raise RuntimeError("Build the QA candidate first")
    started=time.monotonic()
    with tempfile.TemporaryDirectory(dir=work,prefix="qa-crash-") as tmp:
        folder=Path(tmp)
        os.link(img,folder/"base.img")
        (folder/"kernel").symlink_to(work/"kernel",target_is_directory=True)
        guest=folder/"qa-state.qcow2"
        subprocess.run(["qemu-img","create","-q","-f","qcow2","-F","raw","-b","base.img",guest.name],cwd=folder,check=True)
        files={name:build.HERE/name for name in ("check.sh","inject.sh","guest_client.py")}
        ver,=(work/"kernel/usr/lib/modules").iterdir()
        archive=folder/"qemu-modules.tar"
        subprocess.run(["tar","-cf",str(archive),"-C",str(work/"kernel"),
                        "usr/lib/modules/"+ver.name],check=True)
        files.update({"qemu-modules.tar":archive,"next-momo":candidate,"probe.sh":folder/"probe.sh"})
        logs={}
        for phase in ("cut","restore"):
            script=first+"\nphase="+phase+"\n"+(build.HERE/"powercut_guest.sh").read_text()
            (folder/"probe.sh").write_text(script)
            print("POWER_TEST_PHASE",phase,flush=True)
            try:
                logs[phase]=vm.vm(folder,guest,"smoke",files,snapshot=False,mem=2900,
                    marker="DESKPET_TEST_OK smoke",timeout=810,
                    extra="systemd.unit=deskpet.target systemd.show_status=false systemd.default_timeout_start_sec=150s",
                    cut_marker="RUST_CUT_SQLITE_UPDATE" if phase=="cut" else None)
            finally:
                if (folder/"smoke.log").exists():
                    output.with_suffix("."+phase+".log").write_bytes((folder/"smoke.log").read_bytes())
        subprocess.run(["qemu-img","check","-f","qcow2","-q",guest.name],cwd=folder,check=True)
        if build.sha(img)!=original:raise ValueError("Reference image changed")
        if build.identity_marker(logs["cut"])!=build.identity_marker(logs["restore"]):
            raise ValueError("Unexpected machine identity")
        if "ARM_PENDING_UPDATE_AND_LINK_OK" not in logs["cut"] or "ARM_COMMITTED_BEFORE_CUT" not in logs["cut"]:
            raise RuntimeError("Crash injection was not in the intended transaction")
        matched=re.search(r"^ARM_POWER_LOSS_RECOVERY_OK (\{.*\})",logs["restore"],re.M)
        if not matched:raise RuntimeError("No recovery report")
        report={"platform":"QEMU aarch64, guest process killed, no power applied to hardware",
            "sha256":original,"unchanged":True,"qcow2":"clean after recovery boot",
            "seconds":round(time.monotonic()-started,1),
            "uncommittedWalBytes":int(re.search(r"ARM_UNCOMMITTED_WAL (\d+)",logs["cut"])[1]),
            "candidateSha256":build.sha(candidate),"result":json.loads(matched[1])}
        output.write_text(json.dumps(report,indent=2)+"\n")
        print("POWER_CUT_OK",report)


if __name__=="__main__":
    main()
