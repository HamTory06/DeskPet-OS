"""Native 800 × 480 controls shared by the panel, planner and touch keyboard."""
from __future__ import annotations

import os
from functools import lru_cache
from time import monotonic
from math import exp
from pathlib import Path

from PySide6.QtCore import Qt, QSize, QRectF, QByteArray, QEvent, QTimer
from PySide6.QtGui import (QColor, QFont, QFontDatabase, QIcon, QPainter,
                           QPen, QPixmap)
from PySide6.QtSvg import QSvgRenderer
from PySide6.QtWidgets import (QApplication, QFrame, QHBoxLayout, QLabel,
                               QAbstractButton, QLineEdit, QSlider, QPushButton, QScrollArea,
                               QSizePolicy, QVBoxLayout, QWidget)

from .native_icons import PATHS
from .native_material import (Transition, PRESS, tint, gradient, soft_edge, mouse_hover, reduced, solid)

BG = "#F5F6FA"
PANE = "#FFFFFF"
RAISED = "#E6E9F0"
LINE = "#D9DEE8"
HINT = "#576276"
WHITE = "#1D2331"
MINT = "#0065DD"
BRIGHT = "#0054C2"
CORAL = "#C82F39"
AMBER = "#8A4C00"
DARK = "#FFFFFF"
# These legacy semantic roles keep planner and control interfaces compatible.
INK = WHITE
ACCENT = MINT
SEA = "#6AF6E5"


LEFT = Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter
CENTER = Qt.AlignmentFlag.AlignCenter
PLAIN = Qt.TextFormat.PlainText
EXPAND = QSizePolicy.Policy.Expanding
FIXED = QSizePolicy.Policy.Fixed
PREFERRED = QSizePolicy.Policy.Preferred


@lru_cache(maxsize=1)
def _family():
    families = QFontDatabase.families()
    # The offscreen plugin on Windows does not enumerate installed fonts.
    # Use the local OS fonts and never copy a system font into the package.
    if os.name == "nt" and not families:
        directory = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"
        for name in ("NotoSansKR-Regular.ttf", "NotoSansKR-Bold.ttf", "malgun.ttf", "malgunbd.ttf"):
            path = directory / name
            if path.is_file():
                QFontDatabase.addApplicationFont(str(path))
        families = QFontDatabase.families()
    for name in ("Noto Sans CJK KR", "Noto Sans KR", "Malgun Gothic", "맑은 고딕"):
        if name in families:
            return name
    return QApplication.font().family()


def font(size=18, bold=False):
    f = QFont(_family())
    f.setPixelSize(size)
    f.setWeight(QFont.Weight.Bold if bold else QFont.Weight.Normal)
    spacing=-.55 if size>=28 else -.28 if size>=21 else .12 if size<=14 else 0
    if spacing:
        f.setLetterSpacing(QFont.SpacingType.AbsoluteSpacing,spacing)
    return f


def install_style(target):
    """Apply the same native controls to the panel and the desktop test harness."""
    target.setFont(font())
    target.setStyleSheet("""
        QWidget { color: #1D2331; }
        QWidget#root { background: transparent; }
        QWidget#page { background: #F5F6FA; }
        QWidget#pane { background: #FFFFFF; border-radius: 19px; }
        QWidget#header { background: #FCFCFE; }
        QWidget#rail { background: #E7ECF6; }
        QWidget#notice { background: #FFF1D3; color: #8A4C00; border-radius: 15px; padding: 12px; }
        QWidget#well { background: #E9EDF4; border-radius: 13px; }
        QLabel { background: transparent; border: none; }
        QLineEdit, QPlainTextEdit, QTextEdit {
            background: #FFFFFF; color: #1D2331; border: 2px solid rgba(65,81,106,28);
            padding: 5px 10px; border-radius: 13px; selection-color: white;
            selection-background-color: #0065DD;
        }
        QLineEdit:focus, QPlainTextEdit:focus { border-color: #368AFF; }
        QScrollArea, QScrollArea > QWidget > QWidget { border: none; background: transparent; }
        QScrollBar:vertical { width: 7px; border: none; background: transparent; }
        QScrollBar::handle:vertical { background: rgba(51,66,92,95); min-height: 32px; border-radius: 3px; }
        QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
        QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
        QSlider::groove:horizontal { height: 7px; background: #DBDFE8; border-radius: 3px; }
        QSlider::sub-page:horizontal { background: #107CFA; border-radius: 3px; }
        QSlider::handle:horizontal {
            background: #FFFFFF; border: 1px solid rgba(70,81,109,55);
            width: 25px; margin: -10px 0; border-radius: 13px;
        }
    """)


