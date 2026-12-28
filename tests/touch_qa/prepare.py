"""Offline QA dependencies. Refuse root and work outside a private Linux directory."""
from __future__ import annotations
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import sys

HERE=Path(__file__).resolve().parent
VIEWER=HERE.parents[1]/"vm-viewer"
sys.path.insert(0,str(VIEWER))
import viewer
import vm_runtime as vm


def require(value,error):
    if not value:
        raise ValueError(error)


def private(work):
    require(os.geteuid()!=0 and platform.machine()=="x86_64" and sys.platform=="linux",
            "Use unprivileged Ubuntu x86_64")
    require(work.is_dir() and not work.is_symlink() and
            work.stat().st_uid==os.getuid() and not work.stat().st_mode&0o077,
            "Create an empty private Linux workspace with mode 0700")
    return work.resolve()


def verify(work):
    work=private(work)
    require((work/"tools-ok").read_text().strip()==vm.digest(VIEWER/"packages.json"),
            "Package manifest changed. Prepare a new empty directory.")
    env=vm.qemu_environment(work,True)
    for path in ("guest","environment"):
        require((work/path).is_dir() and not (work/path).is_symlink(),"Missing dependencies")
    for name in ("qemu-system-aarch64","qemu-img"):
        binary=work/"environment/usr/bin"/name
        require(binary.is_file() and not binary.is_symlink(),"Missing "+name)
        version=subprocess.check_output([str(binary),"--version"],env=env,text=True)
        require("8.2.2" in version,"Unexpected QEMU")
    return env


def prepare(work,packages):
    work=private(work)
    require(not any(work.iterdir()),"Use a new empty directory")
    os.umask(0o077)
    env={"HOME":str(work),"TMPDIR":str(work),"LANG":"C.UTF-8","PATH":"/usr/bin:/bin"}
    for spec in viewer.requirements():
        file=viewer.checked_package(packages,spec,False)
        target=work/("guest" if spec["scope"]=="guest" else "environment")
        subprocess.run(["/usr/bin/dpkg-deb","-x",str(file),str(target)],check=True,
                       stdin=subprocess.DEVNULL,cwd=work,env=env)
    flags=(work/f"guest/boot/config-{vm.KERNEL}").read_text().splitlines()
    require("CONFIG_INPUT_UINPUT=m" in flags,"Test kernel must include the guest uinput driver")
    (work/"tools-ok").write_text(vm.digest(VIEWER/"packages.json")+"\n")
    verify(work)
    print("PASS all 43 locked packages, QEMU 8.2.2, AArch64 kernel",vm.KERNEL)


if __name__=="__main__":
    a=argparse.ArgumentParser(description=__doc__)
    a.add_argument("--work",required=True,type=Path)
    a.add_argument("--packages",required=True,type=Path)
    args=a.parse_args()
    prepare(args.work,args.packages)
