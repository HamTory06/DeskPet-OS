"""Native touch input with a local two-set Hangul composer and hardware IME support."""
from __future__ import annotations

from PySide6.QtCore import QEvent, Qt, QTextBoundaryFinder, QTimer, Signal
from PySide6.QtGui import QValidator
from PySide6.QtWidgets import QHBoxLayout, QLineEdit, QSizePolicy, QVBoxLayout, QWidget

from .native_style import button, label, set_active


CHO = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ"
JUNG = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ"
JONG = " ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ"
COMBINE = {
    "ㄱㅅ": "ㄳ", "ㄴㅈ": "ㄵ", "ㄴㅎ": "ㄶ", "ㄹㄱ": "ㄺ", "ㄹㅁ": "ㄻ",
    "ㄹㅂ": "ㄼ", "ㄹㅅ": "ㄽ", "ㄹㅌ": "ㄾ", "ㄹㅍ": "ㄿ", "ㄹㅎ": "ㅀ",
    "ㅂㅅ": "ㅄ", "ㅗㅏ": "ㅘ", "ㅗㅐ": "ㅙ", "ㅗㅣ": "ㅚ", "ㅜㅓ": "ㅝ",
    "ㅜㅔ": "ㅞ", "ㅜㅣ": "ㅟ", "ㅡㅣ": "ㅢ",
}
SPLIT = {value: pair for pair, value in COMBINE.items()}
LAYOUTS = {
    "ko": ("ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ", "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "ㅋㅌㅊㅍㅠㅜㅡ"),
    "ko_shift": ("ㅃㅉㄸㄲㅆㅛㅕㅑㅒㅖ", "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "ㅋㅌㅊㅍㅠㅜㅡ"),
    "en": ("qwertyuiop", "asdfghjkl", "zxcvbnm"),
    "symbol": ("!@#$%^&*()", "[]{}<>/\\|~", "'\";:,?+=\x60"),
}


def _parts(ch):
    if len(ch) != 1:
        return None
    n = ord(ch) - 0xAC00
    if 0 <= n < 11172:
        return CHO[n // 588], JUNG[n // 28 % 21], JONG[n % 28]
    return None


def _compose(initial, vowel, final=" "):
    return chr(0xAC00 + CHO.index(initial)*588 + JUNG.index(vowel)*28 + JONG.index(final))


def join_key(last, key):
    """Transform only the active syllable, resyllabifying a final consonant if needed."""
    if not last:
        return key
    if last in CHO and key in JUNG:
        return _compose(last, key)
    syllable = _parts(last)
    if not syllable:
        return COMBINE.get(last+key, last+key)
    first, middle, final = syllable
    if final == " ":
        if key in JONG[1:]:
            return _compose(first, middle, key)
        if middle+key in COMBINE:
            return _compose(first, COMBINE[middle+key])
    elif key in JUNG:
        pair = SPLIT.get(final)
        return (_compose(first, middle, pair[0] if pair else " ")
                + _compose(pair[1] if pair else final, key))
    elif final+key in COMBINE:
        return _compose(first, middle, COMBINE[final+key])
    return last + key


def untype(last):
    """Remove the most recent jamo, including the second half of a compound."""
    syllable = _parts(last)
    if not syllable:
        return SPLIT[last][0] if last in SPLIT else ""
    first, middle, final = syllable
    if final != " ":
        return _compose(first, middle, SPLIT[final][0] if final in SPLIT else " ")
    return _compose(first, SPLIT[middle][0]) if middle in SPLIT else first


def _units(text):
    # Qt cursor positions are UTF-16 offsets. The backend limits Unicode code points.
    return len(text.encode("utf-16-le")) // 2


def _at(text, start, end):
    return text.encode("utf-16-le")[2*start:2*end].decode("utf-16-le", errors="ignore")


def _boundary(text, pos, direction):
    finder = QTextBoundaryFinder(QTextBoundaryFinder.BoundaryType.Grapheme, text)
    finder.setPosition(pos)
    new = finder.toPreviousBoundary() if direction < 0 else finder.toNextBoundary()
    return pos if new < 0 else new


class _Limit(QValidator):
    def __init__(self, limit, parent):
        super().__init__(parent)
        self.limit = limit

    def validate(self, text, position):
        valid = len(text) <= self.limit and not any(0xD800 <= ord(c) <= 0xDFFF for c in text)
        return (QValidator.State.Acceptable if valid else QValidator.State.Invalid, text, position)


class _Entry(QLineEdit):
    touched = Signal()

    def __init__(self, label_text, limit, password, parent=None, *, keyboard=False):
        super().__init__(parent)
        self.setObjectName("typingInput" if keyboard else "fieldInput")
        self.setAccessibleName(label_text)
        self.setFixedHeight(56 if keyboard else 48)
        self.setMinimumWidth(64)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
        self.setMaxLength(2*limit+2)
        self.setValidator(_Limit(limit, self))
        self.setDragEnabled(False)
        self.setClearButtonEnabled(False)
        if password:
            self.setEchoMode(QLineEdit.EchoMode.Password)
            self.setContextMenuPolicy(Qt.ContextMenuPolicy.NoContextMenu)
            self.setInputMethodHints(Qt.InputMethodHint.ImhHiddenText | Qt.InputMethodHint.ImhSensitiveData
                                     | Qt.InputMethodHint.ImhNoPredictiveText | Qt.InputMethodHint.ImhNoAutoUppercase)
        self.setStyleSheet(
            "QLineEdit { background:#FFFFFF; color:#1D2331; border:1px solid rgba(69,90,127,56);"
            " border-radius:15px; padding:0 13px; selection-background-color:#0A71E7;"
            " selection-color:white; lineedit-password-mask-delay:0; font-size:"
            + ("22px;" if keyboard else "18px;")
            + "} QLineEdit:focus { border:2px solid #3388FA; padding:0 12px; }"
        )

    def mouseReleaseEvent(self, event):
        super().mouseReleaseEvent(event)
        if event.button() == Qt.MouseButton.LeftButton and not self.hasSelectedText():
            self.touched.emit()


class TextField(QWidget):
    """A compact, hardware-editable field. Touch edits stay private until accepted."""
    changed = Signal(str)
    submitted = Signal()

    def __init__(self, ui, label, value="", mode="ko", limit=240, password=False,
                 placeholder="", parent=None):
        super().__init__(parent)
        self.ui = ui
        self.caption = label
        self.limit = max(1, int(limit))
        self.password = password
        self.mode = "en" if password and mode == "ko" else mode
        self.keyboard = None
        self.setFixedHeight(48)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
        self.input = _Entry(label, self.limit, password, self)
        self.input.setPlaceholderText(placeholder or label)
        self.input.touched.connect(self.open)
        self.input.textChanged.connect(self.changed.emit)
        self.input.returnPressed.connect(self.submitted.emit)
        self.key = button("", self.open, variant="quiet", icon="keyboard", width=56, height=48)
        self.key.setAccessibleName(label + " 터치 키보드")
        self.key.setObjectName("fieldKeyboard")
        row = QHBoxLayout(self)
        row.setContentsMargins(0, 0, 0, 0)
        row.setSpacing(6)
        row.addWidget(self.input, 1)
        row.addWidget(self.key)
        self.setText(value)

    def text(self):
        return self.input.text()

    def setText(self, value):
        self.input.setText(str(value)[:self.limit])

    def clear(self):
        if self.keyboard:
            self.keyboard.cancel()
        self.input.setText("")

    def open(self):
        if self.keyboard or not self.isEnabled() or self.input.isReadOnly():
            return self.keyboard
        board = TouchKeyboard(self)
        self.keyboard = board
        self.ui.push_overlay(board, on_back=board.cancel)
        board.focus_input()
        return board


class TouchKeyboard(QWidget):
    """800×480 keyboard. The native QLineEdit also receives physical IME commits."""
    def __init__(self, field):
        super().__init__(field.ui)
        self.ui = field.ui
        self.field = field
        self.limit = field.limit
        self.mode = {"sym": "symbol", "number": "symbol", "abc": "en"}.get(field.mode, field.mode)
        if self.mode not in ("ko", "en", "symbol"):
            self.mode = "ko"
        self.shifted = False
        self.composing = False
        self._write = False
        self._closed = False
        self.setObjectName("touchKeyboard")
        self.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)
        self.setStyleSheet("QWidget#touchKeyboard { background:qlineargradient(x1:0,y1:0,x2:0,y2:1,stop:0 #F1F3F9,stop:1 #C9D1DF); }")
        grid = QVBoxLayout(self)
        grid.setContentsMargins(20, 14, 20, 14)
        grid.setSpacing(8)
        controls = QHBoxLayout()
        controls.setSpacing(10)
        self.edit = _Entry(field.caption + " 입력", self.limit, field.password, self, keyboard=True)
        self.edit.setPlaceholderText(field.input.placeholderText())
        self.edit.setText(field.text())
        self.edit.returnPressed.connect(self.commit)
        self.edit.installEventFilter(self)
        self.edit.cursorPositionChanged.connect(self._cursor_changed)
        self.edit.textChanged.connect(self._changed)
        self.edit.inputRejected.connect(self._reject)
        controls.addWidget(self._key("취소", self.cancel, name="cancel", width=86, height=54, variant="quiet"))
        controls.addWidget(self.edit, 1)
        controls.addWidget(self._key("완료", self.commit, name="accept", width=94, height=54, variant="primary"))
        grid.addLayout(controls)
        editing = QHBoxLayout()
        editing.setSpacing(7)
        self.caption = label(field.caption, variant="strong")
        self.caption.setTextFormat(Qt.TextFormat.PlainText)
        self.caption.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)
        self.length = label("", variant="hint")
        self.length.setMinimumWidth(94)
        self.length.setAlignment(Qt.AlignmentFlag.AlignCenter)
        editing.addWidget(self.caption, 1)
        editing.addWidget(self.length)
        editing.addWidget(self._key("전체 선택", self.select_all, name="selectAll", width=112, height=48))
        for name, icon, direction, text in (
            ("start", "caret-double-left", -2, "처음으로"), ("left", "caret-left", -1, "왼쪽으로"),
            ("right", "caret-right", 1, "오른쪽으로"), ("end", "caret-double-right", 2, "끝으로"),
        ):
            key = self._key("", lambda d=direction: self.move(d), name=name, icon=icon, width=60,
                            height=48, variant="quiet", repeat=abs(direction) == 1)
            key.setAccessibleName(text)
            editing.addWidget(key)
        grid.addLayout(editing)
        self.keys = []
        for i in range(4):
            line = QHBoxLayout()
            line.setSpacing(6)
            if i == 3:
                self.shift = self._key("", self.toggle_shift, name="shift", icon="arrow-up", width=102)
                self.shift.setAccessibleName("위쪽 글자")
                line.addWidget(self.shift)
            row = []
            for j in range(9 if i == 3 else 10):
                key = self._key("", lambda r=i, c=j: self.press_at(r, c), name=f"key{i}_{j}")
                key.setStyleSheet("QPushButton { font-size:23px; font-weight:500; padding:0; }")
                line.addWidget(key, 1)
                row.append(key)
            if i == 3:
                self.erase = self._key("", self.backspace, name="erase", icon="backspace", width=102,
                                       variant="quiet", repeat=True)
                self.erase.setAccessibleName("한 글자 지우기")
                line.addWidget(self.erase)
            self.keys.append(row)
            grid.addLayout(line)
        bottom = QHBoxLayout()
        bottom.setSpacing(6)
        self.switches = {}
        for mode, name in (("ko", "한글"), ("en", "ABC"), ("symbol", "!?#")):
            key = self._key(name, lambda m=mode: self.layout_mode(m), name="mode_" + mode, width=83)
            self.switches[mode] = key
            bottom.addWidget(key)
        for key, name in (("-", "dash"), ("_", "underscore"), (" ", "space"), (".", "period"), ("@", "at")):
            b = self._key("띄어쓰기" if key == " " else key, lambda ch=key: self.type_key(ch), name=name,
                          width=0 if key == " " else 66, variant="quiet" if key == " " else "")
            bottom.addWidget(b, int(key == " "))
        grid.addLayout(bottom)
        self.warn = QTimer(self)
        self.warn.setSingleShot(True)
        self.warn.setInterval(1600)
        self.warn.timeout.connect(self._update_count)
        self._update_count()
        self._refresh()

    @staticmethod
    def _key(text, fn, *, name, width=0, height=59, variant="", icon="", repeat=False):
        if name.startswith("key") or name in ("dash","underscore","space","period","at"):
            variant="key"
        elif name in ("shift","erase") or name.startswith("mode_"):
            variant="modifier"
        b = button(text, fn, variant=variant, icon=icon, width=width, height=height)
        b.setProperty("quick",True)
        b.setObjectName("kb_" + name)
        b.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        if not width:
            b.setMinimumWidth(0)
            b.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Fixed)
        if repeat:
            b.setAutoRepeat(True)
            b.setAutoRepeatDelay(480)
            b.setAutoRepeatInterval(76)
        return b

    def focus_input(self):
        self.edit.setFocus(Qt.FocusReason.OtherFocusReason)
        source = self.field.input
        if source.hasSelectedText():
            self.edit.setSelection(source.selectionStart(), source.selectionLength())
        else:
            self.edit.setCursorPosition(source.cursorPosition())

    def _refresh(self):
        rows = LAYOUTS["ko_shift" if self.mode == "ko" and self.shifted else self.mode]
        if self.mode == "en" and self.shifted:
            rows = tuple(s.upper() for s in rows)
        self.rows = ("1234567890", *rows)
        for letters, keys in zip(self.rows, self.keys):
            for i, key in enumerate(keys):
                visible = i < len(letters)
                key.setVisible(visible)
                if visible:
                    key.setText(letters[i])
                    key.setAccessibleName(letters[i])
        self.shift.setVisible(self.mode != "symbol")
        set_active(self.shift, self.shifted)
        for name, control in self.switches.items():
            set_active(control, name == self.mode)

    def _cursor_changed(self, previous, current):
        if not self._write:
            self.composing = False

    def eventFilter(self, source, event):
        if source is self.edit and event.type() in (QEvent.Type.MouseButtonPress, QEvent.Type.InputMethod,
                                                    QEvent.Type.TouchBegin, QEvent.Type.KeyPress):
            self.composing = False
        return super().eventFilter(source, event)

    def _changed(self, text):
        if not self._write:
            self.composing = False
        self._update_count()

    def _update_count(self):
        self.length.setText(f"{len(self.edit.text())} / {self.limit}")
        self.length.setStyleSheet("")

    def _reject(self):
        self.length.setText(f"최대 {self.limit}자")
        self.length.setStyleSheet("color:#A33220;")
        self.warn.start()

    def layout_mode(self, mode):
        if mode not in self.switches:
            return
        self.mode, self.shifted, self.composing = mode, False, False
        self._refresh()

    def toggle_shift(self):
        if self.mode != "symbol":
            self.shifted = not self.shifted
            self._refresh()

    def select_all(self):
        self.composing = False
        self.edit.selectAll()

    def move(self, direction):
        self.composing = False
        text = self.edit.text()
        if abs(direction) > 1:
            pos = 0 if direction < 0 else _units(text)
        elif self.edit.hasSelectedText():
            pos = self.edit.selectionStart() + (self.edit.selectionLength() if direction > 0 else 0)
        else:
            pos = _boundary(text, self.edit.cursorPosition(), direction)
        self.edit.setCursorPosition(pos)

    def _range(self):
        if self.edit.hasSelectedText():
            start = self.edit.selectionStart()
            return start, start + self.edit.selectionLength()
        pos = self.edit.cursorPosition()
        return pos, pos

    def _replace(self, start, end, value):
        source = self.edit.text()
        if len(source) + len(value) - len(_at(source, start, end)) > self.limit:
            self._reject()
            return False
        self._write = True
        try:
            self.edit.setSelection(start, end-start)
            self.edit.insert(value)
        finally:
            self._write = False
        return True

    def press_at(self, row, col):
        if col < len(self.rows[row]):
            self.type_key(self.rows[row][col])

    def type_key(self, ch):
        start, end = self._range()
        hangul = self.mode == "ko" and ch in CHO + JUNG
        value = ch
        if hangul and self.composing and start == end and start > 0:
            last = _at(self.edit.text(), start-1, start)
            if last:
                start -= 1
                value = join_key(last, ch)
        if self._replace(start, end, value):
            self.composing = hangul
        if self.shifted:
            self.shifted = False
            self._refresh()

    def backspace(self):
        start, end = self._range()
        if start != end:
            self._replace(start, end, "")
            self.composing = False
        elif start:
            start = _boundary(self.edit.text(), end, -1)
            value = untype(_at(self.edit.text(), start, end)) if self.composing else ""
            self._replace(start, end, value)
            self.composing = bool(value)

    def commit(self):
        self._finish(True)

    def cancel(self):
        self._finish(False)

    def _finish(self, accept):
        if self._closed:
            return
        self._closed = True
        field, self.field = self.field, None
        field.keyboard = None
        value = self.edit.text() if accept else ""
        self.edit.setText("")
        self.ui.pop_overlay(self)
        if accept:
            field.setText(value)
            field.submitted.emit()
