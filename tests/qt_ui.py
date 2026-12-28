"""End-to-end native panel test. Device and audio HALs are always simulated.
--live-mcp enables one read-only query to the public developer documentation MCP.
"""
from __future__ import annotations

import argparse
import base64
from pathlib import Path
import tempfile
import time
from unittest.mock import patch

from qt_ui_common import (Harness, QPoint, Qt, QTest, QLineEdit, labels,
                          wait, until, tap, touch, find_buttons, qVersion, qt)
from PySide6.QtCore import QBuffer, QIODevice
from PySide6.QtGui import QImage
from qt_settings import exercise as exercise_settings

from deskpet.native_display import MARKS
from deskpet.native_face import MOODS
from deskpet.native_chat import safe_url


def scroll_down(area):
    until(lambda:area.isVisible() and area.verticalScrollBar().maximum()>0,"scrollable settings")
    view=area.viewport()
    x=view.width()//2
    y=view.height()-60
    QTest.touchEvent(view,touch).press(0,QPoint(x,y),view).commit()
    for pos in range(y-10,40,-22):
        QTest.touchEvent(view,touch).move(0,QPoint(x,pos),view).commit()
        wait(18)
    QTest.touchEvent(view,touch).release(0,QPoint(x,40),view).commit()
    wait(580)
    assert area.verticalScrollBar().value()>0


def startup(h):
    w=h.w
    assert not w.state["setup"] and h.direct.readies==1
    h.shot("01-welcome")
    h.press("설정 시작")
    until(lambda:h.find("DeskPet Demo"),"Wi-Fi fixture")
    h.shot("02-wifi")
    h.press("직접 입력")
    h.press("Wi-Fi 비밀번호 터치 키보드")
    inputs=h.top.findChildren(QLineEdit)
    assert inputs and all(i.echoMode()==QLineEdit.EchoMode.Password for i in inputs)
    h.press("a")
    h.press("-")
    h.press("_")
    h.press("!?#")
    h.press("@")
    assert inputs[0].text()=="a-_@"
    h.press("취소")
    h.press("취소")
    assert h.count("wifi")==0
    h.press("DeskPet Demo")
    h.press("연결")
    until(lambda:w.state["wifi"]=="DeskPet Demo","selected network")
    h.press("다음")
    h.shot("03-api")
    h.press("키 입력")
    h.press("OpenAI API 키 터치 키보드")
    assert all(i.echoMode()==QLineEdit.EchoMode.Password for i in h.top.findChildren(QLineEdit))
    h.press("취소")
    h.press("취소")
    assert not h.service.settings.credentials() and not w.state["config"]["share"]
    h.press("시작하기")
    until(lambda:w.page is w.home_view,"home")
    h.shot("04-menu")
    tap(w.home_view.face,QPoint(155,200))
    assert not w.home_view.menu
    wait(830)
    h.shot("05-face")
    tap(w.home_view.face,QPoint(240,210),ms=780)
    assert "음성 대화 준비" in labels(h.top)
    assert not w.speech.active
    h.press("취소")
    h.face_menu()
    h.press("잠자기")
    until(lambda:w.home_view.face.model.mode=="sleep","sleep")
    h.shot("06-sleep")
    tap(w.home_view.face,QPoint(300,230))
    assert w.home_view.menu
    print("PASS Qt touch startup, private fields, setup without API keys, hold, sleep and wake",flush=True)


def notebook(h):
    ui=h.w
    h.press("수첩")
    h.press("메모")
    h.press("등록")
    h.press("수첩 내용 터치 키보드")
    h.shot("07-keyboard")
    h.press("ㄱ")
    h.service.planner.execute("timer",{"title":"작성 중 알림","seconds":1})
    until(lambda:ui.active_alert,"timer during virtual typing")
    h.shot("08-alert")
    h.press("알림 확인")
    until(lambda:not ui.active_alert,"timer acknowledged")
    h.press("ㅏ")
    h.press("완료")
    assert ui.page.editing.title_field.text()=="가"
    h.press("저장")
    until(lambda:not ui.overlays and ui.page.model.rowCount()==1,"memo visible")
    assert h.service.planner.list(kind="note")[0]["title"]=="가"
    h.shot("09-memo")
    tap(ui.page.list.viewport(),QPoint(186,35))
    h.press("삭제")
    h.ack("delete",False)
    assert h.service.planner.list(kind="note")
    h.press("삭제")
    h.ack("delete",True)
    until(lambda:not h.service.planner.list(kind="note") and not ui.overlays,"memo deletion")
    h.press("기억")
    h.press("등록")
    h.enter("수첩 내용","오전 회의 선호")
    h.press("저장")
    until(lambda:not ui.overlays and ui.page.model.rowCount()==1,"saved memory")
    h.close_page()
    print("PASS Hangul composition across alarm, denied and accepted deletion, memory persisted",flush=True)


