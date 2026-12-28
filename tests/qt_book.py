"""Run with python -B tests/qt_book.py -v after installing PySide6 Essentials.

An isolated temporary home, a fake clock and simulated touch events exercise
the native controls and real notebook operations. No device or API is started.
"""
from __future__ import annotations

import gc
import os
import string
import sys
import tempfile
import time
import unittest
import weakref
from datetime import datetime, timedelta
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from PySide6.QtCore import QEvent, QPoint, QSize, QTimer, Qt
from PySide6.QtGui import QInputDevice, QInputMethodEvent
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QLineEdit, QPushButton, QWidget

from deskpet.app import DeskPet
from deskpet.native_book import BookPage, ROW, _countdown
from deskpet.native_book_pickers import Calendar, Duration, Time, maximum_lead
from deskpet.native_keys import CHO, JONG, JUNG, SPLIT, TextField, join_key, untype
from deskpet.native_style import Sheet, install_style
from deskpet.planner import KST, Planner


def flush():
    app = QApplication.instance()
    app.processEvents()
    app.sendPostedEvents(None, QEvent.Type.DeferredDelete)
    app.processEvents()


def click(control, pos=None):
    if not control.isVisible() or not control.isEnabled():
        raise AssertionError(f"unavailable control {control.accessibleName()}")
    QTest.mouseClick(control, Qt.MouseButton.LeftButton, pos=pos or control.rect().center())
    flush()


def named(scope, name):
    return next(b for b in scope.findChildren(QPushButton)
                if b.isVisible() and name in (b.text(), b.accessibleName(), b.objectName()))


def finger(device, target, point=None):
    pt = point or target.rect().center()
    QTest.touchEvent(target, device).press(0, pt, target).commit()
    QTest.qWait(15)
    QTest.touchEvent(target, device).release(0, pt, target).commit()
    QTest.qWait(75)
    flush()


class LocalService(DeskPet):
    def _search(self):
        return None


class Panel(QWidget):
    """Minimal UI adapter. Confirmations always go through the actual DeskPet API."""
    def __init__(self, home, clock):
        super().__init__()
        self.setObjectName("root")
        self.setFixedSize(800, 480)
        self.frames, self.toasts, self.requests = [], [], []
        device = SimpleNamespace(simulator=True, offline=True, close=lambda: None)
        self.service = LocalService(home, hardware=device)
        self.service.planner._clock = clock
        self.state = {}
        self.book = BookPage(self, parent=self)
        self.book.setGeometry(self.rect())
        self.show()
        self.sync()
        self.book.on_enter()
        flush()

    def sync(self):
        planner = self.service.planner
        self.state = {"notebookAvailable": True, "simulator": True,
                      "alerts": planner.due(), "items": planner.list(), "pending": self.service.pending}
        self.book.update_state(self.state)

    def call(self, action, data=None, done=None, failed=None):
        args = {"action": action, **(data or {})}
        self.requests.append(args)

        def receive():
            try:
                response = self.service.do_action(args)
            except Exception as exc:
                if failed:
                    failed(str(exc))
                    return
                raise
            if done:
                done({"ok": True, **response})
            self.sync()
        QTimer.singleShot(0, receive)

    def home(self, *args):
        pass

    def settings(self, *args):
        pass

    def toast(self, text, bad=False):
        self.toasts.append((text, bad))

    def push_overlay(self, panel, on_back=None):
        self.frames.append((panel, on_back))
        panel.setGeometry(self.rect())
        panel.show()
        panel.raise_()
        panel.setFocus()

    def pop_overlay(self, panel):
        self.frames = [(w, cb) for w, cb in self.frames if w is not panel]
        panel.hide()
        panel.deleteLater()

    def back(self):
        self.frames[-1][1]()
        flush()

    def top(self):
        return self.frames[-1][0] if self.frames else self.book

    def clean_up(self):
        self.service.close()
        self.close()
        self.deleteLater()
        flush()


class NativeBookTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.qt = QApplication.instance() or QApplication([])
        cls.qt.setQuitOnLastWindowClosed(False)
        install_style(cls.qt)
        cls.touch = QTest.createTouchDevice(QInputDevice.DeviceType.TouchScreen)

    def setUp(self):
        self.now = datetime(2026, 12, 28, 9, 10, tzinfo=KST)
        clock = lambda: self.now
        for target in ("native_book", "native_book_editor", "native_book_pickers"):
            self.enterContext(patch(f"deskpet.{target}.now_kst", clock))
        home = self.enterContext(tempfile.TemporaryDirectory(dir=os.environ.get("DESKPET_TEST_DIR")))
        self.ui = Panel(Path(home), clock)
        self.addCleanup(self.ui.clean_up)
        self.book = self.ui.book
        self.planner = self.ui.service.planner

    def capture(self, name):
        flush()
        self.assertEqual(self.ui.size(), QSize(800, 480))
        panel = self.ui.top()
        for key in panel.findChildren(QPushButton):
            if not key.isVisible():
                continue
            rect = key.rect().translated(key.mapTo(self.ui, QPoint(0, 0)))
            self.assertTrue(self.ui.rect().contains(rect), f"{name}: {key.accessibleName()} {rect}")
            self.assertGreaterEqual(min(rect.width(), rect.height()), 44, f"{name} {key.accessibleName()}")
        destination = os.environ.get("DESKPET_QT_BOOK_SCREENSHOTS")
        if destination:
            if os.environ.get("DESKPET_QT_STABLE_SHOTS") == "1":
                QTest.qWait(280)
            path = Path(destination)
            path.mkdir(mode=0o700, parents=True, exist_ok=True)
            self.assertTrue(self.ui.grab().save(str(path / f"{name}.png")))

    def test_hangul_all_syllables_and_compounds(self):
        for n in range(11172):
            vowel, final = JUNG[n // 28 % 21], JONG[n % 28].strip()
            letters = CHO[n // 588] + SPLIT.get(vowel, vowel) + SPLIT.get(final, final)
            actual = ""
            for ch in letters:
                actual = join_key(actual, ch)
            self.assertEqual(actual, chr(0xAC00+n))
            for _ in letters:
                actual = untype(actual)
            self.assertEqual(actual, "")
        self.assertEqual(join_key("값", "ㅣ"), "갑시")
        self.assertEqual(join_key("앉", "ㅏ"), "안자")
        self.assertEqual(join_key("꽃", "ㅣ"), "꼬치")

    def test_finger_input_and_row_dispatch(self):
        finger(self.touch, self.book.add_button)
        editor = self.book.editing
        self.assertIsNotNone(editor)
        finger(self.touch, editor.title_field.input)
        keyboard = editor.title_field.keyboard
        for ch in "ㅁㅗㅁㅗㅇㅑ":
            finger(self.touch, named(keyboard, ch))
        self.assertEqual(keyboard.edit.text(), "모모야")
        self.assertEqual(editor.title_field.text(), "")
        self.capture("keyboard-ko")
        finger(self.touch, named(keyboard, "완료"))
        self.assertEqual(editor.title_field.text(), "모모야")
        self.assertFalse(self.ui.requests)
        finger(self.touch, editor.save_button)
        self.assertEqual(self.planner.list()[0]["title"], "모모야")
        finger(self.touch, self.book.list.viewport(), QPoint(138, 42))
        self.assertEqual(self.book.editing.item["title"], "모모야")

    def test_keyboard_ascii_shift_latin_and_password(self):
        field = TextField(self.ui, "연결 암호", password=True, limit=180, parent=self.ui)
        field.show()
        sent = []
        field.submitted.connect(lambda: sent.append(True))
        kb = field.open()
        flush()
        self.assertEqual(kb.mode, "en")
        click(kb.shift)
        click(named(kb, "Q"))
        self.assertFalse(kb.shifted)
        click(named(kb, "p"))
        click(kb.switches["symbol"])
        self.capture("keyboard-symbol")
        for ch in string.punctuation:
            click(named(kb, ch))
        self.assertEqual(kb.edit.text(), "Qp" + string.punctuation)
        self.assertEqual(kb.edit.echoMode(), QLineEdit.EchoMode.Password)
        self.assertNotIn("Qp", kb.edit.displayText())
        click(named(kb, "완료"))
        self.assertEqual(field.text(), "Qp" + string.punctuation)
        self.assertNotIn("Qp", field.input.displayText())
        self.assertEqual(sent, [True])
        field.clear()
        self.assertFalse(field.input.isUndoAvailable())
        self.assertFalse(field.text())

    def test_native_ime_cursor_selection_and_limit(self):
        field = TextField(self.ui, "이름", limit=5, parent=self.ui)
        field.show()
        kb = field.open()
        flush()
        click(kb.shift)
        click(named(kb, "ㄲ"))
        click(named(kb, "ㅗ"))
        click(named(kb, "ㅏ"))
        self.assertEqual(kb.edit.text(), "꽈")
        click(kb.erase)
        self.assertEqual(kb.edit.text(), "꼬")
        kb.select_all()
        kb.backspace()
        event = QInputMethodEvent()
        event.setCommitString("서울")
        self.qt.sendEvent(kb.edit, event)
        self.assertFalse(kb.composing)
        kb.type_key("ㅏ")
        self.assertEqual(kb.edit.text(), "서울ㅏ")
        kb.edit.setText("가🍀나")
        kb.move(-1)
        kb.backspace()
        self.assertEqual(kb.edit.text(), "가나")
        kb.type_key("ㅁ")
        kb.type_key("ㅗ")
        self.assertEqual(kb.edit.text(), "가모나")
        kb.edit.setText("가👨‍👦나")
        kb.move(-1)
        kb.backspace()
        self.assertEqual(kb.edit.text(), "가나")
        kb.edit.setText("가나다라")
        kb.type_key("ㅁ")
        kb.type_key("ㅏ")
        self.assertEqual(kb.edit.text(), "가나다라마")
        kb.type_key("ㅂ")
        kb.type_key("ㅏ")
        self.assertEqual(kb.edit.text(), "가나다라맙")
        self.assertIn("5", kb.length.text())
        kb.select_all()
        kb.type_key("1")
        QTest.keyClick(kb.edit, Qt.Key.Key_Return)
        flush()
        self.assertEqual(field.text(), "1")
        kb = field.open()
        kb.edit.setText("가나다")
        self.ui.back()
        self.assertEqual(field.text(), "1")

    def test_calendar_range_and_leap_year(self):
        results = []
        cal = Calendar(self.ui, "2028-02-14", True, results.append).present()
        self.capture("book-calendar")
        self.assertEqual(len(cal.days), 42)
        click(named(cal, "2028-02-29"))
        self.assertEqual(results, ["2028-02-29"])
        cal = Calendar(self.ui, "1900-01-01", False, results.append).present()
        flush()
        self.assertFalse(cal.nav[-1].isEnabled())
        self.assertFalse(cal.nav[-12].isEnabled())
        cal.step(-1)
        self.assertEqual(cal.month.isoformat(), "1900-01-01")
        self.ui.back()
        cal = Calendar(self.ui, "2200-12-01", True, results.append).present()
        flush()
        self.assertFalse(cal.nav[1].isEnabled())
        self.assertFalse(cal.nav[12].isEnabled())
        click(named(cal, "기한 없음"))
        self.assertEqual(results[-1], "")

    def test_time_duration_and_limits(self):
        results = []
        watch = Time(self.ui, "23:58", True, results.append).present()
        self.capture("book-time")
        click(named(watch, "+5분"))
        self.assertEqual(watch.total(), 3)
        click(named(watch, "−5분"))
        self.assertEqual(watch.total(), 1438)
        click(watch.accept)
        self.assertEqual(results, ["23:58"])
        picker = Duration(self.ui, 300, results.append).present()
        self.capture("book-duration")
        picker.set_seconds(0)
        click(picker.accept)
        self.assertIs(self.ui.top(), picker)
        picker.set_seconds(604800)
        click(picker.dials[1].increment)
        click(picker.accept)
        self.assertIs(self.ui.top(), picker)
        click(picker.dials[1].decrement)
        click(picker.accept)
        self.assertEqual(results[-1], 604800)
        self.assertEqual([maximum_lead(r) for r in ("none", "daily", "weekdays", "weekly", "monthly")],
                         [10080, 1439, 1439, 10079, 10080])
        picker = Duration(self.ui, 600, results.append, advance=True, maximum=1439*60).present()
        flush()
        self.assertEqual(set(picker.dials), {3600, 60})
        click(named(picker, "90분"))
        click(picker.accept)
        self.assertEqual(results[-1], 5400)

    def test_event_touch_flow_and_real_delete_confirmation(self):
        self.capture("book-empty")
        click(self.book.add_button)
        editor = self.book.editing
        editor.title_field.setText("거래처 미팅")
        click(editor.day_button)
        click(named(self.ui.top(), "내일"))
        click(editor.time_button)
        click(named(self.ui.top(), "15:00"))
        click(self.ui.top().accept)
        click(editor.lead_button)
        self.capture("book-notice")
        click(self.ui.top().options[30])
        self.capture("book-event")
        self.assertEqual(self.ui.requests, [])
        click(editor.save_button)
        row, = self.planner.list()
        self.assertEqual(row["notify_at"], "2026-12-29T14:30:00")
        self.assertEqual(self.book.filter, "event")
        click(self.book.list.viewport(), QPoint(140, 44))
        editor = self.book.editing
        click(editor.time_button)
        click(self.ui.top().hour.increment)
        click(self.ui.top().accept)
        click(editor.save_button)
        changed, = self.planner.list()
        self.assertEqual(changed["notify_at"], "2026-12-29T15:30:00")
        self.assertEqual(changed["rev"], 2)
        click(self.book.list.viewport(), QPoint(140, 44))
        editor = self.book.editing
        self.capture("book-edit")
        click(editor.delete_button)
        self.assertEqual(self.ui.state["pending"]["kind"], "delete")
        self.assertEqual(self.planner.list(), [changed])
        self.ui.call("confirm", {"id": self.ui.state["pending"]["id"], "allow": False})
        flush()
        self.assertIs(self.book.editing, editor)
        self.assertEqual(self.planner.list(), [changed])
        click(editor.delete_button)
        self.ui.call("confirm", {"id": self.ui.state["pending"]["id"], "allow": True})
        flush()
        self.assertFalse(self.planner.list())
        self.assertIsNone(self.book.editing)
        self.assertFalse(self.ui.frames)

    def test_repeat_pause_confirmation_weekdays_and_custom_notice(self):
        editor = self.book.editor()
        flush()
        editor.title_field.setText("출근 준비")
        editor.set_day("2027-01-02")
        editor.set_time("08:00")
        click(editor.repeat_button)
        click(self.ui.top().options["weekdays"])
        click(editor.save_button)
        self.assertFalse(self.ui.requests)
        self.assertTrue(self.ui.toasts[-1][1])
        editor.set_day("2027-01-04")
        click(editor.lead_button)
        self.assertNotIn(1440, self.ui.top().options)
        click(self.ui.top().options["custom"])
        click(named(self.ui.top(), "45분"))
        click(self.ui.top().accept)
        click(editor.save_button)
        row, = self.planner.list()
        self.assertEqual(row["lead"], 45)
        self.assertEqual(row["repeat"], "weekdays")
        click(self.book.list.viewport(), QPoint(28, 40))
        self.assertIsInstance(self.ui.top(), Sheet)
        click(named(self.ui.top(), "취소"))
        self.assertFalse(self.planner.get(row["id"])["done"])
        click(self.book.list.viewport(), QPoint(28, 40))
        click(named(self.ui.top(), "반복 중지"))
        self.assertTrue(self.planner.get(row["id"])["done"])
        click(self.book.rail.buttons["done"])
        click(self.book.list.viewport(), QPoint(28, 40))
        click(named(self.ui.top(), "다시 시작"))
        self.assertFalse(self.planner.get(row["id"])["done"])

    def test_reminders_timer_countdown_and_briefing(self):
        for kind in ("alarm", "timer", "briefing"):
            editor = self.book.editor()
            flush()
            click(editor.kind_button)
            self.capture("book-kind")
            click(self.ui.top().options[kind])
            if kind == "timer":
                click(named(editor, "5분"))
            if kind == "alarm":
                editor.title_field.setText("외출 준비")
            self.capture("book-" + kind)
            click(editor.save_button)
        self.book.select("remind")
        self.capture("book-reminders")
        self.assertEqual(self.book.model.rowCount(), 3)
        timer, = self.planner.list(kind="timer")
        self.assertEqual(_countdown(timer), "00:05:00")
        self.assertEqual(self.planner.list(kind="briefing")[0]["repeat"], "daily")
        self.now += timedelta(seconds=300)
        self.book.tick()
        self.ui.sync()
        self.assertEqual(_countdown(timer), "확인 대기")
        alert, = self.ui.state["alerts"]
        self.assertEqual(alert["item_id"], timer["id"])
        self.ui.call("ack", {"id": alert["id"]})
        flush()
        self.assertTrue(self.planner.get(timer["id"])["done"])
        self.assertEqual(self.book.model.rowCount(), 2)

    def test_long_note_memory_task_and_search(self):
        values = {"task": "회의 자료 준비", "memory": "좋아하는 색은 민트",
                  "note": ("<그대로> 긴 메모 " + "마" * 240)[:240]}
        for kind, value in values.items():
            click(self.book.rail.buttons[kind])
            editor = self.book.editor()
            flush()
            self.assertEqual(editor.kind, kind)
            editor.title_field.setText(value)
            if kind == "task":
                self.assertEqual(editor.day, "")
            else:
                self.assertEqual(editor.note_page.toPlainText(), value)
            self.capture("book-" + kind)
            click(editor.save_button)
        self.assertEqual(len(self.planner.list()), 3)
        self.assertEqual(self.planner.list(kind="note")[0]["title"], values["note"])
        click(self.book.rail.buttons["today"])
        self.assertEqual(self.book.model.rowCount(), 1)
        click(self.book.find_button)
        self.book.search.setText("민트")
        self.assertEqual(self.book.model.rows[0]["kind"], "memory")
        self.book.search.setText("일치 항목이 없는 검색")
        self.assertEqual(self.book.model.rowCount(), 0)
        click(self.book.empty_add)
        self.assertEqual(self.book.model.rowCount(), 3)

    def test_revision_conflict_and_unavailable_notebook(self):
        row = self.planner.execute("desk_add", {"title": "첫 내용", "kind": "note"})["item"]
        self.ui.sync()
        editor = self.book.editor(row)
        flush()
        editor.title_field.setText("편집 중")
        self.planner.execute("desk_edit", {"id": row["id"], "title": "외부 변경"})
        self.ui.sync()
        self.assertEqual(editor.title_field.text(), "편집 중")
        click(editor.save_button)
        self.assertTrue(self.ui.toasts[-1][1])
        self.assertEqual(self.planner.get(row["id"])["title"], "외부 변경")
        self.book.update_state({"notebookAvailable": False, "items": [], "warning": "수첩 보호 중"})
        self.capture("book-unavailable")
        self.assertTrue(self.book.problem.isVisible())
        self.assertFalse(self.book.add_button.isVisible())
        self.assertFalse(self.book.editing)
        self.assertFalse(self.book.model.rows)

    def test_5000_entries_virtual_list_and_full_search(self):
        # Use the real in-memory SQLite schema for this high-volume fixture.
        self.planner.close()
        self.ui.service.planner = self.planner = Planner(":memory:", clock=lambda: self.now)
        titles = ("거래처 미팅", "회의 자료 확인", "점심 약속", "우산 챙기기")
        for index in range(5000):
            title = titles[index] if index < len(titles) else f"개인 일정 {index:04}"
            self.planner.execute("desk_add", {"title": title, "kind": "event",
                                             "at": f"2026-12-28T{9+index%12:02}:30", "lead": 0})
        start = time.perf_counter()
        self.ui.sync()
        flush()
        elapsed = time.perf_counter() - start
        self.assertEqual(self.book.model.rowCount(), 5000)
        self.assertLess(len(self.book.findChildren(QPushButton)), 32)
        self.assertGreater(self.book.scrollbar.maximum(), 400000)
        self.capture("book-5000")
        click(self.book.next)
        self.assertGreaterEqual(self.book.scrollbar.value(), ROW)
        self.book.scrollbar.setValue(self.book.scrollbar.maximum())
        flush()
        self.assertIn("5,000", self.book.count.text())
        click(self.book.find_button)
        start = time.perf_counter()
        self.book.search.setText("개인  일정 ４９９９")
        flush()
        search = time.perf_counter() - start
        self.assertEqual(self.book.model.rowCount(), 1)
        self.assertEqual(self.book.model.rows[0]["title"], "개인 일정 4999")
        self.capture("book-search")
        click(self.book.list.viewport(), QPoint(128, 42))
        self.assertEqual(self.book.editing.item["id"], 5000)
        print(f"5000 rows, SQLite + UI {elapsed*1000:.2f} ms, search {search*1000:.2f} ms")

    def test_swipe_does_not_finish_and_refresh_does_not_redirect_touch(self):
        for i in range(8):
            self.planner.execute("desk_add", {"kind": "task", "title": f"확인 {i}"})
        self.ui.sync()
        flush()
        view = self.book.list.viewport()
        QTest.mousePress(view, Qt.MouseButton.LeftButton, pos=QPoint(28, 38))
        QTest.mouseMove(view, QPoint(27, 68))
        QTest.mouseRelease(view, Qt.MouseButton.LeftButton, pos=QPoint(28, 40))
        flush()
        self.assertFalse(self.ui.requests)
        QTest.mousePress(view, Qt.MouseButton.LeftButton, pos=QPoint(28, 38))
        self.planner.execute("desk_add", {"kind": "task", "title": "추가"})
        self.ui.sync()
        QTest.mouseRelease(view, Qt.MouseButton.LeftButton, pos=QPoint(28, 40))
        flush()
        self.assertFalse(self.ui.requests)

    def test_overlay_lifetime(self):
        before = len(self.qt.allWidgets())
        refs = []
        for _ in range(12):
            editor = self.book.editor()
            flush()
            refs.append(weakref.ref(editor))
            for show in (editor.choose_kind, editor.choose_day, editor.choose_time,
                         editor.choose_repeat, editor.title_field.open):
                show()
                flush()
                refs.append(weakref.ref(self.ui.top()))
                self.ui.back()
            self.ui.back()
            del show, editor
        gc.collect()
        self.assertFalse(any(ref() is not None for ref in refs))
        self.assertLessEqual(len(self.qt.allWidgets()), before + 2)
        self.assertEqual(self.qt.topLevelWidgets(), [self.ui])


if __name__ == "__main__":
    unittest.main()