def styled(widget, name):
    widget.setObjectName(name)
    widget.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)
    return widget


@lru_cache(maxsize=256)
def glyph(name, size=24, color=WHITE):
    """Rasterize only the static, licensed paths supplied with this program."""
    data = PATHS.get(name)
    img = QPixmap(size, size)
    img.fill(Qt.GlobalColor.transparent)
    if data:
        src = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">'
               f'<path d="{data}" fill="{QColor(color).name()}"/></svg>').encode("ascii")
        renderer = QSvgRenderer(QByteArray(src))
        p = QPainter(img)
        renderer.render(p, QRectF(0, 0, size, size))
        p.end()
    return img


def icon(name, size=24, color=WHITE):
    return QIcon(glyph(name, size, color))


def mark(name, size=42, color=MINT):
    obj = QLabel()
    obj.setPixmap(glyph(name, size, color))
    obj.setFixedSize(size, size)
    return obj


class PanelButton(QPushButton):
    """Paint a complete native push button with predictable touch geometry."""
    def __init__(self, text, fn, variant, name, width, height, parent):
        super().__init__(str(text), parent)
        self.variant = variant
        self.glyph_name = name
        self.setProperty("variant", variant)
        self.setProperty("active", False)
        self.setAccessibleName(str(text) or name)
        self.setFont(font(17, True))
        self.press_amount=0.0
        self.press_anim=None
        self.pressed.connect(self._press)
        self.released.connect(self._release)
        self.setFixedHeight(height or 48)
        self.setSizePolicy(PREFERRED, FIXED)
        if width:
            self.setFixedWidth(width)
        self.setAutoDefault(False)
        if fn:
            self.clicked.connect(lambda _checked=False: fn())

    def sizeHint(self):
        n = self.fontMetrics().horizontalAdvance(self.text())
        graphic = 30 if self.glyph_name else 0
        return QSize(max(46, n + graphic + 26) if n else 48, self.height() or 48)

    def minimumSizeHint(self):
        return QSize(44, self.height() or 48)

    def setGlyph(self, name):
        self.glyph_name = name
        self.updateGeometry()
        self.update()

    def setText(self, text):
        old=self.text()
        super().setText(text)
        if self.accessibleName()==old:
            self.setAccessibleName(text)
        self.updateGeometry()

    def _press(self):
        # Highlight at finger-down. Keyboard and repeated text entry are immediate.
        if self.press_anim:
            self.press_anim.stop()
        self._amount(1.)

    def _release(self):
        if reduced(self) or self.window().property("typing") or self.property("quick"):
            self._amount(0.)
            return
        if self.press_anim is None:
            self.press_anim=Transition(self,self._amount,self.press_amount)
        self.press_anim.value=self.press_amount
        self.press_anim.go(0.,PRESS)

    def _amount(self,t):
        self.press_amount=t
        self.update()

    def paintEvent(self, event):
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        kind = self.property("variant") or self.variant
        active = self.property("active") or self.isChecked()
        rail = kind=="rail"
        bg,fg={
            "primary":(MINT,DARK),"quiet":("#DFEBFF",BRIGHT),
            "ghost":("transparent",BRIGHT),"warn":("transparent",CORAL),
            "danger":(CORAL,DARK),"recording":("#FFE2DF","#A31524"),
            "rail":("transparent",WHITE),"ink":("#303342","#F9FCFF"),
            "key":(DARK,WHITE),"modifier":("#B9C3D4",WHITE)
        }.get(kind,(RAISED,WHITE))
        if active:
            bg,fg=("#096EE8",DARK)
        color=QColor(bg)
        down=self.isDown()
        pressed=1. if down else self.press_amount
        if not self.isEnabled():
            p.setOpacity(.47)
        elif down:
            color=color.darker(115) if color.alpha() else QColor(32,72,126,30)
        elif mouse_hover(self):
            color=(color.lighter(108) if active or kind in ("primary","danger")
                   else color.darker(104) if color.alpha() else QColor(33,62,106,17))
        if pressed and not reduced(self) and not rail:
            s=1.-.03*pressed
            p.translate(self.width()/2,self.height()/2)
            p.scale(s,s)
            p.translate(-self.width()/2,-self.height()/2)
        focus=self.hasFocus() and self.window().property("keyFocus")
        r=QRectF(self.rect()).adjusted(1,1,-1,-2)
        radius=(12 if rail else 10 if kind in ("key","modifier") else min(19,r.height()/2))
        heavy=active or kind in ("primary","danger")
        if color.alpha()>100:
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(14,41,80,40 if kind in ("key","modifier") else 16))
            p.drawRoundedRect(r.translated(0,1.4),radius,radius)
        p.setPen(QPen(QColor("#669EFE"),2) if focus else Qt.PenStyle.NoPen)
        if heavy and not down:
            p.setBrush(gradient(r,color.lighter(111),color))
        elif color.alpha()==255:
            p.setBrush(gradient(r,color.lighter(102),color))
        else:
            p.setBrush(color)
        p.drawRoundedRect(r,radius,radius)
        text=self.text()
        name=self.glyph_name
        sz=min(22,self.height()-8)
        padding=11 if rail else 6
        image_width=(29 if rail else sz) if name else 0
        gap=9 if rail else 6
        fm=self.fontMetrics()
        if text:
            text=fm.elidedText(text,Qt.TextElideMode.ElideRight,
                               max(1,self.width()-2*padding-image_width-(gap if name else 0)))
        total=fm.horizontalAdvance(text)+image_width+(gap if text and name else 0)
        x=padding if rail else max(3,(self.width()-total)//2)
        if name:
            if rail:
                base=ICON_TINT.get(name,"#5773BC")
                box=QRectF(x,(self.height()-29)/2,29,29)
                p.setBrush(gradient(box,QColor(base).lighter(116),base))
                p.setPen(QPen(QColor(255,255,255,105 if active else 59),1))
                p.drawRoundedRect(box,8,8)
                p.drawPixmap(x+4,(self.height()-21)//2,glyph(name,21,DARK))
            else:
                p.drawPixmap(x,(self.height()-sz)//2,glyph(name,sz,fg))
            x+=image_width+gap
        if text:
            p.setFont(self.font())
            p.setPen(QColor(fg))
            p.drawText(self.rect().adjusted(x,-1,-2,0),LEFT,text)
        p.end()


ICON_TINT={
    "waveform":"#8160DD","wifi-high":"#0078EC","magnifying-glass":"#347BE2",
    "cpu":"#6C778D","power":"#E5424B","shield-check":"#20A16E","speaker-high":"#DF4C76",
    "notebook":"#4A83DB","sun-dim":"#E08B00","calendar":"#DF474B","calendar-blank":"#DE4B53",
    "check-square":"#20A66B","list-checks":"#16A775","note-pencil":"#DF9E13",
    "note":"#DF9E13","brain":"#9C58DA","bookmark":"#8650C5","bell":"#FF783B","check-circle":"#249E8F"
}


def button(text, fn=None, variant="", icon="", width=0, height=48, parent=None):
    return PanelButton(text, fn, variant, icon, width, height, parent)


def symbol(description, name, fn, variant="ghost", size=48):
    b = button("", fn, variant, name, size, size)
    b.setAccessibleName(description)
    return b


def set_active(widget, active):
    widget.setProperty("active", bool(active))
    widget.update()


def label(text="", variant="", wrap=False, parent=None):
    size, bold, color = {
        "title": (22, True, WHITE), "heading": (20, True, WHITE),
        "hint": (16, False, HINT), "small": (15, False, HINT),
        "strong": (17, True, WHITE), "mint": (17, True, MINT),
        "warn": (17, True, AMBER), "error": (17, True, CORAL)
    }.get(variant, (18, False, WHITE))
    item = QLabel(parent)
    item.setTextFormat(PLAIN)
    item.setFont(font(size, bold))
    item.setWordWrap(wrap)
    item.setText(str(text))
    item.setStyleSheet("color: "+color+"; background: transparent; border: none;")
    item.setAlignment(LEFT)
    item.setSizePolicy(QSizePolicy.Policy.Ignored if wrap else PREFERRED, PREFERRED)
    item.setMinimumWidth(0)
    return item


def layout_of(parent, horizontal=False, spacing=8, margins=(0,0,0,0)):
    layout = QHBoxLayout(parent) if horizontal else QVBoxLayout(parent)
    layout.setSpacing(spacing)
    layout.setContentsMargins(*margins)
    return layout


def _box(horizontal, children, spacing):
    item = QWidget()
    layout = layout_of(item, horizontal, spacing)
    for child in children:
        if child is None:
            layout.addStretch(1)
        elif isinstance(child, tuple):
            layout.addWidget(*child)
        elif isinstance(child, int):
            layout.addSpacing(child)
        else:
            layout.addWidget(child)
    return item


def hbox(*widgets, spacing=8):
    return _box(True, widgets, spacing)


def vbox(*widgets, spacing=8):
    return _box(False, widgets, spacing)


class PanelScroll(QScrollArea):
    """Treat a short finger press as a tap and a vertical drag as scrolling.

    A compositor may deliver touch events without any mouse emulation. Resolve
    the gesture in viewport coordinates, avoiding simultaneous click and drag.
    Native sliders and line edits keep their own gesture handling.
    """
    def __init__(self):
        super().__init__()
        self.viewport().setAttribute(Qt.WidgetAttribute.WA_AcceptTouchEvents)
        self.origin=None
        self.pressed=None
        self.dragged=False
        self.motion=QTimer(self)
        self.motion.setInterval(16)
        self.motion.setTimerType(Qt.TimerType.PreciseTimer)
        self.motion.timeout.connect(self._coast)
        self.samples=[]

    def _coast(self):
        if self.origin is not None or not self.isVisible() or reduced(self):
            self.motion.stop()
            return
        # Integrate the decelerating trajectory at the current frame rate.
        bar=self.verticalScrollBar()
        now=monotonic()
        decay=exp(-min(now-self.last,.08)*8.)
        self.last=now
        self.position+=self.speed*(1.-decay)/8.
        self.speed*=decay
        bar.setValue(round(self.position))
        if abs(self.speed)<18 or not bar.minimum()<self.position<bar.maximum():
            self.motion.stop()

    def _record(self,point):
        moment=monotonic()
        self.samples=[s for s in self.samples if moment-s[0]<.105]
        self.samples.append((moment,point.y()))

    def _target(self,point):
        child=self.viewport().childAt(point)
        while child and child!=self.viewport():
            if isinstance(child,(QAbstractButton,QLineEdit,QSlider)):
                return child
            child=child.parentWidget()
        return None

    def viewportEvent(self,event):
        kind=event.type()
        if kind not in (QEvent.Type.TouchBegin,QEvent.Type.TouchUpdate,
                        QEvent.Type.TouchEnd,QEvent.Type.TouchCancel):
            return super().viewportEvent(event)
        points=event.points()
        point=points[0].position().toPoint() if points else None
        if kind==QEvent.Type.TouchBegin and point is not None:
            moving=self.motion.isActive()
            self.motion.stop()
            self.samples=[]
            self._record(point)
            target=self._target(point)
            if not moving and isinstance(target,(QLineEdit,QSlider)):
                event.ignore()
                return False
            self.origin=point
            self.base=self.verticalScrollBar().value()
            self.pressed=target if not moving and target and target.isEnabled() else None
            self.dragged=False
            if self.pressed:
                self.pressed.setDown(True)
        if self.origin is None:
            return super().viewportEvent(event)
        event.accept()
        if len(points)!=1 or kind==QEvent.Type.TouchCancel:
            self.dragged=True
        if point is not None and (point-self.origin).manhattanLength()>=10:
            self.dragged=True
        if self.dragged:
            if self.pressed:
                self.pressed.setDown(False)
                self.pressed=None
            if point is not None and len(points)==1:
                self.verticalScrollBar().setValue(self.base+self.origin.y()-point.y())
                self._record(point)
        if kind in (QEvent.Type.TouchEnd,QEvent.Type.TouchCancel):
            target=self.pressed
            self.pressed=self.origin=None
            if self.dragged and len(self.samples)>1 and kind==QEvent.Type.TouchEnd and not reduced(self):
                start,y0=self.samples[0]
                self.last,y=self.samples[-1]
                delta=self.last-start
                if delta>.012 and abs(y0-y)>=12:
                    self.speed=max(-1800.,min(1800.,(y0-y)/delta))
                    self.position=self.verticalScrollBar().value()
                    self.motion.start()
            if target:
                target.setDown(False)
                if (not self.dragged and point is not None and self._target(point) is target
                        and target.isVisible() and self.window().childAt(self.viewport().mapTo(self.window(),point)) is target):
                    target.click()
        return True


def scroll(widget):
    area = PanelScroll()
    area.setWidgetResizable(True)
    area.setFrameShape(QFrame.Shape.NoFrame)
    area.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
    area.setWidget(widget)
    area.setMinimumSize(0,0)
    area.setSizePolicy(EXPAND, EXPAND)
    return area


class WindowControl(QPushButton):
    """Keep the three native window actions reachable by finger and by keyboard."""
    def __init__(self,name,surface,callback,kind):
        super().__init__()
        self.kind=kind
        self.surface=surface
        self.setAccessibleName(name)
        self.setToolTip(name)
        self.setFixedSize(44,46)
        self.setAutoDefault(False)
        self.clicked.connect(lambda _checked=False:callback())
    def paintEvent(self,event):
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.translate(self.width()/2,self.height()/2)
        fill=QColor(self.surface)
        if self.isDown():
            fill=fill.darker(124)
        p.setPen(QPen(fill.darker(109),.9))
        p.setBrush(gradient(QRectF(-10,-10,20,20),fill.lighter(108),fill))
        p.drawEllipse(QRectF(-10,-10,20,20))
        if self.hasFocus() and self.window().property("keyFocus"):
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.setPen(QPen(QColor("#287FFE"),2))
            p.drawEllipse(QRectF(-14,-14,28,28))
        p.setPen(QPen(QColor(23,27,35,210 if mouse_hover(self) or self.isDown() else 146),1.9,
                      Qt.PenStyle.SolidLine,Qt.PenCapStyle.RoundCap))
        if self.kind=="close":
            p.drawLine(-3,-3,3,3)
            p.drawLine(-3,3,3,-3)
        elif self.kind=="min":
            p.drawLine(-4,0,4,0)
        else:
            p.drawLine(-4,1,-4,4)
            p.drawLine(-4,4,-1,4)
            p.drawLine(4,-1,4,-4)
            p.drawLine(4,-4,1,-4)
        p.end()


def header(title, actions, close, back=None):
    line=styled(QWidget(),"header")
    line.setFixedHeight(60)
    row=layout_of(line,True,6,(22,5,22,5))
    if close:
        row.addWidget(WindowControl("닫기","#FF605B",close,"close"))
        # Only top-level application windows can be left on the Dock. A sheet
        # keeps a single close action and never hides an unresolved permission.
        if title in ("설정","비서 수첩","모모와 대화"):
            def minimise():
                app=line.window()
                if hasattr(app,"minimise_page"):app.minimise_page()
                else:close()
            def zoom():
                app=line.window()
                if hasattr(app,"zoom_page"):app.zoom_page()
            row.addWidget(WindowControl("최소화","#FFBE3C",minimise,"min"))
            row.addWidget(WindowControl("확대 및 복원","#34C759",zoom,"zoom"))
            row.addSpacing(10)
    if back:
        row.addWidget(symbol("뒤로","caret-left",back))
    heading=label(title,"title")
    heading.setSizePolicy(EXPAND,PREFERRED)
    row.addWidget(heading,1)
    for action in actions or []:
        row.addWidget(action)
    line.heading=heading
    return line


class Rail(QWidget):
    def __init__(self, entries, callback):
        super().__init__()
        styled(self, "rail")
        self.setFixedWidth(184)
        layout = layout_of(self, False, 2 if len(entries)>=8 else 5, (10,7,10,7))
        self.buttons = {}
        for key, text, glyph_name in entries:
            b = button(text, lambda k=key:callback(k), "rail", glyph_name,
                       height=46 if len(entries)>=8 else 50)
            b.setSizePolicy(EXPAND, FIXED)
            self.buttons[key] = b
            layout.addWidget(b)
        layout.addStretch(1)

    def select(self, key):
        for k, b in self.buttons.items():
            set_active(b, k==key)


def rail(entries, callback):
    return Rail(entries, callback)


def line():
    frame = QFrame()
    frame.setFixedHeight(1)
    frame.setStyleSheet("background:rgba(66,81,111,30); border:none;")
    return frame


def clear(layout):
    while layout.count():
        item = layout.takeAt(0)
        w = item.widget()
        if w is not None:
            w.hide()
            w.deleteLater()
        elif item.layout() is not None:
            clear(item.layout())


class Sheet(QWidget):
    """A child overlay within the one application surface, never a desktop dialog."""
    def __init__(self, ui, title, body=None, *, width=600, height=300, locked=False):
        super().__init__(ui)
        self.ui = ui
        self.locked = locked
        self.card = styled(QWidget(self), "pane")
        self.card.setFixedSize(width, height)
        shell = layout_of(self.card, False, 8, (20,14,20,16))
        self.heading = label(title, "heading")
        mast = hbox((self.heading, 1))
        if not locked:
            mast.layout().addWidget(symbol("닫기", "x", self.dismiss))
        mast.setFixedHeight(46)
        shell.addWidget(mast)
        self.content = body if body is not None else QWidget()
        self.view = scroll(self.content)
        shell.addWidget(self.view, 1)
        self.foot = hbox(None)
        self.foot.setFixedHeight(50)
        self.foot.hide()
        shell.addWidget(self.foot)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)

    def actions(self, *buttons):
        self.foot.show()
        for b in buttons:
            self.foot.layout().addWidget(b)
        return self

    def present(self):
        self.ui.push_overlay(self, on_back=(lambda:None) if self.locked else self.dismiss)
        return self

    def dismiss(self):
        self.ui.pop_overlay(self)

    def resizeEvent(self, event):
        self.card.move((self.width()-self.card.width())//2,(self.height()-self.card.height())//2)

    def paintEvent(self, event):
        p=QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.fillRect(self.rect(), QColor(17,27,53,115 if solid(self) else 92))
        soft_edge(p,QRectF(self.card.geometry()),19,1.6)
        p.end()
