#!/usr/bin/env python3
"""Run the same offline suite with the deployed ARM64 interpreter and modules."""
from pathlib import Path
import argparse
import os
import tempfile
import vm
import build

GUEST = """#!/bin/bash
set -euo pipefail
grep -qw 'deskpet.mode=check' /proc/cmdline
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
cd /run/build
ip link set lo up
ln -s /opt/deskpet/current/deskpet deskpet
ln -s /opt/deskpet/current/vendor vendor
for n in control kiosk ota; do ln -s "/usr/local/lib/deskpet/$n.py" "install/$n.py"; done
python3 -B -c 'import deskpet,platform; print("TARGET",platform.machine(),platform.python_version(),deskpet.ROOT)'
python3 -B -m unittest discover -s tests -p 'test_*.py' -v
python3 -B tests/alsa_loop.py
export XDG_RUNTIME_DIR=/run/qt-test
install -d -m 0700 "$XDG_RUNTIME_DIR"
python3 -B tests/qt_portable.py --app /opt/deskpet/current --rounds 4
echo ARM_UNIT_TESTS_OK
"""


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--work",required=True,type=Path)
    a=p.parse_args()
    work=a.work.resolve()
    img=work/"pi.img"
    build.verify_layout(img)
    with tempfile.TemporaryDirectory(dir=work,prefix="arm-tests-") as temp:
        tmp=Path(temp)
        os.link(img,tmp/"test.img")
        (tmp/"kernel").symlink_to(work/"kernel",target_is_directory=True)
        (tmp/"check.sh").write_text(GUEST)
        payload={"guest.sh":build.HERE/"guest.sh","check.sh":tmp/"check.sh",
                 "install/boot.py":build.SOURCE/"install/boot.py",
                 "tests/alsa_loop.py":build.SOURCE/"tests/alsa_loop.py",
                 "tests/qt_portable.py":build.SOURCE/"tests/qt_portable.py"}
        for test in (build.SOURCE/"tests").glob("test_*.py"):
            payload["tests/"+test.name]=test
        try:
            report=vm.vm(tmp,tmp/"test.img","check",payload,snapshot=True,mem=1536,timeout=900)
            if not all(t in report for t in ("ARM_UNIT_TESTS_OK","ALSA_LOOP_OK","QT_DEVICE_OK")):
                raise RuntimeError("Guest suite did not finish")
        finally:
            if (tmp/"check.log").exists():
                (work/"arm-tests.log").write_bytes((tmp/"check.log").read_bytes())
        print(report[-430:])


if __name__=="__main__":
    main()
