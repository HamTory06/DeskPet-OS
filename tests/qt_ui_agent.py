"""Four Korean requests through Qt, native IPC bridge, SQLite and scripted peers."""
import base64
from datetime import timedelta
import math
import struct
import time

from qt_ui_common import Harness, until, wait, labels
from test_realtime import Loopback, send, done, now, fake_sources


def peers(case):
    day = (now() + timedelta(days=1)).date().isoformat()
    turn = 0

    def umbrella(ws, event):
        nonlocal turn
        if event["type"] != "response.create":
            return
        turn += 1
        if turn == 1:
            done(ws, "web_search", {"query": day + " 성남시 비 예보"})
        elif turn == 2:
            done(ws, "desk_add", {"kind": "alarm", "title": "우산 챙기기", "at": day + "T08:00", "lead": 0})
        else:
            # Intentionally conflict with the actual 08:00 receipt to exercise
            # the assistant's verified read-back and streaming safeguards.
            done(ws, text="오후 5시에 우산 알림을 등록했어요.")

    def news(ws, event):
        if event["type"] != "response.create":
            return
        choice = event["response"]["tool_choice"]
        if choice == "auto":
            done(ws, text="모의 뉴스 브리핑이에요.")
        elif choice["name"] == "web_search":
            done(ws, "web_search", {"query": "국내 주요 뉴스"})
        else:
            done(ws, "briefing", {"scope": "today"})

    def utterance(ws, number, phrase):
        item = "turn-" + str(number)
        send(ws, "input_audio_buffer.speech_started", item_id=item)
        send(ws, "input_audio_buffer.speech_stopped", item_id=item)
        send(ws, "input_audio_buffer.committed", item_id=item)
        send(ws, "conversation.item.input_audio_transcription.completed", item_id=item,
             transcript=phrase, usage={"type": "duration", "seconds": .32})

    voice_state = {"chunks": 0, "turns": 0}
    # A synthetic signal for the playback clock. All output is muted.
    samples = b"".join(struct.pack("<h", round(12000 * math.sin(i * .093))) for i in range(48000))

    def voice(ws, event):
        kind = event["type"]
        if kind == "input_audio_buffer.append":
            assert len(base64.b64decode(event["audio"], validate=True)) == 7680
            voice_state["chunks"] += 1
            if voice_state["chunks"] == 2:
                utterance(ws, 1, "안녕하세요")
            if voice_state["chunks"] == voice_state.get("interrupt"):
                utterance(ws, 2, "다시 말해 줘")
        if kind == "response.create":
            voice_state["turns"] += 1
            first = voice_state["turns"] == 1
            send(ws, "response.output_audio.delta", item_id="first" if first else "second",
                 delta=base64.b64encode(samples if first else samples[:9600]).decode())
            if first:
                voice_state["interrupt"] = voice_state["chunks"] + 4
            else:
                send(ws, "response.output_audio_transcript.done", transcript="다시 말씀드릴게요.")
                done(ws)
        if kind == "response.cancel":
            done(ws, status="cancelled")

    def slow_sources(query, provider="auto", tool=None):
        if query=="지연 뉴스":
            time.sleep(4.6)
        return fake_sources(query,provider,tool)

    case.app.search.search.side_effect=slow_sources
    voice_state["tool_chunks"]=0

    def delayed(ws,event):
        if event["type"]=="input_audio_buffer.append":
            voice_state["tool_chunks"]+=1
            if voice_state["tool_chunks"]==2:
                utterance(ws,3,"오늘 뉴스 알려줘")
        elif event["type"]=="response.create":
            if event["response"]["tool_choice"]=="auto":
                send(ws,"response.output_audio_transcript.done",transcript="지연 검색을 마쳤어요.")
                done(ws)
            else:
                done(ws,"web_search",{"query":"지연 뉴스"})

    case.scripts.extend([umbrella, news, voice, delayed])
    return voice_state


