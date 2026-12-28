"""QPainter rendering for the front glass, first boot and enclosure preview."""
from __future__ import annotations

from datetime import datetime, timedelta, timezone
import math
import random
from time import monotonic

from PySide6.QtCore import Qt, QTimer, Signal, QRectF, QPointF
from PySide6.QtGui import QColor, QPainter, QPainterPath, QPen

from .native_style import (
    QWidget, label, button, mark, hbox, font, MINT, HINT, CORAL, LEFT, CENTER,
    glyph, styled
)

MOODS = {
    "idle": "대기", "blink": "눈 깜빡임", "happy": "기쁨", "sad": "슬픔",
    "surprised": "놀람", "sleepy": "졸림", "sleep": "수면", "listening": "듣는 중",
    "thinking": "생각 중", "searching": "검색 중", "speaking": "답변 중",
    "alert": "알림", "error": "오류", "offline": "연결 끊김",
}
KST = timezone(timedelta(hours=9))


def smooth(t):
    return t*t*(3-2*t)


def restrict(value, low, high):
    return max(low, min(high,value))


class Motion:
    """All expression geometry is in native panel pixels, independent of scale."""
    def __init__(self):
        self.mode="idle"
        self.last=self.since=monotonic()
        self.glance=self.last+1.8
        self.blink=self.last+random.uniform(2.3,4.9)
        self.x=self.y=self.dx=self.dy=self.amp=0.0

    def set(self, mode):
        mode=mode if mode in MOODS else "idle"
        if mode!=self.mode:
            self.mode=mode
            self.since=monotonic()

    def look(self, x, y):
        if self.mode=="sleep":
            return
        self.dx=restrict((x/800-.5)*115,-57,57)
        self.dy=restrict((y/480-.5)*68,-34,34)
        self.glance=monotonic()+.95

    def draw(self,p,level=0.0,*,still=False):
        t=monotonic()
        m=self.mode
        dt=restrict(t-self.last,0,.12)
        self.last=t
        if t>=self.glance:
            self.glance=t+random.uniform(2.1,5.6)
            self.dx=0 if random.random()<.42 else random.uniform(-27,27)
            self.dy=random.uniform(-8,7)
        dx,dy=self.dx,self.dy
        if m=="thinking":
            dx,dy=35,-23
        elif m=="searching":
            dx,dy=math.sin(t*3.4)*45,-10
        elif m=="listening":
            dx,dy=dx*.3,dy*.25
        elif m in ("sleep","sleepy"):
            dx,dy=0,12
        elif m in ("error","sad"):
            dx,dy=0,17
        elif m in ("surprised","alert"):
            dx,dy=0,-6
        self.x+=(dx-self.x)*(1-math.exp(-16*dt))
        self.y+=(dy-self.y)*(1-math.exp(-13*dt))
        level=restrict(level,0,1) if m in ("listening","speaking") else 0
        self.amp+=(level-self.amp)*(1-math.exp(-(35 if level>self.amp else 13)*dt))
        age=t-self.since
        bounce=math.sin(age*math.pi*2.5)*(1-age/.4) if age<.4 else 0
        ox=self.x
        oy=self.y+math.sin(t*2.2)*3-bounce*11
        z=(t-self.blink)/.21
        if z>1:
            self.blink=t+(.22 if random.random()<.12 else random.uniform(2.8,6.2))
        if m=="blink":
            z=(age%1.1)/.32
        lid=.055+.945*smooth(abs(2*z-1)) if 0<=z<1 else 1
        if still:
            ox=oy=bounce=0
            if m!="blink":lid=1.
            if m not in ("speaking","listening"):t=0.
        palette={"sleep":"#286c65","error":"#ffc092","alert":"#ffe299",
                 "sleepy":"#55cebc","offline":"#87d7cc"}
        color=QColor(palette.get(m,"#61f8e7"))
        p.save()
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.fillRect(QRectF(0,0,800,480),Qt.GlobalColor.black)
        # Layering narrow translucent outlines keeps the effect local and avoids
        # allocating a full-screen blur filter on each frame.
        def trace(path, width):
            p.setBrush(Qt.BrushStyle.NoBrush)
            for halo, alpha in ((35,4),(23,7),(14,10),(7,12),(0,255)):
                tint=QColor(color)
                tint.setAlpha(alpha)
                pen=QPen(tint, width+halo)
                pen.setCapStyle(Qt.PenCapStyle.RoundCap)
                pen.setJoinStyle(Qt.PenJoinStyle.RoundJoin)
                p.setPen(pen)
                p.drawPath(path)

        def pill(x,y,w,h):
            path=QPainterPath()
            if h>=w:
                d=max(.01,(h-w)/2)
                path.moveTo(x,y-d)
                path.lineTo(x,y+d)
            else:
                d=max(.01,(w-h)/2)
                path.moveTo(x-d,y)
                path.lineTo(x+d,y)
            trace(path,min(w,h))

        def arc(x,y,width,curve,stroke,angle=0):
            path=QPainterPath()
            path.moveTo(x-width,y-angle)
            path.quadTo(x,y+curve,x+width,y+angle)
            trace(path,stroke)

        for side in (-1,1):
            x,y=400+side*210+ox,188+oy
            if m=="happy":
                arc(x,y+16,54,-78+math.sin(t*6)*4,23)
            elif m=="sleep":
                arc(x,y+14,52,22+math.sin(t*1.5)*7,16)
            elif m in ("sad","error"):
                arc(x,y-5,53,27,21,side*14)
            else:
                heights={"listening":198,"surprised":216,"alert":196,"sleepy":52+math.cos(t*2)*22,
                         "offline":87,"searching":132,"thinking":147 if side==1 else 175}
                h=(heights.get(m,175)+bounce*5)*lid
                pill(x,y,100 if m=="surprised" else 82,h)
                if h>78:
                    p.setPen(Qt.PenStyle.NoPen)
                    p.setBrush(Qt.GlobalColor.white)
                    p.drawEllipse(QPointF(x-13+ox*.1,y-h/2+30+oy*.04),6.5,6.5)
                if m=="alert":
                    pill(x+side*81,y-86,12,30+math.cos(t*7)*8)
                    pill(x+side*81,y-49,12,12)
        x,y=400+ox*.42,307+oy*.63
        if m=="speaking":
            if self.amp<.035:
                arc(x,y,44,39,12)
            else:
                pill(x,y+13,79-25*self.amp,12+72*self.amp)
        elif m=="listening":
            for i in range(-4,5):
                b=.26+.74*abs(math.cos(t*8+i*.85))
                pill(x+i*18,y+14,10,10+self.amp*61*b)
        elif m in ("thinking","searching"):
            for i in range(3):
                pill(x-39+i*39,y+11+math.sin(t*7+i*1.1)*10,18,18)
        elif m in ("sad","error","offline"):
            arc(x,y+18,43,-36,12)
        elif m in ("surprised","alert"):
            pill(x,y+8,42,51)
        elif m=="sleep":
            p.setFont(font(31,True))
            p.setPen(color)
            p.drawText(QPointF(547,129+math.sin(t)*6),"z")
            p.drawText(QPointF(583,97+math.cos(t)*7),"Z")
        elif m=="sleepy":
            pill(x,y+9,45,11+8*math.cos(t*2))
        else:
            arc(x,y,63 if m=="happy" else 49,69 if m=="happy" else 48,13)
        p.restore()


