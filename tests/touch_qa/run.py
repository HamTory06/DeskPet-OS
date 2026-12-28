#!/usr/bin/env python3
"""Measure the installed compositor's two portrait-panel rotations in a disposable VM."""
from __future__ import annotations
import argparse
import base64
import hashlib
from datetime import datetime, timezone
import json
import math
import os
from pathlib import Path
import re
import socket
import struct
import subprocess
import tempfile
import time
from prepare import HERE, private, require, verify, vm


def boot(tmp,work,base,env,angle,identity,subpixel,preview):
    # Reuse the pinned initramfs serializer, never the normal interactive viewer.
    (tmp/"guest").symlink_to(work/"guest",target_is_directory=True)
    for src,dest in (("guest-init.sh","guest-init"),
                     ("guest_contact.py","viewer-qa")):
        (tmp/dest).write_bytes((HERE/src).read_bytes())
    if preview:
        # An optional preview lives only in the private initramfs + qcow2.
        # Keep the normal release command free of a second disk or host share.
        with (tmp/"viewer-qa").open("ab") as handle:
            handle.write(b"\n")
            for start in range(0,len(preview),3*1024):
                handle.write(b"#~"+base64.b64encode(preview[start:start+3*1024])+b"\n")
    vm.HERE=tmp
    vm.MODULES=(*vm.MODULES,"uinput")
    kernel,archive=vm.initramfs(tmp)
    subprocess.run(["qemu-img","create","-q","-f","qcow2","-F","raw","-b",str(base),"touch.qcow2"],
                   cwd=tmp,env=env,check=True)
    info=json.loads(subprocess.check_output(["qemu-img","info","--output=json","-f","qcow2","touch.qcow2"],
                                             cwd=tmp,env=env))
    require(info["full-backing-filename"]==str(base) and info["backing-filename-format"]=="raw"
            and info["virtual-size"]==vm.IMAGE_BYTES,"Invalid backing file")
    flags="console=ttyAMA0 root=/dev/vda2 rw panic=1 loglevel=3 systemd.show_status=no "
    flags+=f"systemd.unit=deskpet.target vt.global_cursor_default=0 quiet deskpet.touchqa=1 deskpet.rotation={angle}"
    if preview:
        flags+=" deskpet.touchpreview="+hashlib.sha256(preview).hexdigest()
    if identity:
        flags+=" deskpet.identitycontrol=1"
    if subpixel:
        flags+=" deskpet.subpixel=1"
    cmd=[
        "qemu-system-aarch64","-machine","virt,gic-version=3","-cpu","cortex-a76",
        "-accel","tcg,thread=multi","-smp","3","-m","2048","-name","DeskPet touch QA",
        "-nodefaults","-no-user-config","-nic","none","-audiodev","none,id=silent",
        "-monitor","none","-serial","file:../console.log","-L",str(work/"environment/usr/share/qemu"),
        "-sandbox","on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny",
        "-display","sdl,gl=off","-no-reboot",
        "-device","virtio-gpu-pci,xres=480,yres=800,max_outputs=1",
        "-object","rng-builtin,id=random","-device","virtio-rng-pci,rng=random",
        "-kernel",str(kernel),"-initrd",str(archive),"-append",flags,
        "-drive","if=virtio,format=qcow2,file=touch.qcow2,cache=writeback",
        "-qmp","unix:qa.sock,server=on,wait=off"]
    return subprocess.Popen(cmd,cwd=tmp,env=env,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL)


def screenshot(tmp,number):
    """Read only the actual virtual GPU scanout. There is no QMP input path here."""
    with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as sock:
        sock.settimeout(5)
        sock.connect(str(tmp/"qa.sock"))
        with sock.makefile("rb") as stream:
            require("QMP" in json.loads(stream.readline()),"QMP not ready")
            def command(op,fields=None):
                require(op in ("qmp_capabilities","screendump"),"Read-only display checks only")
                raw=json.dumps({"execute":op,"arguments":fields or {}}).encode()+b"\n"
                sock.sendall(raw)
                while True:
                    answer=json.loads(stream.readline())
                    if "return" in answer:
                        return
                    require("event" in answer,"QMP "+str(answer))
            command("qmp_capabilities")
            command("screendump",{"filename":"frame.ppm","format":"ppm"})
            if number==1:
                command("screendump",{"filename":"../portrait.png","format":"png"})
    with (tmp/"frame.ppm").open("rb") as f:
        require(f.readline().strip()==b"P6","Expected RGB")
        size=tuple(map(int,f.readline().split()))
        require(f.readline().strip()==b"255" and size==(480,800),f"Unexpected physical size {size}")
        rgb=f.read()
    require(len(rgb)==480*800*3,"Invalid scanout pixels")
    # Search all possible marker locations without assuming the matrix's sign.
    # Text, sensor feedback and action buttons lie outside the sample windows.
    candidates=[]
    for u,v in ((58,58),(422,58),(240,400),(58,742),(422,742)):
        xs=[];ys=[]
        for y in range(v-39,v+39):
            for x in range(u-39,u+39):
                offset=3*(y*480+x)
                r,g,b=rgb[offset:offset+3]
                if ((r<50 and 75<g<135 and b>174) or
                    (85<r<150 and g>215 and b>180)):
                    xs.append(x+.5)
                    ys.append(y+.5)
        if len(xs)>100:
            candidates.append([round(sum(xs)/len(xs),2),round(sum(ys)/len(ys),2),len(xs)])
    return candidates


