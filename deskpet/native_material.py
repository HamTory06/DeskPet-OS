"""Lightweight native materials, motion and a cached landscape for 800x480 panels."""
from __future__ import annotations

from functools import lru_cache
from PySide6.QtCore import (Qt,QPointF,QRectF,QEasingCurve,QVariantAnimation,
                             QAbstractAnimation)
from PySide6.QtGui import (QColor,QLinearGradient,QRadialGradient,QPainterPath,QPainter,
                            QPixmap,QPen,QRegion)
from PySide6.QtWidgets import QWidget

# Use the same timing for the dock, alerts, short-lived panels and press feedback.
PRESS=100
SHOW=200
HIDE=150
SHEET=250
EASE=QEasingCurve(QEasingCurve.Type.BezierSpline)
EASE.addCubicBezierSegment(QPointF(.23,1),QPointF(.32,1),QPointF(1,1))


def reduced(w):
    window=w.window()
    return bool(window.property("reduceMotion") or window.property("keyboardAction"))


def solid(w):
    return bool(w.window().property("reduceTransparency"))


def mouse_hover(w):
    return bool(w.underMouse() and w.window().property("finePointer") and
                w.cursor().shape()!=Qt.CursorShape.BlankCursor)


class Transition(QVariantAnimation):
    """A single presentation value. A new target can take over on any frame."""
    def __init__(self,parent,apply,initial=0.0):
        super().__init__(parent)
        self.view=parent
        self.apply=apply
        self.value=float(initial)
        self.goal=self.value
        self.valueChanged.connect(self._value)
        self.setEasingCurve(EASE)

    def _value(self,value):
        self.value=float(value)
        self.apply(self.value)

    def go(self,goal,ms=SHOW,*,instant=False):
        goal=float(goal)
        snap=instant or reduced(self.view)
        if not snap and self.goal==goal and self.state()==QAbstractAnimation.State.Running:
            return
        self.stop()
        self.goal=goal
        start=self.value
        if snap or abs(start-goal)<.001:
            self._value(goal)
            return
        # Set both endpoints before starting. Changing an endpoint can emit
        # valueChanged at the previous time, so block the intermediate samples.
        self.blockSignals(True)
        self.setDuration(ms)
        self.setStartValue(start)
        self.setEndValue(goal)
        self.setCurrentTime(0)
        self.blockSignals(False)
        self.start()


def tint(col,alpha=255):
    c=QColor(col)
    c.setAlpha(alpha)
    return c


def gradient(rect,top,bottom):
    g=QLinearGradient(rect.topLeft(),rect.bottomLeft())
    g.setColorAt(0,QColor(top))
    g.setColorAt(1,QColor(bottom))
    return g


def soft_edge(p,r,radius,depth=1.0):
    p.setPen(Qt.PenStyle.NoPen)
    for spread,offset,alpha in ((10,4,4),(7,4,5),(5,3,8),(3,2,9),(1,1,14)):
        box=r.adjusted(-spread,-spread,spread,spread).translated(0,offset)
        p.setBrush(QColor(19,29,55,round(alpha*depth)))
        p.drawRoundedRect(box,radius+spread,radius+spread)


def rounded_mask(widget,radius):
    if not radius:
        widget.clearMask()
        return
    path=QPainterPath()
    path.addRoundedRect(QRectF(widget.rect()),radius,radius)
    widget.setMask(QRegion(path.toFillPolygon().toPolygon()))


