"""Device settings. Secrets and user input never become rich text or arguments."""
from __future__ import annotations

import json
from pathlib import Path

from PySide6.QtCore import Qt, QTimer, QIODevice, QSaveFile, QRectF, QEvent
from PySide6.QtGui import QColor, QPainter, QPen
from PySide6.QtWidgets import QFileDialog, QPushButton, QSlider, QWidget, QScrollArea, QProgressBar

from .native_chat import destination, providers
from .native_face import KST, MOODS
from .native_keys import TextField
from .native_material import PRESS, Transition, mouse_hover, reduced
from .native_setup import Networks, key_dialog, PROVIDERS
from .native_style import (
    MINT, DARK, CORAL, LINE, PANE, RAISED, Sheet, button, label, header, hbox, vbox, font,
    layout_of, line, rail, scroll, styled, symbol, clear, mark, HINT
)

SECTIONS=[
    ("voice","AI 대화","waveform"),("privacy","개인정보","shield-check"),
    ("wifi","Wi-Fi","wifi-high"),("display","화면과 소리","speaker-high"),
    ("search","검색 도구","magnifying-glass"),("health","기기 상태","cpu"),
    ("system","관리와 전원","power")
]


class Switch(QPushButton):
    """Show the confirmed state only. Touch-down changes the track immediately."""
    def __init__(self,description,value,changed):
        super().__init__()
        self.setAccessibleName(description)
        self.setAccessibleDescription("켜짐" if value else "꺼짐")
        self.setProperty("active",bool(value))
        self.setCheckable(True)
        self.setChecked(bool(value))
        self.position=float(bool(value))
        self.transition=None
        self.setFixedSize(62,48)
        self.clicked.connect(lambda:changed(not value))

    def animate_from(self,previous):
        if previous==self.position or reduced(self) or not self.isVisible():
            return
        target=self.position
        self.position=previous
        self.transition=Transition(self,self._move,previous)
        self.transition.go(target,PRESS)

    def _move(self,value):
        self.position=value
        self.update()

    def nextCheckState(self):
        # Consent can be denied. Rebuild from the acknowledged device state.
        pass

    def paintEvent(self,event):
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        on=self.isChecked()
        track=QColor("#27B75A" if on else "#C7CAD2")
        if 0<self.position<1:
            track=QColor(*(round(a+(b-a)*self.position) for a,b in
                            zip((199,202,210),(39,183,90))))
        if self.isDown():
            track=track.darker(118)
        elif mouse_hover(self):
            track=track.darker(105)
        if not self.isEnabled():
            p.setOpacity(.5)
        if self.hasFocus() and self.window().property("keyFocus"):
            p.setPen(QPen(QColor(MINT),2))
            p.drawRoundedRect(QRectF(3,6,56,36),18,18)
        p.setPen(QPen(track.darker(108),1))
        p.setBrush(track)
        p.drawRoundedRect(QRectF(6,9,50,30),15,15)
        p.setPen(Qt.PenStyle.NoPen)
        extra=4 if self.isDown() and not reduced(self) else 0
        knob=QRectF(8+(20-extra)*self.position,11,26+extra,26)
        p.setBrush(QColor(22,29,41,45))
        p.drawRoundedRect(knob.translated(0,1),13,13)
        p.setBrush(QColor(DARK))
        p.drawRoundedRect(knob,13,13)
        p.end()


