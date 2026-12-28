#!/usr/bin/python3
"""Read-only device report. No images, audio, SSIDs, keys or conversation text."""
from __future__ import annotations
import argparse
from datetime import datetime, timezone, timedelta
import socket
import json
from pathlib import Path
import re
import shutil
import subprocess


def run(*cmd):
    try:
        p=subprocess.run(cmd,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                         stderr=subprocess.DEVNULL,check=True,timeout=9)
        return p.stdout.decode("utf8","replace").strip()
    except (OSError,subprocess.SubprocessError):
        return ""


def read(p):
    try:return Path(p).read_text().strip()
    except OSError:return ""


def numeric(s,divisor=1):
    try:return round(int(s)/divisor,1)
    except ValueError:return None


def report():
    state={}
    try:
        with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as conn:
            conn.settimeout(4)
            conn.connect("/run/deskpet-session/momo.sock")
            conn.sendall(b'{"op":"health"}\n')
            with conn.makefile("rb") as stream:
                state=json.loads(stream.readline(2048))
    except (ValueError,OSError):
        pass
    report={"time_kst":datetime.now(timezone(timedelta(hours=9))).isoformat(timespec="seconds"),
            "model":read("/proc/device-tree/model").strip("\x00") or "unknown",
            "version":state.get("version"),"server":state.get("ok") is True,
            "panel_ready":state.get("display") is True,
            "configured_degrees":state.get("rotation"),
            "cpu_c":numeric(read("/sys/class/thermal/thermal_zone0/temp"),1000),
            "root_free_mib":round(shutil.disk_usage("/").free/2**20),
            "memory_available_mib":None,"fan_rpm":None}
    vals=re.search(r"MemAvailable:\s*(\d+)",read("/proc/meminfo"))
    if vals:report["memory_available_mib"]=round(int(vals[1])/1024)
    report["throttled_flags"]=run("vcgencmd","get_throttled") or None
    for p in Path("/sys/class/hwmon").glob("hwmon*/fan1_input"):
        report["fan_rpm"]=numeric(read(p))
        break
    report["backlight"]=any(Path("/sys/class/backlight").glob("*/brightness"))
    report["display_native"]={p.name:read(p/"modes").splitlines()[:3]
                              for p in Path("/sys/class/drm").glob("*-DSI-*")
                              if read(p/"status")=="connected"}
    report["touch_driver"]=bool(re.search("goodix|touchscreen",read("/proc/bus/input/devices"),re.I))
    report["rp1_gpio"]="rp1" in run("gpiodetect").lower()
    report["bcm17_in_use"]="deskpet-touch" in run("gpioinfo")
    report["usb_audio"]=bool(re.search(r"respeaker|seeed|xmos",read("/proc/asound/cards"),re.I))
    # --list-cameras enumerates sensors. It does not start the camera stream.
    report["imx708"]="imx708" in run("rpicam-hello","--list-cameras").lower()
    report["clock_synchronised"]=run("timedatectl","show","--property=NTPSynchronized","--value")=="yes"
    report["services"]={s:run("systemctl","show",s,"-p","ActiveState","--value") or "unknown"
                         for s in ("deskpet","deskpet-kiosk","deskpet-control.socket","NetworkManager",
                                   "ssh","ssh.socket","lightdm")}
    return report


if __name__=="__main__":
    print(json.dumps(report(), ensure_ascii=False, indent=2))
