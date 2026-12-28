"""Realtime GA client. One bounded conversation; never replay an in-flight request."""
from __future__ import annotations

import base64
import binascii
import copy
import json
import queue
import threading
import time
import urllib.request
import urllib.error
from collections import deque

from . import Problem
from .agent_tools import Turn, TOOLS, WRITE, WRITE_INTENT, instructions
from .budget import MODEL, TRANSCRIBE, VOICE_SECONDS, MAX_OUTPUT, RESPONSE_HOLD
from websockets.sync.client import connect
from websockets.exceptions import ConnectionClosed, InvalidStatus, WebSocketException

URL = "wss://api.openai.com/v1/realtime?model=" + MODEL
PCM = {"type":"audio/pcm", "rate":24000}


def session(voice, speak, allowed=None):
    inp = {"format":PCM, "turn_detection":None}
    if voice:
        inp.update(turn_detection={"type":"server_vad","threshold":0.52,
                                   "prefix_padding_ms":320,"silence_duration_ms":650,
                                   "create_response":False, "interrupt_response":False},
                   noise_reduction={"type":"far_field"},
                   transcription={"model":TRANSCRIBE, "languages":["ko"]})
    tools = copy.deepcopy(TOOLS)
    if isinstance(allowed, (tuple,list)) and allowed:
        item = next(t for t in tools if t["name"]=="web_search")
        item["parameters"]["properties"]["tool"]["enum"] = list(dict.fromkeys(allowed))
    return dict(type="realtime", instructions=instructions(), tools=tools, tool_choice="auto",
                max_output_tokens=MAX_OUTPUT, output_modalities=["audio" if speak else "text"],
                audio={"input":inp,"output":{"format":PCM, "voice":"marin"}})


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kw):
        return None


def check_api(key):
    """Non-generating model metadata request; a 200 isn't a successful voice turn."""
    if not key:
        raise Problem("먼저 OpenAI API 키를 등록해 주세요.")
    op = urllib.request.build_opener(NoRedirect, urllib.request.ProxyHandler({}))
    req = urllib.request.Request("https://api.openai.com/v1/models/"+MODEL,
                                 headers={"Authorization":"Bearer "+key})
    try:
        with op.open(req,timeout=9) as response:
            data = json.loads(response.read(16384))
            if data.get("id") != MODEL:
                raise Problem("모델 접근 여부를 확인할 수 없어요.")
    except urllib.error.HTTPError as exc:
        raise Problem(http_error(exc.code)) from None
    except (ValueError,OSError,AttributeError):
        raise Problem("OpenAI 모델 정보를 읽지 못했어요. 연결을 확인해 주세요.") from None
    return "모델 조회 성공 · 음성 생성은 실행하지 않았어요."


def http_error(code):
    return {401:"OpenAI 인증에 실패했어요. 키를 확인해 주세요.",
            403:"프로젝트의 모델 사용 권한을 확인해 주세요.",
            404:"선택한 Realtime 모델에 접근할 수 없어요.",
            429:"OpenAI 사용 한도를 확인해 주세요."}.get(code, "OpenAI 연결 요청이 거절됐어요.")


def history_messages(pairs):
    # Rehydrate only approved cloud conversation text, never local notebook rows
    # or captured audio. Keep roles intact and bound the reconnect context.
    for q, a in list(pairs)[-5:]:
        if not q or not a:
            continue
        yield dict(type="message", role="user",content=[dict(type="input_text",text=q[:1400])])
        yield dict(type="message", role="assistant",content=[dict(type="output_text",text=a[:1600])])


def parse_event(raw):
    event = json.loads(raw)
    if not isinstance(event, dict) or not isinstance(event.get("type"),str):
        raise Problem("음성 서버 응답을 확인할 수 없어요.")
    if event["type"] == "error":
        code = (event.get("error") or {}).get("code")
        if code in ("invalid_api_key","insufficient_quota","rate_limit_exceeded"):
            raise Problem(http_error(401 if code=="invalid_api_key" else 429))
        if code == "response_cancel_not_active":
            return {"type":"noop"}
        raise Problem("Realtime 요청이 거절됐어요. 권한과 음성 모델을 확인해 주세요.")
    return event


