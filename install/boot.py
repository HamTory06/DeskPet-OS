#!/usr/bin/python3
"""Edit only the Raspberry Pi boot configuration, preserving root identity and Imager data."""
from pathlib import Path
import re
import sys

BEGIN = "# >>> DeskPet OS 1.0 >>>"
END = "# <<< DeskPet OS 1.0 <<<"


def render(config, cmdline):
    if config.count(BEGIN)!=config.count(END) or config.count(BEGIN)>1:
        raise ValueError("Unbalanced DeskPet config.txt section")
    if BEGIN in config:
        before,_,rest=config.partition(BEGIN)
        section,mark,after=rest.partition(END)
        if not mark or len(section)>1500:
            raise ValueError("Review config.txt before continuing")
        config=before.rstrip()+"\n"+after.lstrip("\n")
    enabled = [l.split("#",1)[0].strip() for l in config.splitlines()]
    if any(re.match(r"dtoverlay=(vc4-(?:fkms|kms-dsi)|WS_)",l) for l in enabled):
        raise ValueError("Conflicting DSI overlay already configured. Keep a single panel overlay.")
    config = re.sub(r"(?m)^([ \t]*display_auto_detect\s*=\s*1[ \t]*)$",r"# \1",config)
    extra = ["[all]","disable_splash=1","display_auto_detect=0","camera_auto_detect=1",
             "arm_64bit=1","auto_initramfs=1","disable_overscan=1"]
    if not any(s.split(",")[0]=="dtoverlay=vc4-kms-v3d" for s in enabled):
        extra.append("dtoverlay=vc4-kms-v3d")
    extra.extend(["[pi5]","dtoverlay=vc4-kms-dsi-waveshare-panel,4_0_inch","[all]"])
    config = config.rstrip()+"\n\n"+"\n".join([BEGIN,*extra,END])+"\n"
    if len(cmdline.strip().splitlines())!=1 or "root=" not in cmdline:
        raise ValueError("Unexpected kernel command line")
    args = [p for p in cmdline.split() if p not in {"quiet","splash","logo.nologo",
            "plymouth.ignore-serial-consoles"} and not p.startswith((
            "loglevel=","systemd.unit=","vt.global_cursor_default=","systemd.show_status=","cfg80211.ieee80211_regdom="))]
    args.extend(["quiet","splash","plymouth.ignore-serial-consoles","logo.nologo","loglevel=3",
                 "vt.global_cursor_default=0","systemd.show_status=false","cfg80211.ieee80211_regdom=KR","systemd.unit=deskpet.target"])
    return config, " ".join(args)+"\n"


def main():
    fw=Path("/boot/firmware")
    a,b=fw/"config.txt",fw/"cmdline.txt"
    if not (fw/"overlays/vc4-kms-dsi-waveshare-panel.dtbo").is_file():
        raise SystemExit("Missing Waveshare KMS panel overlay")
    cfg,cmd=render(a.read_text(),b.read_text())
    for p,data in ((a,cfg),(b,cmd)):
        tmp=p.with_suffix(".deskpet.tmp")
        with tmp.open("x",encoding="utf8") as dest:
            dest.write(data)
        tmp.replace(p)


if __name__=="__main__":
    main()
