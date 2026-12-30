"""Exercise the installed assistant's access policy in a fresh, disconnected ARM64 snapshot."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "builder"))
import build
import vm


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def run(work, image_sha256, report, notebook=None, exercise=None, adapter=None):
    os.umask(0o077)
    work = work.resolve(strict=True)
    image = work / "pi.img"
    require(os.getuid()!=0 and not image.is_symlink() and image.is_file(), "use a private image file")
    require(not report.exists() and not report.is_symlink(), "use a fresh report path")
    build.verify_layout(image)
    require(build.sha(image)==image_sha256, "image checksum")
    questions=json.loads((HERE/"owner_cases.json").read_bytes())
    require(list(questions)==["ko","en","ja","zh-CN"] and all(len(c)==31 for c in questions.values()),
            "coverage fixtures")
    script_name = ("adapter_guest.py" if adapter else "interaction_guest.py" if exercise
                   else "operations_guest.py" if notebook else "permissions_guest.py")
    fixture=HERE/("owner_cases.json" if script_name=="permissions_guest.py" else script_name)
    code=(HERE/script_name).read_text(encoding="utf8")
    if notebook:
        require(notebook in questions, "known UI language")
    guest="""#!/bin/bash
set -euo pipefail
grep -qw deskpet.owner_check=1 /proc/cmdline
grep -qw deskpet.mode=smoke /proc/cmdline
grep -qa linux,dummy-virt /sys/firmware/devicetree/base/compatible
test -b /dev/vda2
test ! -e /dev/vdc
export LANG=C.UTF-8 PYTHONPATH=/usr/local/share/deskpet-probe
python3 -B -u - <<'CHECK_ORDINARY_ACTIONS'
""" + code + "\nmain("+repr(adapter or exercise or notebook or questions)+")\nCHECK_ORDINARY_ACTIONS\necho 'DESKPET_TEST_OK smoke'\n"
    require(guest.count("\nCHECK_ORDINARY_ACTIONS\n")==1, "script delimiter")
    start=time.monotonic()
    uart=report.with_suffix(".uart.log")
    with tempfile.TemporaryDirectory(dir=work,prefix="policy-") as tmp:
        folder=Path(tmp)
        os.link(image,folder/"guest.img")
        (folder/"kernel").symlink_to(work/"kernel",target_is_directory=True)
        version,=(work/"kernel/usr/lib/modules").iterdir()
        require((version/"modules.dep").is_file(), "kernel module index")
        modules=folder/"qemu-modules.tar"
        subprocess.run(["tar","-cf",str(modules),"-C",str(work/"kernel"),
                        "usr/lib/modules/"+version.name],check=True)
        script=folder/"survey.sh"
        script.write_text(guest,encoding="utf8")
        sources={"qemu-modules.tar":modules,"probe.sh":script,"check.sh":build.HERE/"check.sh",
                 "inject.sh":build.HERE/"inject.sh","guest_client.py":build.HERE/"guest_client.py"}
        output=vm.vm(folder,folder/"guest.img","smoke",sources,mem=3584,timeout=880,snapshot=True,live_log=uart,
                     extra="systemd.unit=deskpet.target systemd.show_status=false deskpet.owner_check=1",
                     marker="DESKPET_TEST_OK smoke")
    require(build.sha(image)==image_sha256 and "reboot: Power down" in output,"guest shutdown and image")
    rows=[json.loads(line[9:]) for line in output.splitlines() if line.startswith("RULES_OK ")]
    if adapter:
        require(len(rows)==1 and rows[0]["profile"]==adapter and rows[0]["preferencesUnchanged"]
                and rows[0]["noCredentials"] and rows[0]["requests"]==["models"]*2+["chat"]*5, "local provider")
    elif exercise:
        require(len(rows)==1 and rows[0]["scenario"]==exercise and rows[0]["receipts"],"missing exercise")
        require(rows[0]["preferencesUnchanged"] and rows[0]["integrity"] and not rows[0]["inference"],
                "exercise did not preserve state")
    elif notebook:
        require(len(rows)==1 and rows[0]["language"]==notebook, "expected language")
        row=rows[0]
        require(row["preferencesUnchanged"] and row["integrity"] and not row["inference"], "offline state")
        require(row["finalKinds"]==["alarm","briefing","event","memory","note","timer"],"unexpected final list")
        require([e["action"] for e in row["turns"]]==[
            "add-event","set-lead","move","add-task","rename","finish","reopen","decline-delete",
            "approve-delete","add-note","add-memory","add-alarm","add-briefing","add-timer","read-note-id"
        ],"incomplete conversation")
        require([e["vote"] for e in row["turns"] if e["vote"] is not None]==[False,True],"wrong vote order")
    else:
        require([r["language"] for r in rows]==list(questions), "all locales")
        for row in rows:
            require(row["refused"]==list(questions[row["language"]]) and row["settingsBefore"]==row["settingsAfter"]
                    and len(row["reads"])==15 and len(set(row["displayed"]))==27, "reported operations")
    data=dict(guest="ARM64 snapshot, application service and native panel",physicalDevices=False,externalNICs=0,
              elapsedSeconds=round(time.monotonic()-start,2),checks=rows,originalUnchanged=True,
              imageSha256=image_sha256,uartSha256=build.sha(uart),fixtureSha256=build.sha(fixture))
    with report.open("x",encoding="utf8") as f:
        json.dump(data,f,indent=2)
        f.write("\n")
    if adapter:
        print("ADAPTER_OK",adapter,len(rows[0]["turns"]))
        return
    if exercise:
        print("INTERACTION_OK",exercise,len(rows[0]["receipts"]))
        return
    if notebook:
        print("NOTEBOOK_OPERATIONS_OK",notebook,len(rows[0]["turns"]))
        return
    print("OWNER_RULES_OK",len(rows),"locales",sum(len(row["refused"]) for row in rows),"denials")


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work",required=True,type=Path)
    parser.add_argument("--sha256",required=True)
    parser.add_argument("--report",required=True,type=Path)
    kind=parser.add_mutually_exclusive_group()
    kind.add_argument("--adapter",choices=("lmstudio","ollama","gateway"),
                      help="Test a local profile and tool decisions with a synthetic loopback server")
    kind.add_argument("--exercise",choices=("keyboard","book_search","calendar","view_entry","alerts","privacy"),
                      help="Check an additional installed panel or consent workflow on a fresh snapshot")
    kind.add_argument("--notebook",choices=("ko","en","ja","zh-CN"), help="Test all seven record types instead of the manual settings boundary")
    args=parser.parse_args()
    run(args.work,args.sha256,args.report.absolute(),args.notebook,args.exercise,args.adapter)