class Scale(QSlider):
    """A tap picks a value. A drag preserves the finger's offset on the knob."""
    def __init__(self,ui,key,description,minimum):
        super().__init__(Qt.Orientation.Horizontal)
        self.ui=ui
        self.key=key
        self.setAccessibleName(description)
        self.setRange(minimum,100)
        self.setValue(int(ui.state["config"][key]))
        self.setFixedSize(222,48)
        self.setAttribute(Qt.WidgetAttribute.WA_AcceptTouchEvents)
        self.delay=QTimer(self)
        self.delay.setSingleShot(True)
        self.delay.timeout.connect(self.commit)
        self.valueChanged.connect(self.changed)
        self.setAccessibleDescription(f"{self.value()}%")
        self.anchor=None
        self.axis=None
        self.scroll_area=None

    def changed(self,value):
        self.setAccessibleDescription(f"{value}%")
        if not self.isSliderDown():
            self.delay.start(275)  # coalesce held arrow keys, never delay the display

    def commit(self):
        self.delay.stop()
        if self.value()!=self.ui.state["config"].get(self.key):
            self.ui.save({self.key:self.value()})

    def center(self):
        fraction=(self.value()-self.minimum())/(self.maximum()-self.minimum())
        return 14+fraction*(self.width()-28)

    def _track(self,x):
        fraction=(x-self.offset-14)/(self.width()-28)
        self.setSliderPosition(round(self.minimum()+fraction*(self.maximum()-self.minimum())))

    def begin(self,pos):
        self.delay.stop()
        self.initial=self.value()
        self.anchor=self.mapToGlobal(pos)
        self.axis=None
        self.offset=pos.x()-self.center()
        if abs(self.offset)>14:
            self.offset=0
        host=self.parentWidget()
        while host is not None and not isinstance(host,QScrollArea):
            host=host.parentWidget()
        self.scroll_area=host
        if host is not None:
            self.scroll_origin=host.verticalScrollBar().value()
        self.setSliderDown(True)
        self._track(pos.x())
        self.update()

    def drag(self,pos):
        if self.anchor is None:
            return
        # Use stable global positions while scrolling moves the widget itself.
        point=self.mapToGlobal(pos)
        delta=point-self.anchor
        if self.axis is None and delta.manhattanLength()>=9:
            self.axis="y" if abs(delta.y())>abs(delta.x()) else "x"
        if self.axis=="y":
            self.setSliderPosition(self.initial)
            if self.scroll_area is not None:
                self.scroll_area.verticalScrollBar().setValue(round(self.scroll_origin-delta.y()))
        else:
            self._track(pos.x())

    def finish(self,cancel=False):
        if self.anchor is None:
            return
        if cancel or self.axis=="y":
            self.setSliderPosition(self.initial)
        self.anchor=None
        self.scroll_area=None
        self.setSliderDown(False)
        self.update()
        if not cancel and self.axis!="y":
            self.commit()

    def event(self,event):
        kind=event.type()
        if kind in (QEvent.Type.TouchBegin,QEvent.Type.TouchUpdate,QEvent.Type.TouchEnd,QEvent.Type.TouchCancel):
            points=event.points()
            if kind==QEvent.Type.TouchCancel or len(points)!=1:
                self.finish(True)
            elif kind==QEvent.Type.TouchBegin:
                self.begin(points[0].position())
            else:
                self.drag(points[0].position())
                if kind==QEvent.Type.TouchEnd:
                    self.finish()
            event.accept()
            return True
        return super().event(event)

    def mousePressEvent(self,event):
        if event.button()==Qt.MouseButton.LeftButton:
            self.begin(event.position())
            event.accept()
        else:
            event.ignore()

    def mouseMoveEvent(self,event):
        self.drag(event.position())

    def mouseReleaseEvent(self,event):
        if event.button()==Qt.MouseButton.LeftButton:
            self.drag(event.position())
            self.finish()

    def wheelEvent(self,event):
        # Wheel/trackpad scrolling in System Settings must not change volume.
        event.ignore()

    def hideEvent(self,event):
        self.finish(True)
        super().hideEvent(event)

    def paintEvent(self,event):
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.setPen(Qt.PenStyle.NoPen)
        if self.hasFocus() and self.window().property("keyFocus"):
            p.setPen(QPen(QColor(MINT),2))
            p.drawRoundedRect(QRectF(1,3,self.width()-2,self.height()-6),12,12)
            p.setPen(Qt.PenStyle.NoPen)
        cx=self.center()
        cy=self.height()/2
        p.setBrush(QColor("#D1D5DD"))
        p.drawRoundedRect(QRectF(10,cy-3,self.width()-20,6),3,3)
        p.setBrush(QColor(MINT))
        p.drawRoundedRect(QRectF(10,cy-3,cx-10,6),3,3)
        p.setBrush(QColor(23,33,53,36))
        p.drawEllipse(QRectF(cx-12,cy-10,24,24))
        p.setPen(QPen(QColor(MINT if self.isSliderDown() else "#B7BECA"),1))
        p.setBrush(QColor("#E5F1FF" if self.isSliderDown() else DARK))
        p.drawEllipse(QRectF(cx-11.5,cy-11.5,23,23))
        p.end()