class Realtime:
    def __init__(self, app, text=None, *, dial=connect):
        self.app, self.text, self.dial = app, text, dial
        self.voice = text is None
        self.speak = app.settings.public()["audio"]
        self.audio = queue.Queue(maxsize=22)
        self.cancel = threading.Event()
        self.hold = False
        self.played = queue.SimpleQueue()
        self.active = False
        self.discard = False
        self.current = None
        self.ticket = None
        self.audio_ticket = None
        self.submitted = 0
        self.segments = set()
        self.charged = set()
        self.started = self.last_activity = time.monotonic()
        self.pending = deque(maxlen=4)
        self.transcripts = {}
        self.item = None
        self.truncate = None
        self.audio_n = 0
        self.output_id = None
        self.ready = False
        self.had_speech = False
        self.delta = ""
        self.first = True

    def put(self, data):
        if self.hold:
            return
        if not self.voice or not isinstance(data,str) or len(data)>48000:
            raise Problem("음성 입력 형식을 확인해 주세요.")
        try:
            raw = base64.b64decode(data,validate=True)
        except (ValueError,binascii.Error):
            raise Problem("음성 데이터를 읽지 못했어요.") from None
        if not 2 <= len(raw) <= 24000 or len(raw)%2:
            raise Problem("음성 데이터 크기를 확인해 주세요.")
        try:
            self.audio.put_nowait((data,len(raw)))
        except queue.Full:
            raise Problem("음성 전송이 지연돼 마이크를 멈췄어요.") from None

    def send(self, kind, **data):
        self.ws.send(json.dumps(dict(type=kind,**data),ensure_ascii=False,
                                allow_nan=False,separators=(",",":")))

    def response(self):
        self.app.ensure_active()
        if self.active or not self.current or self.step >= 7:
            raise Problem("작업 단계 한도에서 멈췄어요. 반영된 항목을 확인해 주세요.")
        needed = self.current.needed()
        choice = ({"type":"function","name":needed} if needed else
                  ("none" if self.step >= 6 or self.current.tool_count>=8 else "auto"))
        self.forced = needed
        self.review = bool(not self.current.question or WRITE_INTENT.search(self.current.question)
                           or self.current.receipts or self.current.sites or self.current.reviews
                           or self.current.personal_lookup())
        self.deferred_audio = []
        self.step += 1
        self.delta, self.audio_n, self.output_id = "", 0, None
        self.active = True
        self.discard = False
        self.app.phase("thinking")
        self.ticket = self.app.ledger.reserve()
        self.send("response.create", response={"instructions":instructions(), "tool_choice":choice,
                                              "output_modalities":["audio" if self.speak else "text"]})
        self.timeout = time.monotonic()+50

    def new_turn(self, question, item=None):
        self.step = 0
        self.item = item
        self.current = Turn(self.app, question, voice=self.voice)
        if self.voice:
            self.app.user(question or "음성 질문")
        self.response()

    def interrupt(self):
        if self.active and not self.discard:
            self.discard = True
            self.send("response.cancel")
            self.timeout = time.monotonic()+10
        if self.output_id and self.audio_n:
            self.truncate = (self.output_id, self.audio_n//48, time.monotonic()+1.0)
        self.output_id = None
        self.app.emit("interrupt")
        if self.voice:
            self.app.phase("listening")

    def completed(self, result):
        if not self.active:
            raise Problem("예상하지 않은 응답을 감지해 연결을 종료했어요.")
        self.active = False
        self.app.ledger.settle(self.ticket,result.get("usage"))
        self.ticket = None
        if self.discard:
            self.current = None
            self.discard = False
            return
        if result.get("status") != "completed":
            raise Problem("AI가 답변을 마치지 못했어요. 자동으로 다시 보내지 않아요.")
        rows = result.get("output") or []
        calls = [r for r in rows if r.get("type")=="function_call"]
        if self.forced and not any(c.get("name")==self.forced for c in calls):
            raise Problem("필요한 도구 실행이 확인되지 않아 멈췄어요.")
        if calls:
            if self.step>=7 or len(calls)+self.current.tool_count>8:
                raise Problem("도구 호출 한도에서 멈췄어요.")
            if len(calls)>1 and any(c.get("name") in WRITE for c in calls):
                raise Problem("검색·조회 결과를 확인한 다음 하나씩 변경할 수 있어요. 이번 요청은 적용하지 않았어요.")
            self.hold = self.voice
            if self.hold:
                self.app.emit("input_hold",active=True)
                with self.audio.mutex:
                    self.audio.queue.clear()
            try:
                for call in calls:
                    try:
                        args = json.loads(call.get("arguments",""))
                    except (ValueError,TypeError):
                        raise Problem("도구 입력을 읽을 수 없어 멈췄어요.") from None
                    data = self.current.execute(call.get("name"),args,call.get("call_id"))
                    self.app.ensure_active()
                    self.send("conversation.item.create", item={
                        "type":"function_call_output","call_id":call["call_id"],
                        "output":json.dumps(data,ensure_ascii=False,separators=(",",":"))})
            finally:
                if self.hold:
                    self.hold = False
                    self.app.emit("input_hold",active=False)
                    self.last_activity=time.monotonic()
            self.response()
            return
        text = self.delta or " ".join(c.get("transcript") or c.get("text","")
                                      for row in rows for c in row.get("content",[])).strip()
        if not text:
            raise Problem("빈 응답을 받았어요.")
        final = self.current.finish(text)
        # Buffered operation claims must match the verified local outcome.
        # Never replay contradictory audio or insert unverified prose into context.
        if self.deferred_audio and text in final:
            self.app.phase("speaking")
            for packet in self.deferred_audio:
                self.app.emit("audio",pcm=packet)
        elif self.deferred_audio:
            self.output_id=None
        self.app.reply(final,self.current.sites)
        self.app.remember(self.current.question,final)
        self.current = None
        self.last_activity = time.monotonic()
        self.first = False
        if self.voice:
            self.app.phase("listening")
        else:
            self.ready = True

    def event(self, e):
        kind = e["type"]
        if kind == "input_audio_buffer.speech_started":
            self.last_activity = time.monotonic()
            self.had_speech = True
            if self.active or self.output_id:
                self.interrupt()
            self.app.phase("listening")
        elif kind == "input_audio_buffer.committed":
            item = e["item_id"]
            if item in self.segments:
                return
            if len(self.segments) >= 50 or len(self.pending) >= 3:
                raise Problem("음성 대화가 길어져 종료했어요. 다시 시작해 주세요.")
            self.segments.add(item)
            self.pending.append((item,time.monotonic()+1.5))
            self.last_activity = time.monotonic()
            self.app.phase("thinking")
        elif kind == "conversation.item.input_audio_transcription.completed":
            item = e["item_id"]
            if item in self.transcripts:
                return
            transcript = str(e.get("transcript",""))[:2000].strip()
            self.transcripts[item] = transcript
            usage = e.get("usage") or {}
            if usage.get("type")=="duration" and type(usage.get("seconds")) in (float,int):
                self.app.ledger.transcription(self.audio_ticket,usage["seconds"])
                self.charged.add(item)
            if item==self.item and self.current:
                self.current.question = transcript
                self.app.replace_question(transcript)
            self.app.emit("transcript",text=transcript)
        elif kind == "conversation.item.input_audio_transcription.failed":
            self.transcripts[e["item_id"]] = ""
        elif kind == "response.done":
            self.completed(e["response"])
        elif self.active and not self.discard and not self.forced:
            if kind == "response.output_audio.delta":
                data = base64.b64decode(e["delta"],validate=True)
                self.output_id = e.get("item_id")
                if self.audio_n==0 and not self.review:
                    self.app.phase("speaking")
                self.audio_n += len(data)
                if self.audio_n > 48000*70:
                    raise Problem("음성 응답 길이 한도에서 재생을 멈췄어요.")
                if self.speak:
                    if self.review:
                        self.deferred_audio.append(e["delta"])
                    else:
                        self.app.emit("audio",pcm=e["delta"])
            elif kind in ("response.output_text.delta","response.output_audio_transcript.delta"):
                self.delta += e["delta"]
                if len(self.delta)>12000:
                    raise Problem("답변이 너무 길어 중지했어요.")
                # Text is published only after accounting and verification in completed().
            elif kind == "response.output_text.done":
                self.delta = e.get("text") or self.delta
            elif kind == "response.output_audio_transcript.done":
                self.delta = e.get("transcript") or self.delta

    def _pump_voice(self):
        stamp = time.monotonic()
        if self.cancel.is_set():
            self.cancel.clear()
            self.interrupt()
        while not self.played.empty():
            ms = self.played.get_nowait()
            if self.truncate:
                item, max_ms, _ = self.truncate
                self.send("conversation.item.truncate",item_id=item,content_index=0,
                          audio_end_ms=max(0,min(ms,max_ms)))
                self.truncate = None
        if self.truncate and stamp>self.truncate[2]:
            # Avoid continuing with unheard words if the client never acknowledged playback.
            self.send("conversation.item.truncate", item_id=self.truncate[0],content_index=0,audio_end_ms=0)
            self.truncate = None
        if self.pending and not self.active and not self.truncate:
            item, limit = self.pending[0]
            if item in self.transcripts or stamp>=limit:
                self.pending.popleft()
                self.new_turn(self.transcripts.get(item,""),item)
        if stamp-self.started > VOICE_SECONDS or self.start_month != self.app.ledger.month():
            raise Problem("음성 세션 시간이 끝났어요. 다시 시작해 주세요.")
        if not self.active and not self.pending and stamp-self.last_activity>55:
            self.ready = True
            return
        for _ in range(4):
            try:
                raw,n = self.audio.get_nowait()
            except queue.Empty:
                break
            if self.submitted+n > VOICE_SECONDS * 48000:
                raise Problem("음성 길이 한도에 도달했어요.")
            if not self.audio_ticket:
                self.audio_ticket = self.app.ledger.reserve(TRANSCRIBE)
            self.submitted += n
            self.send("input_audio_buffer.append",audio=raw)

    def run(self):
        key = self.app.settings.credentials().get("openai")
        config = self.app.settings.public()
        if not key or not config["share"] or self.voice and not config["mic"]:
            raise Problem("OpenAI 키와 대화 전송 동의를 확인해 주세요.")
        budget = self.app.ledger.summary()
        self.start_month = budget["month"]
        if (budget["estimated"]+budget["reserved"]+(RESPONSE_HOLD/1e6)+
                (.055 if self.voice else 0)) > budget["limit"]:
            raise Problem("월 예산 보호를 위해 외부 AI 요청을 중단했어요.")
        try:
            with self.dial(URL,additional_headers={"Authorization":"Bearer "+key},
                           compression=None,proxy=None,open_timeout=10,close_timeout=3,
                           max_size=2_000_000,ping_interval=16,ping_timeout=12) as ws:
                self.ws = ws
                self.app.ensure_active()
                allowed = self.app.search.permitted_names(config["provider"])
                self.send("session.update",session=session(self.voice,self.speak,allowed))
                end = time.monotonic()+12
                while True:
                    if time.monotonic()>end:
                        raise TimeoutError()
                    self.app.ensure_active()
                    e = parse_event(ws.recv(timeout=12))
                    if e["type"]=="session.updated":
                        actual=e.get("session") or {}
                        if self.voice:
                            audio=(actual.get("audio") or {}).get("input") or {}
                            vad=audio.get("turn_detection") or {}
                            if vad.get("create_response") is not False:
                                raise Problem("예산 보호 설정을 확인하지 못해 마이크를 중지했어요.")
                        break
                for msg in history_messages(self.app.context()):
                    self.send("conversation.item.create",item=msg)
                if self.voice:
                    self.app.phase("listening")
                else:
                    self.send("conversation.item.create",item={"type":"message","role":"user",
                              "content":[{"type":"input_text","text":self.text}]})
                    self.new_turn(self.text)
                while not self.ready:
                    self.app.ensure_active()
                    if self.voice:
                        self._pump_voice()
                    if self.active and time.monotonic()>self.timeout:
                        raise TimeoutError()
                    try:
                        raw = ws.recv(timeout=.07 if self.voice else .25)
                    except TimeoutError:
                        continue
                    self.event(parse_event(raw))
        except InvalidStatus as exc:
            raise Problem(http_error(exc.response.status_code)) from None
        except (OSError, TimeoutError, WebSocketException, ConnectionClosed):
            raise Problem("AI 연결이 끊겼어요. 이미 보낸 요청은 자동 반복하지 않아요. 수첩은 계속 사용할 수 있어요.") from None
        finally:
            if self.audio_ticket is not None:
                missing = self.segments - self.charged
                sent = self.submitted/48000 if missing or (self.had_speech and not self.segments) else None
                self.app.ledger.transcription(self.audio_ticket,0,finish=True,sent_seconds=sent)
