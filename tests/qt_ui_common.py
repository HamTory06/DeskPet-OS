"""QTest on one offscreen 800x480 widget tree and the real local service."""
from __future__ import annotations

import os
from pathlib import Path
import sys
import tempfile
from time import monotonic

os.environ["QT_QPA_PLATFORM"]="offscreen"
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))

from PySide6.QtCore import Qt, QPoint, QCoreApplication, QEvent, qVersion
from PySide6.QtGui import QInputMethodEvent
from PySide6.QtWidgets import QApplication, QLabel, QLineEdit, QPushButton, QScrollArea
from PySide6.QtTest import QTest
from deskpet.app import DeskPet
from deskpet.ipc import Direct
from deskpet.native_bridge import NativeBridge
from deskpet.native_ui import MomoWindow

qt=QApplication.instance() or QApplication([])
qt.setQuitOnLastWindowClosed(False)
touch=QTest.createTouchDevice()
errors=[]
old_hook=sys.excepthook
def report(t,e,trace):
    errors.append(t.__name__)
    old_hook(t,e,trace)
sys.excepthook=report
output=Path(os.environ["DESKPET_QT_SHOTS"]) if os.environ.get("DESKPET_QT_SHOTS") else None
if output:
    output.mkdir(parents=True,exist_ok=True)


def wait(ms=65):
    QTest.qWait(ms)
    assert not errors,errors


def until(test,expected,seconds=6):
    deadline=monotonic()+seconds
    while monotonic()<deadline:
        if test():
            return
        wait(18)
    raise AssertionError("Timeout waiting for "+expected)


def find_buttons(host):
    return [b for b in host.findChildren(QPushButton) if b.isVisible()]


def labels(host):
    return [b.text() for b in host.findChildren(QLabel) if b.isVisible()]


def tap(widget,pos=None,*,ms=28,finger=True):
    pos=pos or widget.rect().center()
    assert widget.isVisible() and widget.isEnabled(),widget.objectName()
    if finger:
        QTest.touchEvent(widget,touch).press(0,pos,widget).commit()
        wait(ms)
        QTest.touchEvent(widget,touch).release(0,pos,widget).commit()
    else:
        QTest.mouseClick(widget,Qt.MouseButton.LeftButton,pos=pos)
    wait()


class AuditDirect(Direct):
    def __init__(self,app):
        super().__init__(app)
        self.calls=[]
        self.readies=0
    def request(self,op,body=None):
        if op=="ready":
            self.readies+=1
        if op=="action":
            self.calls.append((body["action"],body.get("ms")))
        return super().request(op,body)


class Harness:
    def __init__(self,home=None,*,service=None,simulator=True,audio_factory=None):
        self.scratch=None
        if home is None and service is None:
            self.scratch=tempfile.TemporaryDirectory(prefix="deskpet-native-ui-")
            home=Path(self.scratch.name)
        self.owns=service is None
        self.service=service or DeskPet(home,simulator=True)
        assert self.service.device.simulator
        self.service.start()
        self.direct=AuditDirect(self.service)
        self.bridge=NativeBridge(self.direct)
        self.w=MomoWindow(self.bridge,simulator=simulator,audio_device="mock",audio_factory=audio_factory)
        self.w.resize(800,480)
        self.w.show()
        self.bridge.start()
        self.measurements=[]
        until(lambda:self.direct.display and self.w.state,"paint acknowledgement")
        wait(110)

    def __enter__(self):
        return self

    def __exit__(self,exc,detail,tb):
        if exc and output:
            self.w.grab().save(str(output/"failure.png"))
        self.w.close()
        self.bridge.close()
        if self.owns:
            self.service.close()
        self.w.deleteLater()
        QCoreApplication.sendPostedEvents(None,QEvent.Type.DeferredDelete)
        if self.scratch:
            self.scratch.cleanup()
        assert not errors,errors

    @property
    def top(self):
        return self.w.overlays[-1] if self.w.overlays else self.w.page

    def find(self,name):
        candidates=find_buttons(self.top)
        current=[b for b in candidates if b.text()==name]
        return next(iter(current),next((b for b in candidates if b.accessibleName()==name),None))

    def press(self,name,*,finger=True):
        until(lambda:self.find(name) is not None and self.find(name).isEnabled(),name)
        b=self.find(name)
        par=b.parentWidget()
        while par:
            if isinstance(par,QScrollArea):
                par.ensureWidgetVisible(b,8,12)
                wait(50)
            par=par.parentWidget()
        xy=b.mapTo(self.w,b.rect().center())
        actual=self.w.childAt(xy)
        assert actual is b or b.isAncestorOf(actual),(name,xy,actual)
        tap(b,finger=finger)

    def enter(self,label,text):
        target=next(w for w in self.top.findChildren(QLineEdit) if w.isVisible() and w.accessibleName()==label)
        target.setFocus()
        target.selectAll()
        event=QInputMethodEvent()
        event.setCommitString(text)
        qt.sendEvent(target,event)
        wait(25)
        assert target.text()==text,label

    def shot(self,name):
        # Let in-window transitions finish before evidence captures. Keep the
        # short microphone, playback and camera indicators at their live times.
        stable=output and os.environ.get("DESKPET_QT_STABLE_SHOTS")=="1"
        if stable and name not in ("07-listening","08-speech","12-camera-active"):
            wait(280)
            if self.w.notices.pending:
                until(lambda:self.w.notices.pending.accept.isEnabled(),"confirmation ready for capture")
                wait(30)
        else:
            wait(70)
        assert self.w.size().toTuple()==(800,480)
        assert self.w.devicePixelRatioF()==1
        for b in find_buttons(self.top):
            point=b.mapTo(self.w,b.rect().center())
            if not self.w.rect().contains(point) or not b.visibleRegion().contains(b.rect().center()):
                continue
            self.measurements.append((min(b.width(),b.height()),min(point.x(),800-point.x())))
        if output:
            assert self.w.grab().save(str(output/(name+".png")))

    def ack(self,kind,accept=True,match=None):
        until(lambda:self.w.notices.pending is not None,kind+" confirmation",15)
        request=self.w.state["pending"]
        assert request["kind"]==kind,(kind,request["kind"])
        if match:
            assert match in request["detail"]
        ident=request["id"]
        self.press("확인" if accept else "취소")
        until(lambda:(self.w.state.get("pending") or {}).get("id")!=ident,"confirmation consumed",14)

    def send(self,phrase):
        self.enter("메시지",phrase)
        self.press("보내기")

    def answer(self,substring):
        until(lambda:self.w.state["history"] and self.w.state["history"][-1]["role"]=="assistant"
              and substring in self.w.state["history"][-1]["text"] and not self.w.working,
              "answer containing "+substring,12)

    def count(self,action):
        return sum(n==action for n,_ in self.direct.calls)

    def face_menu(self):
        assert self.w.page is self.w.home_view
        if not self.w.home_view.menu:
            tap(self.w.home_view.face,QPoint(230,200))
        until(lambda:self.w.home_view.menu,"face menu")

    def close_page(self):
        self.press("닫기")
        until(lambda:self.w.page is self.w.home_view,"face")
