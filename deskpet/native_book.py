"""Momo's native notebook. The list paints only visible rows, including for 5,000 items."""
from __future__ import annotations

import math
import unicodedata
from datetime import date, datetime, timedelta

from PySide6.QtCore import QAbstractListModel, QModelIndex, QRect, QRectF, QSize, Qt, Signal
from PySide6.QtGui import QColor, QPainter, QPen
from PySide6.QtWidgets import (QAbstractItemView, QListView, QScroller, QStackedWidget,
                               QStyle, QStyledItemDelegate, QWidget)

from .native_book_editor import BookEditor, reference
from .native_book_pickers import (ACCENTS, KINDS, REMINDERS, REPEATS, badge, date_label,
                                  lead_label, now_kst)
from .native_keys import TextField
from .native_material import mouse_hover
from .native_style import (AMBER, BRIGHT, CENTER, DARK, EXPAND, FIXED, HINT, LEFT, LINE, MINT, PANE, WHITE, Sheet,
                           button, font, glyph, hbox, header, label, layout_of, mark, rail,
                           set_active, styled, vbox)
from .planner import KST

FILTERS = {
    "today": ("오늘", "sun-dim"), "all": ("전체", "notebook"),
    "event": KINDS["event"], "task": KINDS["task"], "note": KINDS["note"], "memory": KINDS["memory"],
    "remind": ("알림", "bell"), "done": ("완료", "check-circle"),
}
ROW = 81
CHECK = 56


def matches(item, scope, day):
    if scope == "all":
        return True
    if item["done"]:
        return scope == "done"
    if scope == "today":
        when = item["at"][:10]
        return day == when or item["kind"] == "task" and when < day
    if scope == "remind":
        return item["kind"] in REMINDERS
    return item["kind"] == scope


def describe(item):
    stamp = item.get("exact_at") or item["at"]
    parts = [KINDS[item["kind"]][0]]
    if stamp:
        today = now_kst().date()
        day = date.fromisoformat(stamp[:10])
        when = ("오늘" if day == today else "내일" if day == today+timedelta(days=1) else date_label(stamp[:10]))
        parts.append(when + (" " + stamp[11:] if len(stamp) > 10 else " · 종일"))
    elif item["kind"] == "task":
        parts.append("기한 없음")
    if item["repeat"] != "none":
        parts.append(REPEATS[item["repeat"]])
    if item["lead"] >= 0 and item["kind"] not in REMINDERS:
        parts.append(lead_label(item["lead"]) + " 알림")
    if item["done"]:
        parts.append("완료")
    return " · ".join(parts)


def _countdown(item):
    stamp = datetime.fromisoformat(item.get("exact_at") or item["at"]).replace(tzinfo=KST)
    left = math.ceil((stamp - now_kst()).total_seconds())
    if left <= 0:
        return "확인 대기"
    days, left = divmod(left, 86400)
    hours, left = divmod(left, 3600)
    minutes, seconds = divmod(left, 60)
    return (f"{days}일 " if days else "") + f"{hours:02}:{minutes:02}:{seconds:02}"


def _fold(text):
    return " ".join(unicodedata.normalize("NFKC", text).casefold().split())


class BookModel(QAbstractListModel):
    def __init__(self, parent):
        super().__init__(parent)
        self.rows = []
        self.pending = set()
        self.has_timers = False

    def replace(self, rows):
        self.beginResetModel()
        self.rows = rows
        self.has_timers = any(r["kind"] == "timer" and not r["done"] for r in rows)
        self.endResetModel()

    def rowCount(self, parent=QModelIndex()):
        return 0 if parent.isValid() else len(self.rows)

    def data(self, index, role=Qt.ItemDataRole.DisplayRole):
        if not index.isValid() or not 0 <= index.row() < len(self.rows):
            return None
        item = self.rows[index.row()]
        if role == Qt.ItemDataRole.DisplayRole:
            return item["title"]
        if role == Qt.ItemDataRole.AccessibleTextRole:
            return item["title"] + " · " + describe(item)
        if role == Qt.ItemDataRole.UserRole:
            return item
        return None


