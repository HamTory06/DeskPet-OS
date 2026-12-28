"""Native touch dock with five original app tiles. No hidden desktop session."""
from __future__ import annotations
from functools import lru_cache
from PySide6.QtCore import Qt,QRectF,QPointF,QAbstractAnimation
from PySide6.QtGui import (QColor,QPainter,QPen,QPainterPath,QPixmap,
                           QLinearGradient,QRadialGradient,QBrush)
from PySide6.QtWidgets import QWidget,QGraphicsEffect
from .native_style import PanelButton,font,glyph,CENTER
from .native_material import (gradient,soft_edge,tint,mouse_hover,Transition,SHOW,HIDE,
                              solid,reduced)

COLORS={
    "listen":("#6ABAFE","#123FCD"),"chat":("#64ED8A","#0FA74F"),
    "book":("#FFDC64","#FFAD14"),"sleep":("#8872F7","#4335B7"),
    "settings":("#E7EBF1","#919BAF")
}


@lru_cache(maxsize=12)
def tile(key):
    # Paint at 2x for clean rounded corners and fine strokes on desktop and LCD.
    img=QPixmap(124,124)
    img.fill(Qt.GlobalColor.transparent)
    p=QPainter(img)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.scale(2,2)
    box=QRectF(4,3,54,54)
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(QColor(6,16,40,34))
    p.drawRoundedRect(box.translated(0,2),15,15)
    top,bottom=COLORS[key]
    p.setBrush(gradient(box,top,bottom))
    p.setPen(QPen(QColor(255,255,255,91),.8))
    p.drawRoundedRect(box,15,15)
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(Qt.GlobalColor.white)
    if key=="listen":
        for n,h in enumerate((8,18,30,19,35,24,13)):
            x=11+n*6
            r=QRectF(x,30-h/2,3.5,h)
            p.drawRoundedRect(r,1.75,1.75)
    elif key=="chat":
        body=QPainterPath()
        body.addRoundedRect(QRectF(12.5,14,37,29),14,14)
        tail=QPainterPath(QPointF(21,38))
        tail.cubicTo(21,42,20,45,17,48)
        tail.cubicTo(23,47,28,44,30,40)
        tail.closeSubpath()
        p.fillPath(body.united(tail),Qt.GlobalColor.white)
        p.setBrush(QColor("#27BA62"))
        for n in range(3):
            p.drawEllipse(QPointF(23+n*8,29),2.2,2.2)
    elif key=="book":
        r=QRectF(12,13,38,35)
        p.setBrush(QColor(117,54,5,50))
        p.drawRoundedRect(r.translated(0,2),6,6)
        p.setBrush(Qt.GlobalColor.white)
        p.drawRoundedRect(r,6,6)
        p.setPen(QPen(QColor("#FFE2B7"),1.1))
        for y in (24,31,38):
            p.drawLine(18,y,44,y)
        p.setPen(QPen(QColor("#6E4610"),2.6,Qt.PenStyle.SolidLine,Qt.PenCapStyle.RoundCap))
        for x in (20,31,42):
            p.drawLine(x,11,x,16)
        p.setPen(QPen(QColor("#E9790B"),2.6,Qt.PenStyle.SolidLine,Qt.PenCapStyle.RoundCap))
        p.drawLine(20,24,38,24)
        p.drawLine(20,31,32,31)
    elif key=="sleep":
        moon,cut=QPainterPath(),QPainterPath()
        moon.addEllipse(QPointF(30.2,31),16.4,16.4)
        cut.addEllipse(QPointF(37.7,23),15.7,15.7)
        p.fillPath(moon.subtracted(cut),Qt.GlobalColor.white)
        for x,y,r in ((36,21,4.5),(46,29,2.5),(27,14,1.4)):
            shape=QPainterPath(QPointF(x,y-r))
            for dx,dy in ((.3,-.3),(1,0),(.3,.3),(0,1),(-.3,.3),(-1,0),(-.3,-.3)):
                shape.lineTo(x+dx*r,y+dy*r)
            shape.closeSubpath()
            p.fillPath(shape,Qt.GlobalColor.white)
    else:
        p.setBrush(gradient(box,"#566580","#29374A"))
        p.drawEllipse(QPointF(31,30),20.5,20.5)
        p.setPen(QPen(QColor("#F8FAFF"),1.2))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawEllipse(QPointF(31,30),21,21)
        p.drawPixmap(QRectF(12,11,38,38),glyph("gear",76,"#FFFFFF"),QRectF(0,0,76,76))
    p.end()
    return img


