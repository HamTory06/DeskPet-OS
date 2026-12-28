"""Touch-sized calendar and duration selectors for Momo's 800 × 480 display."""
from __future__ import annotations

from datetime import date, datetime, timedelta
from functools import lru_cache

from PySide6.QtCore import QRect, QRectF, Qt
from PySide6.QtGui import QColor, QPainter, QPen, QPixmap
from PySide6.QtWidgets import QGridLayout, QPushButton, QWidget

from .native_material import gradient, mouse_hover
from .native_style import (BRIGHT, CENTER, CORAL, DARK, EXPAND, FIXED, HINT, ICON_TINT,
                           LEFT, LINE, MINT, PANE, WHITE, button, font, glyph, hbox, header,
                           label, layout_of, set_active, styled)
from .planner import KST, MAX_LEAD, MAX_SECONDS


KINDS = {
    "event": ("일정", "calendar-blank"), "task": ("할 일", "check-square"),
    "note": ("메모", "note"), "memory": ("기억", "bookmark"), "alarm": ("알람", "alarm"),
    "timer": ("타이머", "timer"), "briefing": ("아침 브리핑", "sun-horizon"),
}
REMINDERS = ("timer", "alarm", "briefing")
REPEATS = {"none": "반복 안 함", "daily": "매일", "weekdays": "평일마다",
           "weekly": "매주", "monthly": "매월"}
WEEK = "월화수목금토일"


def now_kst():
    return datetime.now(KST)


def date_label(value, *, year=False):
    if not value:
        return "기한 없음"
    day = date.fromisoformat(value)
    prefix = f"{day.year}년 " if year or day.year != now_kst().year else ""
    return f"{prefix}{day.month}월 {day.day}일 ({WEEK[day.weekday()]})"


def duration_label(seconds):
    parts = []
    for size, name in ((86400, "일"), (3600, "시간"), (60, "분"), (1, "초")):
        count, seconds = divmod(seconds, size)
        if count:
            parts.append(f"{count}{name}")
    return " ".join(parts) or "0초"


def lead_label(minutes):
    return ("알림 없음" if minutes < 0 else
            "정각" if minutes == 0 else duration_label(minutes*60) + " 전")


def maximum_lead(repeat):
    return {"daily": 1439, "weekdays": 1439, "weekly": 10079}.get(repeat, MAX_LEAD)


# One colour and one symbol identify each category across all notebook views.
ACCENTS = {
    "alarm": "#D55528", "timer": "#DB7617",
    "sun-horizon": "#CB7A06", "bell-slash": "#778195", "repeat": "#6358C4",
    "clock": "#1271D9", "minus": "#69768D", **ICON_TINT,
}


@lru_cache(maxsize=72)
def badge(name, size=34):
    result = QPixmap(size, size)
    result.fill(Qt.GlobalColor.transparent)
    p = QPainter(result)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    color = QColor(ACCENTS.get(name, MINT))
    p.setBrush(gradient(QRectF(0, 0, size, size), color.lighter(118), color))
    p.setPen(Qt.PenStyle.NoPen)
    p.drawRoundedRect(QRectF(0, 0, size, size), size*.26, size*.26)
    pad = max(3, round(size*.16))
    p.drawPixmap(pad, pad, glyph(name, size-2*pad, DARK))
    p.end()
    return result


def surface(p, rect, *, focus=False, down=False, hover=False, selected=False, radius=13):
    """A quiet inset border and a single-pixel shadow, without offscreen effects."""
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    r = QRectF(rect).adjusted(1, 1, -1, -2)
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(QColor(28, 47, 72, 18))
    p.drawRoundedRect(r.translated(0, 1.5), radius, radius)
    p.setPen(QPen(QColor(MINT if focus or selected else LINE), 2 if focus else 1))
    p.setBrush(QColor("#D9E9FF" if down else "#EAF3FF" if selected else "#F0F6FF" if hover else PANE))
    p.drawRoundedRect(r, radius, radius)


class Group(QWidget):
    def paintEvent(self, event):
        p = QPainter(self)
        surface(p, self.rect(), radius=16)
        p.end()