class BookRow(QStyledItemDelegate):
    def sizeHint(self, option, index):
        return QSize(100, self.parent().row_height)

    def paint(self, painter, option, index):
        row = index.model().rows[index.row()]
        box = option.rect
        painter.save()
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        view = self.parent()
        focus = view.hasFocus() and view.currentIndex() == index and view.window().property("keyFocus")
        pressed = view.pressed_id == row["id"]
        left, y = box.x(), box.y()+box.height()//2
        hover = option.state & QStyle.StateFlag.State_MouseOver and mouse_hover(view.viewport())
        if pressed or focus or hover:
            painter.setPen(QPen(QColor(MINT), 2) if focus else Qt.PenStyle.NoPen)
            painter.setBrush(QColor("#E4F0FF" if pressed or focus else "#F1F6FF"))
            painter.drawRoundedRect(QRectF(box).adjusted(2, 2, -2, -2), 11, 11)
        name = KINDS[row["kind"]][1]
        done = row["done"]
        ring = QRectF(left+CHECK//2-12, y-12, 24, 24)
        painter.setPen(QPen(QColor(ACCENTS[name] if done else "#95A2B5"), 2))
        painter.setBrush(QColor(ACCENTS[name]) if done else Qt.BrushStyle.NoBrush)
        painter.drawEllipse(ring)
        if done:
            painter.drawPixmap(left+CHECK//2-10, y-10, glyph("check", 20, DARK))
        painter.setOpacity(.65 if done else 1.)
        painter.drawPixmap(left+CHECK+1, y-18, badge(name, 36))
        painter.setOpacity(1.)
        painter.drawPixmap(box.right()-31, y-10, glyph("caret-right", 20, "#798599"))
        start, end = left+CHECK+50, box.right()-42
        if index.row()+1 < index.model().rowCount() and box.bottom()+3 < view.viewport().height():
            painter.setPen(QColor(LINE))
            painter.drawLine(start, box.bottom(), box.right()-13, box.bottom())
        stamp = ""
        if row["id"] in index.model().pending:
            stamp = "확인 대기"
        elif row["kind"] == "timer" and not done:
            stamp = _countdown(row)
        if stamp:
            painter.setFont(font(16, True))
            width = painter.fontMetrics().horizontalAdvance(stamp)+22
            chip = QRect(end-width, y-16, width, 32)
            waiting = stamp == "확인 대기"
            painter.setPen(Qt.PenStyle.NoPen)
            painter.setBrush(QColor("#FFF0D5" if waiting else "#E6F0FF"))
            painter.drawRoundedRect(chip, 12, 12)
            painter.setPen(QColor(AMBER if waiting else BRIGHT))
            painter.drawText(chip, CENTER, stamp)
            end -= width+12
        painter.setFont(font(19, True))
        painter.setPen(QColor(HINT if done else WHITE))
        title = painter.fontMetrics().elidedText(" ".join(row["title"].split()),
                                                Qt.TextElideMode.ElideRight, max(0, end-start))
        painter.drawText(QRect(start, y-29, end-start, 30), LEFT, title)
        painter.setFont(font(15))
        painter.setPen(QColor(HINT))
        meta_box = QRect(start, y+3, end-start, 24)
        short = painter.fontMetrics().elidedText(describe(row), Qt.TextElideMode.ElideRight, meta_box.width())
        painter.drawText(meta_box, LEFT, short)
        painter.restore()


class BookList(QListView):
    """A swipe must not accidentally complete or edit the row under the finger."""
    edit_item = Signal(dict)
    finish_item = Signal(dict)

    def __init__(self):
        super().__init__()
        self.row_height = ROW
        self.setObjectName("bookList")
        self.setAccessibleName("수첩 항목 · 왼쪽은 완료 또는 다시 열기, 오른쪽은 편집")
        self.setStyleSheet("QListView {"
                           f" background:{PANE}; border:1px solid {LINE};"
                           " border-radius:15px; padding:1px; outline:0; }"
                           " QListView QScrollBar:vertical { margin:10px 3px 10px 0; width:10px; }")
        self.setMouseTracking(True)
        self.setSizePolicy(EXPAND, EXPAND)
        self.setMinimumSize(0, 0)
        self.setUniformItemSizes(True)
        self.setSelectionMode(QAbstractItemView.SelectionMode.NoSelection)
        self.setEditTriggers(QAbstractItemView.EditTrigger.NoEditTriggers)
        self.setVerticalScrollMode(QAbstractItemView.ScrollMode.ScrollPerPixel)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self._first = None
        self.pressed_id = None
        self.setItemDelegate(BookRow(self))
        QScroller.grabGesture(self.viewport(), QScroller.ScrollerGestureType.TouchGesture)

    def resizeEvent(self, event):
        super().resizeEvent(event)
        # Both the inset 780×460 window and the 800×480 view start with four
        # whole items. Larger desktop windows can show more at the same density.
        available = self.viewport().height()
        height = max(ROW, available // max(4, available // ROW))
        if self.row_height != height:
            self.row_height = height
            self.scheduleDelayedItemsLayout()

    def item_at(self, point):
        index = self.indexAt(point)
        return self.model().rows[index.row()] if index.isValid() else None

    def mousePressEvent(self, event):
        point = event.position().toPoint()
        row = self.item_at(point)
        if row and event.button() == Qt.MouseButton.LeftButton:
            self._first = (point, row["rev"])
            self.pressed_id = row["id"]
            self.viewport().update()
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event):
        if self._first and (event.position().toPoint() - self._first[0]).manhattanLength() > 12:
            self.cancel_press()
        super().mouseMoveEvent(event)

    def cancel_press(self):
        self._first = self.pressed_id = None
        self.viewport().update()

    def mouseReleaseEvent(self, event):
        point = event.position().toPoint()
        row = self.item_at(point)
        first, ident = self._first, self.pressed_id
        self.cancel_press()
        super().mouseReleaseEvent(event)
        if (row and first and row["id"] == ident and row["rev"] == first[1]
                and (point-first[0]).manhattanLength() <= 12
                and (first[0].x() < CHECK) == (point.x() < CHECK)):
            (self.finish_item if point.x() < CHECK else self.edit_item).emit(row)

    def keyPressEvent(self, event):
        index = self.currentIndex()
        if index.isValid() and event.key() in (Qt.Key.Key_Return, Qt.Key.Key_Enter, Qt.Key.Key_Space):
            signal = self.finish_item if event.key() == Qt.Key.Key_Space else self.edit_item
            signal.emit(self.model().rows[index.row()])
            event.accept()
            return
        super().keyPressEvent(event)


class BookPage(QWidget):
    def __init__(self, ui, parent=None):
        super().__init__(parent)
        self.ui = ui
        self.filter, self.query, self.day = "today", "", ""
        self.editing = self.show_id = None
        self._pending_actions = set()
        self._items = None
        self._searchable = []
        self.available = True
        styled(self, "page")
        box = layout_of(self, spacing=0)
        self.find_button = button("검색", self.toggle_search, "ghost", "magnifying-glass", 116)
        self.find_button.setObjectName("book_find")
        self.add_button = button("등록", self.editor, "primary", "plus", 108)
        self.add_button.setObjectName("book_add")
        self.top = header("비서 수첩", [self.find_button, self.add_button], lambda: self.ui.home(True))
        box.addWidget(self.top)
        self.content = QStackedWidget()
        box.addWidget(self.content, 1)
        self.rail = rail([(key, *pair) for key, pair in FILTERS.items()], self.select)
        for key, control in self.rail.buttons.items():
            control.setObjectName("book_filter_" + key)
        self.rail.select(self.filter)
        pane = QWidget()
        body = layout_of(pane, spacing=8, margins=(18, 6, 18, 10))
        self.heading = label("", "heading")
        self.heading.setFont(font(24, True))
        self.heading.setSizePolicy(EXPAND, FIXED)
        self.search = TextField(self.ui, "수첩 검색", limit=80, placeholder="제목이나 내용 검색")
        self.search.setObjectName("book_query")
        self.search.hide()
        self.search.changed.connect(self._typed)
        self.count = label("", "hint")
        self.count.setAlignment(CENTER)
        self.prev = self._pager("앞 항목", "caret-up", -1)
        self.next = self._pager("뒤 항목", "caret-down", 1)
        self.toolbar = hbox((self.heading, 1), (self.search, 1), self.count, self.prev, self.next)
        self.toolbar.setFixedHeight(48)
        body.addWidget(self.toolbar)
        self.views = QStackedWidget()
        body.addWidget(self.views, 1)
        self.list = BookList()
        self.model = BookModel(self)
        self.list.setModel(self.model)
        self.list.edit_item.connect(self.editor)
        self.list.finish_item.connect(self.finish)
        self.scrollbar = self.list.verticalScrollBar()
        self.scrollbar.rangeChanged.connect(self._range)
        self.scrollbar.valueChanged.connect(self._range)
        self.views.addWidget(self.list)
        self.empty_icon = mark("notebook", 62)
        self.empty_text = label("", "heading")
        self.empty_text.setAlignment(CENTER)
        self.empty_add = button("새 항목 등록", self._empty_action, "quiet", "plus", 186)
        self.empty = vbox(None, hbox(None, self.empty_icon, None), self.empty_text,
                          hbox(None, self.empty_add, None), None, spacing=15)
        self.views.addWidget(self.empty)
        self.main = hbox(self.rail, (pane, 1), spacing=0)
        self.content.addWidget(self.main)
        self.problem_text = label("", "hint", wrap=True)
        self.problem_text.setAlignment(CENTER)
        self.problem_text.setMinimumHeight(60)
        self.problem = vbox(None, hbox(None, mark("warning-circle", 62, AMBER), None),
                            hbox(None, label("수첩을 열 수 없어요", "heading"), None),
                            hbox(48, (self.problem_text, 1), 48),
                            hbox(None, button("기기 상태", lambda: self.ui.settings("health"),
                                              "quiet", "cpu", width=156), None), None, spacing=15)
        self.content.addWidget(self.problem)
        self.update_state(getattr(ui, "state", {}) or {})

    def _pager(self, title, icon, direction):
        b = button("", lambda: self.page(direction), "quiet", icon, 48)
        b.setAccessibleName(title)
        b.setAutoRepeat(True)
        b.setAutoRepeatDelay(520)
        b.setAutoRepeatInterval(155)
        return b

    def _range(self, *_):
        n = self.model.rowCount()
        height = self.list.row_height
        visible = self.list.viewport().height()
        pages = n > max(4, visible // height)
        self.prev.setVisible(pages)
        self.next.setVisible(pages)
        offset = self.scrollbar.value()
        self.prev.setEnabled(offset > 0)
        self.next.setEnabled(offset < self.scrollbar.maximum())
        if pages:
            first = min(n, 1 + offset // height)
            last = min(n, max(first, (offset+visible+height//2) // height))
            self.count.setText(f"{first:,}–{last:,} / {n:,}")
        else:
            self.count.setText(f"{n}건")

    def page(self, direction):
        height = self.list.row_height
        step = max(height, self.list.viewport().height() // height * height)
        self.scrollbar.setValue(self.scrollbar.value() + direction*step)

    def on_enter(self):
        self.update_state(self.ui.state)
        self._range()

    def tick(self):
        if self.day != now_kst().date().isoformat():
            self.render()
        elif self.model.has_timers and self.list.isVisible():
            self.list.viewport().update()

    def update_state(self, state):
        self.available = state.get("notebookAvailable", True)
        self.find_button.setVisible(self.available)
        self.add_button.setVisible(self.available)
        self.content.setCurrentWidget(self.main if self.available else self.problem)
        if not self.available:
            if self.editing:
                self.editing.dismiss()
            self.problem_text.setText(state.get("warning") or "기기 상태를 확인하고 보관한 수첩을 복구해 주세요.")
            self._items, self._searchable = None, []
            self.model.replace([])
            return
        rows = state.get("items", [])
        pending = {a.get("item_id") for a in state.get("alerts", [])}
        if pending != self.model.pending:
            self.model.pending = pending
            self.list.viewport().update()
        if self._items != rows or self.day != now_kst().date().isoformat():
            self._items = rows
            self._searchable = [(item, _fold(item["title"])) for item in rows]
            if self.editing and self.editing.item and not any(
                    self.editing.item["id"] == item["id"] for item in rows):
                self.editing.dismiss()
            self.render()

    def select(self, key):
        if key not in FILTERS:
            return
        self.filter = key
        self.rail.select(key)
        self.show_id = None
        self.render(reset=True)

    def toggle_search(self):
        opening = self.search.isHidden()
        self.search.clear()
        self.search.setVisible(opening)
        self.heading.setVisible(not opening)
        self.find_button.setText("검색 끝" if opening else "검색")
        self.find_button.setAccessibleName("검색 닫기" if opening else "검색")
        self.find_button.setGlyph("x" if opening else "magnifying-glass")
        set_active(self.find_button, opening)
        if opening:
            self.select("all")
            if self.ui.state.get("simulator", False):
                self.search.input.setFocus()
            else:
                self.search.open()
        else:
            self.render(reset=True)

    def _typed(self, text):
        self.query = _fold(text)
        self.show_id = None
        self.render(reset=True)

    def _empty_action(self):
        if self.query:
            self.search.clear()
        else:
            self.editor()

    def render(self, *, reset=False):
        self.day = now_kst().date().isoformat()
        self.heading.setText(date_label(self.day) if self.filter == "today" else FILTERS[self.filter][0])
        rows = [item for item, text in self._searchable
                if matches(item, self.filter, self.day) and (not self.query or self.query in text)]
        offset = 0 if reset else self.scrollbar.value()
        self.list.cancel_press()
        self.model.replace(rows)
        if rows:
            self.views.setCurrentWidget(self.list)
            self.list.doItemsLayout()
            self.scrollbar.setValue(min(offset, self.scrollbar.maximum()))
            if self.show_id:
                position = next((i for i, item in enumerate(rows) if item["id"] == self.show_id), None)
                if position is not None:
                    self.list.scrollTo(self.model.index(position), QAbstractItemView.ScrollHint.EnsureVisible)
                    self.show_id = None
        else:
            self.views.setCurrentWidget(self.empty)
            name, icon = FILTERS[self.filter]
            self.empty_icon.setPixmap(badge("magnifying-glass" if self.query else icon, 62))
            self.empty_text.setText("찾는 항목이 없어요." if self.query else {
                "today": "오늘은 비어 있어요.", "done": "완료한 항목이 없어요.", "all": "수첩이 비어 있어요.",
            }.get(self.filter, name + " 항목이 없어요."))
            self.empty_add.setVisible(bool(self.query) or self.filter != "done")
            self.empty_add.setText("검색어 지우기" if self.query else "새 항목 등록")
            self.empty_add.setAccessibleName(self.empty_add.text())
            self.empty_add.setGlyph("x" if self.query else "plus")
        self._range()

    def editor(self, item=None):
        if self.available and not self.editing:
            self.editing = BookEditor(self, item)
            self.editing.present()
        return self.editing

    def saved(self, item):
        if not self.search.isHidden():
            self.toggle_search()
        if not matches(item, self.filter, self.day):
            self.select("done" if item["done"] else "remind" if item["kind"] in REMINDERS else item["kind"])
        self.show_id = item["id"]
        self.render()

    def finish(self, item):
        if item["id"] in self._pending_actions:
            return
        marker = "reopen" if item["done"] else "done"
        if item["repeat"] == "none":
            self._finish(item, marker)
            return
        text = label(f"{item['title']}\n\n{REPEATS[item['repeat']]} 반복하는 모든 회차에 적용돼요.", wrap=True)
        title = "반복을 다시 시작할까요?" if item["done"] else "반복을 중지할까요?"
        sheet = Sheet(self.ui, title, text)

        def accepted():
            sheet.dismiss()
            self._finish(item, marker)

        sheet.actions(button("취소", sheet.dismiss, "ghost", width=110),
                      button("다시 시작" if item["done"] else "반복 중지", accepted,
                             "primary", width=132)).present()

    def _finish(self, item, action):
        ident = item["id"]
        if ident in self._pending_actions:
            return
        self._pending_actions.add(ident)

        def done(result):
            self._pending_actions.discard(ident)
            if result.get("ok") and not result.get("pending") and result.get("item"):
                self.ui.toast("완료했어요." if action == "done" else "다시 열었어요.")

        def failed(message):
            self._pending_actions.discard(ident)
            self.ui.toast(message, bad=True)

        self.ui.call("planner", {"name": "desk_action", "arguments": {**reference(item), "action": action}},
                     done=done, failed=failed)
