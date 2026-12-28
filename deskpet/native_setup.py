"""First-run network and API settings with touch-only operation."""
from __future__ import annotations

from .native_style import (QWidget, button, label, hbox, vbox, mark, header, scroll,
                           layout_of, styled, font, Sheet, clear, CENTER, EXPAND, FIXED)
from .native_material import solid,gradient,soft_edge,tint,rounded_mask
from PySide6.QtCore import Qt,QRectF
from PySide6.QtGui import QColor,QPainter,QPen,QLinearGradient
from shiboken6 import isValid
from .native_keys import TextField

PROVIDERS={"openai":"OpenAI","tavily":"Tavily","exa":"Exa"}


def key_dialog(ui,provider):
    name=PROVIDERS[provider]
    field=TextField(ui,name+" API 키",password=True,mode="en",limit=512,placeholder="API 키 입력")
    body=vbox(field,label("키는 기기 전용 설정에 저장해요. "+name+" 연결에만 사용해요.","hint",True),None)
    sheet=Sheet(ui,name+" API 키",body,height=290)
    def submit():
        value=field.text().strip()
        if not value:
            ui.toast("API 키를 입력해 주세요.",True)
            return
        field.clear()
        save.setEnabled(False)
        def done(result):
            sheet.dismiss()
            if not result.get("pending"):
                ui.toast(result.get("message","키를 저장했어요."))
        def failed(message):
            if sheet in ui.overlays:
                save.setEnabled(True)
            ui.toast(message,True)
        ui.call("key",{"provider":provider,"value":value},done,failed)
    save=button("키 저장",submit,"primary","key",145)
    sheet.actions(button("취소",sheet.dismiss,width=112),save).present()
    if ui.simulator:
        field.input.setFocus()


def wifi_dialog(ui,network=None):
    network=network or {}
    secure=network.get("secure",True)
    name=TextField(ui,"네트워크 이름",mode="en",value=network.get("ssid",""),limit=32)
    secret=TextField(ui,"Wi-Fi 비밀번호",mode="en",password=True,limit=63)
    if not secure:
        secret.hide()
        secret.deleteLater()
    body=vbox(label("네트워크 이름","hint"),name,
              label("비밀번호" if secure else "공개 네트워크","hint"),
              secret if secure else label("신뢰하는 네트워크만 사용해 주세요.","",True),None)
    sheet=Sheet(ui,"Wi-Fi 연결",body,height=362)
    def connect():
        ssid=name.text()
        if not ssid:
            ui.toast("네트워크 이름을 입력해 주세요.",True)
            return
        password=secret.text() if secure else ""
        if secure:
            secret.clear()
        join.setEnabled(False)
        join.setText("연결 중")
        def done(result):
            sheet.dismiss()
            ui.toast(result.get("message","연결했어요."))
        def failed(message):
            if sheet in ui.overlays:
                join.setEnabled(True)
                join.setText("연결")
            ui.toast(message,True)
        ui.call("wifi",{"ssid":ssid,"password":password},done,failed)
    join=button("연결",connect,"primary","wifi-high",148)
    sheet.actions(button("취소",sheet.dismiss,width=112),join).present()


class Networks(QWidget):
    def __init__(self,ui):
        super().__init__()
        self.ui=ui
        self.controls=layout_of(self,False,10)
        self.scan_button=button("주변 검색",self.scan,"","arrows-clockwise",146)
        self.controls.addWidget(hbox(self.scan_button,
            button("직접 입력",lambda:wifi_dialog(ui),"quiet","plus",145),None))
        self.hint=label("","hint",True)
        self.controls.addWidget(self.hint)
        self.rows=vbox(spacing=6)
        self.controls.addWidget(self.rows)

    def scan(self):
        self.scan_button.setEnabled(False)
        self.hint.setText("네트워크를 찾고 있어요…")
        def done(result):
            if not isValid(self.scan_button):return
            self.scan_button.setEnabled(True)
            nets=result.get("networks",[])
            self.hint.setText(f"{len(nets)}개" if nets else "네트워크 이름을 직접 입력해 주세요.")
            clear(self.rows.layout())
            for n in nets:
                strength=n.get("signal",0)
                shape="wifi-high" if strength>66 else "wifi-medium" if strength>33 else "wifi-low"
                description=n["ssid"]+("  ·  보안" if n.get("secure") else "")
                entry=button(description,lambda net=n:wifi_dialog(self.ui,net),"",shape)
                entry.setAccessibleName(n["ssid"])
                entry.setSizePolicy(EXPAND,FIXED)
                self.rows.layout().addWidget(entry)
        def failed(message):
            if not isValid(self.scan_button):return
            self.scan_button.setEnabled(True)
            self.hint.setText(message)
        self.ui.call("wifi_scan",done=done,failed=failed)


class Glass(QWidget):
    def paintEvent(self,event):
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        r=QRectF(self.rect()).adjusted(1,1,-1,-1)
        g=QLinearGradient(0,0,r.width(),r.height())
        alpha=255 if solid(self) else 239
        g.setColorAt(0,tint("#EAF2FE",alpha))
        g.setColorAt(.52,tint("#F7F8FC",alpha))
        g.setColorAt(1,tint("#FFFDFB",alpha))
        p.setBrush(g)
        p.setPen(QPen(tint("#FFFFFF",219),1.4))
        p.drawRoundedRect(r,27,27)
        p.end()