class ChoiceButton(QPushButton):
    def __init__(self, text, name, action, *, compact=False):
        super().__init__(text)
        self.name, self.compact = name, compact
        self.setFont(font(17 if compact else 18, True))
        self.setAccessibleName(text)
        self.setMinimumSize(44, 44)
        self.setSizePolicy(EXPAND, EXPAND)
        self.clicked.connect(lambda: action())

    def setGlyph(self, name):
        self.name = name
        self.update()

    def paintEvent(self, event):
        p = QPainter(self)
        selected = self.property("active")
        surface(p, self.rect(), focus=self.hasFocus() and self.window().property("keyFocus"),
                selected=selected, down=self.isDown(), hover=self.isEnabled() and mouse_hover(self))
        mid = self.height()//2
        start = 12 if self.compact else 18
        if self.name:
            icon_size = 28 if self.compact else 34
            p.drawPixmap(start, mid-icon_size//2, badge(self.name, icon_size))
            start += icon_size+10
        end = self.width()-12
        if selected or (self.compact and self.isEnabled()):
            size = 22 if selected else 18
            end -= size
            p.drawPixmap(end, mid-size//2, glyph("check" if selected else "caret-down", size,
                                                MINT if selected else HINT))
            end -= 5
        p.setFont(self.font())
        p.setPen(QColor(BRIGHT if selected else WHITE))
        rect = QRect(start, 0, max(1, end-start), self.height())
        p.drawText(rect, LEFT, p.fontMetrics().elidedText(self.text(), Qt.TextElideMode.ElideRight, rect.width()))
        p.end()


class CalendarDay(QPushButton):
    """The entire cell responds to touch, not only the highlighted date."""
    def __init__(self, choose, column):
        super().__init__()
        self.column = column
        self.setMinimumSize(44, 44)
        self.setSizePolicy(EXPAND, EXPAND)
        self.clicked.connect(lambda: choose(self.property("day")))

    def paintEvent(self, event):
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        selected, today = self.property("active"), self.property("today")
        rect = self.rect()
        if self.property("otherMonth"):
            color = "#687587"
        else:
            color = {0: CORAL, 6: BRIGHT}.get(self.column, WHITE)
        if not self.isEnabled():
            color = "#B9C0CA"
        focus = self.hasFocus() and self.window().property("keyFocus")
        circle = QRectF((rect.width()-42)/2, (rect.height()-42)/2, 42, 42)
        if selected or self.isDown():
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(BRIGHT if self.isDown() else MINT))
            p.drawEllipse(circle)
            color = DARK
        elif today:
            p.setPen(QPen(QColor(CORAL), 2))
            p.setBrush(QColor("#FFF1F1"))
            p.drawEllipse(circle)
            color = CORAL
        elif self.isEnabled() and mouse_hover(self):
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor("#E5EFFF"))
            p.drawEllipse(circle)
        if focus:
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.setPen(QPen(QColor(MINT), 2))
            p.drawRoundedRect(QRectF(rect).adjusted(2, 2, -2, -2), 10, 10)
        p.setPen(QColor(color))
        p.setFont(font(20, bool(selected or today)))
        p.drawText(rect, CENTER, self.text())
        p.end()


class Selector(QWidget):
    def __init__(self, ui, title, apply, actions=None):
        super().__init__(ui)
        self.ui, self.apply = ui, apply
        self.closed = False
        styled(self, "page")
        shell = layout_of(self, spacing=0)
        self.top = header(title, actions, self.dismiss)
        shell.addWidget(self.top)
        self.body = QWidget()
        shell.addWidget(self.body, 1)

    def present(self):
        self.ui.push_overlay(self, on_back=self.dismiss)
        return self

    def dismiss(self):
        if not self.closed:
            self.closed = True
            self.ui.pop_overlay(self)

    def choose(self, result):
        if not self.closed:
            self.dismiss()
            self.apply(result)