def observe(proc,tmp,out):
    log=out/"console.log"
    scans=[]
    cursor=0
    deadline=time.monotonic()+480
    while proc.poll() is None:
        require(time.monotonic()<deadline,"VM timed out")
        if log.exists():
            with log.open("rb") as f:
                f.seek(cursor)
                for line in f:
                    if not line.endswith(b"\n"):
                        break
                    cursor+=len(line)
                    if line.startswith(b"TOUCHQA_SCAN "):
                        idx,u,v=map(int,line.split()[1:])
                        centers=screenshot(tmp,idx)
                        scans.append({"sample":idx,"virtual_contact_px":[u,v],"scanout_candidates":centers})
                        (out/"scanout.json").write_text(json.dumps(scans,indent=2)+"\n")
                        print("Panel sample",idx,[u,v],"visible at",centers,flush=True)
                    elif line.startswith(b"TOUCHQA_") and len(line)<480:
                        print(line.decode(errors="replace").strip(),flush=True)
        time.sleep(.1)
    require(proc.returncode==0,"QEMU terminated abnormally")
    return scans


def assess(out,scans,angle,negative,expected,subpixel,preview_digest):
    log=(out/"console.log").read_text(errors="replace")
    require("TOUCHQA_COMPLETE" in log,"Guest acceptance missing. See "+str(out/"console.log"))
    raw=log.partition("TOUCHQA_PNG_BEGIN\n")[2].partition("TOUCHQA_PNG_END")[0]
    picture=base64.b64decode("".join(raw.split()),validate=True)
    require(picture[:8]==b"\x89PNG\r\n\x1a\n" and struct.unpack_from(">II",picture,16)==(800,480),
            "Expected 800x480 compositor screenshot")
    (out/"touch-check.png").write_bytes(picture)
    info=json.loads(re.search(r"^TOUCHQA_RESULT (\{.*\})$",log,re.M).group(1))
    info.update(time_utc=datetime.now(timezone.utc).isoformat(timespec="seconds"),
                physical_px=[480,800],scanout=scans,raw_sha256=expected,
                input_units_per_pixel=10 if subpixel else 1,
                control="identity" if negative else "production",firmware="QEMU virt",kernel=vm.KERNEL)
    info.update(preview_sha256=preview_digest)
    if preview_digest:
        require(info["native_sha256"]==preview_digest,"Overlay binary does not match the supplied preview")
    require(info["rotation"]==angle and info["backend"]=="rust-wayland" and info["panel"]==[800,480],
            "Invalid orientation or native Rust runtime")
    require(info["display_info"]["aspectRatio"]=="5:3" and info["display_info"]["supportedRatios"]==["5:3"],
            "Expected exactly one oriented DSI ratio")
    require(len(scans)==5,"Five panel samples required")
    require("TOUCHQA_DEVICE" in log and "ID_INPUT_TOUCHSCREEN=1" in log,"No udev touch evidence")
    for i,sample in enumerate(scans,1):
        centers=sample["scanout_candidates"]
        require(sample["sample"]==i and len(centers)==1,"Target not uniquely identified in display scan-out")
        sample["physical_error_px"]=round(math.dist(centers[0][:2],sample["virtual_contact_px"]),3)
        require(sample["physical_error_px"]<=2,"Touch must match the rendered target, including rotation")
    for name in ("dock","display"):
        data=log.partition("TOUCHQA_STAGE_"+name+"_BEGIN\n")[2].partition("TOUCHQA_STAGE_"+name+"_END")[0]
        image=base64.b64decode("".join(data.split()),validate=True)
        require(image[:8]==b"\x89PNG\r\n\x1a\n" and struct.unpack_from(">II",image,16)==(800,480),
                "Missing app transition")
        (out/(name+".png")).write_bytes(image)
    require(info["setup_by_touch"] and info["commands"]["panel"]=="/opt/deskpet/current/momo --panel"
            and len(info["touches"])==9 and len(info["readings"])==5,"Unexpected panel state")
    points=info["touches"][-5:]
    require(len(info["distances"])==5 and all(math.isclose(math.dist(a,b),d)
            for a,b,d in zip(info["controls"],points,info["distances"])),"Inconsistent guest coordinates")
    info["max_error_px"]=round(max(info["distances"]),4)
    info["mean_error_px"]=round(sum(info["distances"])/5,4)
    markers=[math.dist(a,b) for a,b in zip(info["controls"],info["readings"])]
    info["feedback_max_px"]=round(max(markers),4)
    info["feedback_mean_px"]=round(sum(markers)/5,4)
    print("Wayland samples",points,"max error",info["max_error_px"],"px",flush=True)
    if negative:
        accepted=info["matrix"]=="1 0 0 0 1 0" and sum(err>50 for err in info["distances"])==4
        verdict="identity control, expect four corners to miss"
    else:
        accepted=max(info["distances"])<=2 and info["matrix"]==info["production_matrix"]
        verdict="production matrix, strict 2px Wayland diagnostic limit"
    info["accepted"]=accepted
    info["check"]=verdict
    (out/"result.json").write_text(json.dumps(info,indent=2)+"\n")
    require(accepted,"Failed: "+verdict)
    print("PASS",angle,verdict)


