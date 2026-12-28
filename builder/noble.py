#!/usr/bin/env python3
"""Use the exact Ubuntu 24.04 x86-64 guest tools without changing the host."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

from build import HERE, fetch, LOCK
import embedded

DEPENDENCIES=("python3","xz","curl","dpkg-deb","sfdisk","e2fsck","depmod","tar")


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--cache",type=Path,default=HERE.parent/"cache")
    p.add_argument("--work",type=Path,help="Empty Linux directory on tmpfs or ext4")
    p.add_argument("--output",type=Path)
    p.add_argument("--threads",type=int,default=4,choices=range(1,17))
    p.add_argument("--test-existing",action="store_true")
    p.add_argument("--check",action="store_true",help="Verify all downloads and execute host tools only")
    a=p.parse_args()
    if platform.machine()!="x86_64" or sys.platform!="linux" or sys.version_info<(3,11):
        p.error("Use x86_64 Ubuntu 24.04 with Python 3.11+ or use build.py with installed dependencies")
    if not a.check and not (a.work and a.output):
        p.error("Specify --work and --output")
    os.environ["PATH"]="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
    for name in DEPENDENCIES:
        if not shutil.which(name):
            p.error("Missing "+name)
    hostcache=a.cache/"host-noble"
    hostcache.mkdir(exist_ok=True,parents=True)
    parent=a.work.resolve().parent if a.work else None
    if parent: parent.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="deskpet-tools-",dir=parent) as tmp:
        d=Path(tmp)
        for item in json.loads((HERE/"host-noble.json").read_text()):
            pkg=fetch(hostcache,item)
            subprocess.run(["dpkg-deb","-x",str(pkg),tmp],check=True)
        env={**os.environ,"PYTHONDONTWRITEBYTECODE":"1","TMPDIR":tmp,
             "PATH":f"{d}/usr/bin:{d}/usr/sbin:"+os.environ["PATH"],
             "LD_LIBRARY_PATH":str(d/"usr/lib/x86_64-linux-gnu")}
        for tool in ("qemu-system-aarch64","qemu-img","fsck.fat"):
            if not shutil.which(tool,path=env["PATH"]):
                raise RuntimeError("Unavailable "+tool)
        subprocess.run(["qemu-system-aarch64","--version"],env=env,check=True)
        subprocess.run(["qemu-img","--version"],env=env,check=True)
        if a.check:
            for item in [LOCK["image"],*LOCK["packages"]]:
                fetch(a.cache,item)
            embedded.inputs(a.cache, inspect=True)
            print("Verified 27 host packages, base OS, two AI packs and",len(LOCK["packages"]),"target/VM packages")
            return
        cmd=[sys.executable,"-B","-u",str(HERE/"build.py"),"--cache",str(a.cache),
             "--work",str(a.work),"--output",str(a.output),"--threads",str(a.threads)]
        if a.test_existing:cmd.append("--test-existing")
        subprocess.run(cmd,env=env,check=True)


if __name__=="__main__":
    main()
