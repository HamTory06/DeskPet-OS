"""On-device Qt acceptance with no QtTest, display, Internet, key, or physical audio."""
from __future__ import annotations

import argparse
from datetime import datetime,timezone
import gc
import json
import os
from pathlib import Path
import platform
import sys
import tempfile
import time


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--app",required=True,type=Path,help="Root where the deployed deskpet module resides")
    p.add_argument("--out",type=Path)
    p.add_argument("--rounds",type=int,default=6,choices=range(1,301),metavar="1..300")
    args=p.parse_args()
    root=args.app.resolve()
    os.environ["QT_QPA_PLATFORM"]="offscreen"
    os.environ["QT_SCALE_FACTOR"]="1"
    if args.out:
        args.out.mkdir(parents=True,exist_ok=True)
    sys.path.insert(0,str(root))
    import deskpet
    from deskpet.app import DeskPet
    from deskpet.ipc import Direct
    from deskpet.native_bridge import NativeBridge
    from deskpet.native_ui import MomoWindow
    from deskpet.native_style import Rail
    from PySide6.QtCore import Qt,QEvent,QPointF,QCoreApplication,qVersion
    from PySide6.QtGui import QMouseEvent,QFontMetrics
    from PySide6.QtWidgets import QApplication,QPushButton
    assert Path(deskpet.ROOT).resolve()==root
    app=QApplication(["DeskPet standalone verification"])
    app.setQuitOnLastWindowClosed(False)
    exceptions=[]
    previous=sys.excepthook
    def trap(kind,error,tb):
        exceptions.append(kind.__name__)
        previous(kind,error,tb)
    sys.excepthook=trap

    def spin(ms=0):
        deadline=time.monotonic()+ms/1000
        while True:
            app.processEvents()
            QCoreApplication.sendPostedEvents(None,QEvent.Type.DeferredDelete)
            assert not exceptions,exceptions
            if time.monotonic()>=deadline:
                return
            time.sleep(.004)

    def wait(check,label):
        limit=time.monotonic()+14
        while not check():
            if time.monotonic()>limit:
                raise RuntimeError("No "+label)
            spin(10)

    with tempfile.TemporaryDirectory(prefix="momo-qt-") as profile:
        service=DeskPet(Path(profile),simulator=True)
        service.start()
        direct=Direct(service)
        bridge=NativeBridge(direct)
        window=MomoWindow(bridge,simulator=True,audio_device="mock")
        window.show()
        bridge.start()
        left=Qt.MouseButton.LeftButton
        records=[]
        samples=[]
        def target(name):
            host=window.overlays[-1] if window.overlays else window.page
            chosen=[b for b in host.findChildren(QPushButton) if b.isVisible() and b.isEnabled()
                    and name in (b.text(),b.accessibleName())]
            assert len(chosen)==1,(name,len(chosen))
            return chosen[0]
        def tap(name):
            b=target(name)
            pt=QPointF(b.rect().center())
            pos=b.mapToGlobal(pt)
            top=window.childAt(b.mapTo(window,b.rect().center()))
            assert top is b,(name,type(top))
            assert min(b.width(),b.height())>=44,(name,b.size().toTuple())
            QCoreApplication.sendEvent(b,QMouseEvent(QEvent.Type.MouseButtonPress,pt,pos,left,left,
                                                      Qt.KeyboardModifier.NoModifier))
            assert b.isDown(),name
            QCoreApplication.sendEvent(b,QMouseEvent(QEvent.Type.MouseButtonRelease,pt,pos,left,
                                                      Qt.MouseButton.NoButton,Qt.KeyboardModifier.NoModifier))
            records.append(name)
            spin(4)
        def frame(name):
            spin(255)
            view=window.grab()
            assert view.width()==800 and view.height()==480,(name,view.size().toTuple())
            if args.out:
                assert view.save(str(args.out/(name+".png")))
        def reclaim():
            spin(40)
            gc.collect()
            spin(40)
            return len(app.allWidgets())

        try:
            wait(lambda:direct.display and window.state,"native first paint")
            assert not window.state["setup"]
            assert all(QFontMetrics(target("설정 시작").font()).inFont(c) for c in "모모수첩일정알림")
            frame("native-welcome")
            tap("오프라인으로 시작")
            wait(lambda:window.page is window.home_view,"offline first use")
            home=window.home_view
            dock=home.controls
            frame("native-dock")
            assert dock.shown and dock.isEnabled() and dock.motion.value==1.
            home.set_menu(False)
            spin(25)
            closing=dock.motion.value
            assert not dock.isEnabled()
            home.set_menu(True)
            opening=dock.motion.value
            assert abs(opening-closing)<.01
            # The next action happens while the dock is appearing.
            tap("글로 대화")
            assert type(window.page).__name__=="ChatPage"
            page=window.page
            page.field.setText("중간에 적어 둔 메모")
            tap("최소화")
            assert page.isHidden() and window.minimised["ChatPage"] is page
            tap("글로 대화")
            assert window.page is page and page.field.text()=="중간에 적어 둔 메모"
            tap("닫기")
            tap("수첩")
            book=window.page
            tap("확대 및 복원")
            assert book.width()==800 and not book.findChild(Rail).isVisible()
            tap("확대 및 복원")
            assert book.width()==780 and book.findChild(Rail).isVisible()
            tap("닫기")
            # Reduced motion is persisted and takes effect at the service boundary.
            window.save(dict(reduceMotion=True,reduceTransparency=True))
            wait(lambda:window.property("reduceMotion") and window.property("reduceTransparency"),
                 "accessibility flags")
            home.set_menu(False)
            assert dock.isHidden() and not dock.isEnabled()
            home.set_menu(True)
            assert dock.motion.value==1. and dock.isVisible()
            for i in range(args.rounds+1):
                tap("설정")
                tap("개인정보")
                assert window.page.tab=="privacy"
                tap("최소화")
                tap("설정")
                assert window.page.tab=="privacy"
                tap("닫기")
                assert not window.minimised and not window.overlays
                if i in {0,args.rounds//2,args.rounds}:
                    samples.append(reclaim())
            assert max(samples)<=min(samples)+2,samples
            window.save(dict(reduceMotion=False,reduceTransparency=False))
            wait(lambda:not window.property("reduceMotion") and not window.property("reduceTransparency"),
                 "standard motion")
            assert not window.state["budget"]["requests"] and not service.settings.credentials()
            assert not window.speech.active and not window.speech.playing
            info=dict(at=datetime.now(timezone.utc).isoformat(timespec="seconds"),
                      qt=qVersion(),python=platform.python_version(),machine=platform.machine(),
                      system=sys.platform,platform=app.platformName(),app_version=deskpet.VERSION,
                      screen=[window.width(),window.height()],actions=len(records),
                      interrupted_dock=[round(closing,6),round(opening,6)],restored_draft=True,
                      model_requests=0,physical_audio=False,
                      widgets=samples,rounds=args.rounds,exceptions=exceptions)
            if args.out:
                (args.out/"native-qt.json").write_text(json.dumps(info,indent=2)+"\n",encoding="utf8")
            print("QT_DEVICE_OK",json.dumps(info),flush=True)
        finally:
            window.close()
            bridge.close()
            service.close()
            sys.excepthook=previous


if __name__=="__main__":
    main()
