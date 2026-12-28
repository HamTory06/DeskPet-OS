"""Private, touch-first notebook editor. Only Save sends a proposed mutation."""
from __future__ import annotations

from datetime import date, timedelta

from PySide6.QtCore import QRect, Qt
from PySide6.QtGui import QColor, QPainter, QTextOption
from PySide6.QtWidgets import (QGridLayout, QPlainTextEdit, QPushButton, QScroller,
                               QStackedWidget, QWidget)

from .native_book_pickers import (ACCENTS, Calendar, ChoiceButton, Duration, KINDS, Options, REMINDERS,
                                  REPEATS, Time, badge, date_label, duration_label, lead_label,
                                  maximum_lead, now_kst, surface)
from .native_keys import TextField
from .native_material import mouse_hover
from .native_style import (EXPAND, FIXED, HINT, LEFT, LINE, PANE, WHITE, Sheet,
                           button, font, glyph, hbox, header, label, layout_of, set_active, styled)


def reference(item):
    return {"id": item["id"], "rev": item["rev"]}


class SlotButton(QPushButton):
    """A single hit target containing a label, its current value and a disclosure arrow."""
    def __init__(self, name, icon, on_click):
        super().__init__()
        self.name, self.icon_name = name, icon
        self.setObjectName("book_" + name)
        self.setSizePolicy(EXPAND, EXPAND)
        self.setMinimumSize(48, 74)
        self.setMaximumHeight(116)
        self.clicked.connect(lambda: on_click())
        self.caption = self.value = ""

    def describe(self, caption, value):
        self.caption, self.value = str(caption), str(value)
        self.setAccessibleName(self.caption + " " + self.value)
        self.update()

    def paintEvent(self, event):
        painter = QPainter(self)
        surface(painter, self.rect(), focus=self.hasFocus() and self.window().property("keyFocus"),
                down=self.isDown(), hover=mouse_hover(self), radius=15)
        mid = self.height() // 2
        painter.drawPixmap(17, mid-20, badge(self.icon_name, 40))
        painter.drawPixmap(self.width()-32, mid-10, glyph("caret-right", 20, HINT))
        for text, size, bold, color, offset, height in (
            (self.caption, 16, False, HINT, -30, 26), (self.value, 20, True, WHITE, -3, 34),
        ):
            painter.setFont(font(size, bold))
            painter.setPen(QColor(color))
            box = QRect(72, mid+offset, self.width()-110, height)
            text = painter.fontMetrics().elidedText(text, Qt.TextElideMode.ElideRight, box.width())
            painter.drawText(box, LEFT, text)
        painter.end()


def preview_text():
    preview = QPlainTextEdit()
    preview.setReadOnly(True)
    preview.setContextMenuPolicy(Qt.ContextMenuPolicy.NoContextMenu)
    preview.setFont(font(19))
    preview.setAccessibleName("내용 전체")
    preview.setWordWrapMode(QTextOption.WrapMode.WrapAtWordBoundaryOrAnywhere)
    preview.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
    preview.setMinimumHeight(0)
    preview.setPlaceholderText("입력한 내용을 여기에서 확인할 수 있어요.")
    QScroller.grabGesture(preview.viewport(), QScroller.ScrollerGestureType.TouchGesture)
    return preview


