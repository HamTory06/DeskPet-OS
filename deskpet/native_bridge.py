"""Qt's main thread owns the widgets. Service I/O stays on two worker threads."""
from __future__ import annotations

import queue
import threading
import time
from PySide6.QtCore import QObject, QTimer, Signal, Qt

from . import Problem


class _Events(QObject):
    state = Signal(object)
    notice = Signal(object)


class NativeBridge:
    def __init__(self, transport):
        self.transport=transport
        self.signals=_Events()
        self.event=self.signals.notice
        self.stateChanged=self.signals.state
        self.work=queue.Queue(maxsize=96)
        self.inbox=queue.Queue(maxsize=320)
        self.stop=threading.Event()
        self.active=False
        self.waiting=False
        self.dirty=False
        self.connected=False
        self.displayed=False
        self.last_state=0.0
        self.next_check=0.0
        self.threads=[]
        self.pump=QTimer(self.signals)
        self.pump.setTimerType(Qt.TimerType.PreciseTimer)
        self.pump.setInterval(16)
        self.pump.timeout.connect(self._drain)

    def start(self):
        if self.active:
            return
        self.active=True
        for name,fn in (("native-events",self._listen),("native-requests",self._run)):
            thread=threading.Thread(target=fn,daemon=True,name=name)
            self.threads.append(thread)
            thread.start()
        self.pump.start()
        self.refresh()

    def close(self):
        if self.stop.is_set():
            return
        self.pump.stop()
        self.stop.set()
        self.active=False
        for t in self.threads:
            if t.is_alive() and t is not threading.current_thread():
                t.join(timeout=1.3)
        self.threads=[]

    def _enqueue(self,op,body=None,done=None,failed=None):
        if self.stop.is_set():
            return False
        try:
            self.work.put_nowait((op,body,done,failed))
            return True
        except queue.Full:
            if failed:
                failed("요청이 밀렸어요. 잠시 후 다시 시도해 주세요.")
            return False

    def request(self,action,data=None,done=None,failed=None):
        return self._enqueue("action",{**(data or {}),"action":action},done,failed)

    def ready(self):
        self.displayed=True
        self._enqueue("ready")

    def refresh(self):
        if self.waiting:
            self.dirty=True
        elif self.active:
            self.waiting=self._enqueue("state")

    def _emit(self,*event):
        while not self.stop.is_set():
            try:
                self.inbox.put(event,timeout=.1)
                return
            except queue.Full:
                continue

    def _listen(self):
        while not self.stop.is_set():
            try:
                for event in self.transport.events(self.stop):
                    if self.stop.is_set():
                        break
                    self._emit("event",event,None,None,None)
            except Exception:
                pass
            if not self.stop.is_set():
                self._emit("offline",None,None,None,"기기 서비스와 다시 연결하고 있어요.")
                self.stop.wait(.9)

    def _run(self):
        while not self.stop.is_set():
            try:
                op,body,done,failed=self.work.get(timeout=.2)
            except queue.Empty:
                continue
            desc=None
            try:
                reply=self.transport.request(op,body)
                if not isinstance(reply,dict):
                    raise ValueError()
                if reply.get("ok") is False:
                    desc=reply.get("message") or "작업을 처리할 수 없어요."
            except Problem as exc:
                reply,desc=None,str(exc)
            except Exception:
                reply,desc=None,"기기와 통신하지 못했어요."
            self._emit(op,reply,done,failed,desc)
            if op=="action" and body["action"] not in ("pcm","played","wifi_scan","discover","test_api"):
                self._emit("refresh",None,None,None,None)

    def _disconnected(self):
        if self.connected or not self.next_check:
            self.event.emit({"type":"disconnected"})
        self.connected=False
        self.next_check=time.monotonic()+1.4

    def _drain(self):
        for _ in range(90):
            if not self.active:
                break
            try:
                op,data,done,failed,desc=self.inbox.get_nowait()
            except queue.Empty:
                break
            if op=="offline":
                self._disconnected()
            elif op=="event":
                if data.get("type")=="refresh":
                    self.refresh()
                else:
                    self.event.emit(data)
            elif op=="refresh":
                self.refresh()
            elif op=="state":
                self.waiting=False
                if desc or "config" not in data:
                    self._disconnected()
                else:
                    if not self.connected and self.displayed:
                        self.ready()
                    self.connected=True
                    self.last_state=time.monotonic()
                    self.next_check=self.last_state+20
                    self.stateChanged.emit(data)
                if self.dirty:
                    self.dirty=False
                    self.refresh()
            elif desc:
                if failed:
                    failed(desc)
                elif op=="action":
                    self.event.emit({"type":"error","message":desc})
            elif done:
                done(data)
        if self.active and not self.waiting and time.monotonic()>=self.next_check:
            self.refresh()
