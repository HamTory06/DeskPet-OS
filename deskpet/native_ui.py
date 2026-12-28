"""Momo's single Qt window. All device work crosses the asynchronous bridge."""
from __future__ import annotations

from time import monotonic

from PySide6.QtCore import Qt, QEvent, QTimer
from PySide6.QtGui import QIcon, QPainter, QColor
from PySide6.QtWidgets import QApplication, QStackedWidget, QVBoxLayout, QWidget, QSizePolicy

from .native_face import HomePage
from .native_material import Arrival,wallpaper,rounded_mask,solid,SHOW,DesktopRim
from .native_style import Rail
from .native_audio import AudioError
from .native_notice import NoticeCenter
from .native_style import (CENTER, Sheet, button, glyph, install_style, label,
                           styled, vbox, WHITE, BRIGHT, CORAL)


class MomoWindow(QWidget):
    """800 × 480 on the panel, resizable on a PC, no system shell in the UI."""
    def __init__(self, bridge, *, simulator=True, audio_device="auto", audio_factory=None):
        super().__init__()
        self.bridge=bridge
        self.simulator=simulator
        self.state={}
        self.page=None
        self.closing=False
        self.partial=""
        self.overlays=[]
        self._back={}
        self._prior_focus={}
        self._screen_ready=False
        self._screen_scheduled=False
        self._warning=None
        self._budget_warning=None
        self._reaction=None
        self._hold=False
        self._manual_ms=None
        self._playing_turn=False
        self._suppress=False
        self._audio_state=()
        self._starting=True
        self._connected=True
        self._voice_requested=False
        if audio_factory is None:
            from .native_audio import NativeAudio
            audio_factory=NativeAudio
        self.speech=audio_factory(self.call,on_failure=self.voice_failure,
                                  on_playback=self.playback,device=audio_device)
        self.setWindowTitle("모모 · DeskPet OS 1.0"+(" · PC 시뮬레이터" if simulator else ""))
        self.setWindowIcon(QIcon(glyph("robot",64,"#1caa91")))
        self.setMinimumSize(800,480)
        self.resize(800,480)
        if not simulator:
            self.setWindowFlag(Qt.WindowType.FramelessWindowHint)
            self.setCursor(Qt.CursorShape.BlankCursor)
        install_style(self)
        styled(self,"root")
        self.minimised={}
        self._inset=0
        self.stack=QStackedWidget()
        self.stack.setSizePolicy(QSizePolicy.Policy.Ignored,QSizePolicy.Policy.Ignored)
        outer=QVBoxLayout(self)
        self.desktop=outer
        outer.setContentsMargins(0,0,0,0)
        outer.addWidget(self.stack)
        self.rim=DesktopRim(self)
        self.loading=label("모모를 깨우고 있어요…","mint")
        self.loading.setAlignment(CENTER)
        self.loading.setStyleSheet("background:#000;color:#77f2dd;")
        self.stack.addWidget(self.loading)
        self.home_view=HomePage(self)
        self.stack.addWidget(self.home_view)
        self.notices=NoticeCenter(self)
        self.banner=label("","",True,self)
        self.banner.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        self.banner.setAlignment(CENTER)
        self.banner.hide()
        self.banner_timer=QTimer(self)
        self.banner_timer.setSingleShot(True)
        self.banner_timer.timeout.connect(self.banner.hide)
        self.reaction_timer=QTimer(self)
        self.reaction_timer.setSingleShot(True)
        self.reaction_timer.timeout.connect(self.clear_reaction)
        self.audio_timer=QTimer(self)
        self.audio_timer.timeout.connect(self.poll_audio)
        self.audio_timer.start(20)
        self.clock=QTimer(self)
        self.clock.timeout.connect(self.tick)
        self.clock.start(1000)
        bridge.stateChanged.connect(self.receive_state)
        bridge.event.connect(self.receive_event)
        QApplication.instance().installEventFilter(self)

    @property
    def active_alert(self):
        return self.notices.alert is not None

    @property
    def working(self):
        s=self.state
        return bool((s.get("busy") and not s.get("voice")) or
                    s.get("phase") in ("thinking","searching","speaking"))

    @property
    def phase(self):
        if not self._connected:
            return "offline"
        if self.speech.playing:
            return "speaking"
        phase=self.state.get("phase","idle")
        if self.working:
            return phase if phase!="idle" else "thinking"
        if self.speech.capturing:
            return "listening"
        if self._reaction:
            return self._reaction
        return phase if self.state.get("online",False) else "offline"

    def toast(self,message,bad=False):
        if self.closing or not message:
            return
        self.banner.setText(str(message)[:500])
        bg,fg=("#FFF0EC",CORAL) if bad else ("#E6F1FF",BRIGHT)
        self.banner.setStyleSheet(f"background:{bg};color:{fg};border:1px solid rgba(47,90,165,36);border-radius:20px;padding:9px 17px;")
        width=min(680,self.width()-40,max(230,self.banner.fontMetrics().horizontalAdvance(str(message))+46))
        height=min(144,max(48,self.banner.heightForWidth(width)+4))
        self.banner.setGeometry((self.width()-width)//2,10,width,height)
        self.banner.raise_()
        self.banner.show()
        Arrival.show(self.banner,SHOW)
        self.banner_timer.start(5500 if bad else 3000)

    def push_overlay(self,widget,on_back=None):
        if widget in self.overlays or self.closing:
            return
        self.banner.hide()
        self._prior_focus[widget]=self.focusWidget()
        self.overlays.append(widget)
        self._back[widget]=on_back
        if widget.parentWidget() is not self:
            widget.setParent(self)
        widget.setGeometry(self.rect())
        widget.show()
        widget.raise_()
        widget.setFocus(Qt.FocusReason.OtherFocusReason)
        if isinstance(widget,Sheet):
            Arrival.show(widget.card)

    def pop_overlay(self,widget):
        if widget not in self.overlays:
            return
        was_top=self.overlays[-1] is widget
        self.overlays.remove(widget)
        self._back.pop(widget,None)
        prior=self._prior_focus.pop(widget,None)
        widget.hide()
        widget.deleteLater()
        if was_top and prior is not None:
            try:
                if prior.isVisible() and prior.isEnabled():
                    prior.setFocus(Qt.FocusReason.OtherFocusReason)
            except RuntimeError:
                pass  # Parent sheet may have been closed under a confirmation.
        if self.overlays:
            self.overlays[-1].raise_()

    def ask(self,title,description,accept,callback,*,danger=False):
        body=vbox(label(description,"",True),None)
        sheet=Sheet(self,title,body,width=628,height=314,locked=True)
        def yes():
            sheet.dismiss()
            callback()
        sheet.actions(button("취소",sheet.dismiss,width=118),
                      button(accept,yes,"danger" if danger else "primary",width=165)).present()
        self._back[sheet]=sheet.dismiss
        return sheet

    def options(self,title,entries,selected,callback):
        from PySide6.QtWidgets import QGridLayout
        body=QWidget()
        grid=QGridLayout(body)
        grid.setContentsMargins(0,0,0,0)
        grid.setSpacing(8)
        extent=min(442,106+((len(entries)+1)//2)*62)
        sheet=Sheet(self,title,body,height=extent)
        def choose(value):
            sheet.dismiss()
            callback(value)
        for i,(key,text) in enumerate(entries):
            b=button(text,lambda value=key:choose(value),
                     "primary" if key==selected else "",height=52)
            grid.addWidget(b,i//2,i%2)
        return sheet.present()

    def _display_settings(self):
        cfg=self.state.get("config",{})
        for name in ("reduceMotion","reduceTransparency"):
            value=bool(cfg.get(name))
            if self.property(name)!=value:
                self.setProperty(name,value)
                self.update()

    def _fit_window(self):
        gap=self._inset
        self.desktop.setContentsMargins(gap,gap,gap,gap)
        self.desktop.activate()
        rounded_mask(self.stack,20 if gap else 0)
        self.rim.setGeometry(self.rect())
        self.rim.setVisible(bool(gap))
        self.update()

    def paintEvent(self,event):
        if self._inset or (self.page and type(self.page).__name__=="WelcomePage"):
            p=QPainter(self)
            if solid(self):
                p.fillRect(self.rect(),QColor("#42649C"))
            else:
                p.drawPixmap(0,0,wallpaper(self.width(),self.height()))
            p.end()
        else:
            super().paintEvent(event)

    def _switch(self,page,*,keep=False):
        self.banner.hide()
        old=self.page
        if not keep and old is not None and old!=self.home_view and old is not page:
            self.stack.removeWidget(old)
            old.deleteLater()
        self.page=page
        if self.stack.indexOf(page)<0:
            self.stack.addWidget(page)
        name=type(page).__name__
        floating=name in ("ChatPage","SettingsPage","BookPage")
        self._inset=10 if floating and not page.property("expanded") else 0
        self.stack.setCurrentWidget(page)
        self._fit_window()
        self.update_page()
        if floating:
            Arrival.show(page,SHOW)

    def zoom_page(self):
        if self.overlays or self.page is self.home_view:
            return
        zoom=not self.page.property("expanded")
        self.page.setProperty("expanded",zoom)
        for nav in self.page.findChildren(Rail):
            nav.setVisible(not zoom)
        self._inset=0 if zoom else 10
        self._fit_window()

    def minimise_page(self):
        if self.overlays or self.page is self.home_view:
            return
        key=type(self.page).__name__
        if key not in ("ChatPage","BookPage","SettingsPage"):
            return
        self.minimised[key]=self.page
        self.home_view.open(True)
        self._switch(self.home_view,keep=True)

    def home(self,menu=True):
        self.home_view.open(menu)
        self._switch(self.home_view)

    def book(self):
        from .native_book import BookPage
        self._switch(self.minimised.pop("BookPage",None) or BookPage(self))

    def settings(self,tab=None):
        from .native_options import SettingsPage
        existing=self.minimised.pop("SettingsPage",None)
        if existing and tab:
            existing.select(tab)
        self._switch(existing or SettingsPage(self,tab or "voice"))

    def chat(self,*,search=False,draft=""):
        from .native_chat import ChatPage
        existing=self.minimised.pop("ChatPage",None)
        if existing and (search or draft):
            existing.search=search
            if draft:
                existing.fill(draft)
        self._switch(existing or ChatPage(self,search,draft))


    def preview(self,mode):
        self.home(False)
        self.home_view.preview(mode)

    def react(self,mode,ms=1200):
        self._reaction=mode
        self.reaction_timer.start(ms)
        self.update_page()

    def clear_reaction(self):
        self._reaction=None
        self.update_page()

    def call(self,action,data=None,done=None,failed=None):
        if self.closing:
            return
        if action in ("pcm","played"):
            return self.bridge.request(action,data,done,failed)
        def deliver(fn,result):
            if self.closing or fn is None:
                return
            try:
                fn(result)
            except RuntimeError as exc:
                # A delayed response can arrive after the originating page closed.
                if "deleted" not in str(exc).lower():
                    raise
        def ok(result):
            if self.closing:
                return
            if result.get("pending") and self.state:
                self.state["pending"]=result["pending"]
                self.notices.sync()
            deliver(done,result)
        def fail(message):
            if failed:
                deliver(failed,message)
            else:
                self.toast(message,True)
        return self.bridge.request(action,data or {},ok,fail)

    def save(self,values,done=None):
        def saved(result):
            # Store only values positively acknowledged by the service. The
            # bridge will also deliver its authoritative snapshot.
            self.state["config"].update(values)
            self._display_settings()
            self.speech.set_volume(self.state["config"].get("volume",28))
            self.update_page()
            if done:
                done()
            elif result.get("message") and result["message"]!="설정을 저장했어요.":
                self.toast(result["message"])
        self.call("settings",{"values":values},saved)

    def consent(self,done=None):
        if self.state["config"].get("share"):
            self.save({"share":False})
            return
        self.ask("OpenAI로 전송할까요?",
                 "기기에서 처리하지 못한 대화와 문맥을 OpenAI로 보내요. 음성 대화 중에는 마이크 소리도 전송해요. "
                 "API 요금이 발생하며, 수첩과 검색어는 전송 전에 따로 확인해요. 설정에서 언제든 끌 수 있어요.",
                 "전송 허용",lambda:self.save({"share":True},done))

    def clear_chat(self):
        self.call("clear",done=lambda r:self.toast(r.get("message")) if not r.get("pending") else None)

    def update_page(self):
        if self.page and self.state and not self.closing:
            self.page.update_state(self.state)

    def tick(self):
        if self.closing or not self.state:
            return
        self.notices.tick()
        self.notices.sync()
        if self.page and hasattr(self.page,"tick"):
            self.page.tick()

    def receive_state(self,state):
        if self.closing:
            return
        self.state=state
        self._display_settings()
        self._connected=True
        self.speech.set_volume(state["config"].get("volume",28))
        if self._starting:
            self._starting=False
            if state["setup"]:
                self.home(self.simulator)
            else:
                from .native_setup import WelcomePage
                self._switch(WelcomePage(self))
        if (self.speech.active or self._voice_requested) and not all(state["config"].get(k) for k in ("share","mic","openai")):
            self.end_voice()
        warning=state.get("warning","")
        if warning and self._warning!=warning:
            if self._warning is None and not state.get("pending"):
                self.notices.warning(warning)
            else:
                self.toast(warning,True)
        self._warning=warning
        budget=state["budget"].get("warning","")
        if budget and self._budget_warning!=budget:
            self.toast(budget,True)
        self._budget_warning=budget
        self.notices.sync()
        self.update_page()

    def hold(self,value=None):
        if value is not None:
            self._hold=bool(value)
        pause=bool(self._hold or self.state.get("pending") or self.notices.pending)
        if self.speech.paused!=pause:
            self.speech.pause(pause)

    def begin_turn(self):
        self._playing_turn=False
        self._suppress=False
        self._manual_ms=None
        self.partial=""
        self.hold(False)

    def _output(self):
        if not self._playing_turn:
            self.speech.start_turn()
            self._playing_turn=True
            self.partial=""

    def receive_event(self,event):
        if self.closing:
            return
        kind=event.get("type","")
        s=self.state
        if kind=="error":
            self.notices.recording(False)
            if self.speech.active:
                self.end_voice()
            self.speech.interrupt()
            self.partial=""
            self._playing_turn=False
            self.react("error",4000)
            self.toast(event.get("message","작업을 마치지 못했어요."),True)
            return
        if kind in ("disconnected","disconnect"):
            self._connected=False
            self.leave()
            self.toast("모모 서비스에 다시 연결하고 있어요.",True)
            return
        if not s:
            return
        if kind=="phase":
            s["phase"]=event["phase"]
            if s["phase"]=="speaking":
                self._output()
        elif kind=="input_hold":
            self.hold(event.get("active",False))
        elif kind=="transcript":
            if not self._playing_turn:
                self.partial=event.get("text","")[-1500:]
        elif kind=="text":
            self._output()
            self.partial=(self.partial+event.get("text",""))[-3500:]
        elif kind=="audio":
            if not self._suppress and s["config"]["audio"] and self.isVisible() and not self.isMinimized():
                self._output()
                try:
                    self.speech.play(event.get("pcm",""))
                except (ValueError,RuntimeError,OSError,AudioError):
                    self.speech.interrupt()
                    self.toast("답변 소리를 재생할 수 없어요.",True)
            return
        elif kind=="interrupt":
            measured=self.speech.interrupt()
            ms=self._manual_ms[0] if self._manual_ms and monotonic()<self._manual_ms[1] else measured
            self._manual_ms=None
            self._suppress=False
            if self.speech.active:
                self.call("played",{"ms":int(ms)})
            self._playing_turn=False
            self.partial=""
        elif kind=="done":
            s["busy"]=bool(s.get("voice"))
            s["phase"]="listening" if self.speech.capturing else "idle"
            self._playing_turn=False
            self.partial=""
            self._suppress=False
            # Voice sessions stay open after each turn. Fetch the committed
            # history and usage now instead of waiting for session shutdown.
            self.bridge.refresh()
        elif kind=="voice":
            s["voice"]=bool(event["active"])
            if not s["voice"]:
                self._voice_requested=False
                self.speech.close_mic()
                self.hold(False)
                self.partial=""
        elif kind=="confirm":
            s["pending"]=event["pending"]
            self.notices.sync()
        elif kind=="alert":
            item=event["alert"]
            if not any(a["id"]==item["id"] for a in s["alerts"]):
                s["alerts"].append(item)
            self.notices.sync()
        elif kind=="camera":
            self.notices.recording(bool(event["active"]))
        elif kind=="photo":
            self.notices.photo(event.get("jpeg",""))
        elif kind=="touch":
            if self.overlays or not self.isVisible() or self.isMinimized() or not s.get("setup"):
                return
            if self.speech.active:
                self.end_voice()
            elif self.page is not self.home_view:
                self.home()
            else:
                self.home_view.tap(True)
        else:
            return
        self.update_page()

    def voice(self):
        if self.speech.active:
            self.end_voice()
            return
        if self.working or self.speech.playing:
            self.cancel()
            return
        c=self.state["config"]
        if not c["openai"]:
            self.ask("음성 대화 준비","음성 대화에는 OpenAI API 키가 필요해요. 수첩과 알림은 키 없이도 쓸 수 있어요.",
                     "설정 열기",self.settings)
        elif not c["share"]:
            self.consent(self.voice)
        elif not c["mic"]:
            self.ask("마이크를 허용할까요?",
                     "음성 대화가 끝날 때까지 주변 소리도 OpenAI로 전송돼요. 마이크 끄기를 누르거나 창을 숨기면 입력을 멈춰요.",
                     "마이크 허용",lambda:self.save({"mic":True},self.voice))
        elif not self.overlays and self.isVisible() and not self.isMinimized():
            self.begin_turn()
            self._voice_requested=True
            self.speech.start()
            self.update_page()

    def end_voice(self):
        self._voice_requested=False
        self.speech.close_mic()
        self.hold(False)
        self.speech.interrupt()
        self.partial=""
        self._suppress=True
        self._playing_turn=False
        self.call("voice_stop")
        self.update_page()

    def voice_failure(self,message):
        if not self.closing:
            if self._voice_requested or self.state.get("voice") or self.speech.active:
                self.end_voice()
            self.toast(message,True)

    def playback(self,*_):
        self.update_page()

    def cancel(self):
        self._suppress=True
        self.partial=""
        self._playing_turn=False
        self._manual_ms=(self.speech.interrupt(),monotonic()+1.7)
        def stopped(_):
            self.hold(False)
            self._suppress=False
            self.update_page()
        self.call("stop",done=stopped)

    def poll_audio(self):
        self.speech.poll()
        a=self.speech
        stamp=(a.active,a.capturing,a.paused,a.playing)
        if stamp!=self._audio_state:
            self._audio_state=stamp
            self.update_page()

    def leave(self):
        if self.closing:
            return
        if self.speech.active or self._voice_requested:
            self.end_voice()
        else:
            self.speech.interrupt()
        self.notices.hide_photo()
        self._suppress=True
        self.partial=""

    def back(self):
        if self.overlays:
            widget=self.overlays[-1]
            handler=self._back.get(widget)
            if handler:
                handler()
        elif not self.state.get("setup"):
            if hasattr(self.page,"back"):
                self.page.back()
        elif self.speech.active:
            self.end_voice()
        elif self.working or self.speech.playing:
            self.cancel()
        elif self.page is self.home_view:
            self.home(not self.home_view.menu)
        else:
            self.home()

    def report_ready(self):
        self._screen_scheduled=False
        if (not self._screen_ready and not self.closing and self.page
                and self.page.isVisible() and self.width()>=800 and self.height()>=480 and self.page.width()>=780 and self.page.height()>=460):
            self._screen_ready=True
            self.bridge.ready()

    def eventFilter(self,obj,event):
        if self.closing:
            return False
        et=event.type()
        if (et==QEvent.Type.Paint and (obj is self.page or obj is self.home_view.face)
                and self.state and not (self._screen_ready or self._screen_scheduled)):
            self._screen_scheduled=True
            QTimer.singleShot(0,self.report_ready)
        if et==QEvent.Type.MouseMove and isinstance(obj,QWidget) and obj.window() is self:
            if event.source()==Qt.MouseEventSource.MouseEventNotSynthesized:
                self.setProperty("finePointer",True)
        if et not in (QEvent.Type.KeyPress,QEvent.Type.MouseButtonPress,QEvent.Type.TouchBegin):
            return False
        if not isinstance(obj,QWidget) or obj.window()!=self:
            return False
        self.setProperty("keyboardAction",et==QEvent.Type.KeyPress)
        if et==QEvent.Type.TouchBegin:
            self.setProperty("finePointer",False)
        if et==QEvent.Type.KeyPress:
            if event.key()==Qt.Key.Key_Escape and not event.isAutoRepeat():
                self.back()
                return True
            if event.key() in (Qt.Key.Key_Tab,Qt.Key.Key_Backtab):
                self.setProperty("keyFocus",True)
        elif self.property("keyFocus"):
            self.setProperty("keyFocus",False)
        if self.overlays:
            top=self.overlays[-1]
            if obj!=top and not top.isAncestorOf(obj):
                top.setFocus()
                return True
        return False

    def resizeEvent(self,event):
        super().resizeEvent(event)
        if hasattr(self,"rim"):
            self._fit_window()
        for overlay in getattr(self,"overlays",[]):
            overlay.setGeometry(self.rect())

    def hideEvent(self,event):
        self.leave()
        super().hideEvent(event)

    def changeEvent(self,event):
        if event.type()==QEvent.Type.WindowStateChange and self.isMinimized() and hasattr(self,"speech"):
            self.leave()
        super().changeEvent(event)

    def closeEvent(self,event):
        self.leave()
        self.closing=True
        self.audio_timer.stop()
        self.clock.stop()
        self.speech.close()
        QApplication.instance().removeEventFilter(self)
        super().closeEvent(event)
