#!/usr/bin/env python3
"""Exercise the image's real 16K Pi 5 kernel, its initramfs and first-boot growth.

The Pi kernel doesn't ship virtio block support. Preload an immutable image in
the guest initramfs, expand the guest-only sparse copy, and mount that through
the kernel's own loop driver. No host block device is ever given to QEMU.
"""
from __future__ import annotations
import argparse
import base64
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import time

import audit_image
import build

HERE=Path(__file__).resolve().parent
MEMORY=8192
FIRMWARE=("kernel_2712.img","initramfs_2712","cmdline.txt","issue.txt")
BINS={"zstd":"usr/bin/zstd","losetup":"usr/sbin/losetup",
      "liblz4.so.1":"usr/lib/aarch64-linux-gnu/liblz4.so.1",
      "libxxhash.so.0":"usr/lib/aarch64-linux-gnu/libxxhash.so.0",
      "libsmartcols.so.1":"usr/lib/aarch64-linux-gnu/libsmartcols.so.1"}


def stage(img,source):
    """Read only trusted files from a local build using the optional audit mount."""
    if os.geteuid()!=0:
        raise ValueError("Use the optional privileged stage on a trusted local build")
    source.mkdir(exist_ok=False,mode=0o755)
    with audit_image.target(img) as (root,boot):
        for name in FIRMWARE:
            f=boot/name
            assert not f.is_symlink() and f.is_file()
            shutil.copyfile(f,source/name)
        for name,rel in BINS.items():
            f=(root/rel).resolve(strict=True)
            assert f.is_relative_to(root) and f.is_file()
            shutil.copyfile(f,source/name)
    info={"files":{k:build.sha(source/k) for k in (*FIRMWARE,*BINS)},"image":build.sha(img)}
    (source/"inputs.json").write_text(json.dumps(info,indent=2)+"\n")
    for f in source.iterdir():
        f.chmod(0o644)
    print("Staged Pi firmware and RAM-disk tools from",info["image"])


def run(img,source,work):
    if os.geteuid()==0:
        raise ValueError("Launch tests as an ordinary user")
    if not (source/"inputs.json").is_file():
        raise ValueError("Stage the verified kernel and initramfs first")
    spec=json.loads((source/"inputs.json").read_text())
    for name in (*FIRMWARE,*BINS):
        if build.sha(source/name)!=spec["files"][name]:
            raise ValueError("QA input damaged "+name)
    if build.sha(img)!=spec["image"]:
        raise ValueError("Wrong input image")
    work.mkdir(exist_ok=True,parents=True)
    if work.is_symlink() or (work/"qa.log").exists():
        raise FileExistsError("Use a new working folder, keep the previous diagnostic log")
    layer=work/"fixture"
    extra=layer/"momo-qa"
    extra.mkdir(parents=True,mode=0o755)
    for name in BINS:
        shutil.copyfile(source/name,extra/name)
        (extra/name).chmod(0o755)
    shutil.copyfile(HERE/"pi_ram_check.sh",extra/"accept.sh")
    shutil.copyfile(HERE/"pi_ram_boot.sh",extra/"start")
    (extra/"start").chmod(0o755)
    shutil.copyfile(HERE/"guest_client.py",extra/"guest_client.py")
    with gzip.open(source/"kernel_2712.img","rb") as src,(work/"Image").open("xb") as dest:
        shutil.copyfileobj(src,dest,1<<20)
    subprocess.run(["zstd","-q","-1","-T4",str(img),"-o",str(extra/"card.zst")],check=True)
    names=["momo-qa"]+[f.relative_to(layer).as_posix() for f in sorted(extra.iterdir())]
    with (work/"test.initrd").open("xb") as out:
        # Linux accepts multiple initramfs archives. Retain all the stock bytes
        # and append only new, isolated names. The original /init runs unchanged.
        with (source/"initramfs_2712").open("rb") as fw:
            shutil.copyfileobj(fw,out,1<<20)
        out.write(bytes((-out.tell())%4))
        out.flush()  # the cpio subprocess writes directly at the file descriptor offset
        subprocess.run(["cpio","--quiet","--reproducible","--owner=0:0","-o","-H","newc"],
                       cwd=layer,stdout=out,input=("\n".join(names)+"\n").encode(),check=True)
    # The appended archive now owns the guest copy. Retain the source image.
    (extra/"card.zst").unlink()
    cmdline=(source/"cmdline.txt").read_text().split()
    if "root=PARTUUID=22d631a0-02" not in cmdline or "resize" not in cmdline:
        raise ValueError("Unsupported card layout")
    args=[a for a in cmdline if not a.startswith(("console=","loglevel=")) and a not in ("quiet","splash")]
    args+=["momo.ramcard=1","rdinit=/momo-qa/start","console=ttyAMA0,115200",
           "earlycon=pl011,0x09000000","loglevel=6","panic=2","systemd.default_timeout_start_sec=160s"]
    qemu=["qemu-system-aarch64","-machine","virt,gic-version=3","-accel","tcg","-cpu","cortex-a76",
          "-m",str(MEMORY),"-smp","4","-nodefaults","-no-reboot","-display","none","-nic","none",
          "-serial","stdio","-monitor","none","-kernel","Image","-initrd","test.initrd","-append"," ".join(args)]
    start=time.monotonic()
    print("Virtual RAM test started, no host drive, no virtual NIC, stock Pi kernel",flush=True)
    log=work/"qa.log"
    with log.open("xb") as f:
        result=subprocess.run(qemu,cwd=work,stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT,
                              timeout=1600)
    elapsed=round(time.monotonic()-start,2)
    raw=log.read_text(errors="replace")
    shown=[s.strip()[:180] for s in raw.splitlines() if re.match(r"^(PI_|KernelPageSize|Resizing root)",s)]
    print("\n".join(shown))
    if (result.returncode or "PI_KERNEL_AND_CARD_OK" not in raw or
        "PI_KERNEL_FIRMWARE_HASH "+spec["files"]["kernel_2712.img"] not in raw or
        "PI_OPENBOT_CHAT_OK" not in raw or
        "reboot: Power down" not in raw or build.sha(img)!=spec["image"]):
        raise RuntimeError("Inspect the QA console log")
    capture=re.search(r"PI_KERNEL_SCREEN_BEGIN\s*(.*?)\s*PI_KERNEL_SCREEN_END",raw,re.S)
    shot=base64.b64decode("".join(capture[1].split()),validate=True)
    (work/"pi-kernel.png").write_bytes(shot)
    data=dict(machine="QEMU virt cortex-a76, no Pi peripherals or EEPROM",
              boot="Pi kernel, original initramfs plus QA RAM disk and headless output fixture",
              image_unchanged=True,physical_devices=0,seconds=elapsed,input=spec,events=shown,
              screen_sha256=hashlib.sha256(shot).hexdigest(),log_sha256=build.sha(log))
    (work/"pi-kernel.json").write_text(json.dumps(data,indent=2)+"\n")


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("mode",choices=("stage","run"))
    p.add_argument("--image",type=Path,required=True)
    p.add_argument("--firmware",type=Path,required=True)
    p.add_argument("--work",type=Path)
    a=p.parse_args()
    if a.image.is_symlink():
        p.error("Use an ordinary local image")
    build.verify_layout(a.image)
    if a.mode=="stage":
        stage(a.image,a.firmware)
    else:
        if not a.work:p.error("Specify a new working directory")
        run(a.image.resolve(),a.firmware.resolve(),a.work.absolute())