def main():
    args=argparse.ArgumentParser(description=__doc__)
    args.add_argument("--work",type=Path,required=True)
    args.add_argument("--base",type=Path,required=True)
    args.add_argument("--sha256",required=True)
    args.add_argument("--preview",type=Path,help="Optional ARM64 momo test build, overlay only")
    args.add_argument("--preview-sha256",help="Trusted preview ELF digest, required with --preview")
    args.add_argument("--rotation",type=int,choices=(90,270),required=True)
    args.add_argument("--identity-control",action="store_true")
    args.add_argument("--subpixel",action="store_true",
                      help="Comparison sensor only. Use ten input units per display pixel.")
    args.add_argument("--run",required=True,help="New subdirectory of --work")
    args.add_argument("--evidence",type=Path,help="Optional new output directory for the numeric and image evidence only")
    a=args.parse_args()
    os.umask(0o077)
    work=private(a.work)
    env=verify(work)
    require(re.fullmatch("[a-z0-9_-]{1,36}",a.run),"Invalid run name")
    require(re.fullmatch("[0-9a-f]{64}",a.sha256),"Expected trusted raw image SHA-256")
    preview=None
    require(bool(a.preview)==bool(a.preview_sha256),"Supply both preview path and SHA-256 or neither")
    if a.preview:
        require(a.preview.is_file() and not a.preview.is_symlink() and 4096<a.preview.stat().st_size<64<<20,
                "A regular ARM64 preview is required")
        preview=a.preview.read_bytes()
        require(preview[:6]==b"\x7fELF\x02\x01" and preview[18:20]==b"\xb7\0"
                and hashlib.sha256(preview).hexdigest()==a.preview_sha256,"Preview digest or ABI mismatch")
    vm.verify_raw(a.base)
    base=a.base.resolve()
    require(vm.digest(base)==a.sha256,"Verify the raw image before boot")
    if a.evidence:
        a.evidence.mkdir(mode=0o700)
        # UNIX sockets and temporary logs stay in this user's private Linux
        # directory. Only the explicitly listed non-secret results survive.
        with tempfile.TemporaryDirectory(dir=work,prefix=a.run+"-") as root:
            out=Path(root)
            try:
                perform(a,work,base,env,preview,out)
            finally:
                for name in ("scanout.json","result.json","portrait.png","touch-check.png","dock.png","display.png"):
                    src=out/name
                    if src.is_file() and not src.is_symlink():
                        with (a.evidence/name).open("xb") as dest:
                            dest.write(src.read_bytes())
        return
    out=work/a.run
    out.mkdir(mode=0o700)
    perform(a,work,base,env,preview,out)


def perform(a,work,base,env,preview,out):
    if os.getpriority(os.PRIO_PROCESS,0)<12:
        os.nice(12-os.getpriority(os.PRIO_PROCESS,0))
    try:
        with tempfile.TemporaryDirectory(dir=out,prefix="vm-") as d:
            tmp=Path(d)
            proc=boot(tmp,work,base,env,a.rotation,a.identity_control,a.subpixel,preview)
            try:
                scans=observe(proc,tmp,out)
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
            subprocess.run(["qemu-img","check","-q","-f","qcow2","touch.qcow2"],
                           cwd=tmp,env=env,check=True)
    finally:
        require(vm.digest(base)==a.sha256,"Base image was changed")
    assess(out,scans,a.rotation,a.identity_control,a.sha256,a.subpixel,a.preview_sha256)


if __name__=="__main__":
    main()
