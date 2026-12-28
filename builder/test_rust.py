#!/usr/bin/env python3
"""Compile all eight Rust packages' locked tests. Execute host tests or save ARM binaries for the VM."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
PACKAGES = ("device","planner","system","providers","update","agent","panel","runtime")
ARM = "aarch64-unknown-linux-gnu"


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--output", type=Path, required=True)
    ap.add_argument("--arm",action="store_true")
    ap.add_argument("--offline",action="store_true")
    ap.add_argument("--only", nargs="+", choices=PACKAGES, default=PACKAGES)
    args=ap.parse_args()
    dest=args.output.resolve()
    dest.mkdir(exist_ok=True,parents=True)
    triple=ARM if args.arm else re.search(r"^host: (\S+)",subprocess.check_output(["rustc","-vV"],text=True),re.M)[1]
    report={"target":triple,"rust":subprocess.check_output(["rustc","--version"],text=True).strip(),
            "profile":"release","suites":[]}
    for pkg in args.only:
        manifest=ROOT/"rust"/pkg/"Cargo.toml"
        cmd=["cargo","test","--manifest-path",str(manifest),"--no-run","--release","--tests",
             "--locked","--message-format=json-render-diagnostics"]
        if args.offline:cmd.append("--offline")
        if args.arm:cmd+=["--target",ARM]
        print("Compiling",pkg,flush=True)
        data=subprocess.check_output(cmd,encoding="utf-8")
        rows=[json.loads(line) for line in data.splitlines() if line.startswith("{")]
        paths=[(r["target"]["name"]+"-"+r["target"]["kind"][0],Path(r["executable"])) for r in rows if r.get("executable") and r.get("profile",{}).get("test")]
        if not paths:
            raise RuntimeError("No tests found in "+pkg)
        for name,path in paths:
            slot=pkg+"-"+name
            if not re.fullmatch("[a-z0-9_-]+",slot):
                raise ValueError(slot)
            info={"suite":slot,"sha256":hashlib.sha256(path.read_bytes()).hexdigest()}
            if args.arm:
                with path.open("rb") as f:head=f.read(20)
                if head[:6]!=b"\x7fELF\x02\x01" or int.from_bytes(head[18:],"little")!=183:
                    raise ValueError("Not an AArch64 test")
                target=dest/slot
                if target.is_symlink():raise ValueError(target)
                shutil.copyfile(path,target)
            else:
                start=time.monotonic()
                result=subprocess.run([path,"--color","never","--test-threads=3"],cwd=manifest.parent,
                       encoding="utf-8",errors="replace",stdout=subprocess.PIPE,
                       stderr=subprocess.STDOUT,timeout=420,env=dict(os.environ,RUST_BACKTRACE="0"))
                (dest/(slot+".log")).write_text(result.stdout,encoding="utf-8")
                last=re.findall(r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored",result.stdout)
                if result.returncode or not last:
                    raise RuntimeError(slot+" failed\n"+result.stdout[-1400:])
                info.update(passed=int(last[-1][0]),ignored=int(last[-1][1]),seconds=round(time.monotonic()-start,3))
            report["suites"].append(info)
            print("Test",slot,info.get("passed","built"),flush=True)
        (dest/"index.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    if not args.arm:
        print("Native suite",sum(s["passed"] for s in report["suites"]),"passed",sum(s["ignored"] for s in report["suites"]),"ignored")
    print("RUST_TEST_BINARIES_OK",triple,len(report["suites"]),flush=True)


if __name__=="__main__":
    main()
