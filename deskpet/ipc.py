"""DeskPet OS native IPC. No HTTP listener, TCP control port or network UI."""
from __future__ import annotations

import contextlib
import json
import os
from pathlib import Path
import queue
import secrets
import signal
import socket
import stat
import struct
import threading
import time

from . import VERSION, Problem
from .app import PUBLIC_ERRORS

PANEL_SOCKET = "/run/deskpet-session/momo.sock"
MAX_IN = 65536
MAX_OUT = 12 << 20
MAX_EVENT = 3 << 20


class LinkError(Problem):
    pass


def encode(data):
    return json.dumps(data, ensure_ascii=False, allow_nan=False,
                      separators=(",",":")).encode("utf8") + b"\n"


def _bad(_):
    raise ValueError()


def _fields(pairs):
    keys={}
    for k,v in pairs:
        if k in keys:
            raise ValueError()
        keys[k]=v
    return keys


def message(stream, limit):
    raw=stream.readline(limit+1)
    if not raw:
        raise EOFError()
    if not raw.endswith(b"\n") or len(raw)>limit:
        raise ValueError()
    data=json.loads(raw.decode("utf8"),parse_constant=_bad,object_pairs_hook=_fields)
    if not isinstance(data,dict):
        raise ValueError()
    encode(data)  # also rejects invalid UTF-8 surrogate escapes
    return data


def response(app,body):
    try:
        if not isinstance(body,dict) or len(encode(body))>MAX_IN:
            raise Problem("요청 크기와 입력 형식을 확인해 주세요.")
        return {"ok":True,**app.do_action(body)}
    except PUBLIC_ERRORS as exc:
        return {"ok":False,"message":str(exc)}
    except (TypeError,KeyError,ValueError,RecursionError,OverflowError):
        return {"ok":False,"message":"입력 형식을 확인해 주세요."}
    except Exception:
        return {"ok":False,"message":"처리에 실패했어요. 기기 상태를 확인해 주세요."}


class Direct:
    """In-process endpoint used only by the standalone desktop simulator."""
    def __init__(self,app):
        self.app=app
        self.display=False
        self.instance=secrets.token_hex(8)

    def request(self,op,body=None):
        if op=="state":
            return self.app.state()
        if op=="action":
            return response(self.app,body)
        if op=="ready":
            self.display=True
            return {"ok":True}
        if op=="health":
            return dict(ok=True,version=VERSION,instance=self.instance,display=self.display,
                        rotation=self.app.settings.public()["rotation"])
        raise LinkError("지원하지 않는 작업이에요.")

    def events(self,stop):
        with self.app.hub.subscribe() as q:
            yield {"type":"refresh"}
            while not stop.is_set() and not self.app.shutdown.is_set():
                try:
                    data=q.get(timeout=.25)
                except queue.Empty:
                    continue
                if data is None:
                    break
                yield data


class Client:
    """Length-bounded requests and events over a private SOCK_STREAM pathname."""
    def __init__(self,path=PANEL_SOCKET):
        self.path=str(path)

    @contextlib.contextmanager
    def _connected(self,timeout=8):
        try:
            with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as conn:
                conn.settimeout(timeout)
                conn.connect(self.path)
                with conn.makefile("rb") as stream:
                    yield conn,stream
        except (OSError,ValueError,EOFError,RecursionError):
            raise LinkError("모모 서비스에 연결할 수 없어요.") from None

    def request(self,op,body=None):
        data={"op":op}
        if body is not None:
            data["body"]=body
        line=encode(data)
        if len(line)>MAX_IN:
            raise LinkError("요청이 너무 길어요.")
        timeout=3 if op=="health" else 14 if op=="state" else 52
        with self._connected(timeout) as (sock,stream):
            sock.sendall(line)
            return message(stream,MAX_OUT)

    def events(self,stop):
        with self._connected(8) as (sock,stream):
            sock.sendall(encode(dict(op="events")))
            while not stop.is_set():
                payload=message(stream,MAX_EVENT)
                if payload.get("type")=="ping":
                    continue
                if "type" not in payload:
                    raise LinkError("이벤트 연결을 확인해 주세요.")
                yield payload