class WelcomePage(QWidget):
    def __init__(self,ui):
        super().__init__()
        styled(self,"onboarding")
        self.ui=ui
        self.stage=0
        self.sections=layout_of(self,False,0,(58,53,58,53))
        self.panels=[self.intro(),self.wifi(),self.api()]
        for i,p in enumerate(self.panels):
            self.sections.addWidget(p,1)
            p.setVisible(i==0)

    def paintEvent(self,event):
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        r=QRectF(self.panels[self.stage].geometry()).adjusted(1,1,-1,-1)
        soft_edge(p,r,27,1.35)
        p.end()

    def intro(self):
        from .native_display import Enclosure
        view=Glass()
        box=layout_of(view,False,4,(26,17,26,17))
        brand=label("DeskPet OS 1.0","strong")
        brand.setFont(font(16,True))
        device="PC 시뮬레이터" if self.ui.simulator else "Raspberry Pi 5"
        box.addWidget(hbox(mark("robot",25),brand,None,label(device,"small")))
        face=Enclosure(self.ui.state.get("config",{}).get("reduceMotion",False))
        face.setProperty("hero",True)
        face.setFixedSize(255,262)
        face.setAccessibleName("모모")
        face.face.set("idle")
        def greet(event):
            if event.button()==Qt.MouseButton.LeftButton:
                face.face.set("happy" if face.face.mode!="happy" else "idle")
                face.update()
        face.mouseReleaseEvent=greet
        heading=label("안녕, 저는 모모예요.")
        heading.setFont(font(32,True))
        intro=label("하루 일정과 할 일을 챙겨 드릴게요.\n수첩과 알림은 오프라인에서도 쓸 수 있어요.","hint",True)
        intro.setFont(font(16))
        greeting=vbox(None,heading,intro,12,
            button("설정 시작",lambda:self.go(1),"primary",height=51),
            button("오프라인으로 시작",self.finish,"ghost",height=46),None,spacing=8)
        box.addWidget(hbox(face,(greeting,1),spacing=17),1)
        prefs=label("한국어   ·   서울 시간","small")
        prefs.setAlignment(CENTER)
        box.addWidget(prefs)
        return view


    def step(self,number,heading,glyph,body,right,action):
        panel=Glass()
        box=layout_of(panel,False,0,(6,7,6,10))
        titlebar=header(heading,[action],None,self.back)
        titlebar.setStyleSheet("QWidget#header {background:transparent;}")
        box.addWidget(titlebar)
        aside=vbox(mark(glyph,46),label(f"{number} / 2","mint"),*body,None,spacing=14)
        aside.layout().setContentsMargins(23,24,18,15)
        right.layout().setContentsMargins(20,22,20,20)
        aside.setFixedWidth(266)
        box.addWidget(hbox(aside,(scroll(right),1),spacing=5),1)
        return panel

    def wifi(self):
        self.wifi_state=label("","heading",True)
        self.networks=Networks(self.ui)
        note=("PC 네트워크는 바꾸지 않아요. 연결 절차는 DeskPet Demo로 시험해 보세요."
              if self.ui.simulator else "이미 연결했거나 나중에 설정하려면 다음을 누르세요.")
        return self.step(1,"Wi-Fi 연결","wifi-high",[self.wifi_state,label(note,"hint",True)],
            vbox(self.networks,None),button("다음",lambda:self.go(2),"primary","arrow-right",116))

    def api(self):
        ui=self.ui
        self.ready=label("","heading")
        self.key=button("키 입력",lambda:key_dialog(ui,"openai"),"quiet","key",141)
        self.test=button("연결 확인",self.check_api,"","pulse",150)
        self.allow=button("OpenAI 전송 설정",ui.consent)
        right=vbox(self.ready,hbox(self.key,self.test,None),
            label("연결 확인은 모델 접근 권한만 조회해요.","hint",True),
            self.allow,
            label("AI 대화는 유료 API를 사용해요. 음성은 마이크를 켠 뒤에만 전송해요.","hint",True),
            None,spacing=15)
        return self.step(2,"OpenAI 연결","microphone",
            [label("AI 대화는 선택이에요.","heading",True),
             label("건너뛰려면 시작하기를 누르세요. 나중에 설정에서 연결할 수 있어요.","hint",True)],
            right,button("시작하기",self.finish,"primary","check",148))

    def check_api(self):
        self.test.setEnabled(False)
        def show(text,bad=False):
            self.test.setEnabled(True)
            self.ui.toast(text,bad)
        self.ui.call("test_api",done=lambda r:show(r.get("message","모델에 접근할 수 있어요.")),
                     failed=lambda t:show(t,True))

    def go(self,number):
        self.stage=number
        self.sections.setContentsMargins(*((58,53,58,53) if not number else (22,20,22,20)))
        for i,p in enumerate(self.panels):
            p.setVisible(i==number)
        self.update_state(self.ui.state)
        if number==1:
            self.networks.scan()

    def back(self):
        if self.stage:
            self.go(self.stage-1)

    def finish(self):
        ui=self.ui
        def done(_):
            ui.state["setup"]=True
            ui.home(True)
        ui.call("setup",done=done)

    def update_state(self,s):
        wifi=s.get("wifi","")
        self.wifi_state.setText("연결됨 · "+wifi if wifi else "네트워크 연결됨" if s["online"] else "오프라인")
        linked=s["config"]["openai"]
        self.ready.setText("API 키 저장됨" if linked else "API 키가 없어요.")
        self.key.setText("키 바꾸기" if linked else "키 입력")
        self.test.setEnabled(linked)
        self.allow.setEnabled(linked)
        self.allow.setText("OpenAI 전송 끄기" if s["config"]["share"] else "OpenAI 전송 설정")
