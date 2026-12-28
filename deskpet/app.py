"""Momo service orchestration. UI and hardware share one local capability boundary."""
from __future__ import annotations

from collections import deque
import contextlib
import json
from pathlib import Path
import queue
import secrets
import sqlite3
import threading
import time

from . import VERSION, Problem
from .agent_tools import (READ, WRITE, SECRET, PII, UNSUPPORTED, EXTERNAL_ACTION, bind_change, description,
                          destinations, evidence, safe_query)
from .budget import Ledger, MODEL, now
from .hardware import Hardware
from .mcp_search import Search, SearchError, APP_PROVIDERS
from .planner import Planner, PlannerError
from .realtime import Realtime, check_api
from .settings import Settings, PROVIDERS

PUBLIC_ERRORS = (Problem, PlannerError, SearchError)


class Cancelled(Problem):
    pass


class UnavailableNotebook:
    """Preserve a failed SQLite file. Never silently initialise a replacement."""
    def list(self,*a,**kw):
        return []
    def due(self):
        return []
    def parse(self,text):
        return []
    def execute(self,*a,**kw):
        raise PlannerError("수첩 무결성을 확인할 수 없어 저장과 조회를 중지했어요.")
    get = execute
    ack = execute
    def close(self):
        pass
    clear_context = close


class EventHub:
    def __init__(self):
        self.streams = set()
        self.lock = threading.Lock()

    @contextlib.contextmanager
    def subscribe(self):
        s = queue.Queue(maxsize=160)
        with self.lock:
            if len(self.streams)>=5:
                raise Problem("열린 모모 창이 너무 많아요.")
            self.streams.add(s)
        try:
            yield s
        finally:
            with self.lock:
                self.streams.discard(s)

    def publish(self, name, **fields):
        event = {"type":name, **fields}
        with self.lock:
            for s in list(self.streams):
                try:
                    s.put_nowait(event)
                except queue.Full:
                    # Retain bounded memory if a paused display stops consuming audio.
                    self.streams.discard(s)
                    while not s.empty():
                        with contextlib.suppress(queue.Empty):
                            s.get_nowait()
                    s.put_nowait(None)


