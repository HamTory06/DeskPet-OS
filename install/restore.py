#!/usr/bin/python3
"""Preserve the previous Pi's boot/display path when installing over Raspberry Pi OS."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path("/var/backups/deskpet-pre-install")
BASE = "/etc/systemd/system/"
TAGS = ["deskpet.service","deskpet-kiosk.service","deskpet-radio.service"]
PATHS = [
    "/boot/firmware/config.txt","/boot/firmware/cmdline.txt","/etc/locale.conf",
    "/etc/localtime","/etc/timezone","/etc/locale.gen","/etc/plymouth/plymouthd.conf",
    "/etc/initramfs-tools/modules","/etc/initramfs-tools/conf.d/deskpet",
    BASE+"deskpet.target","/etc/pam.d/deskpet",
    BASE+"sockets.target.wants/deskpet-control.socket", BASE+"getty@tty1.service.d/90-deskpet.conf",
    *(BASE+x for x in ("default.target","getty@tty1.service","userconfig.service",
                       "lightdm.service","deskpet-control.socket","deskpet-control@.service",
                       "deskpet-recover.service",*TAGS)),
    *(BASE+"deskpet.target.wants/"+x for x in TAGS)
]


def kernel_images():
    kernels=sorted(Path("/boot").glob("initrd.img-*-rpi-2712"))
    return tuple(map(str,kernels)) + ("/boot/firmware/initramfs_2712",)


def save():
    ROOT.mkdir(mode=0o700,parents=True,exist_ok=False)
    index={}
    for name in [*PATHS,*kernel_images()]:
        p=Path(name)
        if p.is_symlink():
            index[name]=["link",os.readlink(p)]
        elif p.is_file():
            target=ROOT/name[1:]
            target.parent.mkdir(parents=True,exist_ok=True)
            shutil.copy2(p,target)
            index[name]=["file",None]
        elif p.exists():
            raise ValueError("Unexpected directory")
        else:
            index[name]=["absent",None]
    (ROOT/"index.json").write_text(json.dumps(index))


def restore():
    if ROOT.is_symlink() or ROOT.stat().st_uid or ROOT.stat().st_mode & 0o077:
        raise RuntimeError("Backup is not private")
    table=json.loads((ROOT/"index.json").read_text())
    if set(table)!=set(PATHS)|set(kernel_images()):
        raise RuntimeError("Bad backup index or kernel version changed. Do not restore an old initrd onto another kernel.")
    for name,(kind,value) in table.items():
        dest=Path(name)
        if dest.is_dir() and not dest.is_symlink():
            raise RuntimeError("Unexpected directory")
        if kind=="absent":
            dest.unlink(missing_ok=True)
            continue
        tmp=dest.with_name(dest.name+".deskpet-restore")
        if tmp.exists() or tmp.is_symlink():
            raise FileExistsError(tmp)
        if kind=="link":
            tmp.symlink_to(value)
        elif kind=="file":
            src=ROOT/name[1:]
            if src.is_symlink() or not src.is_file():
                raise RuntimeError("Missing original file")
            shutil.copyfile(src,tmp)
            if not name.startswith("/boot/firmware/"):
                shutil.copystat(src,tmp)
        else:
            raise ValueError(kind)
        tmp.replace(dest)
    os.sync()
    subprocess.run(["systemctl","daemon-reload"],check=True)
    print("Previous boot configuration restored. User data retained. Reboot when ready.")


if __name__=="__main__":
    if os.geteuid()!=0:
        raise SystemExit("Run with sudo")
    if sys.argv[1:]==["save"]:
        save()
    elif sys.argv[1:]==["restore-boot"]:
        restore()
    else:
        raise SystemExit("Expected save or restore-boot")
