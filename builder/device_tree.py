#!/usr/bin/env python3
"""Read-only Device Tree integration test. Runs in the Pi userland inside a QEMU overlay."""
from __future__ import annotations
from pathlib import Path
import argparse
import json
import os
import subprocess
import tempfile


def require(ok, msg):
    if not ok:
        raise ValueError(msg)


def get(file, node, prop, typ="s"):
    return subprocess.check_output(["fdtget","-t",typ,str(file),node,prop],text=True).strip()


def assess():
    fw=Path("/boot/firmware")
    overlays=fw/"overlays"
    settings=(fw/"config.txt").read_text().splitlines()
    require("dtoverlay=vc4-kms-v3d" in settings,"Missing KMS")
    require("camera_auto_detect=1" in settings,"Missing camera auto detection")
    require("dtoverlay=vc4-kms-dsi-waveshare-panel,4_0_inch" in settings,"Wrong display")
    kms=get(overlays/"overlay_map.dtb","/vc4-kms-v3d","bcm2712")
    require(kms=="vc4-kms-v3d-pi5","Unexpected Pi 5 alias")
    results=[]
    for base in sorted(fw.glob("bcm2712*-rpi-5-b.dtb")):
        warnings=[]
        with tempfile.TemporaryDirectory() as temp:
            src=base
            # The last merge simulates the overlay that a detected IMX708 would receive.
            for i,(name,params) in enumerate(((kms,[]),("vc4-kms-dsi-waveshare-panel",["4_0_inch"]),
                                             ("imx708",["cam0"]))):
                dst=Path(temp)/f"combined{i}.dtb"
                run=subprocess.run(["dtmerge",str(src),str(dst),str(overlays/(name+".dtbo")),*params],
                                   capture_output=True,check=True,text=True)
                if run.stderr.strip():
                    warnings.append(run.stderr.strip()[:200])
                src=dst
            nodes={s:get(src,"/__symbols__",s) for s in ("csi0","dsi1","i2c_csi_dsi0","i2c_csi_dsi1")}
            for alias,path in nodes.items():
                require(get(src,path,"status")=="okay",alias+" disabled")
            dsi=nodes["i2c_csi_dsi1"]
            csi=nodes["i2c_csi_dsi0"]
            require(dsi!=csi,"Bus collision")
            panel=get(src,dsi+"/panel_disp1@45","compatible")
            touch=get(src,dsi+"/goodix@14","compatible")
            sensor=get(src,csi+"/imx708@1a","compatible")
            lens=get(src,csi+"/dw9817@c","compatible")
            require(panel=="waveshare,4.0inch-panel" and touch=="goodix,gt911","Wrong Waveshare SKU")
            require(sensor=="sony,imx708" and "dw9817" in lens,"Wrong camera or autofocus")
            require(get(src,csi+"/imx708@1a","lens-focus","x")==get(src,csi+"/dw9817@c","phandle","x"),
                    "Autofocus wiring mismatch")
            coords=[int(get(src,dsi+"/goodix@14","touchscreen-size-"+k,"u")) for k in ("x","y")]
            flags=subprocess.check_output(["fdtget","-p",str(src),dsi+"/goodix@14"],text=True).splitlines()
            require(coords==[800,480] and "touchscreen-swapped-x-y" in flags,"Touch dimensions")
            result={"base":base.name,"kms":kms,"buses":nodes,"panel":panel,"touch":touch,
                    "sensor_if_detected":sensor,"focus":lens,"touch_native_input":coords,
                    "touchscreen_flags":[f for f in flags if f.startswith("touchscreen-")],
                    "warnings":list(dict.fromkeys(warnings))}
            results.append(result)
    require(results,"No Pi 5 DTB")
    print("DEVICE_TREE "+json.dumps(results,ensure_ascii=True,sort_keys=True))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work",type=Path,required=True)
    parser.add_argument("--output",type=Path,required=True)
    args=parser.parse_args()
    import vm
    import build
    work=args.work.resolve()
    img=work/"pi.img"
    build.verify_layout(img)
    with tempfile.TemporaryDirectory(dir=work,prefix="dt-check-") as td:
        temp=Path(td)
        (temp/"kernel").symlink_to(work/"kernel",target_is_directory=True)
        os.link(img,temp/"target.img")
        (temp/"check.sh").write_text("set -eu\npython3 -IB /run/build/tree.py --guest\n")
        files={"guest.sh":build.HERE/"guest.sh","check.sh":temp/"check.sh","tree.py":Path(__file__)}
        log=vm.vm(temp,temp/"target.img","check",files,snapshot=True,mem=1300,timeout=230)
        rows=json.loads(next(x[12:] for x in log.splitlines() if x.startswith("DEVICE_TREE ")))
        with args.output.open("x",encoding="utf-8") as f:
            f.write(json.dumps(rows,indent=2,ensure_ascii=False)+"\n")
        print("Verified",len(rows),"DTBs. Review warnings in",args.output)


if __name__=="__main__":
    import sys
    if sys.argv[1:]==["--guest"]:
        assess()
    else:
        main()