@lru_cache(maxsize=2)
def wallpaper(w,h):
    """An original, fixed dusk landscape. Curves and light are painted once per size."""
    img=QPixmap(w,h)
    img.fill(QColor("#397ADA"))
    p=QPainter(img)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.scale(w/800,h/480)
    sky=QLinearGradient(100,-30,510,410)
    for at,c in ((0,"#294BBC"),(.28,"#438DDE"),(.51,"#80C8F4"),(.71,"#F7C1AF"),
                 (.9,"#FFA98B"),(1,"#FFA48B")):
        sky.setColorAt(at,QColor(c))
    p.fillRect(QRectF(0,0,800,480),sky)
    halo=QRadialGradient(677,120,355)
    halo.setColorAt(0,QColor(255,250,202,236))
    halo.setColorAt(.60,QColor(255,226,205,88))
    halo.setColorAt(1,QColor(246,181,216,0))
    p.fillRect(QRectF(0,0,800,480),halo)

    def wave(start,curves,a,b,y):
        path=QPainterPath(QPointF(-10,start))
        for points in curves:
            path.cubicTo(*points)
        path.lineTo(820,495)
        path.lineTo(-10,495)
        path.closeSubpath()
        g=QLinearGradient(115,y,670,y+220)
        g.setColorAt(0,QColor(a))
        g.setColorAt(1,QColor(b))
        p.fillPath(path,g)

    wave(105,[(167,124,264,403,513,205),(660,97,694,144,823,60)],
         "#8FCFFF","#9283DD",122)
    wave(124,[(109,139,178,301,339,296),(569,289,590,104,821,132)],
         "#4584D8","#6050B5",184)
    wave(180,[(135,154,155,311,372,319),(583,329,668,180,820,161)],
         "#429FD9","#193E9E",195)
    wave(184,[(108,173,147,323,338,346),(558,373,726,217,824,263)],
         "#236CC7","#352682",242)
    wave(348,[(185,397,276,285,481,356),(705,427,733,267,824,278)],
         "#37C0CB","#2855B6",303)
    wave(365,[(147,401,282,315,448,372),(613,425,725,351,816,334)],
         "#1167AB","#23418D",358)
    wave(412,[(126,434,312,360,532,426),(628,455,766,373,819,380)],
         "#0C5081","#172656",386)
    p.end()
    return img


class Arrival:
    """A transient, input-transparent compositing effect, without page screenshots."""
    @staticmethod
    def show(view,ms=SHEET,origin=None):
        from PySide6.QtWidgets import QGraphicsEffect
        if not view.isVisible() or reduced(view):
            return
        class Entrance(QGraphicsEffect):
            def __init__(self,widget):
                super().__init__(widget)
                self.widget=widget
                self.alpha=.0
            def draw(self,p):
                anchor=origin or QPointF(self.widget.rect().center())
                p.save()
                p.setOpacity(.4+.6*self.alpha)
                factor=.96+.04*self.alpha
                p.translate(anchor)
                p.scale(factor,factor)
                p.translate(-anchor)
                self.drawSource(p)
                p.restore()
            def advance(self,t):
                self.alpha=t
                self.update()
            def complete(self):
                self.setEnabled(False)
        effect=Entrance(view)
        view.setGraphicsEffect(effect)
        anim=Transition(effect.widget,effect.advance)
        # The target may close or be minimised before arrival. Qt then owns
        # teardown, so the application never waits to acknowledge the next tap.
        anim.setParent(effect)
        effect.anim=anim
        anim.finished.connect(effect.complete)
        anim.go(1.,ms)


class DesktopRim(QWidget):
    """Antialiased trim over the integer-only clip region of a rounded window."""
    def __init__(self,parent):
        super().__init__(parent)
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        self.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.hide()

    def paintEvent(self,event):
        from PySide6.QtGui import QBrush
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        frame=QRectF(self.rect()).adjusted(10.75,10.75,-10.75,-10.75)
        edge=QPainterPath()
        edge.addRect(QRectF(self.rect()))
        edge.addRoundedRect(frame,20,20)
        brush=QBrush(QColor("#42649C")) if solid(self) else QBrush(wallpaper(self.width(),self.height()))
        p.fillPath(edge,brush)
        # Two faint rings cover only the frame, never text, sliders or the dock.
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.setPen(QPen(QColor(20,29,64,45),1.2))
        p.drawRoundedRect(frame.adjusted(-.6,-.6,.6,.6),20.5,20.5)
        p.setPen(QPen(QColor(255,255,255,189),1.1))
        p.drawRoundedRect(frame.adjusted(.4,.4,-.4,-.4),19.5,19.5)
        p.end()