class DockButton(PanelButton):
    def __init__(self,title,key,fn,app,owner):
        super().__init__(title,fn,"dock","",98,88,owner)
        self.app=app
        self.key=key
        self.setFont(font(15,True))
        self.setObjectName("dock_"+key)
    def paintEvent(self,event):
        p=QPainter(self)
        p.setRenderHints(QPainter.RenderHint.Antialiasing|QPainter.RenderHint.SmoothPixmapTransform)
        down=self.isDown()
        hover=mouse_hover(self) and not down
        if self.hasFocus() and self.window().property("keyFocus"):
            p.setPen(QPen(QColor("#95D2FF"),2))
            p.drawRoundedRect(QRectF(3,1,92,85),16,16)
        if not reduced(self):
            p.translate(49,36)
            s=1.-.03*(1. if down else self.press_amount)
            p.scale(s,s)
            p.translate(-49,-36)
        if down:
            p.setOpacity(.78)
        p.drawPixmap(QRectF(18,0 if hover else 2,62,62),tile(self.key),QRectF(0,0,124,124))
        p.setFont(self.font())
        p.setPen(QColor("#FFFFFF"))
        p.drawText(QRectF(0,60,98,23),CENTER,self.text())
        if self.app and self.app in getattr(self.window(),"minimised",{}):
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor("#B7E7FF"))
            p.drawEllipse(QPointF(49,85),2.25,2.25)
        p.end()


class Lift(QGraphicsEffect):
    def __init__(self,view):
        super().__init__(view)
        self.fraction=0.
        self.view=view

    def draw(self,painter):
        painter.save()
        painter.setOpacity(self.fraction)
        if not reduced(self.view):
            painter.translate(0,12*(1-self.fraction))
        self.drawSource(painter)
        painter.restore()


class Dock(QWidget):
    def __init__(self,home,ui):
        super().__init__(home)
        self.setAccessibleName("모모 독")
        self.setObjectName("dock")
        self.setFixedSize(540,100)
        self.buttons=[]
        actions=[
            ("음성 대화","listen",ui.voice,None),
            ("글로 대화","chat",ui.chat,"ChatPage"),
            ("수첩","book",ui.book,"BookPage"),
            ("잠자기","sleep",home.rest,None),
            ("설정","settings",lambda:ui.settings(),"SettingsPage")
        ]
        for n,args in enumerate(actions):
            b=DockButton(*args,self)
            b.move(16+n*100+(10 if n>=3 else 0),6)
            self.buttons.append(b)
        self.effect=Lift(self)
        self.setGraphicsEffect(self.effect)
        self.motion=Transition(self,self._advance)
        self.motion.finished.connect(self._settle)
        self.shown=False
        self.hide()

    def show_for(self,requested,urgent=False):
        if self.shown==requested and not urgent:
            if requested:
                self.update()
            return
        self.shown=requested
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents,not requested)
        self.setEnabled(requested)
        if requested:
            self.show()
            self.raise_()
        self.effect.setEnabled(True)
        self.motion.go(1. if requested else 0.,SHOW if requested else HIDE,instant=urgent)
        if self.motion.state()==QAbstractAnimation.State.Stopped:
            self._settle()

    def _advance(self,t):
        self.effect.fraction=t
        self.effect.update()
        if self.motion.value==self.motion.goal and not self.shown:
            self.hide()

    def _settle(self):
        self.setVisible(self.shown)
        self.effect.setEnabled(False)

    def paintEvent(self,event):
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        rect=QRectF(1,1,self.width()-2,self.height()-2)
        opaque=solid(self)
        p.setBrush(gradient(rect,tint("#40506B",255 if opaque else 172),
                            tint("#212535",255 if opaque else 200)))
        p.setPen(QPen(tint("#F4FAFF",93),1.1))
        p.drawRoundedRect(rect,29,29)
        p.setPen(QPen(tint("#FFFFFF",35),1.0))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawRoundedRect(rect.adjusted(2,2,-2,-2),27,27)
        p.setPen(QPen(tint("#FFFFFF",67),1))
        p.drawLine(320,20,320,80)
        p.end()
