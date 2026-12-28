#!/usr/bin/env python3
"""Read-only audit of a trusted build result. Refuses physical devices.
The optional mount stage requires root on Linux; the normal build is unprivileged.
"""
from __future__ import annotations
from contextlib import contextmanager
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

import build
import embedded


def check(condition, message):
    if not condition:
        raise ValueError(message)


@contextmanager
def target(img):
    check(img.is_file() and not img.is_symlink(),"Expected a regular image")
    path=img.resolve()
    check(os.geteuid()==0,"Only the optional read-only loop mount requires root")
    check(not subprocess.check_output(["losetup","-j",str(path)]),"Image already attached")
    loop=subprocess.check_output(["losetup","--show","--find","-rP",str(path)],text=True).strip()
    check(re.fullmatch(r"/dev/loop\d+",loop),"Unknown loop device")
    try:
        name=subprocess.check_output(["losetup","-n","-O","BACK-FILE",loop],text=True).strip()
        check(name==str(path),"Wrong loop backing")
        check(subprocess.check_output(["blockdev","--getro",loop],text=True).strip()=="1","Must be read-only")
        with tempfile.TemporaryDirectory(prefix="deskpet-audit-") as tmp:
            root=Path(tmp)
            subprocess.run(["mount","-o","ro,noload,nosuid,nodev,noexec",loop+"p2",str(root)],check=True)
            try:
                fw=root/"boot/firmware"
                check(fw.resolve()==fw and fw.is_dir(),"Unexpected boot directory")
                subprocess.run(["mount","-o","ro,nosuid,nodev,noexec",loop+"p1",str(fw)],check=True)
                try:
                    yield root,fw
                finally:
                    subprocess.run(["umount",str(fw)],check=True)
            finally:
                subprocess.run(["umount",str(root)],check=True)
    finally:
        subprocess.run(["losetup","-d",loop],check=True)


def tree_hash(values):
    return hashlib.sha256(json.dumps(values,sort_keys=True,separators=(",",":")).encode()).hexdigest()


def local_assistant(root,cache):
    # The optional JS graph and model server live outside the Rust UI/updater.
    # Check every executable and text file against the pinned build archives.
    systemd=root/"etc/systemd/system"
    check(os.readlink(systemd/"sockets.target.wants/deskpet-openbot.socket")=="../deskpet-openbot.socket",
          "Missing local OpenBot activation")
    cfg=(systemd/"deskpet-openbot.socket").read_text()
    check(all(s in cfg for s in ("SocketMode=0600","SocketUser=deskpet","ListenStream=/run/deskpet-openbot.sock")),
          "Unexpected local endpoint")
    check((root/"etc/deskpet/embedded-ai.txt").read_bytes()==embedded.PIN_PATH.read_bytes(),
          "Local engine pin set changed")
    result={}
    pinned=embedded.inputs(cache) if cache is not None else {}
    for name,archive in embedded.NAMES.items():
        label=archive[0]
        unit="deskpet-openbot" if label=="DeskPet-OpenBot" else "deskpet-model"
        settings=(systemd/(unit+".service")).read_text()
        check(all(v in settings for v in ("User="+unit,"NoNewPrivileges=yes","RestrictAddressFamilies=AF_UNIX","IPAddressDeny=any")),
              "Unconfined local component")
        check(not (systemd/"deskpet.target.wants"/(unit+".service")).is_symlink(),"Background inference on boot")
        folder=root/"opt"/unit
        check(not folder.is_symlink() and folder.stat().st_uid==0,"Unsafe local component root")
        files={}
        for file in folder.rglob("*"):
            check(not file.is_symlink() and file.stat().st_uid==0 and not file.stat().st_mode&0o022,"Unsafe local component entry")
            if file.is_dir():continue
            check(file.is_file() and file.name not in ("openbot.token","engine.token","credentials",".env"),"Unexpected file in local component")
            files[file.relative_to(folder).as_posix()]=build.sha(file)
        if pinned:
            check(files==embedded.members(pinned["payload/engines/"+name],detailed=True),"Installed component differs from archive "+name)
        check(all(leaf in files for leaf in archive[1:]),"Missing embedded runtime file")
        result[unit]={"archive":name,"files":len(files),"tree_sha256":tree_hash(files),"matched_archive":bool(pinned),
                      "binaries":{k:files[k] for k in archive[1:]}}
    return result