def control(description,aside,hint=None):
    title=label(description,"strong",True)
    title.setFont(font(17,True))
    content=vbox(title,spacing=0)
    if hint:
        note=label(hint,"hint",True)
        note.setFont(font(15))
        content.layout().addWidget(note)
    row=hbox((content,1),aside,spacing=10)
    row.setMinimumHeight(62 if hint else 52)
    return row


def metric(description,value):
    text=label(str(value),"strong")
    text.setFont(font(17,True))
    row=hbox(label(description),None,text)
    row.setMinimumHeight(40)
    return row


def group(*rows):
    """Keep related controls on one surface with inset row separators."""
    box=styled(QWidget(),"settingGroup")
    box.setStyleSheet("QWidget#settingGroup {background:"+PANE+";border:1px solid "+LINE+";border-radius:13px;}")
    layout=layout_of(box,False,0,(15,4,12,4))
    for index,row in enumerate(rows):
        if index:
            separator=line()
            separator.setStyleSheet("background:"+LINE+";border:none;")
            layout.addWidget(separator)
        layout.addWidget(row)
    return box


def meter(value,maximum=100):
    bar=QProgressBar()
    bar.setTextVisible(False)
    bar.setRange(0,1000)
    bar.setValue(round(1000*min(1,max(0,value/max(1,maximum)))))
    bar.setFixedHeight(6)
    bar.setAccessibleName("사용률")
    bar.setAccessibleDescription(f"{bar.value()/10:g}%")
    color=CORAL if bar.value()>=900 else MINT
    bar.setStyleSheet("QProgressBar {border:none;background:"+RAISED+";border-radius:3px;}"
                      "QProgressBar::chunk {background:"+color+";border-radius:3px;}")
    return bar


