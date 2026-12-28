"""Native display settings on a temporary profile, with no host power or audio changes."""
from __future__ import annotations

import json
from pathlib import Path
from unittest.mock import patch

from qt_ui_common import Harness, QPoint, QTest, Qt, tap, touch, until, wait
from PySide6.QtWidgets import QFileDialog
from deskpet.native_options import Scale


def slider(h,key):
    return next(w for w in h.w.page.current.findChildren(Scale) if w.key==key and w.isVisible())


def drag(h,key,steps):
    control=slider(h,key)
    before=control.value()
    low=control.minimum()
    calls=h.count("settings")
    start=QPoint(round(control.center())+8,control.height()//2)
    finger=QTest.touchEvent(control,touch)
    finger.press(0,start,control).commit()
    wait(24)
    assert control.isSliderDown() and control.value()==before
    for dx in steps:
        point=start+QPoint(dx,0)
        finger.move(0,point,control).commit()
        wait(16)
        target=min(100,max(low,before+dx*(100-low)/(control.width()-28)))
        assert abs(control.value()-target)<1,(control.value(),target)
        assert control.isSliderDown()
        assert h.service.settings.public()[key]==before and h.count("settings")==calls
    final=control.value()
    finger.release(0,point,control).commit()
    until(lambda:(h.w.state["config"][key]==final==h.service.settings.public()[key]
                  and slider(h,key).value()==final),key+" drag accepted")
    assert h.count("settings")==calls+1
    return final


def scroll_over_slider(h):
    control=slider(h,"brightness")
    calls=h.count("settings")
    area=h.w.page.current
    top=area.verticalScrollBar().value()
    start=QPoint(control.width()//2,control.height()//2)
    finger=QTest.touchEvent(control,touch)
    finger.press(0,start,control).commit()
    wait(20)
    dest=control.mapToGlobal(start-QPoint(0,55))
    finger.move(0,control.mapFromGlobal(dest),control).commit()
    wait(24)
    finger.release(0,control.mapFromGlobal(dest),control).commit()
    wait(100)
    assert not control.isSliderDown() and control.value()==10
    assert h.count("settings")==calls and h.service.settings.public()["brightness"]==10
    assert area.verticalScrollBar().value()>=top+54


def window_controls(h):
    """Operate the three in-window controls with ordinary finger gestures."""
    ui=h.w
    h.press("화면과 소리")
    page=ui.page
    assert page.size().toTuple()==(780,460)
    h.press("확대 및 복원")
    until(lambda:page.size().toTuple()==(800,480) and not page.nav.isVisible(),"focus mode")
    h.shot("settings-expanded")
    h.press("확대 및 복원")
    until(lambda:page.size().toTuple()==(780,460) and page.nav.isVisible(),"normal window")
    page.current.verticalScrollBar().setValue(145)
    h.press("최소화")
    until(lambda:ui.page is ui.home_view and ui.home_view.menu,"minimised to dock")
    assert ui.minimised.get("SettingsPage") is page and page.isHidden()
    h.shot("settings-minimised")
    h.press("설정")
    until(lambda:ui.page is page and page.tab=="display","existing settings resumed")
    assert page.current.verticalScrollBar().value()==145
    h.close_page()
    assert "SettingsPage" not in ui.minimised
    h.press("설정")
    until(lambda:getattr(ui.page,"tab",None)=="voice","fresh settings")
    assert ui.page is not page
    print("PASS zoom and restore, minimise to dock, resume with original scroll, close and reopen",flush=True)


def exercise(h,directory):
    """Start within Settings. Return to the power tab after a verified restore."""
    ui=h.w
    h.press("관리와 전원")
    file=Path(directory)/"prefs.json"
    with patch.object(QFileDialog,"getSaveFileName",return_value=(str(file),"JSON")):
        h.press("백업")
        until(file.is_file,"preference snapshot")
    saved=json.loads(file.read_bytes())["config"]
    expected={"volume","brightness","rotation","alerts","audio","reduceMotion","reduceTransparency"}
    assert set(saved)==expected and saved=={k:ui.state["config"][k] for k in expected}
    assert not saved["reduceMotion"] and not saved["reduceTransparency"]
    h.press("화면과 소리")
    assert drag(h,"volume",[13,42,80,41,97])==78
    assert drag(h,"brightness",[-12,-35,-94,-167,-192])==10
    volume=slider(h,"volume")
    tap(volume,QPoint(volume.width()-4,24))
    until(lambda:ui.state["config"]["volume"]==100 and slider(h,"volume").value()==100,"max volume")
    QTest.mouseClick(slider(h,"volume"),Qt.MouseButton.LeftButton,pos=QPoint(3,24))
    until(lambda:ui.state["config"]["volume"]==0 and slider(h,"volume").value()==0,"mute")
    scroll_over_slider(h)
    print("PASS touch sliders track 8 px grab offset and reverse, one write per drag, 0/100 volume, 10 minimum brightness, vertical scrolling without writes",flush=True)
    for title,key in (("동작 줄이기","reduceMotion"),("투명도 줄이기","reduceTransparency")):
        h.press(title)
        until(lambda:ui.state["config"][key] and h.service.settings.public()[key],key+" enabled")
        assert h.find(title).isChecked()
    h.shot("12b-accessibility")
    h.press("외형 보기")
    assert not h.top.stage.timer.isActive()
    h.press("기쁨")
    assert h.top.stage.face.mode=="happy"
    h.press("닫기")
    h.press("관리와 전원")
    with patch.object(QFileDialog,"getOpenFileName",return_value=(str(file),"JSON")):
        h.press("복원")
        h.ack("restore")
    def restored():
        for settings in (ui.state["config"],h.service.settings.public()):
            if any(settings[k]!=v for k,v in saved.items()) or any(settings[k] for k in ("camera","mic","share")):
                return False
        return True
    until(restored,"saved settings and revoked permissions")
    print("PASS reduced motion and reduced transparency, no preview timer, screen/sound backup and seven fields restored with permissions off",flush=True)


if __name__=="__main__":
    with Harness() as h:
        h.press("오프라인으로 시작")
        until(lambda:h.w.state["setup"] and h.w.page is h.w.home_view,"home")
        h.w.settings()
        until(lambda:getattr(h.w.page,"tab",None)=="voice","settings")
        window_controls(h)
        exercise(h,h.scratch.name)
