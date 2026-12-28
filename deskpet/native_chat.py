"""Conversation, direct search and source inspection in the device window."""
from __future__ import annotations

from urllib.parse import urlsplit

from PySide6.QtCore import QTimer, Qt
from PySide6.QtGui import QGuiApplication
from PySide6.QtWidgets import QWidget, QSizePolicy, QLayout

from .native_face import MOODS
from .native_keys import TextField
from .native_style import (
    styled, button, symbol, set_active, label, hbox, vbox, mark,
    layout_of, clear, header, scroll, Sheet, CENTER, EXPAND, PREFERRED
)

FRESHNESS={"today":"오늘","recent":"7일 이내","older":"7일보다 오래됨",
           "future":"미래 날짜","unknown":"날짜 미확인"}
DOMAINS={"government":"정부 도메인","academic":"학술 도메인","web":"웹 문서"}
BUILTIN=[("auto","자동"),("tavily","Tavily"),("exa","Exa"),("firecrawl","Firecrawl")]


def providers(config):
    return BUILTIN+[(r["name"],r["name"]) for r in config.get("servers",[])]


def destination(config):
    key=config.get("provider","auto")
    if key=="auto":
        return "Tavily → Exa → Firecrawl"
    return dict(providers(config)).get(key,key)


def safe_url(raw):
    if not isinstance(raw,str) or len(raw)>4096 or any(ord(x)<32 for x in raw):
        return None
    try:
        parts=urlsplit(raw)
        if (parts.scheme not in ("http","https") or not parts.hostname
                or parts.username is not None or parts.password is not None):
            return None
        return parts
    except ValueError:
        return None


def folded(text):
    """Allow long unbroken URLs to wrap. The original URL is kept for copy."""
    return "\u200b".join(text[i:i+26] for i in range(0,len(text),26))


def describe_source(ui,row):
    url=row.get("url","")
    source=safe_url(url)
    if not source:
        return
    day=row.get("published") or "날짜 미확인"
    age=FRESHNESS.get(row.get("freshness"),"날짜 미확인")
    metadata=" · ".join(dict.fromkeys((source.hostname,day,age)))
    domain=DOMAINS.get(row.get("domain_type"),"웹 문서")
    kind="HTTPS" if source.scheme=="https" else "보안 연결 아님"
    body=vbox(label(row.get("title") or source.hostname,"strong",True),
              label(metadata,"mint",True),
              label(f"{domain} · {kind}","hint",True),
              label(row.get("text",""),"",True),label(folded(url),"hint",True),None,spacing=14)
    d=Sheet(ui,"검색한 자료",body,width=710,height=448)
    if ui.simulator:
        def copy_url():
            QGuiApplication.clipboard().setText(url)
            ui.toast("원문 주소를 복사했어요.")
        d.actions(button("원문 주소 복사",copy_url,"quiet"))
    d.present()