class DeskPet:
    def __init__(self, home, *, simulator=True, hardware=None, realtime=Realtime):
        self.home = Path(home)
        self.settings = Settings(home)
        self.lock = threading.RLock()
        self.commands = threading.RLock()
        self.device = hardware or Hardware(home, simulator)
        self.simulator = self.device.simulator
        self.realtime = realtime
        self.hub = EventHub()
        self.emit = self.hub.publish
        self.shutdown = threading.Event()
        self.cancelled = threading.Event()
        self.history = deque(maxlen=32)
        self.pairs = deque(maxlen=5)
        self.pending = self.decision = self.engine = self.worker = None
        self.status = "idle"
        self.voice = self.busy = self.camera_active = False
        self.threads = []
        self.search = self._search()
        self.last_alerts = set()
        self.ledger = None
        try:
            self.planner = Planner(self.home/"notebook.sqlite3")
        except PlannerError:
            self.planner = UnavailableNotebook()
            self.settings.warning = "수첩 무결성 오류 · 원본을 보존했어요. 복구 전에는 수첩과 알림이 동작하지 않아요."
        self.notebook_available = not isinstance(self.planner,UnavailableNotebook)
        try:
            self.ledger = Ledger(self.home/"usage.sqlite3")
        except (sqlite3.Error,Problem):
            self.settings.warning = (self.settings.warning+" 사용량 장부를 열 수 없어 유료 AI를 껐어요.").strip()

    def _search(self):
        cfg, keys = self.settings.public(), self.settings.credentials()
        # Registration alone never opts a server into fallback.
        enabled = APP_PROVIDERS if cfg["provider"]=="auto" else [cfg["provider"]]
        return Search(keys.get("tavily",""), keys.get("exa",""), cfg["servers"],
                      enabled=enabled)

    def start(self):
        self.device.watch(self.touch)
        for target in (self._monitor,self._schedule):
            thread = threading.Thread(target=target, daemon=True, name="deskpet-"+target.__name__)
            self.threads.append(thread)
            thread.start()

    def close(self):
        self.shutdown.set()
        self.stop()
        for t in [self.worker]+self.threads:
            if t and t.is_alive() and t!=threading.current_thread():
                t.join(2)
        self.device.close()
        self.planner.close()

    def _monitor(self):
        rounds = 0
        while not self.shutdown.is_set():
            was = (self.device.online, self.device.wifi)
            try:
                self.device.refresh(probe_camera=rounds%20==0)
                if rounds%10 == 0 and not self.device.button:
                    self.device.watch(self.touch)
                if (self.device.online,self.device.wifi)!=was:
                    self.emit("refresh")
                if rounds == 0 and not self.simulator:
                    self.device.brightness(self.settings.public()["brightness"])
            except (OSError, Problem):
                pass
            rounds += 1
            self.shutdown.wait(6)

    def _schedule(self):
        while not self.shutdown.is_set():
            try:
                self.tick()
            except (sqlite3.Error, OSError, PlannerError):
                self.emit("error",message="알림 저장소를 확인해 주세요.")
                self.shutdown.wait(5)
            self.shutdown.wait(1)

    def tick(self):
        with self.lock:
            if self.pending and self.expiry < time.monotonic():
                self._cancel_pending()
        alerts = self.planner.due()
        ids = {a["id"] for a in alerts}
        new = [a for a in alerts if a["id"] not in self.last_alerts]
        self.last_alerts = ids
        if new:
            if self.settings.setup:
                self.emit("alert",alert=new[0])
            self.emit("refresh")

    def touch(self):
        if self.settings.setup and not self.pending:
            self.emit("touch")

    def phase(self, phase):
        self.status = phase
        self.emit("phase",phase=phase)

    def user(self, text):
        with self.lock:
            self.history.append({"role":"user","text":text})
        self.emit("refresh")

    def replace_question(self, text):
        if text:
            with self.lock:
                if self.history and self.history[-1].get("text")=="음성 질문":
                    self.history[-1] = {"role":"user","text":text}
            self.emit("refresh")

    def remember(self, question, answer):
        if question and answer:
            with self.lock:
                self.pairs.append((question,answer))

    def context(self):
        with self.lock:
            return list(self.pairs)

    def reply(self, text, sources=None):
        self.ensure_active()
        with self.lock:
            self.history.append({"role":"assistant","text":text,"sources":sources or []})
        self.emit("done",text=text,sources=sources or [])

    def state(self):
        try:
            budget = self.ledger.summary() if self.ledger else None
        except Problem:
            budget = None
        if not budget:
            budget = dict(month=now().strftime("%Y-%m"),model=MODEL,limit=100,estimated=0,
                          reserved=0,tokens=0,warning="사용 기록 오류로 AI가 중지됐어요.")
        cfg = self.settings.public()
        items = self.planner.list()
        alerts = self.planner.due()
        with self.lock:
            return dict(version=VERSION,simulator=self.simulator,setup=self.settings.setup,
                        simulatedOffline=self.device.offline,notebookAvailable=self.notebook_available,
                        config=cfg,online=self.device.online,phase=self.status,
                        voice=self.voice,busy=self.busy,cameraActive=self.camera_active,
                        wifi=self.device.wifi,ip=self.device.ip,health=self.device.health(),
                        budget=budget,items=items,alerts=alerts,pending=self.pending,
                        history=list(self.history),warning=self.settings.warning)

    def ensure_active(self):
        if self.cancelled.is_set() or self.shutdown.is_set():
            raise Cancelled("요청을 중단했어요.")

    def _defer(self, title, detail, kind, on_decide):
        with self.lock:
            if self.pending:
                raise Problem("먼저 화면에 표시된 요청을 확인해 주세요.")
            self.expiry = time.monotonic()+90
            self.pending = dict(id=secrets.token_urlsafe(18),title=title,detail=detail,
                                kind=kind,expires=int(time.time())+90)
            self.decision = on_decide
            self.emit("confirm",pending=self.pending)
            return {"pending":self.pending}

    def _cancel_pending(self):
        # Caller holds lock. A decline never performs device/record actions.
        if self.pending:
            fn = self.decision
            self.pending = self.decision = None
            fn(False)
            self.emit("refresh")

    def confirm(self, ident, allow):
        with self.lock:
            if self.pending and self.expiry < time.monotonic():
                self._cancel_pending()
            if (not self.pending or type(allow) is not bool or not isinstance(ident,str)
                    or self.pending["id"]!=ident):
                raise Problem("만료됐거나 이미 처리한 확인 요청이에요.")
            fn = self.decision
            self.pending = self.decision = None
        try:
            return fn(allow) or {}
        finally:
            self.emit("refresh")

    def defer(self, title, detail, kind, on_accept):
        return self._defer(title,detail,kind,lambda yes:on_accept() if yes else {"message":"취소했어요."})

    def approve(self,title,detail,kind):
        done = threading.Event()
        result = []
        def answer(yes):
            result.append(yes)
            done.set()
        with self.lock:
            self.ensure_active()
            self._defer(title,detail,kind,answer)
        while not done.wait(.25):
            self.ensure_active()
            if time.monotonic()>self.expiry:
                with self.lock:
                    if self.decision is answer:
                        self._cancel_pending()
        self.ensure_active()
        return bool(result and result[0])

    def stop(self):
        with self.lock:
            self.cancelled.set()
            self._cancel_pending()
            self.emit("interrupt")

    def _run(self, job):
        try:
            job()
        except Cancelled:
            pass
        except Exception as exc:
            message = str(exc) if isinstance(exc,PUBLIC_ERRORS) else "요청을 처리하지 못했어요. 수첩을 확인해 주세요."
            if isinstance(exc,SearchError) and exc.diagnostics:
                message = " · ".join(f"{x['provider']} {x['message']}" for x in exc.diagnostics)
            if not self.cancelled.is_set():
                turn = getattr(self.engine,"current",None)
                if turn and turn.receipts:
                    message += "\n이미 반영한 내용\n" + "\n".join(turn.receipts)
                if isinstance(exc,SearchError):
                    message += "\n검색 자료가 없어 추정해서 답하지 않았어요."
                with self.lock:
                    self.history.append(dict(role="assistant",text=message))
                self.emit("error",message=message)
        finally:
            with self.lock:
                if self.voice:
                    self.emit("voice",active=False)
                self.voice = self.busy = False
                self.engine = None
                self.phase("idle")
                self.emit("refresh")

    def launch(self, job, *, voice=False):
        with self.lock:
            if self.busy or self.pending or self.shutdown.is_set():
                raise Problem("진행 중인 작업이 있어요.")
            self.cancelled.clear()
            self.busy = True
            self.voice = voice
            if voice:
                self.emit("voice", active=True)
            self.worker = threading.Thread(target=self._run,args=(job,),daemon=True,name="deskpet-job")
            self.worker.start()
        return {}

    def require_cloud(self, voice=False):
        cfg = self.settings.public()
        if not self.ledger:
            raise Problem("사용량 장부를 확인하기 전에는 AI를 사용할 수 없어요.")
        if not cfg["openai"] or not cfg["share"]:
            raise Problem("이 요청은 설정에서 OpenAI 키와 대화 전송 동의가 필요해요. 수첩과 알림은 오프라인으로 쓸 수 있어요.")
        if voice and not cfg["mic"]:
            raise Problem("설정에서 마이크를 허용해 주세요.")
        if self.device.offline:
            raise Problem("시뮬레이터가 오프라인이에요. 로컬 수첩을 사용할 수 있어요.")

    def chat(self, text):
        if not isinstance(text,str) or not 1<=len(text.strip())<=1800:
            raise Problem("대화 내용을 1~1800자로 입력해 주세요.")
        q = text.strip()
        if SECRET.search(q) or any(k in q for k in self.settings.credentials().values() if k):
            raise Problem("대화에 비밀번호나 API 키를 입력하지 마세요.")
        self.user(q)
        if UNSUPPORTED.search(q):
            raise Problem("모모는 결제, 송금이나 외부 메시지 발송을 지원하지 않아요.")
        if not self.notebook_available and any(x in q for x in ("수첩","일정","알림","기억","등록","알람","타이머","메모","할 일","미팅")):
            raise PlannerError("손상된 수첩을 복구한 뒤 다시 요청해 주세요. 이 요청은 외부로 보내지 않았어요.")
        self.phase("thinking")
        plan = self.planner.parse(q)
        if plan:
            result = []
            for op in plan:
                self.ensure_active()
                name, args = op["name"], op["arguments"]
                data, before = bind_change(self.planner,name,args)
                if name=="desk_action" and data.get("action")=="delete":
                    if not self.approve("수첩에서 삭제할까요?",before+"\n반복 항목은 전체가 삭제돼요.","delete"):
                        raise Problem("삭제를 취소했어요.")
                self.ensure_active()
                result.append(self.planner.execute(name,data)["message"])
                self.emit("refresh")
            self.reply("\n".join(result))
            return
        if EXTERNAL_ACTION.search(q):
            raise Problem("외부 예약, 연락, 전송은 지원하지 않아요. 수첩에 남기려면 일정이나 메모로 요청해 주세요.")
        self.require_cloud()
        if PII.search(q):
            if not self.approve("개인정보가 포함될 수 있어요. OpenAI에 보낼까요?",q,"share"):
                raise Problem("대화를 외부로 보내지 않았어요.")
        self.engine = self.realtime(self,q)
        self.engine.run()

    def voice_job(self):
        self.require_cloud(True)
        self.engine = self.realtime(self)
        self.engine.run()

    def direct_search(self, raw):
        q = safe_query(raw, self.settings.credentials().values())
        search, provider = self.search, self.settings.public()["provider"]
        recipients = destinations(search,provider)
        if self.device.offline:
            raise Problem("오프라인에서는 검색할 수 없어요.")
        if not self.approve("공개 정보를 검색할까요?", f"{recipients} MCP\n{q}\nOpenAI 대화 모델로는 보내지 않아요.", "search"):
            raise Problem("검색을 취소했어요.")
        self.user(q)
        self.phase("searching")
        result = search.search(q, provider)
        self.ensure_active()
        warning = evidence(result)
        lines = [f"{result['provider']} 검색 · 자료 {len(result['sources'])}건 · 조회 {result['checked_at'][:16].replace('T',' ')} KST"]
        for d in result.get("diagnostics",[]):
            lines.append(f"{d['provider']} · {d['message']}")
        if warning:
            lines.append(warning)
        self.reply("\n".join(lines),result["sources"])

    def planner_action(self, name, args):
        if name not in READ|WRITE or not isinstance(args,dict):
            raise Problem("수첩 작업을 확인해 주세요.")
        data, before = bind_change(self.planner,name,args)
        def apply():
            r = self.planner.execute(name,data)
            self.emit("refresh")
            return r
        if name=="desk_action" and data.get("action")=="delete":
            return self.defer("수첩에서 삭제할까요?",before+"\n반복 항목은 전체가 삭제돼요.","delete",apply)
        return apply()

    def photo(self):
        if not self.settings.public()["camera"]:
            raise Problem("카메라 허용이 꺼져 있어요.")
        self.camera_active = True
        self.emit("camera",active=True)
        try:
            encoded = self.device.photo()
            if self.settings.public()["camera"]:
                self.emit("photo",jpeg=encoded)
        finally:
            self.camera_active = False
            self.emit("camera",active=False)
        return {}

    def update_settings(self, values, internal=False):
        self.settings.validate(values,internal=internal)
        light_error = False
        if "brightness" in values:
            try:
                self.device.brightness(values["brightness"])
            except Problem:
                light_error = True
        self.settings.change(values,internal=internal)
        if "servers" in values or "provider" in values:
            self.search = self._search()
        if values.get("share") is False:
            self.pairs.clear()
        self.emit("refresh")
        return {"message":"설정을 저장했지만 백라이트는 조절할 수 없어요." if light_error else "설정을 저장했어요."}

    def do_action(self, d):
        with self.commands:
            return self._action(d)

    def _action(self, d):
        if not isinstance(d,dict) or not isinstance(d.get("action"),str):
            raise Problem("요청 형식이 맞지 않아요.")
        action = d["action"]
        if action == "confirm":
            return self.confirm(d.get("id"),d.get("allow"))
        if action == "ack":
            if not self.planner.ack(d.get("id")):
                raise Problem("확인할 알림이 없어요.")
            self.emit("refresh")
            return {}
        if action == "stop" or action == "voice_stop":
            engine = self.engine
            if self.voice and engine and action=="stop" and not self.pending and not engine.hold:
                engine.cancel.set()
            elif action=="stop" or self.voice:
                self.stop()
            return {}
        if action in ("pcm","played"):
            engine = self.engine
            if not self.voice or not engine or self.cancelled.is_set():
                return {"ignored":True}
            if action=="pcm":
                if not self.pending and not engine.hold and self.settings.public()["mic"]:
                    engine.put(d.get("pcm"))
            elif type(d.get("ms")) in (int,float):
                engine.played.put_nowait(max(0,min(70000,int(d["ms"]))))
            return {}
        if action=="touch":
            self.touch()
            return {}
        if action=="settings" and isinstance(d.get("values"),dict):
            opts = d["values"]
            if opts and all(k in ("mic","share","camera") and v is False for k,v in opts.items()):
                self.stop()
                return self.update_settings(opts)
        if self.pending:
            raise Problem("먼저 확인창에서 선택해 주세요.")
        if action=="planner":
            return self.planner_action(d.get("name"),d.get("arguments"))
        if self.busy:
            raise Problem("진행 중인 작업을 마치거나 중지해 주세요.")
        if action=="setup":
            self.settings.change({},setup=True)
        elif action=="settings":
            return self.update_settings(d.get("values"))
        elif action=="key":
            p, value = d.get("provider"), d.get("value")
            self.settings._validate_key(p,value)
            if p!="openai" and value.lower().startswith("sk-") or p=="exa" and value.lower().startswith("tvly-"):
                raise Problem("제공처에 맞는 키를 등록해 주세요.")
            def set_key():
                self.settings.key(p,value)
                self.search = self._search()
                if p=="openai":
                    self.pairs.clear()
                self.emit("refresh")
                return {"message":"키를 저장했어요." if value else "키를 해제했어요."}
            if self.settings.public().get(p):
                return self.defer("기존 키를 변경할까요?",p + (" 키 교체" if value else " 키 삭제"),"key",set_key)
            return set_key()
        elif action=="wifi_scan":
            return {"networks":self.device.scan()}
        elif action=="wifi":
            self.device.connect(d.get("ssid"),d.get("password",""))
            self.emit("refresh")
            return {"message":"모의 연결 완료" if self.simulator else "Wi-Fi가 연결됐어요."}
        elif action=="test_api":
            return {"message":check_api(self.settings.credentials().get("openai"))}
        elif action=="discover":
            return {"tools":self.search.discover(self.settings.public()["provider"])}
        elif action in ("mcp_add","mcp_remove"):
            cfg = self.settings.public()
            name = d.get("name")
            if action=="mcp_add":
                spec = {k:d.get(k) for k in ("name","url","tools")}
                if d.get("field"):
                    spec["field"] = d["field"]
                update = {"servers":cfg["servers"]+[spec]}
            else:
                if name not in [s["name"] for s in cfg["servers"]]:
                    raise Problem("등록한 서버 이름을 확인해 주세요.")
                update = {"servers":[s for s in cfg["servers"] if s["name"]!=name]}
                if cfg["provider"]==name:
                    update["provider"]="auto"
            self.settings.validate(update,internal=True)
            return self.defer("검색 서버를 등록할까요?" if action=="mcp_add" else "검색 서버를 지울까요?",
                              json.dumps(spec,ensure_ascii=False) if action=="mcp_add" else name,
                              "mcp",lambda:self.update_settings(update,True))
        elif action=="search":
            return self.launch(lambda:self.direct_search(d.get("query")))
        elif action=="chat":
            return self.launch(lambda:self.chat(d.get("text")))
        elif action=="voice_start":
            self.require_cloud(True)
            return self.launch(self.voice_job,voice=True)
        elif action=="clear":
            def clear():
                with self.lock:
                    self.pairs.clear()
                    self.history.clear()
                self.planner.clear_context()
                return {"message":"대화를 지웠어요."}
            return self.defer("대화를 지울까요?","현재 대화와 참조를 지워요. 수첩과 사용량 기록은 유지해요.","delete",clear)
        elif action=="power":
            mode = d.get("mode")
            if mode not in ("poweroff","reboot"):
                raise Problem("전원 작업을 확인해 주세요.")
            title = "다시 시작할까요?" if mode=="reboot" else "모모를 종료할까요?"
            def power():
                self.device.power(mode)
                return {"message":"시뮬레이션만 했어요. PC 전원은 그대로예요." if self.simulator else "전원 요청을 전달했어요."}
            return self.defer(title,"PC에서는 모의 실행만 해요." if self.simulator else "열려 있는 대화는 종료돼요.","power",power)
        elif action=="photo":
            if not self.settings.public()["camera"]:
                raise Problem("먼저 설정에서 카메라를 허용하세요.")
            return self.defer("사진 한 장을 촬영할까요?","화면에서만 확인해요. 파일로 저장하거나 외부로 보내지 않아요.","photo",self.photo)
        elif action=="backup":
            return {"backup":self.settings.backup(),"message":"기기 설정을 백업했어요. 인증정보와 수첩은 제외했어요."}
        elif action=="restore":
            opts = self.settings.load_backup(d.get("backup"))
            return self.defer("설정을 복원할까요?", "음량·밝기·회전·알림·음성 출력을 복원해요. 마이크·카메라·AI 전송은 꺼져요.",
                              "restore",lambda:self.update_settings(opts))
        elif action=="simulate_network" and self.simulator and type(d.get("offline")) is bool:
            self.device.offline = d["offline"]
            self.device.refresh()
        else:
            raise Problem("지원하지 않는 요청이에요.")
        self.emit("refresh")
        return {}