def fake_photo():
    image=QImage(800,480,QImage.Format.Format_RGB32)
    image.fill(Qt.GlobalColor.darkCyan)
    output=QBuffer()
    output.open(QIODevice.OpenModeFlag.WriteOnly)
    assert image.save(output,"JPEG")
    time.sleep(.65)
    return base64.b64encode(bytes(output.data())).decode("ascii")


def privacy(h,directory):
    ui=h.w
    h.press("설정")
    h.shot("10-budget")
    h.press("개인정보")
    h.shot("11-privacy")
    h.press("카메라 사용 허용")
    h.press("허용")
    until(lambda:ui.state["config"]["camera"],"camera permission")
    with patch.object(h.service.device,"photo",side_effect=fake_photo) as capture:
        h.press("한 장 촬영")
        h.ack("photo",False)
        capture.assert_not_called()
        h.press("한 장 촬영")
        h.press("확인")
        until(lambda:ui.notices.camera is not None,"capture indicator")
        h.shot("12-camera-active")
        until(lambda:ui.notices.preview is not None,"temporary photo")
        assert ui.notices.preview.picture.pixmap().width()>100
        capture.assert_called_once()
        h.press("닫기")
        assert ui.notices.preview is None
    assert not list(directory.glob("*.jpg"))
    exercise_settings(h,directory)
    h.press("종료")
    h.ack("power",False)
    assert not h.service.device.last_control
    h.press("재시작")
    h.ack("power")
    assert h.service.device.last_control=="reboot" and h.service.device.simulator
    h.shot("13-power")
    h.press("Wi-Fi")
    h.press("오프라인 시험")
    until(lambda:ui.state["simulatedOffline"],"offline")
    h.close_page()
    h.press("글로 대화")
    h.send("오늘 일정 알려줘")
    until(lambda:any(x["role"]=="assistant" for x in ui.state["history"]),"offline local reply")
    assert ui.state["budget"]["tokens"]==0
    h.close_page()
    h.press("설정")
    h.press("Wi-Fi")
    h.press("오프라인 시험")
    until(lambda:not ui.state["simulatedOffline"],"restored network")
    h.close_page()
    print("PASS one-shot approval before simulated frame, indicator, close, safe backup/restore and simulated power/network",flush=True)


def calibration(h):
    h.press("설정")
    h.press("화면과 소리")
    h.shot("14-display")
    h.press("90°")
    h.press("270°")
    until(lambda:h.w.state["config"]["rotation"]==270,"rotation")
    scroll_down(h.w.page.current)
    h.press("검사")
    for x,y in MARKS:
        tap(h.top,QPoint(x,y))
    assert h.top.distances==[0.]*5,h.top.distances
    h.shot("15-calibration")
    h.press("다시 검사")
    for x,y in MARKS:
        tap(h.top,QPoint(x+6,y+8))
    assert h.top.distances==[10.]*5,h.top.distances
    h.press("닫기")
    h.press("외형 보기")
    assert h.top.stage.timer.isActive()
    h.shot("16-housing")
    for mood,name in MOODS.items():
        h.press(name)
        assert h.top.stage.face.mode==mood
        h.shot("mood-"+mood)
    h.press("닫기")
    h.press("보기")
    h.press("생각 중")
    assert h.w.home_view.face.model.mode=="thinking"
    tap(h.w.home_view.face,QPoint(200,160))
    assert h.w.page.tab=="display"
    h.press("기기 상태")
    h.shot("17-health")
    h.press("센서 터치 시험")
    until(lambda:"음성 대화 준비" in labels(h.top),"simulated GPIO event")
    h.press("취소")
    h.face_menu()
    print("PASS touch scrolling, 5-point offsets 0 and 10 px, all 14 moods and sensor event",flush=True)