class SettingsPage(QWidget):
    def __init__(self,ui,tab="voice"):
        super().__init__()
        self.ui=ui
        styled(self,"page")
        self.last=None
        self.clock_count=0
        self.current=None
        self.tab=None
        self.nav=rail(SECTIONS,self.select)
        note="DeskPet OS "+str(ui.state["version"])+(" · PC 시뮬레이터" if ui.simulator else "")
        content=layout_of(self,False,0)
        content.addWidget(header("설정",[label(note,"hint")],ui.home))
        self.host=hbox(self.nav,spacing=0)
        content.addWidget(self.host,1)
        self.select(tab)

    def select(self,key):
        self.tab=key
        self.nav.select(key)
        self.last=None
        self.update_state(self.ui.state)

    def tick(self):
        if self.tab=="health":
            self.clock_count+=1
            if self.clock_count%5==0:
                self.ui.bridge.refresh()

    def update_state(self,s):
        if not self.tab:
            return
        device=None
        if self.tab=="health":
            device=s["health"].copy()
            device["uptime"]=int(device.get("uptime",0)//60)
            device["ip"]=s.get("ip")
            device["online"]=s.get("online")
            device["warning"]=s.get("warning")
            device["notebookAvailable"]=s.get("notebookAvailable")
        if self.tab=="wifi":
            device=(s.get("wifi"),s.get("online"),s.get("simulatedOffline"))
        key=(s["config"].copy(),device,s["budget"].copy() if self.tab=="voice" else None)
        if self.last==key:
            return
        old=self.current
        previous={}
        top=0
        if old is not None and self.last is not None:
            top=old.verticalScrollBar().value()
            previous={b.accessibleName():b.position for b in old.findChildren(Switch)}
        self.last=key
        content=getattr(self,"tab_"+self.tab)(s)
        content.layout().setContentsMargins(15,12,12,16)
        self.current=scroll(content)
        if old is not None:
            self.host.layout().removeWidget(old)
            old.hide()
            old.deleteLater()
        self.host.layout().addWidget(self.current,1)
        if self.host.isVisible():
            self.current.show()
            self.host.layout().activate()
        if top:
            self.current.verticalScrollBar().setValue(top)
        if previous:
            for toggle in self.current.findChildren(Switch):
                toggle.animate_from(previous.get(toggle.accessibleName(),toggle.position))

    def toggle(self,description,key,hint,question=None):
        ui=self.ui
        def apply(value):
            if value and question:
                ui.ask(description,question,"허용",lambda:ui.save({key:True}))
            else:
                ui.save({key:value})
        return control(description,Switch(description,ui.state["config"].get(key,False),apply),hint)

    def key(self,name):
        ui=self.ui
        title=PROVIDERS[name]
        saved=ui.state["config"].get(name)
        buttons=hbox(button("바꾸기" if saved else "키 입력",lambda:key_dialog(ui,name),"quiet","key",133))
        if saved:
            buttons.layout().addWidget(symbol(title+" 키 삭제","trash",lambda:ui.call("key",{"provider":name,"value":""}),"warn"))
        return control(title+" API 키",buttons,"저장됨" if saved else "미설정")

    def tab_voice(self,s):
        ui=self.ui
        c=s["config"]
        b=s["budget"]
        def test():
            area=self.current
            probe.setEnabled(False)
            def notify(message,bad=False):
                ui.toast(message,bad)
                if self.tab=="voice" and self.current is area:
                    probe.setEnabled(True)
            ui.call("test_api",done=lambda r:notify(r.get("message","모델에 접근할 수 있어요.")),
                    failed=lambda msg:notify(msg,True))
        probe=button("연결 확인",test,"","pulse",143)
        probe.setEnabled(bool(c["openai"]))
        connection=group(self.key("openai"),
            control("OpenAI 전송",Switch("OpenAI 전송",c["share"],lambda _:ui.consent()),
                    "대화 내용과 음성을 전송해요. 요금이 발생해요."),
            control("모델 접근 확인",probe,b["model"]))
        estimate=label(f"\u0024{b['estimated']:.4f} / \u0024{b['limit']}","mint")
        top=vbox(hbox(label(b["month"]+" · 이 기기 추정액","strong"),None,estimate),
                 meter(b["estimated"],b["limit"]),spacing=9)
        top.layout().setContentsMargins(0,10,0,10)
        usage=group(top,
            metric("응답에서 확인한 토큰",f"{b['tokens']:,}개"),
            metric("예약·미확정 금액",f"\u0024{b['reserved']:.4f}"),
            metric("인식한 음성 길이",f"{b.get('seconds',0):.2f}초"),
            metric("사용량 확인 / 전체 기록",f"{b.get('reports',0)} / {b.get('requests',0)}건"))
        panel=vbox(connection,spacing=12)
        layout=panel.layout()
        if b.get("warning"):
            layout.addWidget(label(b["warning"],"warn",True))
        layout.addWidget(usage)
        layout.addWidget(label("다른 기기의 사용액은 포함하지 않아요. 실제 청구액은 OpenAI 계정에서 확인하세요.","hint",True))
        layout.addStretch()
        return panel

    def tab_privacy(self,s):
        ui=self.ui
        photo=button("한 장 촬영",lambda:ui.call("photo"),"","camera",145)
        photo.setEnabled(s["config"]["camera"])
        permissions=group(
            self.toggle("마이크 사용 허용","mic","음성 대화 중에만 켜져요.",
                "음성 대화 중에는 주변 소리도 OpenAI로 전송돼요. 마이크 끄기를 누르거나 창을 숨기면 입력을 멈춰요."),
            self.toggle("카메라 사용 허용","camera","촬영할 때마다 다시 확인해요.",
                "촬영 버튼을 누르고 화면에서 직접 승인한 경우에만 사진 한 장을 찍어요."),
            control("사진 미리 보기",photo,"동의 절차만 시험 · 실제 촬영 없음" if ui.simulator else "이 기기 화면에서만 확인"))
        history=group(control("대화 기록",button("비우기",ui.clear_chat,"warn","trash",142),
                              "수첩과 기억은 유지돼요."))
        return vbox(permissions,history,
            label("수첩 내용과 검색어는 보내기 전에 확인할 수 있어요. API 키와 비밀번호를 대화나 수첩에 넣지 마세요.","hint",True),
            None,spacing=12)

    def tab_wifi(self,s):
        ui=self.ui
        online=bool(s.get("online"))
        status=control(s.get("wifi") or "Wi-Fi",mark("wifi-high" if online else "wifi-slash",28,MINT if online else HINT),
                       "네트워크에 연결됐어요." if online else "네트워크 연결이 없어요.")
        rows=[status]
        if ui.simulator:
            off=Switch("오프라인 시험",s.get("simulatedOffline"),
                       lambda v:ui.call("simulate_network",{"offline":v}))
            rows.append(control("오프라인 시험",off,"PC 네트워크는 바뀌지 않아요."))
        nearby=Networks(ui)
        nearby.layout().setContentsMargins(0,7,0,6)
        nearby.hint.setText("목록에 없는 네트워크는 이름을 직접 입력하세요.")
        return vbox(group(*rows),group(nearby),None,spacing=12)

    def scale(self,key,text,minimum):
        slider=Scale(self.ui,key,text,minimum)
        amount=label(str(slider.value())+"%","strong")
        amount.setAlignment(Qt.AlignmentFlag.AlignRight|Qt.AlignmentFlag.AlignVCenter)
        amount.setFixedWidth(60)
        slider.valueChanged.connect(lambda v:amount.setText(str(v)+"%"))
        return control(text,hbox(amount,slider,spacing=12))

    def tab_display(self,s):
        from .native_display import touch_check, housing
        ui=self.ui
        rotation=s["config"]["rotation"]
        rotate=button(str(rotation)+"°",lambda:ui.options("화면 회전",[(90,"90°"),(270,"270°")],
            rotation,lambda v:ui.save({"rotation":v},lambda:ui.toast("재부팅하면 적용돼요."))),
            "","arrow-clockwise",138)
        preview=button("보기",lambda:ui.options("표정 미리 보기",list(MOODS.items()),None,ui.preview),"","smiley",138)
        sound=group(self.scale("volume","음량",0),
            self.toggle("음성 답변","audio","모모가 소리 내어 답해요."),
            self.toggle("알림 소리","alerts","알림이 올 때 짧게 울려요."))
        display=group(self.scale("brightness","밝기",10),
            control("가로 방향",rotate,"다시 시작하면 적용돼요."),
            control("터치 위치 확인",button("검사",lambda:touch_check(ui),"","hand-tap",138),
                    "다섯 지점에서 좌표 오차를 확인해요."))
        access=group(
            self.toggle("동작 줄이기","reduceMotion","화면이 바뀔 때 움직임을 줄여요."),
            self.toggle("투명도 줄이기","reduceTransparency","배경을 더 선명하게 구분해요."))
        checks=[control("표정 미리 보기",preview,"얼굴의 움직임을 시험해요.")]
        if ui.simulator:
            checks.append(control("R3.3 외형 보기",button("외형 보기",lambda:housing(ui),"","robot",138),
                                  "로봇 외형과 표정을 함께 봐요."))
        return vbox(sound,display,access,group(*checks),None,spacing=12)

    def tab_search(self,s):
        ui=self.ui
        c=s["config"]
        current=c["provider"]
        select=button(dict(providers(c)).get(current,current),
                      lambda:ui.options("검색 공급자",providers(c),current,lambda name:ui.save({"provider":name})),
                      "","caret-down",145)
        actions=hbox(button("도구 확인",self.discover,"","list-checks"),
                     button("검색 시험",self.probe,"quiet","magnifying-glass"))
        actions.layout().setContentsMargins(0,8,0,5)
        search=group(control("검색 공급자",select,destination(c) if current=="auto" else "선택한 서버만 사용"),actions)
        servers=[control("추가 MCP 서버",button("등록",self.add_server,"","plus",126),"허용할 검색 도구를 지정해요.")]
        for server in c["servers"]:
            name=server["name"]
            remove=symbol(name+" 삭제","trash",lambda who=name:ui.call("mcp_remove",{"name":who}),"warn")
            servers.append(control(name,remove,server["url"]+" · "+", ".join(server["tools"])))
        return vbox(search,label("도구 확인은 목록만 조회해요. 검색 시험은 승인 후 실행해요.","hint",True),
            group(self.key("tavily"),self.key("exa"),*servers),None,spacing=8)

    def discover(self):
        ui=self.ui
        body=vbox(label("허용한 도구의 목록과 입력 항목을 확인하고 있어요.","hint",True),None)
        sheet=Sheet(ui,"MCP 도구 확인",body,width=675,height=406).present()
        def done(result):
            if sheet not in ui.overlays:
                return
            col=body.layout()
            clear(col)
            tools=result.get("tools",[])
            col.addWidget(label("도구 목록을 확인했어요. 검색은 따로 시험해 주세요." if tools else
                                result.get("message","도구를 찾지 못했어요."),"hint",True))
            for tool in tools:
                col.addWidget(line())
                col.addWidget(label(tool["provider"]+" · "+tool["name"],"mint",True))
                fields=tool.get("inputSchema",{}).get("properties",{})
                if fields:
                    col.addWidget(label("입력 항목 · "+", ".join(fields),"",True))
            col.addStretch()
        def failed(message):
            if sheet in ui.overlays:
                clear(body.layout())
                body.layout().addWidget(label(message,"error",True))
                body.layout().addStretch()
        ui.call("discover",done=done,failed=failed)

    def probe(self):
        from datetime import datetime,timedelta
        day=(datetime.now(KST)+timedelta(days=1)).strftime("%Y-%m-%d")
        self.ui.chat(search=True,draft=day+" 성남 날씨 예보")

    def add_server(self):
        ui=self.ui
        fields=[
            TextField(ui,"공급자 이름",mode="en",limit=32,placeholder="공급자 이름 · 영문 소문자로 시작"),
            TextField(ui,"HTTPS 주소",mode="en",limit=512),
            TextField(ui,"허용할 검색 도구",mode="en",limit=300,placeholder="허용할 검색 도구 이름을 쉼표로 구분"),
            TextField(ui,"검색어 필드",mode="en",limit=80,placeholder="검색어 필드 (선택 · 기본 자동 탐색)")]
        body=vbox(*fields,label("신뢰하는 서버만 등록하세요. 주소에 키를 넣지 마세요.","hint",True),None,spacing=10)
        sheet=Sheet(ui,"MCP 서버 등록",body,width=657,height=436)
        def submit():
            name,url,tools,query_field=(f.text().strip() for f in fields)
            payload={"name":name,"url":url,"tools":[t.strip() for t in tools.split(",") if t.strip()]}
            if not name or not url or not payload["tools"]:
                ui.toast("이름과 주소, 허용할 도구를 입력해 주세요.",True)
                return
            if query_field:
                payload["field"]=query_field
            save.setEnabled(False)
            def failed(message):
                if sheet in ui.overlays:
                    save.setEnabled(True)
                ui.toast(message,True)
            ui.call("mcp_add",payload,lambda _:sheet.dismiss(),failed)
        save=button("등록",submit,"primary","check",135)
        sheet.actions(button("취소",sheet.dismiss,width=112),save).present()

    def tab_health(self,s):
        h=s["health"]
        view=vbox(spacing=12)
        layout=view.layout()
        if s.get("warning"):
            layout.addWidget(label(s["warning"],"warn",True))
        device="PC 시뮬레이터" if self.ui.simulator else "Raspberry Pi 5"
        def measure(value,unit):
            return "확인 불가" if value is None else str(value)+unit
        def connected(value):
            return "감지됨" if value else "미감지"
        def resource(name,value):
            if value is None:
                return metric(name,"확인 불가")
            track=meter(value)
            track.setAccessibleName(name)
            track.setFixedWidth(160)
            amount=label(measure(value,"%"),"strong")
            amount.setFixedWidth(60)
            amount.setAlignment(Qt.AlignmentFlag.AlignVCenter|Qt.AlignmentFlag.AlignRight)
            row=hbox(label(name),None,track,amount,spacing=8)
            row.setMinimumHeight(40)
            return row
        layout.addWidget(group(
            control(device,mark("cpu",30),"DeskPet OS "+str(s["version"])),
            metric("비서 수첩","사용 중지" if s.get("notebookAvailable") is False else "사용 가능"),
            resource("메모리 사용률",h.get("memory")),
            resource("저장공간 사용률",h.get("storage")),
            metric("CPU 온도",measure(h.get("temp")," °C")),
            metric("팬 속도",measure(h.get("fan")," RPM")),
            metric("실행 시간",measure(int(h.get("uptime",0)//60),"분"))))
        peripherals=[metric("카메라",connected(h.get("camera"))),
            metric("오디오",connected(h.get("audio"))),
            metric("터치센서 · BCM17",connected(h.get("gpio"))),
            metric("네트워크","연결됨" if s.get("online") else "오프라인")]
        if s.get("ip"):
            peripherals.append(metric("기기 주소",s["ip"]))
        if h.get("clockSynced") is not None:
            peripherals.append(metric("시계 동기화","확인됨" if h["clockSynced"] else "미확인"))
        layout.addWidget(group(*peripherals))
        if self.ui.simulator:
            layout.addWidget(label("PC 측정값 또는 모의 상태예요. 실제 Pi 측정값과 다를 수 있어요.","hint",True))
            layout.addWidget(button("센서 터치 시험",self.touch,"quiet","hand-tap"))
        layout.addStretch()
        return view

    def touch(self):
        self.ui.home(False)
        self.ui.call("touch")

    def tab_system(self,s):
        ui=self.ui
        def section(title,body,left,right):
            content=vbox(label(title,"strong"),label(body,"hint",True),hbox(left,right),spacing=10)
            content.layout().setContentsMargins(0,9,0,10)
            return group(content)
        backup=section("설정 보관","화면과 소리 설정을 백업해요. 복원 시 마이크, 카메라와 OpenAI 전송은 꺼져요.",
                       button("백업",self.backup,"","download-simple"),
                       button("복원",self.restore,"","upload-simple"))
        power=section("기기 전원","PC 전원을 변경하지 않는 시험 모드예요." if ui.simulator else
                      "기기가 완전히 종료된 후 전원을 분리하세요.",
                      button("재시작",lambda:ui.call("power",{"mode":"reboot"}),"","arrows-clockwise"),
                      button("종료",lambda:ui.call("power",{"mode":"poweroff"}),"warn","power"))
        return vbox(backup,power,None,spacing=14)

    def backup(self):
        ui=self.ui
        def done(result):
            if ui.simulator:
                where,_=QFileDialog.getSaveFileName(ui,"기기 설정 백업","DeskPet-settings.json","JSON (*.json)")
                if not where:
                    return
                data=json.dumps(result["backup"],ensure_ascii=False,indent=2).encode()
                target=QSaveFile(where)
                if (not target.open(QIODevice.OpenModeFlag.WriteOnly)
                        or target.write(data)!=len(data) or not target.commit()):
                    ui.toast("파일을 저장할 수 없어요. 폴더와 디스크 여유 공간을 확인하세요.",True)
                    return
            ui.toast(result.get("message","설정을 백업했어요."))
        ui.call("backup",done=done)

    def restore(self):
        ui=self.ui
        request={}
        if ui.simulator:
            where,_=QFileDialog.getOpenFileName(ui,"설정 복원","","JSON (*.json)")
            if not where:
                return
            try:
                path=Path(where)
                if not path.is_file() or path.stat().st_size>64000:
                    raise ValueError()
                with path.open("rb") as handle:
                    request["backup"]=json.loads(handle.read(64001))
            except (OSError,ValueError,RecursionError):
                ui.toast("설정 백업 파일을 확인해 주세요.",True)
                return
        ui.call("restore",request)