class ChatPage(QWidget):
    def __init__(self,ui,search=False,draft=""):
        super().__init__()
        styled(self,"page")
        self.ui=ui
        self.search=search
        self.sending=False
        self.cached=None
        col=layout_of(self,False,0)
        self.phase_text=label("","mint")
        self.mic=button("음성 대화",ui.voice,"quiet","microphone",176)
        self.clear=symbol("대화 비우기","trash",ui.clear_chat)
        col.addWidget(header("모모와 대화",[self.phase_text,self.mic,self.clear],ui.home))
        self.messages=vbox(spacing=11)
        self.messages.layout().setSizeConstraint(QLayout.SizeConstraint.SetMinimumSize)
        self.messages.layout().setContentsMargins(20,15,20,6)
        self.area=scroll(self.messages)
        col.addWidget(self.area,1)
        self.partial=label("","mint")
        self.partial.setFixedHeight(31)
        self.partial.setSizePolicy(QSizePolicy.Policy.Ignored,QSizePolicy.Policy.Fixed)
        self.partial.setContentsMargins(20,0,20,0)
        col.addWidget(self.partial)
        self.hint=label("","hint")
        self.hint.setFixedHeight(38)
        self.hint.setContentsMargins(20,0,20,0)
        self.hint.setSizePolicy(QSizePolicy.Policy.Ignored,QSizePolicy.Policy.Fixed)
        col.addWidget(self.hint)
        self.mode=button("검색",self.toggle,"quiet","magnifying-glass",108)
        self.field=TextField(ui,"메시지",value=draft,limit=1800)
        self.field.input.returnPressed.connect(self.submit)
        self.send=button("보내기",self.submit,"primary","arrow-up",126)
        bottom=hbox(self.mode,(self.field,1),self.send,spacing=9)
        bottom.layout().setContentsMargins(20,0,20,16)
        col.addWidget(bottom)
        self.scroller=QTimer(self)
        self.scroller.setSingleShot(True)
        self.scroller.timeout.connect(self.move_to_bottom)
        self.update_state(ui.state)

    def move_to_bottom(self):
        bar=self.area.verticalScrollBar()
        bar.setValue(bar.maximum())

    def toggle(self):
        self.search=not self.search
        self.update_state(self.ui.state)

    def submit(self):
        if self.ui.working or self.ui.speech.playing:
            self.ui.cancel()
            return
        if self.sending or self.ui.speech.active or self.ui.overlays:
            return
        text=self.field.text().strip()
        if not text:
            self.ui.toast("검색어를 입력해 주세요." if self.search else "메시지를 입력해 주세요.",True)
            return
        if self.search and len(text)>180:
            self.ui.toast("직접 검색은 180자 이내로 입력해 주세요.",True)
            return
        self.sending=True
        self.ui.begin_turn()
        self.update_state(self.ui.state)
        def success(result):
            self.sending=False
            if self.field.text().strip()==text:
                self.field.clear()
            self.update_state(self.ui.state)
        def failed(message):
            self.sending=False
            self.ui.toast(message,True)
            self.update_state(self.ui.state)
        self.ui.call("search" if self.search else "chat",
                     {"query" if self.search else "text":text},success,failed)

    def fill(self,text):
        self.field.setText(text)
        self.field.input.setFocus()

    def empty(self,blocked):
        box=vbox(None,spacing=15)
        layout=box.layout()
        layout.addWidget(mark("magnifying-glass" if self.search else "chat-circle-text",56),0,CENTER)
        title=label("무엇을 찾아볼까요?" if self.search else "오늘은 무엇을 도와드릴까요?","heading")
        layout.addWidget(title,0,CENTER)
        if blocked and not self.search:
            row=hbox(button("직접 검색",self.toggle,"quiet","magnifying-glass"))
        else:
            choices=("오늘 주요 뉴스","내일 성남 날씨") if self.search else ("오늘 일정 알려줘","5분 타이머 맞춰줘")
            row=hbox(*(button(x,lambda v=x:self.fill(v),width=188) for x in choices))
        layout.addWidget(row,0,CENTER)
        layout.addStretch(1)
        return box

    def history(self,entries,blocked):
        key=(entries,self.search,blocked)
        if self.cached==key:
            return
        self.cached=key
        layout=self.messages.layout()
        clear(layout)
        if not entries:
            layout.addWidget(self.empty(blocked),1)
            return
        # Show whole messages. No links, commands or formatted markup are
        # interpreted from a model response or a remote document.
        for entry in entries:
            mine=entry["role"]=="user"
            text=entry.get("text","")
            item=label(text,"",True)
            box=styled(vbox(item,spacing=8),"bubble")
            valid=[]
            for r in entry.get("sources") or []:
                parsed=safe_url(r.get("url"))
                if parsed:
                    valid.append((r,parsed))
            if valid:
                box.layout().addWidget(label(f"검색 출처 · {len(valid)}건","mint"))
                for r,parsed in valid:
                    day=r.get("published","")
                    age=FRESHNESS.get(r.get("freshness"),"날짜 미확인")
                    name=" · ".join(x for x in (parsed.hostname,day,age) if x)
                    b=button(name,lambda row=r:describe_source(self.ui,row),"quiet","caret-right",height=46)
                    b.setAccessibleName("출처 "+parsed.hostname)
                    box.layout().addWidget(b)
            bg="#0969DF" if mine else "#E6E9F0"
            if mine: item.setStyleSheet("color:white; background: transparent; border:none;")
            box.setStyleSheet("QWidget#bubble {background:"+bg+";border-radius:19px;}")
            box.layout().setContentsMargins(16,11,16,12)
            width=max(185,min(658,max((item.fontMetrics().horizontalAdvance(x) for x in text.splitlines()),default=40)+45))
            if valid:
                width=max(590,width)
            box.setFixedWidth(width)
            item.ensurePolished()
            height=max(28,item.heightForWidth(width-32))
            item.setFixedHeight(height)
            if valid:
                height+=8+max(28,item.fontMetrics().height())+len(valid)*(46+8)
            box.setFixedHeight(height+23)
            row=hbox(None,box) if mine else hbox(box,None)
            row.setFixedHeight(box.height())
            layout.addWidget(row)
        layout.addStretch()
        layout.activate()
        self.scroller.start(25)

    def update_state(self,s):
        ui=self.ui
        busy=ui.working or ui.speech.playing
        mic=ui.speech.active
        blocked=s.get("notebookAvailable") is False
        c=s["config"]
        self.mic.setText("마이크 끄기" if mic else "음성 대화")
        self.mic.setGlyph("microphone-slash" if mic else "microphone")
        self.mic.setProperty("variant","recording" if mic else "quiet")
        self.mic.setEnabled(mic or not busy)
        state=("마이크 일시 정지" if ui.speech.paused else "마이크 켜짐") if mic else (
            MOODS.get(ui.phase,"확인 중") if busy else "")
        self.phase_text.setText(state)
        self.mode.setEnabled(not (mic or busy or self.sending))
        self.clear.setEnabled(bool(s["history"]) and not (mic or busy))
        self.send.setEnabled(not self.sending and not (mic and not busy))
        self.send.setText("중지" if busy else "검색하기" if self.search else "보내기")
        self.send.setGlyph("stop" if busy else "arrow-up")
        self.send.setProperty("variant","danger" if busy else "primary")
        set_active(self.mode,self.search)
        self.field.setEnabled(not mic)
        self.field.input.setPlaceholderText("음성 대화 중" if mic else "공개 정보 검색" if self.search else "메시지를 입력하세요")
        cloud=c["openai"] and c["share"]
        if self.search:
            hint="직접 검색 · "+destination(c)+" · 검색어 전송 전 확인"
        elif blocked:
            hint="수첩 사용 중지 · "+("AI 대화는 OpenAI에 전송돼요." if cloud else "공개 정보는 직접 검색할 수 있어요.")
        else:
            hint="기기에서 먼저 처리해요. AI 대화는 OpenAI에 전송돼요." if cloud else "기기 내 대화 · 수첩, 알림, 타이머를 쓸 수 있어요."
        self.hint.setText(hint)
        self.partial.setVisible(bool(ui.partial))
        self.partial.setText(self.partial.fontMetrics().elidedText(ui.partial.replace("\n"," "),Qt.TextElideMode.ElideLeft,max(650,self.width()-50)))
        self.history(s["history"],blocked)