class Options(Selector):
    """Common values and an optional custom choice fit on a single page."""
    def __init__(self, ui, title, options, current, apply, note=""):
        super().__init__(ui, title, apply)
        box = layout_of(self.body, spacing=12, margins=(20, 16, 20, 18))
        if note:
            info = label(note, "hint", wrap=True)
            info.setFixedHeight(42)
            box.addWidget(info)
        grid = QGridLayout()
        grid.setSpacing(10)
        box.addLayout(grid, 1)
        cols = 2 if len(options) > 5 else 1
        self.options = {}
        for index, (key, text, glyph) in enumerate(options):
            pick = ChoiceButton(text, glyph, lambda k=key: self.choose(k))
            pick.setObjectName("choose_" + str(key))
            pick.setAccessibleName(text)
            set_active(pick, key == current)
            self.options[key] = pick
            grid.addWidget(pick, index // cols, index % cols)
        for i in range(cols):
            grid.setColumnStretch(i, 1)


class Calendar(Selector):
    def __init__(self, ui, value, allow_empty, apply):
        self.today = now_kst().date()
        self.selected = date.fromisoformat(value) if value else None
        self.month = (self.selected or self.today).replace(day=1)
        self.nav = {}
        for delta, title, icon in ((-12, "작년", "caret-double-left"), (-1, "지난달", "caret-left"),
                                   (1, "다음 달", "caret-right"), (12, "내년", "caret-double-right")):
            nav = button("", lambda d=delta: self.step(d), variant="quiet", icon=icon, width=60)
            nav.setAccessibleName(title)
            nav.setAutoRepeat(True)
            nav.setAutoRepeatDelay(500)
            nav.setAutoRepeatInterval(150)
            self.nav[delta] = nav
        super().__init__(ui, "날짜 선택", apply, list(self.nav.values()))
        box = layout_of(self.body, True, spacing=16, margins=(18, 16, 18, 16))
        side = QWidget()
        side.setFixedWidth(188)
        controls = layout_of(side, spacing=10)
        summary = Group()
        summary.setAccessibleName("선택한 날짜")
        stack = layout_of(summary, margins=(10, 9, 10, 9), spacing=0)
        stack.addStretch()
        if self.selected:
            heading = label(f"{self.selected.year}년 {self.selected.month}월", "strong")
            number = label(str(self.selected.day), "title")
            number.setFont(font(68))
            number.setFixedHeight(96)
            weekday = label(WEEK[self.selected.weekday()]+"요일", "strong")
            weekday.setStyleSheet(f"color:{CORAL if self.selected.weekday()==6 else HINT};")
            labels = (heading, number, weekday)
        else:
            labels = (label("기한 없음", "heading"),)
        for item in labels:
            item.setAlignment(CENTER)
            stack.addWidget(item)
        stack.addStretch()
        controls.addWidget(summary, 1)
        for offset, name in ((0, "오늘"), (1, "내일")):
            key = button(name, lambda d=offset: self.choose((self.today+timedelta(days=d)).isoformat()),
                         variant="quiet", height=50)
            key.setSizePolicy(EXPAND, FIXED)
            controls.addWidget(key)
        if allow_empty:
            clear = button("기한 없음", lambda: self.choose(""), variant="ghost", icon="minus")
            controls.addWidget(clear)
        box.addWidget(side)
        panel = Group()
        box.addWidget(panel, 1)
        grid = QGridLayout(panel)
        grid.setContentsMargins(10, 10, 10, 10)
        grid.setSpacing(0)
        for number, day in enumerate("일월화수목금토"):
            name = label(day, "hint")
            name.setAlignment(CENTER)
            name.setFixedHeight(36)
            if number in (0, 6):
                name.setStyleSheet("color:" + (CORAL if number == 0 else BRIGHT) + ";")
            grid.addWidget(name, 0, number)
            grid.setColumnStretch(number, 1)
        self.days = []
        for index in range(42):
            key = CalendarDay(self.choose, index % 7)
            self.days.append(key)
            grid.addWidget(key, 1 + index // 7, index % 7)
        self.draw_month()

    def step(self, delta):
        year, m = divmod(self.month.year * 12 + self.month.month - 1 + delta, 12)
        if 1900 <= year <= 2200:
            self.month = date(year, m+1, 1)
            self.draw_month()

    def draw_month(self):
        self.top.heading.setText(f"{self.month.year}년 {self.month.month}월")
        for delta, control in self.nav.items():
            year = (self.month.year * 12 + self.month.month - 1 + delta) // 12
            control.setEnabled(1900 <= year <= 2200)
        start = self.month - timedelta(days=(self.month.weekday()+1) % 7)
        for index, key in enumerate(self.days):
            day = start + timedelta(days=index)
            key.setProperty("day", day.isoformat())
            key.setAccessibleName(day.isoformat())
            key.setText(str(day.day))
            key.setProperty("today", day == self.today)
            key.setProperty("otherMonth", day.month != self.month.month)
            key.setEnabled(1900 <= day.year <= 2200)
            set_active(key, day == self.selected)


class Dial(Group):
    def __init__(self, title, number, maximum, width=142):
        super().__init__()
        self.setFixedSize(width, 208)
        self.maximum = maximum
        box = layout_of(self, spacing=2, margins=(7, 6, 7, 6))
        self.increment = self.control(title + " 증가", 1, "caret-up")
        self.decrement = self.control(title + " 감소", -1, "caret-down")
        self.value_label = label("", "title")
        self.value_label.setFont(font(45, True))
        self.value_label.setAlignment(CENTER)
        self.value_label.setAccessibleName(title)
        unit = label(title, "hint")
        unit.setFixedHeight(26)
        unit.setAlignment(CENTER)
        box.addWidget(self.increment)
        box.addWidget(self.value_label, 1)
        box.addWidget(unit)
        box.addWidget(self.decrement)
        self.set_number(number)

    def control(self, title, amount, icon):
        key = button("", lambda: self.set_number(self.value+amount), "quiet", icon=icon, height=48)
        key.setAutoRepeat(True)
        key.setAutoRepeatDelay(410)
        key.setAutoRepeatInterval(82)
        key.setAccessibleName(title)
        key.setSizePolicy(EXPAND, FIXED)
        return key

    def set_number(self, number):
        self.value = int(number) % (self.maximum+1)
        self.value_label.setText(f"{self.value:02}")


class Time(Selector):
    def __init__(self, ui, value, allow_empty, apply):
        super().__init__(ui, "시각 선택 · 24시간제", apply)
        h, m = map(int, (value or (now_kst()+timedelta(minutes=5)).strftime("%H:%M")).split(":"))
        self.hour, self.minute = Dial("시", h, 23), Dial("분", m, 59)
        box = layout_of(self.body, spacing=16, margins=(20, 16, 20, 16))
        colon = label(":", "title")
        colon.setFont(font(37, True))
        dials = hbox(self.hour, colon, self.minute, spacing=17)
        quick = QWidget()
        grid = QGridLayout(quick)
        grid.setContentsMargins(0, 0, 0, 0)
        grid.setSpacing(9)
        for i, hour in enumerate((8, 9, 12, 15, 18, 21)):
            preset = button(f"{hour:02}:00", lambda v=hour: self.set_minutes(v*60), height=54)
            preset.setSizePolicy(EXPAND, FIXED)
            grid.addWidget(preset, i // 2, i % 2)
        for i, (direction, text) in enumerate(((-5, "−5분"), (5, "+5분"))):
            key = button(text, lambda d=direction: self.set_minutes(self.total()+d), "quiet", height=54)
            key.setSizePolicy(EXPAND, FIXED)
            grid.addWidget(key, 3, i)
        box.addWidget(hbox(10, dials, 20, (quick, 1), spacing=10), 1)
        self.accept = button("이 시각으로", self.save, "primary", "check", 178, 54)
        left = (button("종일", lambda: self.choose(""), "quiet", "sun-dim", 112, 54)
                if allow_empty else label("한국 표준시", "hint"))
        box.addWidget(hbox(left, None, self.accept))

    def total(self):
        return self.hour.value*60 + self.minute.value

    def set_minutes(self, minutes):
        h, m = divmod(minutes % 1440, 60)
        self.hour.set_number(h)
        self.minute.set_number(m)

    def save(self):
        self.choose(f"{self.hour.value:02}:{self.minute.value:02}")


class Duration(Selector):
    """Countdown seconds or notice minutes. The caller always receives seconds."""
    def __init__(self, ui, seconds, apply, *, advance=False, maximum=MAX_SECONDS):
        super().__init__(ui, "얼마나 미리 알려드릴까요?" if advance else "타이머 길이", apply)
        self.maximum = int(maximum)
        self.minimum = 60 if advance else 1
        box = layout_of(self.body, spacing=12, margins=(20, 16, 20, 16))
        self.dials = {}
        for size, title, limit in ((86400, "일", self.maximum//86400), (3600, "시간", 23),
                                    (60, "분", 59), (1, "초", 59)):
            if limit and size >= self.minimum:
                self.dials[size] = Dial(title, 0, limit, width=154)
        self.set_seconds(seconds)
        box.addWidget(hbox(None, *self.dials.values(), None, spacing=16), 1)
        presets = []
        for minutes in ((5, 10, 15, 30, 45, 90) if advance else (1, 3, 5, 10, 25, 30)):
            if minutes * 60 <= maximum:
                key = button(f"{minutes}분", lambda m=minutes: self.set_seconds(m * 60), "quiet", height=48)
                key.setSizePolicy(EXPAND, FIXED)
                presets.append(key)
        box.addWidget(hbox(*presets))
        self.note = label(f"{duration_label(self.minimum)}부터 {duration_label(maximum)}까지", "hint")
        self.accept = button("시간 선택", self.save, "primary", "check", 164, 54)
        box.addWidget(hbox((self.note, 1), self.accept))

    def set_seconds(self, value):
        value = min(int(value), self.maximum)
        for scale, dial in self.dials.items():
            n, value = divmod(value, scale)
            dial.set_number(n)

    def save(self):
        seconds = sum(scale*dial.value for scale, dial in self.dials.items())
        if not self.minimum <= seconds <= self.maximum:
            self.note.setStyleSheet(f"color:{CORAL};")
            self.note.setText(f"{duration_label(self.minimum)} 이상 {duration_label(self.maximum)} 이하로 선택해 주세요.")
            return
        self.choose(seconds)
