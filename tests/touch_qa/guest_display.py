#!/usr/bin/python3
"""Launch the installed compositor and its unmodified TouchCheck on a virtual panel."""
import json
import os
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
import platform
import re
import subprocess
import sys
import time


def require(ok):
    if not ok:
        raise SystemExit("Only the isolated arm64 touch-check VM is supported")


def configure():
    """Use DRM Virtual-1 in place of DSI-1, with its native mode fixed in portrait."""
    degrees=os.environ["DESKPET_TRANSFORM"]
    require(degrees in ("90","270"))
    ok=False
    for _ in range(15):
        names=session.displays()
        if len(names)==1 and re.fullmatch(r"(Virtual|Unknown|VGA)-\d+",names[0],re.I):
            base=["wlr-randr","--output",names[0],"--on","--scale","1","--transform",degrees]
            for option in ("--mode","--custom-mode"):
                if subprocess.run(base+[option,"480x800"],timeout=8).returncode==0:
                    ok=True
                    break
        if ok:
            break
        time.sleep(.45)
    require(ok)
    outputs=subprocess.check_output(["wlr-randr"],text=True)
    require("480x800" in outputs and "Transform: "+degrees in outputs)
    print("TOUCHQA_SCREEN_CONFIG",outputs,flush=True)
    return outputs


def panel(runtime):
    degrees=os.environ["DESKPET_TRANSFORM"]
    outputs=configure()
    os.environ.update(QT_QPA_PLATFORM="wayland",QT_WAYLAND_DISABLE_WINDOWDECORATION="1",
                      QT_SCALE_FACTOR="1",QT_AUTO_SCREEN_SCALE_FACTOR="0")
    sys.path.insert(0,"/opt/deskpet/current")
    from PySide6.QtCore import QEvent,QObject,QTimer,Qt,qVersion
    from PySide6.QtGui import QWindow
    from PySide6.QtWidgets import QApplication,QWidget
    from deskpet.native_display import TouchCheck, MARKS
    from deskpet.native_style import install_style
    qt=QApplication([])
    require(qt.platformName()=="wayland")
    report=runtime/"touch-report.json"
    touches=[]
    releases=[]

    class Witness(QObject):
        def eventFilter(self,obj,event):
            if isinstance(obj,QWindow):
                if event.type()==QEvent.Type.TouchBegin:
                    pt=event.points()[0]
                    touches.append([round(pt.position().x(),3),round(pt.position().y(),3),
                                    event.pointingDevice().type().name])
                if event.type()==QEvent.Type.MouseButtonRelease:
                    releases.append(event.source().name)
            return False

    observer=Witness()
    qt.installEventFilter(observer)
    host=QWidget()
    host.setCursor(Qt.CursorShape.BlankCursor)
    host.setWindowFlag(Qt.WindowType.FramelessWindowHint)
    install_style(host)
    checker=TouchCheck(host)
    host.resize(800,480)
    checker.setGeometry(host.rect())
    host.showFullScreen()
    checker.show()
    checker.raise_()
    state=None

    def publish():
        nonlocal state
        if not host.windowHandle().isExposed():
            return
        checker.setGeometry(host.rect())
        data={"rotation":int(degrees),"qt":qVersion(),"qpa":qt.platformName(),
              "window":list(host.size().toTuple()),"panel":list(qt.primaryScreen().size().toTuple()),
              "controls":list(MARKS),"touch_begins":touches,"mouse_releases":releases,
              "readings":checker.readings,"distances":checker.distances,
              "output":[s.strip() for s in outputs.splitlines() if "current" in s or "Transform:" in s]}
        raw=json.dumps(data,ensure_ascii=True)
        if state!=raw:
            tmp=report.with_suffix(".tmp")
            tmp.write_text(raw)
            tmp.replace(report)
            state=raw
    sender=QTimer(host)
    sender.timeout.connect(publish)
    sender.start(80)
    qt.exec()


if __name__=="__main__":
    require(platform.machine()=="aarch64" and os.geteuid()!=0)
    require(b"linux,dummy-virt" in Path("/sys/firmware/devicetree/base/compatible").read_bytes())
    words=Path("/proc/cmdline").read_text().split()
    require("deskpet.touchqa=1" in words)
    angle,=[int(f.split("=")[1]) for f in words if f.startswith("deskpet.rotation=")]
    require(angle in (90,270))
    for _ in range(100):
        if Path("/run/touch-device.ready").exists():
            break
        time.sleep(.2)
    require(Path("/run/touch-device.ready").exists())
    spec=spec_from_file_location("session",Path(__file__).with_name("kiosk-physical.py"))
    session=module_from_spec(spec)
    spec.loader.exec_module(session)
    # Preserve production compositor(), XML and matrices. Only the selected
    # angle, connector adapter, and foreground diagnostic window are fixtures.
    production_health=session.health
    def selected():
        state=production_health()
        if state:
            state["rotation"]=angle
        return state
    if "deskpet.identitycontrol=1" in words:
        session.MATRICES={90:"1 0 0 0 1 0",270:"1 0 0 0 1 0"}
    if "deskpet.osflow=1" in words:
        require(angle==90 and "deskpet.identitycontrol=1" not in words)
        # Keep the production service, configured rotation, viewer lifecycle,
        # application code and command line. Only the connector is virtual.
        session.configure_screen=lambda:bool(configure())
    else:
        session.health=selected
        session.panel=panel
    session.main()
