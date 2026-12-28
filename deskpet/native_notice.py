"""Model-independent review, alarm and single-picture overlays."""
from __future__ import annotations

import base64
import binascii
from time import time

from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QImage, QPixmap
from PySide6.QtWidgets import QLabel

from .native_style import Sheet, button, label, mark, hbox, vbox, CENTER, CORAL


class NoticeCenter:
    def __init__(self,ui):
        self.ui=ui
        self.pending=self.alert=self.camera=self.preview=None
        self.expect_photo=False
        self.notified=set()

    def warning(self,message):
        ui=self.ui
        body=vbox(label(message,"warn",True),None)
        if ui.state.get("notebookAvailable") is False:
            body.layout().insertWidget(1,label("설정과 직접 검색은 계속 사용할 수 있어요.","",True))
        sheet=Sheet(ui,"기기 상태 확인",body,locked=True)
        if ui.state.get("setup"):
            def health():
                sheet.dismiss()
                ui.settings("health")
            sheet.actions(button("기기 상태",health,"","cpu"))
        sheet.actions(button("확인",sheet.dismiss,"primary",width=120)).present()

    def sync(self):
        ui,s=self.ui,self.ui.state
        if not s or ui.closing:
            return
        request=s.get("pending")
        if self.pending and self.pending.ident!=(request or {}).get("id"):
            self.pending.dismiss()
            self.pending=None
        if request and not self.pending:
            self.hide_alert()
            self.confirm(request)
        ui.hold()
        if self.alert and not any(x["id"]==self.alert.ident for x in s["alerts"]):
            self.hide_alert()
        if (not self.pending and not self.alert and not self.camera and not self.preview
                and s.get("setup") and s.get("alerts") and ui.isVisible() and not ui.isMinimized()):
            self.remind(s["alerts"][0])

    def confirm(self,request):
        ui=self.ui
        info=label(request["detail"],"",True)
        info.setStyleSheet("background:#F0F3F9;color:#202633;border-radius:14px;padding:15px;")
        body=vbox(info,None)
        if ui.speech.active:
            body.layout().insertWidget(1,label("기다리는 동안 마이크를 멈췄어요.","hint",True))
        d=Sheet(ui,request["title"],body,width=664,height=382,locked=True)
        d.ident=request["id"]
        d.expires=request.get("expires",0)
        d.busy=False
        d.time_label=label("","mint")
        d.setAccessibleName("요청 확인")
        self.pending=d
        def decide(allow):
            if d is not self.pending or d.busy:
                return
            d.busy=True
            yes.setEnabled(False)
            no.setEnabled(False)
            if request.get("kind")=="photo":
                self.expect_photo=allow
            def resolved(result):
                if self.pending is d:
                    if (ui.state.get("pending") or {}).get("id")==d.ident:
                        ui.state["pending"]=None
                    self.sync()
                if result.get("message"):
                    ui.toast(result["message"])
            def failed(message):
                self.expect_photo=False
                if self.pending is d:
                    d.busy=False
                    no.setEnabled(True)
                    yes.setEnabled(not d.expires or d.expires>time())
                ui.toast(message,True)
                ui.bridge.refresh()
            ui.call("confirm",{"id":d.ident,"allow":allow},resolved,failed)
        danger=request.get("kind") in {"delete","restore","power"} or "삭제" in request["detail"]
        no=button("취소",lambda:decide(False),width=124)
        yes=button("확인",lambda:decide(True),"danger" if danger else "primary","check",width=124)
        d.accept=yes
        yes.setEnabled(False)
        d.actions(d.time_label,no,yes).present()
        ui._back[d]=lambda:decide(False)
        no.setFocus()
        # Guard against a second tap landing on the newly opened action.
        d.delay=QTimer(d)
        d.delay.setSingleShot(True)
        d.delay.timeout.connect(lambda:yes.setEnabled(not d.busy and (not d.expires or d.expires>time())))
        d.delay.start(360)
        self.tick()

    def tick(self):
        d=self.pending
        if d and d.expires:
            left=max(0,int(d.expires-time()+.999))
            d.time_label.setText(f"{left}초 후 만료" if left else "시간이 지났어요.")
            if not left:
                d.accept.setEnabled(False)

    def hide_alert(self):
        if self.alert:
            self.alert.dismiss()
            self.alert=None
            self.ui.update_page()

    def remind(self,item):
        ui=self.ui
        if ui.speech.active:
            ui.end_voice()
        ident=item["id"]
        message=item.get("message","")
        title=item["title"]
        content=vbox(label(title,"heading",True))
        if message and message!=title:
            content.layout().addWidget(label(message,"",True))
        if item.get("at"):
            content.layout().addWidget(label(item["at"].replace("T"," ")+" · 한국 시간","hint"))
        content.layout().addStretch()
        body=hbox(mark("bell",42), (content,1), spacing=18)
        count=len(ui.state["alerts"])
        d=Sheet(ui,"모모의 알림"+(f" · {count}건" if count>1 else ""),body,
                width=632,height=320,locked=True)
        d.ident=ident
        self.alert=d
        def ack():
            btn.setEnabled(False)
            def result(_):
                ui.state["alerts"]=[a for a in ui.state["alerts"] if a["id"]!=ident]
                self.sync()
            def failed(text):
                if self.alert is d:
                    btn.setEnabled(True)
                ui.toast(text,True)
                ui.bridge.refresh()
            ui.call("ack",{"id":ident},result,failed)
        btn=button("알림 확인",ack,"primary","check",175)
        btn.setEnabled(False)
        d.actions(btn).present()
        d.delay=QTimer(d)
        d.delay.setSingleShot(True)
        d.delay.timeout.connect(lambda:btn.setEnabled(True))
        d.delay.start(350)
        if ident not in self.notified and ui.state["config"].get("alerts"):
            self.notified.add(ident)
            if len(self.notified)>128:
                self.notified={ident}
            ui.speech.alert()
        ui.update_page()

    def recording(self,active):
        if not active and self.camera:
            self.camera.dismiss()
            self.camera=None
        if active and not self.camera:
            content=hbox(mark("camera",52,CORAL),label("사진 한 장을 찍고 있어요.","strong"),None)
            self.camera=Sheet(self.ui,"카메라 켜짐",content,width=520,height=186,locked=True).present()

    def hide_photo(self):
        if self.preview:
            self.preview.picture.clear()
            self.preview.dismiss()
            self.preview=None
        self.expect_photo=False

    def photo(self,jpeg):
        self.recording(False)
        if not self.expect_photo:
            return
        self.hide_photo()
        if not self.ui.isVisible() or self.ui.isMinimized():
            return
        try:
            if not isinstance(jpeg,str) or len(jpeg)>2_000_000:
                raise ValueError()
            data=base64.b64decode(jpeg,validate=True)
            image=QImage.fromData(data,"JPEG")
            if image.isNull() or max(image.width(),image.height())>2048:
                raise ValueError()
        except (ValueError,binascii.Error):
            self.ui.toast("이번 사진을 표시할 수 없어요.",True)
            return
        frame=QLabel()
        frame.setAlignment(CENTER)
        frame.setPixmap(QPixmap.fromImage(image.scaled(580,306,Qt.AspectRatioMode.KeepAspectRatio,
                                                       Qt.TransformationMode.SmoothTransformation)))
        d=Sheet(self.ui,"사진 미리 보기",frame,width=650,height=450,locked=True)
        d.picture=frame
        self.preview=d
        d.actions(button("닫기",self.hide_photo,"primary",width=130)).present()
        self.ui._back[d]=self.hide_photo
        d.timeout=QTimer(d)
        d.timeout.setSingleShot(True)
        d.timeout.timeout.connect(self.hide_photo)
        d.timeout.start(30000)