class MomoFace(QWidget):
    touched=Signal(bool)

    def __init__(self, parent=None, levels=None, *, inset=False):
        super().__init__(parent)
        self.model=Motion()
        self.levels=levels or (lambda _input:0)
        self.inset=inset
        self.timer=QTimer(self)
        self.timer.timeout.connect(self.update)
        self.down=None
        self.setAttribute(Qt.WidgetAttribute.WA_OpaquePaintEvent,not inset)
        self.setAccessibleName("모모 · 대기")
        self.setObjectName("momoFace")

    def set_mode(self,mode):
        if self.model.mode!=mode:
            self.model.set(mode)
            self.setAccessibleName("모모 · "+MOODS[self.model.mode])
            self.update()

    def showEvent(self,event):
        self.timer.start(40)

    def hideEvent(self,event):
        self.timer.stop()

    def _point(self,event):
        scale=min(self.width()/800,self.height()/480)
        self.model.look((event.position().x()-self.width()/2)/scale+400,
                        (event.position().y()-self.height()/2)/scale+240)

    def mousePressEvent(self,event):
        if event.button()==Qt.MouseButton.LeftButton:
            self.down=monotonic()
            self._point(event)
            event.accept()

    def mouseMoveEvent(self,event):
        if self.down is not None:
            self._point(event)

    def mouseReleaseEvent(self,event):
        if self.down is not None:
            elapsed=monotonic()-self.down
            self.down=None
            if self.rect().contains(event.position().toPoint()):
                self.touched.emit(elapsed>=.72)
            event.accept()

    def paintEvent(self,event):
        mode=self.model.mode
        p=QPainter(self)
        if self.inset:
            p.setRenderHint(QPainter.RenderHint.Antialiasing)
            p.setPen(Qt.PenStyle.NoPen)
            clip=QPainterPath()
            clip.addRoundedRect(QRectF(self.rect()),self.height()*.285,self.height()*.285)
            p.setClipPath(clip)
            p.fillRect(self.rect(),Qt.GlobalColor.black)
        else:
            p.fillRect(self.rect(),Qt.GlobalColor.black)
        zoom=min(self.width()/800,self.height()/480)
        p.translate((self.width()-800*zoom)/2,(self.height()-480*zoom)/2-
                    (18*zoom if self.property("withDock") else 0))
        p.scale(zoom,zoom)
        amp=self.levels(mode=="listening") if mode in ("listening","speaking") else 0
        still=bool(self.window().property("reduceMotion"))
        self.model.draw(p,amp,still=still)
        p.end()
        moving=abs(self.model.x-self.model.dx)>1 or abs(self.model.y-self.model.dy)>1
        fast=mode not in ("sleep","idle","offline") or moving or abs(self.model.last-self.model.blink)<.25
        interval=125 if mode=="sleep" else 33 if fast else 59
        if still and mode not in ("listening","speaking","blink"):
            interval=250
        if interval!=self.timer.interval():
            self.timer.setInterval(interval)


