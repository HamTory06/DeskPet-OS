"""Panel-coordinate diagnostics and the PC-only R3.3 enclosure preview."""
from __future__ import annotations

import math
from time import monotonic

from PySide6.QtCore import Qt, QRectF, QPointF, QTimer
from PySide6.QtGui import (QColor, QLinearGradient, QPainter, QPainterPath,
                           QPen, QRadialGradient)

from .native_face import MOODS, Motion
from .native_style import (QWidget, CENTER, button, font, label, header,
                           set_active, layout_of, styled, hbox, vbox,
                           MINT, HINT, AMBER, WHITE, BG, LINE)

MARKS=((58,58),(742,58),(400,240),(58,422),(742,422))


class TouchCheck(QWidget):
    def __init__(self,ui):
        super().__init__(ui)
        self.ui=ui
        self.readings=[]
        self.distances=[]
        self.setAccessibleName("터치 위치 확인")
        self.actions=hbox(button("다시 검사",self.restart,"","arrows-clockwise",150),
                          button("닫기",self.dismiss,"primary","x",105))
        self.actions.setParent(self)
        self.setAttribute(Qt.WidgetAttribute.WA_OpaquePaintEvent)

    def dismiss(self):
        self.ui.pop_overlay(self)

    def restart(self):
        self.readings.clear()
        self.distances.clear()
        self.update()

    def panel(self):
        zoom=min(self.width()/800,self.height()/480)
        return (self.width()-800*zoom)/2,(self.height()-480*zoom)/2,zoom

    def resizeEvent(self,event):
        x,y,s=self.panel()
        self.actions.setGeometry((self.width()-263)//2,round(y+422*s)-24,263,48)

    def mouseReleaseEvent(self,event):
        if event.button()!=Qt.MouseButton.LeftButton or len(self.readings)>=len(MARKS):
            return
        x,y,s=self.panel()
        px=(event.position().x()-x)/s
        py=(event.position().y()-y)/s
        if not (0<=px<=800 and 0<=py<=480):
            return
        tx,ty=MARKS[len(self.readings)]
        self.distances.append(math.hypot(tx-px,ty-py))
        self.readings.append((px,py))
        self.update()

    def paintEvent(self,event):
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.fillRect(self.rect(),QColor(BG))
        x,y,s=self.panel()
        p.translate(x,y)
        p.scale(s,s)
        def text(value,cy,size=18,tint=HINT,bold=False):
            p.setPen(QColor(tint))
            p.setFont(font(size,bold))
            p.drawText(QRectF(96,cy-20,608,40),CENTER,value)
        def dot(cx,cy,r,color,solid=False):
            p.setPen(QPen(QColor(color),2))
            p.setBrush(QColor(color) if solid else Qt.BrushStyle.NoBrush)
            p.drawEllipse(QPointF(cx,cy),r,r)
        n=len(self.readings)
        for i,(cx,cy) in enumerate(MARKS):
            current=i==n
            if current:
                dot(cx,cy,36,"#DDEBFF",True)
                dot(cx,cy,29,MINT)
                dot(cx,cy,5,MINT,True)
                for sign in (-1,1):
                    p.drawLine(cx+sign*12,cy,cx+sign*23,cy)
                    p.drawLine(cx,cy+sign*12,cx,cy+sign*23)
            else:
                dot(cx,cy,16,"#8A95A9")
                dot(cx,cy,2,"#8490A6",True)
            if i<n:
                dot(*self.readings[i],6,"#E88800",True)
                dot(*self.readings[i],6,AMBER)
        if n==len(MARKS):
            avg=sum(self.distances)/n
            high=max(self.distances)
            text("터치 검사 결과",54,23,WHITE,True)
            text(f"평균 오차 {avg:.1f} px · 최대 {high:.1f} px",126,21,MINT,True)
            text("주황색 점이 실제로 누른 위치예요.",312,18,WHITE,True)
            text("방향이 맞지 않으면 화면 회전을 확인하세요.",345,17)
        else:
            text(f"터치 위치 확인    {n+1} / 5",54,22,WHITE,True)
            text("파란 원의 가운데를 눌러 주세요.",117,20,MINT,True)
            text("800 × 480 화면 기준 · 설정은 바뀌지 않아요.",352,17)
        p.end()


def touch_check(ui):
    panel=TouchCheck(ui)
    ui.push_overlay(panel,on_back=panel.dismiss)
    return panel


def radial(cx,cy,r,stops):
    brush=QRadialGradient(cx,cy,r)
    for at,hex_color in stops:
        brush.setColorAt(at,QColor(hex_color))
    return brush


class Enclosure(QWidget):
    """A visual fit preview, not a mechanical measurement."""
    def __init__(self,reduce_motion=False):
        super().__init__()
        self.reduce_motion=reduce_motion
        self.face=Motion()
        self.timer=QTimer(self)
        self.timer.timeout.connect(self.update)
        self.setMinimumSize(330,332)

    def showEvent(self,event):
        if not self.reduce_motion:
            self.timer.start(40)

    def hideEvent(self,event):
        self.timer.stop()

    def paintEvent(self,event):
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.setPen(Qt.PenStyle.NoPen)
        if not self.property("hero"):
            p.setBrush(radial(self.width()*.44,self.height()*.34,self.height()*.84,
                              [(0,"#FFFFFF"),(1,"#DFE8F6")]))
            p.setPen(QPen(QColor(LINE),1))
            p.drawRoundedRect(QRectF(self.rect()).adjusted(.5,.5,-.5,-.5),17,17)
            p.setPen(Qt.PenStyle.NoPen)
        scale=min(self.width()/378,self.height()/386)
        p.translate(self.width()/2-189*scale,self.height()/2-193*scale)
        p.scale(scale,scale)
        # Soft contact shadow and the fixed ivory body.
        p.save()
        p.translate(189,349)
        p.scale(1,.12)
        p.setBrush(radial(0,0,133,[(0,"#70362a20"),(1,"#00362a20")]))
        p.drawEllipse(QPointF(0,0),137,137)
        p.restore()
        body=QPainterPath()
        body.moveTo(79,328)
        body.cubicTo(70,239,96,223,179,209)
        body.cubicTo(264,185,309,241,298,328)
        body.cubicTo(292,354,85,354,79,328)
        p.setBrush(radial(147,243,171,[(0,"#fffef8"),(.64,"#e9e4dc"),(.92,"#bcb2a6"),(1,"#a99e90")]))
        p.drawPath(body)
        p.save()
        p.translate(190,138)
        p.rotate(-6)
        shadow=QLinearGradient(0,-100,0,119)
        for at,color in ((0,"#fffef8"),(.25,"#dcd7cc"),(.67,"#f4f1eb"),(.91,"#bdb3a4"),(1,"#918576")):
            shadow.setColorAt(at,QColor(color))
        p.setBrush(shadow)
        p.drawRoundedRect(QRectF(-136,-101,272,202),57,60)
        p.translate(-101,-86)
        p.setBrush(QColor("#000000"))
        p.setPen(QPen(QColor("#696661"),1.2))
        p.drawRoundedRect(QRectF(0,0,224,164),47,47)
        p.setBrush(QColor("#090b0c"))
        p.setPen(QPen(QColor("#32363a"),1.7))
        p.drawEllipse(QPointF(112,16),4.5,4.5)
        p.save()
        # Aperture coordinates from the supplied 119 × 87 mm R3.3 mask.
        p.translate(224*15.4/119,164*27.05/87)
        p.scale(224*88.2/119/800,164*53.6/87/480)
        if self.reduce_motion and self.face.mode=="blink":
            self.face.since=monotonic()-.16
        self.face.draw(p,.44 if self.reduce_motion else .36+math.sin(monotonic()*11)*.36)
        p.restore()
        p.setPen(Qt.PenStyle.NoPen)
        p.save()
        p.shear(.09,0)
        for i in range(2):
            for j in range(2):
                p.setBrush(QColor(177,216,245,46-j*26))
                p.drawRoundedRect(QRectF(14+i*15,10+j*22,12,19),1.8,1.8)
        p.restore()
        glass=QLinearGradient(0,0,120,173)
        glass.setColorAt(0,QColor(255,255,255,29))
        glass.setColorAt(.52,QColor(255,255,255,3))
        glass.setColorAt(1,QColor(255,255,255,8))
        p.setBrush(glass)
        p.drawRoundedRect(QRectF(0,0,224,164),47,47)
        p.restore()
        p.end()


class HousingPage(QWidget):
    def __init__(self,ui):
        super().__init__(ui)
        styled(self,"page")
        self.ui=ui
        self.stage=Enclosure(ui.state["config"].get("reduceMotion",False))
        self.buttons={}
        content=layout_of(self,False,0)
        content.addWidget(header("R3.3 외형 보기",[],self.dismiss))
        right=vbox(label("미리 보기에는 마이크와 카메라를 쓰지 않아요.","small",True),spacing=5)
        items=list(MOODS.items())
        for offset in range(0,len(items),2):
            row=hbox(spacing=7)
            for key,name in items[offset:offset+2]:
                b=button(name,lambda k=key:self.select(k),height=45)
                row.layout().addWidget(b,1)
                self.buttons[key]=b
            right.layout().addWidget(row)
        pair=hbox((self.stage,1),(right,1),spacing=16)
        pair.layout().setContentsMargins(18,11,18,15)
        content.addWidget(pair,1)
        self.select("idle")

    def select(self,key):
        self.stage.face.set(key)
        self.stage.update()
        for which,b in self.buttons.items():
            set_active(b,which==key)

    def dismiss(self):
        self.ui.pop_overlay(self)


def housing(ui):
    if not ui.simulator:
        return
    panel=HousingPage(ui)
    ui.push_overlay(panel,on_back=panel.dismiss)
    return panel