def mcp(h,live):
    ui=h.w
    h.press("설정")
    h.press("검색 도구")
    h.shot("18-tools")
    h.press("등록")
    for name,value in (("공급자 이름","docs"),("HTTPS 주소","https://developers.openai.com/mcp"),
                       ("허용할 검색 도구","search_openai_docs")):
        h.enter(name,value)
    h.shot("19-registration")
    h.press("등록")
    h.ack("mcp")
    until(lambda:len(ui.state["config"]["servers"])==1,"registered server")
    h.press("자동")
    h.press("docs")
    until(lambda:ui.state["config"]["provider"]=="docs","selected custom provider")
    if live:
        h.press("도구 확인")
        until(lambda:"docs · search_openai_docs" in labels(h.top),"docs tool listing",50)
        h.shot("20-discovery")
        h.press("닫기")
    h.press("검색 시험")
    query="OpenAI Realtime API voice activity detection silence_duration_ms threshold prefix_padding_ms"
    h.enter("메시지",query)
    h.press("검색하기")
    h.ack("search",False,match=query)
    until(lambda:not ui.working and not h.service.busy,"cancellation")
    assert not any(x.get("sources") for x in ui.state["history"])
    print("PASS custom MCP registration, provider selection and search veto",flush=True)
    if live:
        h.enter("메시지",query)
        h.press("검색하기")
        h.ack("search",True,match=query)
        until(lambda:any(x.get("sources") for x in ui.state["history"]),"public MCP search",80)
        last=ui.state["history"][-1]
        rows=last.get("sources",[])
        assert rows and all(safe_url(r["url"]) and r["text"] for r in rows)
        assert ui.state["budget"]["tokens"]==0
        h.shot("21-docs-result")
        host=safe_url(rows[0]["url"]).hostname
        h.press("출처 "+host)
        assert any(host in line for line in labels(h.top))
        h.shot("22-source")
        h.press("닫기")
        print("PASS public MCP",host,len(rows),"source(s), verified URL + text, 0 OpenAI generation tokens",flush=True)
    h.close_page()


def restart(directory):
    with Harness(home=directory,simulator=False) as h:
        assert h.w.state["setup"] and h.w.state["config"]["rotation"]==270
        assert not h.w.home_view.menu
        assert h.w.home_view.face.size().toTuple()==(800,480)
        assert h.service.planner.list(kind="memory")[0]["title"]=="오전 회의 선호"
        until(lambda:h.w.active_alert,"unacknowledged timer restored")
        assert h.w.state["alerts"][0]["title"]=="다시 시작 시험"
        h.press("알림 확인")
        until(lambda:not h.w.state["alerts"],"timer acknowledgement")
        h.face_menu()
        h.press("설정")
        h.press("화면과 소리")
        assert not h.find("외형 보기")
        h.close_page()
        assert h.direct.readies==1
    with Harness(home=directory,simulator=False) as h:
        assert not h.w.state["alerts"]
    print("PASS restart, native setup persisted, memory and one pending timer recovered, no duplicate",flush=True)


def damaged():
    with tempfile.TemporaryDirectory(prefix="momo-ui-invalid-") as tmp:
        bad=Path(tmp)/"notebook.sqlite3"
        sample=b"Synthetic invalid database exclusively for a display test."
        bad.write_bytes(sample)
        with Harness(home=Path(tmp)) as h:
            assert not h.w.state["notebookAvailable"]
            assert "기기 상태 확인" in labels(h.top)
            h.shot("23-warning")
            h.press("확인")
            h.press("오프라인으로 시작")
            h.press("수첩")
            assert not h.find("등록")
            h.press("기기 상태")
            assert any("수첩 무결성" in line for line in labels(h.top))
            h.shot("24-degraded")
            h.close_page()
            h.press("글로 대화")
            h.press("직접 검색")
            h.enter("메시지","공개 자료")
            h.press("검색하기")
            h.ack("search",False)
        assert bad.read_bytes()==sample
    print("PASS invalid database preserved; startup, notebook and health warnings; direct search still reachable",flush=True)


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--live-mcp",action="store_true")
    args=parser.parse_args()
    print("Qt",qVersion(),qt.platformName(),"native touch, 800 × 480, simulated devices",flush=True)
    with tempfile.TemporaryDirectory(prefix="momo-ui-") as tmp:
        directory=Path(tmp)
        with Harness(home=directory) as h:
            startup(h)
            notebook(h)
            privacy(h,directory)
            calibration(h)
            mcp(h,args.live_mcp)
            assert h.direct.readies==1
            minimum=min(x for x,_ in h.measurements)
            edge=min(x for _,x in h.measurements)
            assert minimum>=44 and edge>=20,(minimum,edge)
            print("PASS",len(h.measurements),"control samples; minimum dimension",minimum,
                  "px; horizontal center inset",edge,"px",flush=True)
            h.service.planner.execute("timer",{"title":"다시 시작 시험","seconds":1})
            until(lambda:h.w.active_alert,"test timer")
        restart(directory)
    damaged()
    print("PASS all native UI acceptance checks",flush=True)


if __name__=="__main__":
    main()