class HomePage(QWidget):
    def __init__(self,ui):
        super().__init__()
        self.ui=ui
        self.face=MomoFace(self,self._level)
        self.face.touched.connect(self.tap)
        self.sleep=self.demo=None
        self.menu=False
        self.menu_timer=QTimer(self)
        self.menu_timer.setSingleShot(True)
        self.menu_timer.timeout.connect(lambda:self.set_menu(False))
        self.sleep_timer=QTimer(self)
        self.sleep_timer.setSingleShot(True)
        self.sleep_timer.timeout.connect(self._asleep)
        from .native_dock import Dock
        self.status_icon=mark("wifi-high",23,"#F8FAFF")
        self.status_text=label("","strong")
        self.cost=button("",lambda:ui.settings("voice"),"ink","waveform",218,45)
        self.cost.setFont(font(15,True))
        self.status=hbox(self.status_icon,self.status_text,None,self.cost)
        self.status.setParent(self)
        self.controls=Dock(self,ui)


        self.stop_reply=button("답변 중지",ui.cancel,"","stop",148,54)
        self.stop_mic=button("마이크 끄기",ui.end_voice,"recording","microphone-slash",175,54)
        self.talk=hbox(None,button("대화 보기",ui.chat,"","chat-circle-text",148,54),
                       self.stop_reply,self.stop_mic,None,spacing=10)
        self.talk.setParent(self)
        self.preview_button=button("",lambda:ui.settings("display"),"quiet","x",250,52,self)
        self.caption=label("","strong",parent=self)
        self.caption.setStyleSheet("color:#FAFCFF; background:rgba(0,0,0,180);")
        self.caption.setAlignment(CENTER)
        self.caption.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        for widget in (self.status,self.controls,self.talk,self.preview_button,self.caption):
            widget.hide()

    def _level(self,input_level):
        if self.demo:
            return max(0,.36+math.sin(monotonic()*11)*.36)
        return self.ui.speech.amplitude(input_level)

    def resizeEvent(self,event):
        w,h=self.width(),self.height()
        self.face.setGeometry(self.rect())
        self.controls.move((w-self.controls.width())//2,h-112)
        self.talk.setGeometry(20,h-69,w-40,54)
        self.preview_button.move((w-250)//2,h-69)
        self.status.setGeometry(30,9,w-60,46)
        self.caption.setGeometry(24,h-115,w-48,34)

    def open(self,menu=False):
        self.sleep_timer.stop()
        self.demo=self.sleep=None
        self.set_menu(menu)

    def set_menu(self,visible):
        self.menu=visible
        self.menu_timer.stop()
        if visible:
            self.menu_timer.start(12000)
        self.update_state(self.ui.state)

    def tap(self,long=False):
        if self.ui.overlays or not self.ui.state:
            return
        if self.demo:
            self.ui.settings("display")
        elif self.sleep:
            self.sleep=None
            self.sleep_timer.stop()
            self.ui.react("surprised",650)
            self.set_menu(True)
        elif self.ui.speech.active or long:
            self.ui.voice()
        elif self.ui.working or self.ui.speech.playing:
            self.ui.cancel()
        else:
            if not self.menu:
                self.ui.react("happy",850)
            self.set_menu(not self.menu)

    def rest(self):
        self.sleep="sleepy"
        self.set_menu(False)
        self.sleep_timer.start(1650)

    def _asleep(self):
        self.sleep="sleep"
        self.update_state(self.ui.state)

    def preview(self,key):
        self.demo=key
        self.set_menu(False)

    def tick(self):
        if self.menu:
            self.update_state(self.ui.state)

    def update_state(self,s):
        if not s:
            return
        app=self.ui
        audio=app.speech
        mic=audio.active
        busy=app.working or audio.playing
        mode="alert" if app.active_alert else self.demo or self.sleep or app.phase
        self.face.set_mode(mode)
        visible=self.menu or mic or busy
        show_dock=self.menu and not (mic or busy)
        if self.face.property("withDock")!=show_dock:
            self.face.setProperty("withDock",show_dock)
        self.controls.show_for(show_dock,urgent=bool(mic or busy) and self.controls.isVisible())
        self.talk.setVisible(mic or busy)
        self.stop_mic.setVisible(mic)
        self.stop_reply.setVisible(busy)
        self.preview_button.setVisible(bool(self.demo))
        if self.demo:
            self.preview_button.setText(MOODS[self.demo]+" · 닫기")
        self.status.setVisible(visible)
        self.caption.setVisible(bool((mic or busy) and app.partial))
        if app.partial:
            raw=app.partial.replace("\n"," ")
            self.caption.setText(self.caption.fontMetrics().elidedText(raw,Qt.TextElideMode.ElideLeft,max(self.width()-54,300)))
        if not visible:
            return
        symbol="microphone" if mic else ("wifi-high" if s["online"] else "wifi-slash")
        self.status_icon.setPixmap(glyph(symbol,23,"#FFB28E" if mic else "#E8EDF6"))
        now=datetime.now(KST)
        text=f"{now.month}월 {now.day}일 ({'월화수목금토일'[now.weekday()]})  {now:%H:%M}"+("" if s["online"] else "  ·  오프라인")
        if mic:
            text="마이크 "+("일시 정지" if audio.paused else "켜짐" if audio.capturing else "준비 중")
        self.status_text.setText(text)
        color="#FFC4A5" if mic else "#E8EDF6"
        if self.status_text.property("tint")!=color:
            self.status_text.setStyleSheet("color:"+color+"; background:transparent;")
            self.status_text.setProperty("tint",color)
        price=s["budget"]["estimated"]
        self.cost.setText(f"이 기기 추정  \u0024{price:.4f}")
        self.cost.setEnabled(not (mic or busy))
