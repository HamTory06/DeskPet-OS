#!/usr/bin/env python3
"""Run native checks in an AArch64 virtual guest. No host device or outside network."""
from pathlib import Path
import argparse
import json
import os
import re
import tempfile

import build
import vm

VIEWS = ("welcome","control","abilities","settings","gateway","book","ai-local","ai-openbot",
         "local-home","local-chat","local-wait","system")

GUEST = """#!/bin/bash
set -Eeuo pipefail
grep -qw 'deskpet.mode=check' /proc/cmdline
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
cd /run/build
ip link set lo up
export LANG=C.UTF-8 LC_ALL=C.UTF-8 TZ=Asia/Seoul RUST_BACKTRACE=0
export HOME=/run/deskpet-qa TMPDIR=/run/deskpet-qa
install -d -m 0700 "$HOME"
momo=/opt/deskpet/current/momo
test "$("$momo" --version)" = "1.0.4"
test -x /usr/local/lib/deskpet/deskpet-control
test -x /usr/local/lib/deskpet/deskpet-admin
test -x /usr/local/lib/deskpet/deskpet-update
for view in @VIEWS@; do
  "$momo" --render "$view" "$HOME/$view.png"
  test -s "$HOME/$view.png"
done
echo ARM_RUST_VIEWS_OK
if [ -f ./rebuilt ]; then
    chmod 0700 ./rebuilt
    test "$(./rebuilt --version)" = "$("$momo" --version)"
    for view in @VIEWS@; do
        ./rebuilt --render "$view" "$HOME/clean-$view.png"
        cmp "$HOME/$view.png" "$HOME/clean-$view.png"
        echo "ARM_VIEW_MATCH $view $(sha256sum "$HOME/$view.png" |cut -d\' \' -f1)"
    done
    echo ARM_CLEAN_BUILD_VIEWS_OK
fi
shopt -s nullglob
for test in suites/*;do
    echo ARM_SUITE "${test##*/}"
    chmod 0700 "$test"
    "$test" --test-threads=2 --color never
done
echo ARM_RUST_TESTS_OK
"""


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--work", required=True, type=Path)
    ap.add_argument("--tests", type=Path, help="test_rust.py --arm output. If omitted, validate deployed executables and the native sample views only.")
    ap.add_argument("--compare", type=Path, help="A trusted local ARM64 build to render against the packaged executable")
    args=ap.parse_args()
    work=args.work.resolve()
    image=work/"pi.img"
    build.verify_layout(image)
    counts={}
    with tempfile.TemporaryDirectory(dir=work,prefix="arm-tests-") as temp:
        tmp=Path(temp)
        os.link(image,tmp/"test.img")
        (tmp/"kernel").symlink_to(work/"kernel",target_is_directory=True)
        (tmp/"check.sh").write_text(GUEST.replace("@VIEWS@", " ".join(VIEWS)))
        payload={"guest.sh":build.HERE/"guest.sh","check.sh":tmp/"check.sh"}
        if args.compare:
            if not args.compare.is_file() or args.compare.is_symlink():
                raise ValueError("Expected a native executable file")
            with args.compare.open("rb") as f:head=f.read(20)
            if head[:6]!=b"\x7fELF\x02\x01" or int.from_bytes(head[18:],"little")!=183:
                raise ValueError("Invalid native executable")
            payload["rebuilt"]=args.compare
        if args.tests:
            suites=json.loads((args.tests/"index.json").read_text(encoding="utf-8"))
            if suites["target"]!="aarch64-unknown-linux-gnu":
                raise ValueError("Use the ARM64 test binaries")
            for row in suites["suites"]:
                name=row["suite"]
                if not re.fullmatch("[a-z0-9_-]+",name):raise ValueError("Unexpected test name")
                binary=args.tests/name
                if binary.is_symlink() or build.sha(binary)!=row["sha256"]:
                    raise ValueError("Missing or changed test "+name)
                payload["suites/"+name]=binary
        try:
            log=vm.vm(tmp,tmp/"test.img","check",payload,snapshot=True,mem=2500,timeout=2100)
        finally:
            if (tmp/"check.log").exists():
                (work/"arm-tests.log").write_bytes((tmp/"check.log").read_bytes())
        if not all(key in log for key in ("ARM_RUST_VIEWS_OK","ARM_RUST_TESTS_OK")):
            raise RuntimeError("Guest suite did not finish")
        for block in log.split("ARM_SUITE ")[1:]:
            name=block.splitlines()[0].strip()
            results=re.findall(r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored",block)
            if not results:raise RuntimeError("Missing result for "+name)
            counts[name]={"passed":int(results[-1][0]),"ignored":int(results[-1][1])}
        if args.tests and len(counts)!=len(suites["suites"]):
            raise RuntimeError("Incomplete tests")
        report={"arch":"aarch64","kernel":"QEMU Cloud","network":"loopback only",
                "nativeViews":len(VIEWS),"suites":counts,"totalPassed":sum(s["passed"] for s in counts.values()),
                "totalIgnored":sum(s["ignored"] for s in counts.values()),"imageSha256":build.sha(image)}
        if args.compare:
            if "ARM_CLEAN_BUILD_VIEWS_OK" not in log:raise RuntimeError("No comparison result")
            matches=re.findall(r"^ARM_VIEW_MATCH ([a-z-]+) ([0-9a-f]{64})\s*$",log,re.M)
            if [n for n,_ in matches]!=list(VIEWS):
                raise RuntimeError("Missing an independent render comparison")
            report["compared"]={"imageCount":len(VIEWS),"equalPng":len(matches),"views":dict(matches),
                                "version":"1.0.4","binary":build.sha(args.compare)}
        (work/"arm-tests.json").write_text(json.dumps(report,indent=2)+"\n")
        print("ARM_TEST_OK",report["totalPassed"],report["totalIgnored"])


if __name__=="__main__":
    main()
