#!/usr/bin/env python3
"""Inspect a relocated local manifest with genuine Imager GUI in a disposable ARM64 VM.
No devices are passed through. No storage is selected or written to.
"""
from pathlib import Path
import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import tempfile

import vm
import build

IMAGE = build.TITLE+".img.xz"
GUI = dict(name="imager_2.1.0_arm64.AppImage",size=32233992,
           sha256="8556e8d9b2f1699752c36d6e97fa1f66ad171aacdc80583befc867ad99c299e3",
           url="https://github.com/raspberrypi/rpi-imager/releases/download/v2.1.0/imager_2.1.0_arm64.AppImage")
WTYPE = dict(name="wtype_0.4-3+b1_arm64.deb",size=9816,
             sha256="e2b329dcffdbefebfd9128b4abff9c7965421bf5e4e62e144355816583257705",
             url="https://deb.debian.org/debian/pool/main/w/wtype/wtype_0.4-3%2bb1_arm64.deb")

GUEST=r"""#!/bin/bash
set -eu
grep -qw 'deskpet.mode=check' /proc/cmdline
grep -qa 'linux,dummy-virt' /sys/firmware/devicetree/base/compatible
cd /run/build
ip link set lo up
if [ -e /sys/class/net/eth0 ]; then
    ip link set eth0 up
    ip addr add 10.0.2.15/24 dev eth0
    ip route add default via 10.0.2.2 dev eth0
fi
mount -t tmpfs -o mode=1777,size=160m tmpfs /dev/shm
trap 'umount /dev/shm' EXIT
install -d -o deskpet-display -g deskpet-display -m 700 /run/qa /run/qa/labwc /run/qa/home /run/qa/tmp
# Official Imager uses additional GLX and X11 client libraries. Extract
# only in the disposable /run tmpfs, never install with dpkg on the image.
for dep in /run/build/imager-libs/*.deb; do
    dpkg-deb -x "$dep" /run/build/qa-support
done
chmod 755 /run/build/imager21 /run/build/wtype /run/build/screen.sh
runuser -u deskpet-display -- env HOME=/run/qa/home XDG_RUNTIME_DIR=/run/qa TMPDIR=/run/qa/tmp \
   XDG_SESSION_TYPE=wayland QT_QPA_PLATFORM=wayland QT_QUICK_BACKEND=software WLR_BACKENDS=headless \
   WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1 APPIMAGE_EXTRACT_AND_RUN=1 \
   LC_ALL=en_GB.UTF-8 dbus-run-session -- labwc -C /run/qa/labwc -S /run/build/screen.sh
"""

CAPTURE=r"""#!/bin/bash
set -eu
test "$(id -u)" != "0"
cd /run/qa
wlr-randr --output HEADLESS-1 --custom-mode 1152x832
LD_LIBRARY_PATH=/run/build/qa-support/usr/lib/aarch64-linux-gnu /run/build/imager21 --debug --disable-telemetry --repo /run/build/deskpet.rpi-imager-manifest >ui.log 2>&1 &
app=$!
trap 'kill -TERM "$app" 2>/dev/null || :' EXIT
for round in $(seq 1 10); do
    sleep 4
    if ! kill -0 "$app" 2>/dev/null;then
        echo "IMAGER_UI_EXITED"
        tail -45 ui.log | cut -b1-300
        exit 1
    fi
    if grep -qi 'OS list now available' ui.log;then break;fi
done
sleep 14
if grep -qi 'OS list now available - navigating to device selection' ui.log; then
    # The controlled repository has exactly one model. Only select that model.
    /run/build/wtype -k Down -s 800 -k Return
    sleep 5
    echo IMAGER_LIST_AVAILABLE
fi
grim -t png -l 5 result.png
echo 'IMAGER_IMAGE_BEGIN'
base64 result.png
echo 'IMAGER_IMAGE_END'
"""


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--work",type=Path,required=True)
    ap.add_argument("--release",type=Path,required=True)
    ap.add_argument("--qa-cache",type=Path,required=True)
    ap.add_argument("--screenshot",type=Path,required=True)
    ap.add_argument("--no-interface",action="store_true")
    a=ap.parse_args()
    work=a.work.resolve()
    a.qa_cache.mkdir(parents=True,exist_ok=True)
    imager=build.fetch(a.qa_cache,GUI)
    keyboard=build.fetch(a.qa_cache,WTYPE)
    support=json.loads((build.HERE/"imager-qa.json").read_text(encoding="utf-8"))
    deps={"imager-libs/"+item["name"]:build.fetch(a.qa_cache,item) for item in support}
    man=json.loads((a.release/"DeskPet-OS-1.0.rpi-imager-manifest").read_text(encoding="utf8"))
    entry,=man["os_list"]
    assert len(man["imager"]["devices"])==1 and entry["devices"]==["pi5-64bit"]
    xz=a.release/IMAGE
    if xz.stat().st_size!=entry["image_download_size"] or build.sha(xz)!=entry["image_download_sha256"]:
        raise ValueError("Wrong input image")
    entry["url"]="file:///run/build/"+IMAGE
    img=work/"pi.img"
    build.verify_layout(img)
    with tempfile.TemporaryDirectory(dir=work,prefix="imager-view-") as td:
        tmp=Path(td)
        (tmp/"kernel").symlink_to(work/"kernel",target_is_directory=True)
        os.link(img,tmp/"guest.img")
        (tmp/"manifest").write_text(json.dumps(man))
        (tmp/"check.sh").write_text(GUEST)
        (tmp/"screen.sh").write_text(CAPTURE)
        subprocess.run(["dpkg-deb","-x",str(keyboard),str(tmp/"tool")],check=True)
        payload={"guest.sh":build.HERE/"guest.sh","check.sh":tmp/"check.sh",
                 "screen.sh":tmp/"screen.sh","deskpet.rpi-imager-manifest":tmp/"manifest",
                 "wtype":tmp/"tool/usr/bin/wtype","imager21":imager,IMAGE:xz,**deps}
        log=vm.vm(tmp,tmp/"guest.img","check",payload,snapshot=True,mem=5300,timeout=480,
                  isolated_link=not a.no_interface)
        f=re.search("IMAGER_IMAGE_BEGIN(.*?)IMAGER_IMAGE_END",log,re.S)
        if not f:
            raise RuntimeError("No screenshot captured. Guest diagnostics\n"+log[-2100:])
        screenshot=base64.b64decode("".join(f[1].split()),validate=True)
        if not screenshot.startswith(b"\x89PNG"):
            raise ValueError("Invalid screenshot")
        with a.screenshot.open("xb") as dst:
            dst.write(screenshot)
        print("Manifest available in Imager", "IMAGER_LIST_AVAILABLE" in log,
              "· inspect the local screenshot for the OS name and version")


if __name__=="__main__":
    main()