def exercise(h,case,stats):
    ui=h.w
    seen=[]
    h.bridge.event.connect(lambda item:seen.append((item["type"],item.get("text",""))))
    h.press("오프라인으로 시작")
    h.press("글로 대화")
    h.send("내일 오후 3시에 거래처 미팅 등록해줘.")
    h.answer("오후 3시")
    h.send("그거 30분 전에 알려줘.")
    h.answer("오후 2시 30분")
    a,=[x for x in ui.state["items"] if x["title"]=="거래처 미팅"]
    day=(now()+timedelta(days=1)).date().isoformat()
    assert a["at"]==day+"T15:00" and a["notify_at"]==day+"T14:30:00" and a["rev"]==2
    assert ui.state["budget"]["requests"]==0
    h.shot("01-meeting-reminder")
    print("PASS 1–2, one local calendar record, next day 15:00, same id at rev 2 and 14:30 notification",flush=True)
    h.close_page()
    h.press("설정")
    h.press("OpenAI 전송")
    h.press("전송 허용")
    until(lambda:ui.state["config"]["share"],"conversation permission")
    h.close_page()
    h.press("글로 대화")
    h.send("내일 성남 날씨 확인해서 비가 오면 아침 8시에 우산 챙기라고 알려줘.")
    until(lambda:ui.notices.pending,"search approval")
    h.shot("02-search-consent")
    assert case.app.search.search.call_count==0
    h.ack("search",match="성남시 비 예보")
    until(lambda:ui.notices.pending and ui.state["pending"]["kind"]=="write","conditional write review")
    assert not case.app.planner.list(kind="alarm")
    assert "08:00" in ui.state["pending"]["detail"]
    h.shot("03-rain-review")
    h.ack("write",match="자동 재검색은 없어요")
    h.answer("현재 조회 결과")
    alarm,=case.app.planner.list(kind="alarm")
    assert alarm["at"]==day+"T08:00" and alarm["notify_at"]==day+"T08:00:00"
    receipt=ui.state["history"][-1]
    assert "내일 오전 8시 우산 챙기기 · 알람 등록했어요" in receipt["text"]
    assert "자동 재검색은 하지 않아요" in receipt["text"]
    assert "오후 5시" not in receipt["text"]
    assert not any("오후 5시" in t for k,t in seen if k=="text")
    assert len({s["site"] for s in receipt["sources"]})==2
    assert all(day in s["text"] and "성남시 비 예보" in s["text"] for s in receipt["sources"])
    assert any("오전 8시 우산 챙기기" in text for text in labels(ui.page))
    h.shot("04-verified-alarm")
    print("PASS 3, both searches dated, explicit search and write, 08:00 SQLite receipt overrides wrong 17:00",flush=True)
    h.send("오늘 일정이랑 주요 뉴스 브리핑해줘.")
    h.ack("search",match="국내 주요 뉴스")
    until(lambda:ui.notices.pending,"share review")
    h.shot("05-privacy-review")
    h.ack("share",match="시연 일정")
    h.answer("공개 자료")
    final=ui.state["history"][-1]
    assert "내 수첩" in final["text"] and "시연 일정" in final["text"]
    assert len(final["sources"])==2
    assert case.app.ledger.summary()["tokens"]==720
    until(lambda:ui.state["budget"]["tokens"]==720,"UI ledger refresh")
    h.shot("06-briefing")
    print("PASS 4, approval for local record sharing, notebook and sources separated, 720 synthetic tokens",flush=True)

    h.close_page()
    h.press("설정")
    h.press("화면과 소리")
    h.press("음성 답변")
    until(lambda:ui.state["config"]["audio"],"spoken answer")
    h.close_page()
    h.press("음성 대화")
    assert not ui.speech.active
    h.press("마이크 허용")
    until(lambda:ui.speech.capturing,"capture")
    h.shot("07-listening")
    until(lambda:ui.speech.playing,"playing synthetic answer")
    until(lambda:ui.home_view.face.model.amp>.04,"audio-synchronised mouth")
    h.shot("08-speech")
    until(lambda:any(x["text"]=="다시 말씀드릴게요." for x in ui.state["history"]),"second voice turn")
    h.press("마이크 끄기")
    until(lambda:not ui.state["voice"] and not ui.speech.active,"release")
    assert [x["text"] for x in list(case.app.history)[-3:]]==["안녕하세요","다시 말해 줘","다시 말씀드릴게요."]
    assert stats["chunks"]>=6 and stats["turns"]==2
    assert sum(e["type"]=="response.cancel" for e in case.seen)==1
    duration,=[e["audio_end_ms"] for e in case.seen if e["type"]=="conversation.item.truncate"]
    assert 80<duration<2000,duration
    print("PASS silent audio devices, 2 simulated utterances, cancel and truncate",duration,"ms",flush=True)
    h.face_menu()
    h.press("글로 대화")
    h.shot("09-voice-transcript")
    h.press("음성 대화")
    until(lambda:ui.notices.pending,"delayed MCP request")
    assert ui.speech.paused and not ui.speech.capturing
    h.ack("search",match="지연 뉴스")
    assert ui.speech.active and ui.speech.paused and not ui.speech.capturing
    sent=h.count("pcm")
    wait(4080)
    assert h.count("pcm")==sent and ui.speech.paused and not ui.speech.capturing
    until(lambda:any("지연 검색을 마쳤어요" in x["text"] for x in ui.state["history"]),"slow reply")
    until(lambda:h.count("pcm")>sent and ui.speech.capturing,"resumed input")
    h.press("마이크 끄기")
    until(lambda:not ui.state["voice"] and not ui.speech.active,"voice stop")
    assert case.app.search.search.call_count==3
    assert not case.failures
    assert h.direct.readies==1
    print("PASS input held through approval + 4.6s tool delay, no audio sent during delay, microphone resumed",flush=True)


def main():
    case=Loopback()
    case.setUp()
    try:
        case.app.settings.change({"share":False,"mic":False})
        case.app.planner.execute("desk_add",dict(kind="event",title="시연 일정",at=now().date().isoformat()))
        stats=peers(case)
        with Harness(service=case.app) as h:
            exercise(h,case,stats)
    finally:
        case.doCleanups()


if __name__=="__main__":
    main()