class NativeService:
    """One service UID and its authenticated display UID on the same Linux host."""
    def __init__(self,app,path=PANEL_SOCKET,*,allowed=None,display_uid=None):
        self.app=app
        self.path=Path(path)
        self.instance=secrets.token_hex(8)
        if allowed is None:
            import pwd
            display_uid=pwd.getpwnam("deskpet-display").pw_uid
            allowed=(display_uid,0,os.geteuid())
        self.allowed=frozenset(allowed)
        self.display_uid=display_uid
        self.ready_at=0.0
        self.stopping=threading.Event()
        self.slots=threading.BoundedSemaphore(16)
        self.bound=threading.Event()
        self.events_lock=threading.Lock()
        self.subscribers=0

    def status(self):
        return dict(ok=not self.stopping.is_set(),version=VERSION,instance=self.instance,
                    display=self.ready_at>0 and time.monotonic()-self.ready_at<125,
                    rotation=self.app.settings.public()["rotation"])

    def dispatch(self, req, uid):
        if uid not in self.allowed:
            raise PermissionError()
        op=req.get("op")
        if op=="action" and set(req)=={"op","body"}:
            return response(self.app,req["body"])
        if set(req)!={"op"}:
            raise ValueError()
        if op=="health":
            return self.status()
        if op=="state":
            if uid==self.display_uid and self.ready_at:
                self.ready_at=time.monotonic()
            return self.app.state()
        if op=="ready" and uid==self.display_uid:
            self.ready_at=time.monotonic()
            return {"ok":True}
        raise ValueError()

    def _stream(self,conn,uid):
        is_display=uid==self.display_uid
        if is_display:
            with self.events_lock:
                self.subscribers+=1
        try:
            with self.app.hub.subscribe() as q:
                conn.sendall(encode({"type":"refresh"}))
                while not self.stopping.is_set():
                    try:
                        data=q.get(timeout=1)
                    except queue.Empty:
                        data={"type":"ping"}
                    if data is None:
                        return
                    payload=encode(data)
                    if len(payload)>MAX_EVENT:
                        return
                    conn.sendall(payload)
        finally:
            if is_display:
                with self.events_lock:
                    self.subscribers-=1
                    if self.subscribers==0:
                        self.ready_at=0
                        if self.app.voice or self.app.pending:
                            self.app.stop()

    def _handle(self,conn):
        try:
            with conn:
                conn.settimeout(7)
                _,uid,_=struct.unpack("3i",conn.getsockopt(socket.SOL_SOCKET,socket.SO_PEERCRED,12))
                if uid not in self.allowed:
                    return
                try:
                    with conn.makefile("rb") as stream:
                        req=message(stream,MAX_IN)
                        if req=={"op":"events"}:
                            self._stream(conn,uid)
                            return
                        answer=encode(self.dispatch(req,uid))
                        if len(answer)>MAX_OUT:
                            raise ValueError()
                except (ValueError,KeyError,TypeError,OverflowError,RecursionError,Problem):
                    answer=encode({"ok":False,"message":"기기 요청을 확인해 주세요."})
                conn.sendall(answer)
        except (OSError,EOFError,TimeoutError):
            pass
        except Exception:
            # Do not write credentials, PCM, record contents or HTTP exceptions to logs.
            pass
        finally:
            self.slots.release()

    def close(self):
        self.stopping.set()

    def serve(self):
        if self.path.is_symlink():
            raise Problem("전용 소켓 경로를 확인해 주세요.")
        if self.path.exists():
            old=self.path.lstat()
            if not stat.S_ISSOCK(old.st_mode) or old.st_uid!=os.geteuid():
                raise Problem("지정한 전용 소켓을 교체할 수 없어요.")
            # The process lock has already been acquired in __main__.
            self.path.unlink()
        with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as listener:
            listener.bind(str(self.path))
            try:
                os.chmod(self.path,0o660)
                listener.listen(16)
                listener.settimeout(.4)
                self.bound.set()
                while not self.stopping.is_set():
                    try:
                        conn,_=listener.accept()
                    except TimeoutError:
                        continue
                    if not self.slots.acquire(blocking=False):
                        conn.close()
                        continue
                    try:
                        threading.Thread(target=self._handle,args=(conn,),daemon=True,
                                         name="deskpet-ipc").start()
                    except RuntimeError:
                        self.slots.release()
                        conn.close()
            finally:
                self.stopping.set()
                self.path.unlink(missing_ok=True)