class BookEditor(QWidget):
    def __init__(self, book, item=None):
        super().__init__(book.ui)
        self.book, self.ui, self.item = book, book.ui, item
        self.closed = self.sending = False
        self.active_selector = None
        self.kind = item["kind"] if item else (
            book.filter if book.filter in KINDS else "alarm" if book.filter == "remind" else "event")
        self.defaults()
        if item:
            # Editing a series must preserve its original weekday or month-end anchor.
            at = item.get("starts_at") or item.get("at", "")
            self.day, _, self.clock = at.partition("T")
            self.clock = self.clock[:5]
            self.lead, self.repeat = item["lead"], item["repeat"]
        styled(self, "page")
        shell = layout_of(self, spacing=0)
        self.delete_button = button("삭제", self.remove, "warn", "trash", 102, parent=self)
        actions = [self.delete_button] if item else []
        self.delete_button.setVisible(False)
        self.top = header(KINDS[self.kind][0] + " 수정" if item else "새 항목", actions, self.dismiss)
        shell.addWidget(self.top)
        if item:
            self.delete_button.show()
        main = QWidget()
        shell.addWidget(main, 1)
        box = layout_of(main, spacing=12, margins=(20, 16, 20, 16))
        self.kind_button = ChoiceButton("", "", self.choose_kind, compact=True)
        self.kind_button.setFixedWidth(178)
        self.kind_button.setObjectName("book_kind")
        self.kind_button.setEnabled(not item)
        self.title_field = TextField(self.ui, "수첩 내용", item["title"] if item else "", limit=240)
        self.title_field.setObjectName("book_title")
        self.title_field.changed.connect(self._title_changed)
        self.view_button = button("", self.full_title, "ghost", "eye", 48)
        self.view_button.setAccessibleName("내용 전체 보기")
        self.title_row = hbox(self.kind_button, (self.title_field, 1), self.view_button)
        self.title_row.setFixedHeight(50)
        box.addWidget(self.title_row)
        self.pages = QStackedWidget()
        box.addWidget(self.pages, 1)
        self.calendar_page = QWidget()
        self.pages.addWidget(self.calendar_page)
        grid = QGridLayout(self.calendar_page)
        grid.setContentsMargins(0, 0, 0, 0)
        grid.setSpacing(12)
        self.day_button = SlotButton("date", "calendar-blank", self.choose_day)
        self.time_button = SlotButton("time", "clock", self.choose_time)
        self.repeat_button = SlotButton("repeat", "repeat", self.choose_repeat)
        self.lead_button = SlotButton("lead", "bell", self.choose_lead)
        grid.addWidget(self.day_button, 0, 0)
        grid.addWidget(self.time_button, 0, 1)
        grid.addWidget(self.repeat_button, 1, 0)
        grid.addWidget(self.lead_button, 1, 1)
        self.reminder_note = label("", "hint", wrap=True)
        grid.addWidget(self.reminder_note, 1, 1)
        grid.setColumnStretch(0, 1)
        grid.setColumnStretch(1, 1)
        self.note_page = preview_text()
        self.pages.addWidget(self.note_page)
        self.timer_page = QWidget()
        self.pages.addWidget(self.timer_page)
        timer_box = layout_of(self.timer_page, spacing=12)
        timer_box.addStretch()
        self.duration_button = SlotButton("duration", "timer", self.choose_duration)
        self.duration_button.setFixedHeight(102)
        timer_box.addWidget(self.duration_button)
        self.presets = {}
        for m in (1, 3, 5, 10, 25, 30):
            b = button(str(m)+"분", lambda n=m: self.set_seconds(n*60), height=51)
            b.setSizePolicy(EXPAND, FIXED)
            self.presets[m*60] = b
        timer_box.addWidget(hbox(*self.presets.values()))
        timer_box.addStretch()
        self.hint = label("", "hint", wrap=True)
        self.hint.setFixedHeight(54)
        self.save_button = button("수정 저장" if item else "저장", self.save, "primary", "check", 158, 56)
        self.save_button.setObjectName("book_save")
        self.footer = hbox((self.hint, 1), self.save_button, spacing=12)
        self.footer.setFixedHeight(56)
        box.addWidget(self.footer)
        self._title_changed(self.title_field.text())
        self.refresh()

    def present(self):
        self.ui.push_overlay(self, on_back=self.dismiss)
        return self

    def dismiss(self):
        if self.closed:
            return
        self.closed = True
        if self.title_field.keyboard:
            self.title_field.keyboard.cancel()
        if self.active_selector and not self.active_selector.closed:
            self.active_selector.dismiss()
        if self.book.editing is self:
            self.book.editing = None
        self.ui.pop_overlay(self)

    def defaults(self):
        stamp = now_kst()
        self.day = "" if self.kind == "task" and self.book.filter != "today" else stamp.date().isoformat()
        self.clock, self.lead, self.repeat, self.seconds = "", -1, "none", 300
        if self.kind in ("alarm", "briefing"):
            self.day = (stamp.date() + timedelta(days=int(stamp.hour >= 8))).isoformat()
            self.clock, self.lead = "08:00", 0
            if self.kind == "briefing":
                self.repeat = "daily"

    def _title_changed(self, value):
        self.note_page.setPlainText(value)
        self.view_button.setEnabled(bool(value))

    def full_title(self):
        if self.title_field.text():
            view = preview_text()
            view.setFixedHeight(216)
            view.setPlainText(self.title_field.text())
            sheet = Sheet(self.ui, "내용 전체", view, width=730, height=382)
            sheet.actions(button("확인", sheet.dismiss, "primary", width=122)).present()

    def refresh(self):
        name, graphic = KINDS[self.kind]
        self.kind_button.setText(name)
        self.kind_button.setGlyph(graphic)
        self.kind_button.setAccessibleName("항목 종류 " + name)
        self.title_field.input.setPlaceholderText({
            "note": "메모 내용", "memory": "모모가 기억할 내용", "briefing": "아침 브리핑",
            "timer": "타이머 이름 (선택)", "alarm": "알람 이름",
        }.get(self.kind, "제목"))
        plain = self.kind in ("note", "memory")
        self.view_button.setVisible(not plain)
        if plain:
            self.pages.setCurrentWidget(self.note_page)
            self.note_page.setStyleSheet(
                "QPlainTextEdit {"
                f" background:{PANE}; color:{WHITE}; border:1px solid {LINE};"
                f" border-top:4px solid {ACCENTS[graphic]};"
                " border-radius:14px; padding:14px 16px; }"
            )
            hint = ("이 기기에 보관해요. 외부로 공유하기 전에 내용을 확인할 수 있어요." if self.kind == "memory"
                    else "비밀번호나 API 키는 메모하지 마세요.")
        elif self.kind == "timer" and not self.item:
            self.pages.setCurrentWidget(self.timer_page)
            self.duration_button.describe("타이머 길이", duration_label(self.seconds))
            for seconds, control in self.presets.items():
                set_active(control, seconds == self.seconds)
            hint = "저장하는 순간부터 시간이 흘러요."
        else:
            self.pages.setCurrentWidget(self.calendar_page)
            reminder = self.kind in REMINDERS
            self.day_button.describe("시작 날짜" if self.repeat != "none" else "날짜",
                                     date_label(self.day, year=True))
            self.time_button.describe("시각 · 24시간제", self.clock or ("종일" if self.day else "지정 안 함"))
            self.repeat_button.setVisible(self.kind != "timer")
            self.lead_button.setVisible(not reminder)
            self.reminder_note.setVisible(reminder)
            self.reminder_note.setText({
                "briefing": "지정한 시각에 오늘 일정과 남은 할 일을 알려드려요.",
                "alarm": "선택한 시각에 알람이 울려요.",
                "timer": "종료 날짜와 시각을 바꿀 수 있어요.",
            }.get(self.kind, ""))
            self.repeat_button.describe("반복", REPEATS[self.repeat])
            self.lead_button.icon_name = "bell-slash" if self.lead < 0 else "bell"
            self.lead_button.describe("미리 알림", lead_label(self.lead))
            hint = ("한국 시각 기준 · 변경은 반복 일정 전체에 적용돼요." if self.repeat != "none" else
                    "한국 시각 기준" if reminder else "시각을 선택하면 미리 알림을 설정할 수 있어요.")
            if self.item and self.item["done"]:
                hint = "완료한 항목이에요. 수정한 뒤 다시 열어야 알림이 적용돼요."
        self.hint.setText(hint)

    def _open(self, selector):
        self.active_selector = selector.present()

    def choose_kind(self):
        if not self.item:
            self._open(Options(self.ui, "항목 종류", [(k, *v) for k, v in KINDS.items()], self.kind,
                               self.set_kind, "수첩에 어떤 내용을 남길까요?"))

    def set_kind(self, kind):
        if kind != self.kind and not self.item:
            self.kind = kind
            self.defaults()
            self.refresh()

    def choose_day(self):
        self._open(Calendar(self.ui, self.day, self.kind == "task", self.set_day))

    def set_day(self, value):
        self.day = value
        if not value:
            self.clock, self.lead, self.repeat = "", -1, "none"
        self.refresh()

    def choose_time(self):
        self._open(Time(self.ui, self.clock, self.kind not in REMINDERS, self.set_time))

    def set_time(self, value):
        if value:
            if not self.day:
                self.day = now_kst().date().isoformat()
            if not self.clock:
                self.lead = 0
        else:
            self.lead = -1
        self.clock = value
        self.refresh()

    def choose_repeat(self):
        self._open(Options(self.ui, "반복 주기", [(k, v, "repeat" if k != "none" else "minus")
                                                 for k, v in REPEATS.items()],
                           self.repeat, self.set_repeat,
                           "매월 반복은 해당 날짜가 없으면 그달의 마지막 날에 알려드려요."))

    def set_repeat(self, value):
        self.repeat = value
        if value != "none" and not self.day:
            self.day = now_kst().date().isoformat()
        self.refresh()
        if self.lead > maximum_lead(value):
            self.ui.toast("반복 주기보다 짧은 미리 알림을 선택해 주세요.", bad=True)

    def choose_lead(self):
        if not self.clock:
            self.ui.toast("먼저 날짜와 시각을 선택해 주세요.", bad=True)
            return
        choices = [(v, lead_label(v), "bell-slash" if v < 0 else "")
                   for v in (-1, 0, 5, 10, 15, 30, 60, 120, 1440) if v <= maximum_lead(self.repeat)]
        choices.append(("custom", "직접 설정", "clock"))
        self._open(Options(self.ui, "미리 알림", choices, self.lead, self.set_lead))

    def set_lead(self, value):
        if value == "custom":
            self._open(Duration(self.ui, (self.lead if self.lead > 0 else 30)*60,
                                lambda total: self.set_lead(total//60),
                                advance=True, maximum=maximum_lead(self.repeat)*60))
        else:
            self.lead = value
            self.refresh()

    def choose_duration(self):
        self._open(Duration(self.ui, self.seconds, self.set_seconds))

    def set_seconds(self, value):
        self.seconds = value
        self.refresh()

    def _busy(self, state):
        self.sending = state
        self.save_button.setEnabled(not state)
        self.delete_button.setEnabled(not state)

    def _failed(self, reason):
        if not self.closed:
            self._busy(False)
            self.ui.toast(str(reason), bad=True)

    def save(self):
        if self.sending or self.closed:
            return
        title = self.title_field.text().strip() or {"timer": "타이머", "briefing": "아침 브리핑"}.get(self.kind)
        if not title:
            self.ui.toast("내용을 입력해 주세요.", bad=True)
            return
        if self.kind == "timer" and not self.item:
            name = "timer"
            args = {"title": title, "seconds": self.seconds}
        else:
            plain = self.kind in ("note", "memory")
            if not plain:
                if self.lead > maximum_lead(self.repeat):
                    self.ui.toast("반복 주기보다 짧은 미리 알림을 선택해 주세요.", bad=True)
                    return
                if self.repeat == "weekdays" and self.day and date.fromisoformat(self.day).weekday() >= 5:
                    self.ui.toast("평일 반복의 시작일은 월요일부터 금요일까지예요.", bad=True)
                    return
            at = "" if plain else self.day + ("T" + self.clock if self.clock else "")
            args = {"kind": self.kind, "title": title, "at": at, "lead": -1 if plain else self.lead,
                    "repeat": "none" if plain else self.repeat}
            name = "desk_edit" if self.item else "desk_add"
            if self.item:
                args.update(reference(self.item))
        self._busy(True)
        self.ui.call("planner", {"name": name, "arguments": args}, done=self._saved, failed=self._failed)

    def _saved(self, result):
        if self.closed:
            return
        self._busy(False)
        if result.get("pending"):
            return
        if not result.get("ok") or not result.get("item"):
            self._failed("수첩에 저장된 항목을 확인할 수 없어요.")
            return
        self.dismiss()
        self.book.saved(result["item"])
        self.ui.toast("수정했어요." if self.item else "저장했어요.")

    def remove(self):
        if self.sending or self.closed or not self.item:
            return
        self._busy(True)
        # The shared confirmation layer owns this operation. An initial pending
        # response does not imply deletion or justify closing the editor.
        def accepted(result):
            if not self.closed:
                self._busy(False)

        self.ui.call("planner", {"name": "desk_action",
                                 "arguments": {**reference(self.item), "action": "delete"}},
                     done=accepted, failed=self._failed)
