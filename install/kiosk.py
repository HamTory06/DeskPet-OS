#!/usr/bin/python3
"""Single-purpose labwc session. No user shell, panel or external desktop."""
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time
import socket

CONTROL=Path("/run/deskpet-session/momo.sock")
MATRICES = {90:"0 -1 1 1 0 0",270:"0 1 0 -1 0 1"}
LIB = Path("/usr/local/lib/deskpet")


def health():
    try:
        with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as conn:
            conn.settimeout(2.5)
            conn.connect(str(CONTROL))
            conn.sendall(b'{"op":"health"}\n')
            with conn.makefile("rb") as stream:
                data=json.loads(stream.readline(2048))
        return data if data.get("ok") and data.get("rotation") in MATRICES else {}
    except (ValueError,OSError,AttributeError):
        return {}


def compositor(runtime, ready):
    d = runtime/"deskpet-labwc"
    d.mkdir(mode=0o700,exist_ok=True)
    rotation = ready["rotation"]
    # Apply exactly one coordinate transform. The panel overlay already provides
    # the native orientation. Do not also set libinput calibration via a udev rule.
    (d/"rc.xml").write_text(f"""<?xml version="1.0"?>
<labwc_config>
  <core><decoration>client</decoration><gap>0</gap></core>
  <theme><dropShadows>no</dropShadows></theme>
  <keyboard><keybind key="W-F12"><action name="None"/></keybind></keyboard>
  <mouse><context name="Root"><mousebind button="Right" action="Press"><action name="None"/></mousebind></context></mouse>
  <touch deviceName="" mapToOutput="" mouseEmulation="no"/>
  <libinput><device category="touch"><calibrationMatrix>{MATRICES[rotation]}</calibrationMatrix></device></libinput>
</labwc_config>
""",encoding="utf8")
    for f in ("autostart","environment","shutdown"):
        (d/f).write_text("# Managed DeskPet session\n")
    (d/"menu.xml").write_text("<openbox_menu/>\n")
    os.environ.update(DESKPET_TRANSFORM=str(rotation), DESKPET_INSTANCE=ready["instance"],
                      XKB_DEFAULT_LAYOUT="us",XDG_SESSION_TYPE="wayland",
                      XDG_CURRENT_DESKTOP="labwc",XDG_CONFIG_HOME=str(runtime/"deskpet-config"))
    os.execv("/usr/bin/labwc",["labwc","-C",str(d),"-S",str(LIB/"kiosk.py")+" panel"])


def displays():
    raw = subprocess.check_output(["wlr-randr"],timeout=5,text=True)
    return [m[1] for m in re.finditer(r"^([a-zA-Z0-9_.-]+)\s",raw,re.M)]


def configure_screen():
    rotation = os.environ["DESKPET_TRANSFORM"]
    headless = os.environ.get("WLR_BACKENDS")=="headless"
    for attempt in range(18):
        try:
            names = displays()
            panel = next((x for x in names if x.startswith("DSI-")),None)
            if not panel and headless:
                panel = next((x for x in names if x.startswith("HEADLESS-")),None)
            if panel:
                cmd = ["wlr-randr","--output",panel,"--on","--scale","1","--transform",rotation]
                if headless:
                    cmd += ["--custom-mode","480x800"]
                for name in names:
                    if name!=panel and not name.startswith("NOOP-"):
                        cmd += ["--output",name,"--off"]
                subprocess.run(cmd,check=True,timeout=6)
                print("Display prepared",panel,"transform",rotation,flush=True)
                return True
        except (subprocess.SubprocessError,OSError):
            pass
        time.sleep(.45)
    return False


def panel(runtime):
    if not configure_screen():
        raise SystemExit("Waiting for DSI output")
    env={**os.environ,"QT_QPA_PLATFORM":"wayland","QT_WAYLAND_DISABLE_WINDOWDECORATION":"1",
         "QT_SCALE_FACTOR":"1","QT_AUTO_SCREEN_SCALE_FACTOR":"0","PYTHONNOUSERSITE":"1"}
    child=subprocess.Popen(["/usr/bin/python3","-B","-s","-m","deskpet","--panel"],
                           cwd="/opt/deskpet/current",env=env,stdin=subprocess.DEVNULL)
    try:
        failures=0
        ready=False
        started=time.monotonic()
        while child.poll() is None:
            time.sleep(3)
            h=health()
            if not h:
                failures+=1
                if failures>=5:
                    break
            elif h["instance"]!=os.environ["DESKPET_INSTANCE"]:
                break
            else:
                failures=0
                if h.get("display"):ready=True
                elif ready or time.monotonic()-started>150:
                    break
    finally:
        if child.poll() is None:
            child.terminate()
            try: child.wait(timeout=6)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()


def main():
    if os.geteuid()==0:
        raise SystemExit("Non-root session required")
    rt = Path(os.environ.get("XDG_RUNTIME_DIR",f"/run/user/{os.getuid()}"))
    if not rt.is_dir() or rt.stat().st_uid != os.getuid():
        raise SystemExit("PAM runtime unavailable")
    os.environ["XDG_RUNTIME_DIR"] = str(rt)
    os.environ["DBUS_SESSION_BUS_ADDRESS"] = "unix:path="+str(rt/"bus")
    if sys.argv[1:]==["panel"]:
        panel(rt)
        return
    for _ in range(60):
        state = health()
        if state:
            compositor(rt,state)
        time.sleep(.5)
    raise SystemExit("Waiting for local service")


if __name__=="__main__":
    main()