def inspect(root,fw,*,inventory=None,cache=None):
    evidence={}
    cmd=(fw/"cmdline.txt").read_text().strip()
    config=(fw/"config.txt").read_text().splitlines()
    pid=build.MBR_ID[2:]
    check("\n" not in cmd and "root=PARTUUID="+pid+"-02" in cmd and " resize " in cmd,"Kernel root")
    for token in ("quiet","splash","cfg80211.ieee80211_regdom=KR","rootwait","systemd.show_status=false"):
        check(token in cmd.split(),"Boot flag "+token)
    fstab=(root/"etc/fstab").read_text()
    check(all("PARTUUID="+pid+"-0"+str(n) in fstab for n in (1,2)),"fstab mismatch")
    for line in ("arm_64bit=1","dtoverlay=vc4-kms-v3d","camera_auto_detect=1","display_auto_detect=0",
                 "dtoverlay=vc4-kms-dsi-waveshare-panel,4_0_inch","auto_initramfs=1","disable_splash=1"):
        check(line in config,line)
    files=("bcm2712-rpi-5-b.dtb","kernel_2712.img","initramfs_2712","config.txt","cmdline.txt",
           "overlays/vc4-kms-dsi-waveshare-panel.dtbo","user-data","network-config","meta-data")
    evidence["boot_sha256"]={name:build.sha(fw/name) for name in files}
    modules=sorted(x.name for x in (root/"usr/lib/modules").iterdir())
    check(any(x.endswith("rpi-2712") for x in modules) and not any("cloud" in x for x in modules),
          "Pi kernel tree required; VM kernel prohibited")
    evidence["modules"]=modules
    check((root/"etc/localtime").readlink()==Path("/usr/share/zoneinfo/Asia/Seoul"),"Time zone")
    check("LANG=ko_KR.UTF-8" in (root/"etc/locale.conf").read_text(),"Locale")
    check("Theme=momo" in (root/"etc/plymouth/plymouthd.conf").read_text(),"Plymouth")
    platforms={}
    for binary in ("opt/deskpet/releases/1.0.2/momo","opt/deskpet-openbot/node","opt/deskpet-model/llama-server","usr/bin/labwc","usr/local/lib/deskpet/deskpet-control","usr/local/lib/deskpet/deskpet-update","usr/local/lib/deskpet/deskpet-admin","usr/lib/systemd/systemd"):
        with (root/binary).open("rb") as f:
            h=f.read(20)
        check(h[:6]==b"\x7fELF\x02\x01" and int.from_bytes(h[18:20],"little")==183,binary+" must be AArch64")
        platforms[binary]="ELF64 AArch64"
    evidence["platform"]=platforms
    base=root/"etc/systemd/system"
    check(os.readlink(base/"default.target").endswith("/multi-user.target"),"Unexpected desktop target")
    for service in ("deskpet.service","deskpet-kiosk.service","deskpet-radio.service"):
        check((base/"deskpet.target.wants"/service).resolve()==(base/service),"Autostart "+service)
    for disabled in ("ssh.service","ssh.socket","sshswitch.service","lightdm.service","userconfig.service",
                     "saned.socket","vncserver-virtuald.service","vncserver-x11-serviced.service","fio.service"):
        check(os.readlink(base/disabled)=="/dev/null","Unexpected active service "+disabled)
    check("users: []" in (fw/"user-data").read_text(),"Default Imager seed")
    check(not any((fw/name).exists() for name in ("ssh","ssh.txt","userconf","userconf.txt","firstrun.sh")),"Provisioning data")
    check((root/"etc/machine-id").read_text().strip() in ("","uninitialized"),"First boot identity")
    check((root/"var/lib/dbus/machine-id").is_symlink() and os.readlink(root/"var/lib/dbus/machine-id")=="/etc/machine-id",
          "Do not ship a pre-generated D-Bus machine ID")
    check(not (root/"var/lib/systemd/random-seed").exists() and not (root/"var/lib/NetworkManager/secret_key").exists(),
          "Unexpected installation-time seed")
    evidence["identity"]="uninitialized, D-Bus linked, no system or network seed"
    check(not list((root/"etc/ssh").glob("ssh_host_*_key")),"Host keys must be generated per unit")
    check(not (root/"etc/deskpet/update-public.pem").exists(),"Test signer leaked")
    staged=root/"var/lib/deskpet-updates"
    history=root/"opt/deskpet/.ota"
    for folder in (staged,history):
        check(not folder.is_symlink() and folder.is_dir() and folder.stat().st_uid==0
              and folder.stat().st_mode & 0o777==0o700 and not any(folder.iterdir()),"Unsafe or populated update folder")
    check(not (root/"opt/deskpet/releases/1.0.3").exists(),"QA update release in image")
    for n in ("deskpet-apply@.service","deskpet-rollback@.service"):
        service=(base/n).read_text()
        check("-expected" in service and "%i" in service and "SupplementaryGroups=deskpet-view" in service,
              "Approved target binding missing")
    evidence["signed_update"]={"empty_staging":True,"no_signing_key":True,"approval_bound_to_target":True}
    check(not (root/"usr/local/share/deskpet-probe").exists() and not (base/"deskpet-probe.service").exists(),
          "VM-only test material found")
    for folder in ("etc/NetworkManager/system-connections","etc/netplan","var/lib/deskpet","var/lib/deskpet-display"):
        p=root/folder
        check(not p.exists() or not any(p.iterdir()),"Data present in "+folder)
    accounts={}
    for row in (root/"etc/shadow").read_text().splitlines():
        user,credential,*_=row.split(":")
        check(credential.startswith(("!","*")),"Non-locked login exists")
        if user in ("root","pi","deskpet","deskpet-display","deskpet-openbot","deskpet-model"):
            accounts[user]="locked"
    check(len(accounts)==6,"Account guard")
    evidence["on_device"]=local_assistant(root,cache)
    evidence["accounts"]=accounts
    evidence["private_state"]="empty"
    check(os.readlink(root/"opt/deskpet/current")=="releases/1.0.2","Release link")
    deployed=root/"opt/deskpet/releases/1.0.2"
    runtime=build.runtime_files()
    expected={n.removeprefix("payload/") for n in runtime if n.startswith("payload/licenses/") or n in ("payload/momo","payload/VERSION")}
    actual={p.relative_to(deployed).as_posix() for p in deployed.rglob("*") if p.is_file()}
    check(actual==expected,"Source/target inventory mismatch")
    pairs={"payload/"+n:deployed/n for n in actual}
    check((deployed/"VERSION").read_text().strip()=="1.0.2","Rust version")
    for bin_name in ("deskpet-admin","deskpet-control","deskpet-update"):
        pairs["payload/"+bin_name]=root/"usr/local/lib/deskpet"/bin_name
    for file in (root/"usr/local/lib/deskpet").rglob("*"):
        check(file.suffix not in (".py",".js",".html",".css"),"Unexpected local runtime file")
    for name in ("deskpet.service","deskpet-kiosk.service","deskpet-control@.service","deskpet-recover.service"):
        data=(base/name).read_text()
        check("python" not in data.lower() and "chromium" not in data.lower(),"Unexpected service interpreter")
    check("ExecStart=/opt/deskpet/current/momo --service" in (base/"deskpet.service").read_text(),"Rust backend missing")
    check("ExecStart=/opt/deskpet/current/momo --session" in (base/"deskpet-kiosk.service").read_text(),"Rust panel missing")
    for n in runtime:
        if not n.startswith("install/"):
            continue
        leaf=Path(n).name
        if leaf.endswith((".service",".socket",".target")):
            pairs[n]=base/leaf
        elif leaf=="radio.sh":
            pairs[n]=root/"usr/local/lib/deskpet"/leaf
        elif leaf in ("momo.plymouth","momo.script","portrait.png","momo.png"):
            pairs[n]=root/"usr/share/plymouth/themes/momo"/leaf
        elif leaf=="deskpet-pam.conf":
            pairs[n]=root/"etc/pam.d/deskpet"
    fingerprints={}
    for name,p in sorted(pairs.items()):
        check(not p.is_symlink() and p.stat().st_uid==0 and not p.stat().st_mode & 0o022,"Unsafe owner/mode "+name)
        digest=build.sha(p)
        check(digest==build.sha(runtime[name]),"Hash mismatch "+name)
        fingerprints[name]=digest
    evidence["matched_source_files"]=len(pairs)
    evidence["installed_hashes"]=fingerprints
    evidence["deployed_tree_sha256"]=tree_hash(fingerprints)
    evidence["empty_world_writable_set"]=True
    packages={}
    for stanza in (root/"var/lib/dpkg/status").read_text().split("\n\n"):
        fields=dict(s.split(": ",1) for s in stanza.splitlines() if s and s[0]!=" " and ": " in s)
        if fields.get("Status")=="install ok installed":
            packages[fields["Package"]+":"+fields["Architecture"]]=fields["Version"]
    forbidden=[n for n in packages if re.search(r"^(chromium|firefox|libwebkit|libqt[56]webengine|libqt6gui|libqt6widgets|python3-pyside|lightdm|xserver-xorg-core|epiphany-browser|falkon|midori|gdm3|konqueror|libqt6webview)",n,re.I)]
    check(not forbidden, "Unexpected browser or desktop package")
    check("systemd.unit=deskpet.target" in cmd and (base/"deskpet.target").is_file(),"Not the DeskPet boot target")
    check('PRETTY_NAME="DeskPet OS 1.0"' in (root/"etc/os-release").read_text(),"OS branding missing")
    check(not any(x.endswith((".js",".css",".html",".py")) or x=="deskpet/server.py" for x in actual),"Web UI found")
    evidence["native"]={"renderer":"Rust / tiny-skia + softbuffer / Wayland","boot_target":"deskpet.target","control":"AF_UNIX",
                        "browser_packages":forbidden,"native_ui_html_js_css":0,"inference":"OpenBot on demand, Unix sockets"}
    if inventory is not None:
        inventory.update(packages)
    evidence["package_count"]=len(packages)
    evidence["package_set_sha256"]=tree_hash(packages)
    evidence["packages"]={k:v for k,v in packages.items() if k.split(":")[0] in (
        "libwayland-client0","libxkbcommon0","alsa-utils","fonts-noto-cjk","linux-image-rpi-2712","python3","systemd","labwc",
        "raspi-firmware","python3-libgpiod","rpicam-apps","rpicam-apps-lite","libcamera-apps","cloud-init","network-manager","libwlroots-0.20")}
    stats=os.statvfs(root)
    evidence["free_MiB"]=stats.f_bavail*stats.f_frsize//2**20
    return evidence


if __name__=="__main__":
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("image",type=Path)
    ap.add_argument("--inventory",type=Path,help="Write the installed package versions and architectures")
    ap.add_argument("--cache",type=Path,help="Compare the installed files with both locked inference archives")
    args=ap.parse_args()
    tab=build.verify_layout(args.image)
    with target(args.image) as (root,fw):
        packages={}
        out=inspect(root,fw,inventory=packages,cache=args.cache)
    if args.inventory:
        if args.inventory.exists() or args.inventory.is_symlink():
            raise FileExistsError("Save the inventory to a new path")
        with args.inventory.open("x",encoding="utf8") as f:
            f.write(json.dumps(packages,sort_keys=True,indent=2)+"\n")
    out["partitions"]=[{k:x[k] for k in ("start","size","type")} for x in tab["partitions"]]
    print(json.dumps(out,indent=2))
