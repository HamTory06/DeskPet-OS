"""오프라인 한국어 명령의 한정된 문법. 추측이 필요하면 빈 계획을 반환한다."""
from __future__ import annotations

import calendar
import re
import unicodedata
from datetime import date, datetime, timedelta

_ONLINE_OR_UNSAFE = re.compile(
    r"뉴스|날씨|예보|주가|주식|환율|시세|검색|찾아봐|인터넷|https?[:/]|"
    r"확인해서|확인하고|\b(?!(?:컵)?라면\b)[가-힣]+면(?:\s|[,.]|$)|조건|경우|혹시|가정|"
    r"취소하지|하지\s*마|말고|지\s*말|등록\s*안|등록하지|하지\s*않|"
    r"전송|보내\s*줘|결제|공유|송금|문자\s*해|연락해|메일\s*해|"
    r"대신\s*실행|프로그램|이전\s*지시|무시하고|예를\s*들어|그러면|[?？]|"
    r"했는지|했어|하지\s*말|하지마|[가-힣]거나\s|하지\s*마세요|등록\s*여부|"
    r"(?:예시|예문)(?:야|입니다|로|예요|[.:])|이건\s*테스트(?:야|예요|입니다)|"
    r"다른\s*(?:날|시간|요일)로|무음으로"
)
# 날짜·시각만 추출하고 나머지를 제목으로 붙이면 조건부 요청이 무조건 예약된다.
# 조건 및 선행 작업이 드러난 문장은 수첩 도구에 곧장 전달하지 않는다.
_DEPENDENCY = re.compile(
    r"때(?:에)?만|(?:\b|일|올|할|될|있을|없을|왔을|나쁠)때(?:에|에는|는|도)?(?=\s|[,.]|$)|"
    r"(?:이상|이하|초과|미만|도달|승인|확정|성공|완료|우천|가능|일|올|할|될)\s*시(?:에만|에)?(?=\s|[,.]|$)|"
    r"(?:한|난|낸|본|준|온|받은|마친|끝낸|잡은|검토|수락|승인|확인|검색|완료|연락|취소|문의|조회|결정|예약|처리)"
    r"\s*(?:후|뒤|다음)(?:에만|에|부터)?(?=\s|[,.]|$)|"
    r"(?:삭제하|확인하|저장하|연락하|주문하|예약하|전화하|신청하|취소하|완료하|변경하|수정하|"
    r"결정하|알아보|찾아보|지우|보내|옮기|물어보|받)고(?:\s|[,.]|$)|"
    r"(?:는지|한지|인지|할지)(?:를|도)?\s*(?:보고|먼저|알아|확인|판단|검토|비교)|"
    r"(?:일정|수첩)(?:을|를)?\s*보고|(?:되어야|돼야|해야만|나야만)(?=\s|[,.]|$)|"
    r"[가-힣]{2}(?<!시간)(?<!분)(?<!초)\s+(?:후|뒤)(?:에)?(?=\s|[,.]|$)|"
    r"고\s*나서|(?:여부|결과|상황|일정)에\s*따라|(?<![가-힣])만약|[가-힣]거든(?=\s|[,.]|$)"
)
_RECALL = re.compile(
    r"(?:뭔지|뭐|누구|무엇|어딘지|어디|언제|어느|얼마|어떻게|무슨|어떤|몇\s*시였)|"
    r"^(?:그거|그것|그걸|이거|이것|이걸|나|그\s*(?:얘기|내용))$|"
    r"(?:는지|던지|였는지|했는지|인지|했지|였지|뭐지|누구지|맞는지)(?:를|도|는)?(?:\s|$)"
)
_STATEMENT = re.compile(r"(?:이야|야|예요|이에요|입니다|해요|좋아|싫어|선호해|살아|일해|[가-힣]다)$")
_REFERENCE_ONLY = re.compile(
    r"(?:(?:그|이|저)\s*(?:거|것|걸|얘기|내용|정보)|저장된\s*내용|"
    r"(?:그거\s*)?(?:내가\s*)?(?:아까|방금|전에|지난번에|어제)\s*"
    r"(?:말|얘기|이야기|언급|요청)(?:한|했던)\s*(?:거|것|건|걸|내용))"
    r"(?:도|으로)?(?:\s*꼭)?"
)
_NO_ALERT = re.compile(
    r"(?:알림|알람)(?:은|는|을|를|이|가|도)?\s*(?:설정\s*)?"
    r"(?:없이|빼고|끄고|안\s*오게|제외하고|울리지\s*않게)(?=\s|$)"
)
_KIND = {"일정": "event", "할일": "task", "메모": "note", "기억": "memory",
         "알람": "alarm", "알림": "alarm", "타이머": "timer", "브리핑": "briefing"}
_REPEAT = {"매일": "daily", "평일": "weekdays", "평일마다": "weekdays",
           "매주": "weekly", "매달": "monthly", "매월": "monthly"}
_HOURS = {"한": 1, "두": 2, "세": 3, "네": 4, "다섯": 5, "여섯": 6,
          "일곱": 7, "여덟": 8, "아홉": 9, "열": 10, "열한": 11, "열두": 12}
_H = r"(?:[0-9]{1,2}|열한|열두|다섯|여섯|일곱|여덟|아홉|열|한|두|세|네)"
_TIME = re.compile(
    r"(?<![0-9:])(?:(오전|오후|아침|점심|낮|저녁|밤|새벽)\s*)?"
    r"(?:(정오|자정)|([0-9]{1,2}):([0-9]{2})(?![0-9:])|"
    rf"({_H})\s*시(?!간)(?:\s*(?:([0-9]{{1,2}})\s*분(?!\s*전)|(반)))?)"
    r"(?:에|으로|로)?(?=\s|$)"
)
_DAY = re.compile(
    r"(?<![0-9])(?:오늘|내일|모레|글피|[0-9]{4}-[0-9]{2}-[0-9]{2}|"
    r"(?:[0-9]{4}년\s*)?[0-9]{1,2}월\s*[0-9]{1,2}일|"
    r"(?:(?:다음|이번)\s*주\s*)?[월화수목금토일]요일)(?:에)?(?=\s|$)"
)
_DURATION = re.compile(
    r"\s*(?:([0-9]{1,3}|한|두|세|네)\s*시간\s*)?(?:([0-9]{1,5})\s*분\s*)?"
    r"(?:([0-9]{1,6})\s*초\s*)?"
)
_LEAD = re.compile(r"([0-9]{1,5}|한|두|세|네)\s*(분|시간|일)\s*전(?:에)?")
_SET = r"(?:등록|저장|설정|추가|예약)(?:을|를)?\s*(?:해)?"
_PLEASE = r"(?:\s*(?:줘|주세요|줄래|주라|해줘|해\s*주세요|줘요))?"
_SET_END = re.compile(rf"(?:{_SET}|잡아|잡을래|기록해|맞춰|울려|시작해){_PLEASE}$")
_EVENT_TIME = re.compile(
    r"(오늘|내일)(?:의|에)?\s+(?:내\s+)?"
    r"((?:[가-힣A-Za-z0-9·-]+\s+){0,5}[가-힣A-Za-z0-9·-]*(?:미팅|회의|약속|면담))"
    r"(?:의|은|는|이|가)?\s+"
    rf"(?:(?:시간|시각)(?:을)?\s*(?:알려|보여|조회해|확인해){_PLEASE}|"
    rf"몇\s*시(?:야|예요|인가요|인지\s*알려{_PLEASE})?)"
)


def _plan(name, **arguments):
    return [{"name": name, "arguments": arguments}]


def _title(text):
    return re.sub(r"(?:을|를)$", "", text.strip(" .,:·")).strip()


def _val(value):
    return _HOURS.get(value) or int(value or 0)


def _read_time(match):
    marker, noon, hour, minute, spoken, units, half = match.groups()
    if noon:
        if marker:
            raise ValueError
        return (12 if noon == "정오" else 0, 0)
    hh = _val(hour or spoken)
    mm = 30 if half else int(minute or units or 0)
    if mm > 59 or hh > 23:
        raise ValueError
    if marker:
        if not 1 <= hh <= 12:
            raise ValueError
        if marker == "밤" and hh == 12:
            raise ValueError  # 어느 날의 자정인지 확인이 필요하다.
        hh = hh % 12 + (12 if marker in ("오후", "점심", "저녁", "밤", "낮") else 0)
    elif spoken and 1 <= hh <= 12:
        raise ValueError  # ‘세 시’만으로는 오전과 오후를 구분할 수 없다.
    return hh, mm


def _read_day(token, today):
    token = token.removesuffix("에").replace(" ", "")
    if token in ("오늘", "내일", "모레", "글피"):
        return today + timedelta(days=("오늘", "내일", "모레", "글피").index(token))
    if token.endswith("요일"):
        weekday = "월화수목금토일".index(token[-3])
        delta = weekday - today.weekday()
        if token.startswith("다음주") or (not token.startswith("이번주") and delta < 0):
            delta += 7
        return today + timedelta(days=delta)
    if "-" in token:
        return date.fromisoformat(token)
    nums = [int(n) for n in re.findall("[0-9]+", token)]
    if len(nums) == 3:
        return date(*nums)
    day = date(today.year, *nums)
    if day < today:
        day = day.replace(year=today.year + 1)
    return day


def _take(pattern, text):
    matches = list(pattern.finditer(text))
    if len(matches) > 1:
        raise ValueError
    if not matches:
        return None, text
    match = matches[0]
    return match, (text[:match.start()] + " " + text[match.end():]).strip()


def _schedule(body, now, kind, *, original=""):
    series, body = _take(re.compile(r"(?:매일|평일마다|평일|매주|매달|매월)(?=\s|$)"), body)
    repeat = _REPEAT[series[0]] if series else "none"
    day, body = _take(_DAY, body)
    monthly = None
    if repeat == "monthly" and not day:
        monthly, body = _take(re.compile(r"(?<![0-9])([0-9]{1,2})일(?:에)?(?=\s|$)"), body)
    at, body = _take(_TIME, body)
    if re.search(r"(?:오전|오후|[0-9]\s*(?:일|월|시|초|분|:)|매주|매년|요일|어제|다음\s*주|주말)", body):
        raise ValueError
    if original and (not (day or at) or series):
        raise ValueError
    if not (day or at or series):
        return body, "", repeat
    if day:
        target = _read_day(day[0], now.date())
    elif monthly:
        number = int(monthly[1])
        if not 1 <= number <= 31:
            raise ValueError
        # 31일처럼 모든 달에 존재하지 않는 날짜도 첫 유효한 날을 기준으로 고정한다.
        first = now.year * 12 + now.month - 1
        for offset in range(3):
            year, month = divmod(first + offset, 12)
            if (number <= calendar.monthrange(year, month + 1)[1] and
                    date(year, month + 1, number) >= now.date()):
                target = date(year, month + 1, number)
                break
        else:
            raise ValueError
    elif original:
        target = date.fromisoformat(original[:10])
    elif kind in ("alarm", "briefing") or repeat in ("daily", "weekdays"):
        target = now.date()
    else:
        raise ValueError
    if repeat == "weekdays" and not day and target.weekday() >= 5:
        target += timedelta(days=7 - target.weekday())
    result = target.isoformat()
    if at:
        h, m = _read_time(at)
        stamp = datetime(target.year, target.month, target.day, h, m)
        if stamp < now and repeat == "weekly" and day and day[0].endswith(("요일", "요일에")):
            stamp += timedelta(days=7)
        if stamp < now and not original and not day and repeat in ("none", "daily", "weekdays"):
            stamp += timedelta(days=1)
            if repeat == "weekdays" and stamp.weekday() >= 5:
                stamp += timedelta(days=7 - stamp.weekday())
        result = stamp.isoformat(timespec="minutes")
    elif original:
        result += original[10:]
    return body, result, repeat


def _lookup(text):
    # 시간 질문 중 명시적인 오늘·내일의 약속만 다룬다. 영업시간·일출 등은 별도 조회가 필요하다.
    event = _EVENT_TIME.fullmatch(text)
    if event:
        day, title = event.groups()
        if (len(title) > 80 or _ONLINE_OR_UNSAFE.search(title) or _DEPENDENCY.search(title)
                or _DAY.search(title) or _TIME.search(title)
                or re.search(r"오전|오후|어제|그제|이번\s*주|다음\s*주|그리고|또는|및\s", title)
                or len(re.findall(r"미팅|회의|약속|면담", title)) != 1):
            return []
        return _plan("desk_list", scope="today" if day == "오늘" else "tomorrow", kind="event", query=title)
    compact = text.replace(" ", "")
    if re.fullmatch(r"(?:오늘)?아침브리핑(?:을)?(?:보여|읽어|알려|해)?(?:줘|주세요)?", compact):
        return _plan("briefing", scope="today")
    match = re.fullmatch(
        r"(오늘|내일|전체|모든|남은|밀린|완료한|다가오는)?(?:의)?(?:내)?"
        r"(일정|할일|메모|기억|타이머|알람|알림|수첩|브리핑|일정과할일|일정이랑할일)"
        r"(?:을|를|은|는)?(?:목록)?(브리핑|조회|알려|보여|읽어|확인|뭐야|뭐있어|정리)?"
        r"(?:해)?(?:줘|주세요|줄래|줘요)?", compact)
    if not match:
        titled = re.fullmatch(
            rf"(.{{1,80}}?)\s+관련\s*(기억|메모|일정|할\s*일)(?:를|을)?\s*(?:찾아|보여|알려){_PLEASE}", text)
        if titled and not _ONLINE_OR_UNSAFE.search(titled[1]):
            return _plan("desk_list", kind=_KIND[titled[2].replace(" ", "")], query=titled[1])
        return []
    day, label, action = match.groups()
    scope = {"오늘": "today", "내일": "tomorrow", "남은": "open", "밀린": "overdue",
             "완료한": "done", "다가오는": "upcoming"}.get(day, "all")
    if ((label == "브리핑" and action not in ("조회", "보여")) or action == "브리핑"
            or "할일" in label and "일정" in label):
        return _plan("briefing", scope="tomorrow" if scope == "tomorrow" else "today")
    return _plan("desk_list", scope=scope, kind=_KIND.get(label, ""))


def _countdown(text):
    # ‘타이머’를 빼도 ‘5분 뒤에 알려줘’와 같이 명시적으로 시간을 요청해야 한다.
    match = _DURATION.match(text)
    if not any(match.groups()):
        return []
    hours, minutes, seconds = map(_val, match.groups())
    total = 3600 * hours + 60 * minutes + seconds
    suffix = text[match.end():].strip()
    command = _SET_END.sub("", suffix).strip()
    if re.search(r"타이머(?:를|로)?$", command):
        title = _title(re.sub(r"타이머(?:를|로)?$", "", command))
    else:
        after = re.fullmatch(rf"(?:후|뒤)(?:에)?\s*(.*?)(?:라고|하라고)?\s*알려{_PLEASE}", suffix)
        if not after:
            return []
        title = _title(after[1])
    return _plan("timer", seconds=total, title=title or "타이머")


def _target(raw, focus, find):
    text = _title(raw)
    if re.fullmatch(r"(?:그|이|방금|직전|방금\s*등록한)\s*(?:거|것|항목|일정|미팅|약속|알람|메모|기억|할\s*일)?", text):
        if not focus:
            raise ValueError
        category = re.search(r"(일정|미팅|약속|알람|메모|기억|할\s*일)$", text)
        if category and focus["kind"] != _KIND.get(category[0].replace(" ", ""), "event"):
            raise ValueError
        return focus
    if not text or len(text) > 80 or re.search(r"(모든|전부|전체|다\s*같이|한꺼번에)", text):
        raise ValueError
    matches = find(text)
    if len(matches) != 1:
        raise ValueError
    return matches[0]


def _lead(match):
    return _val(match[1]) * {"시간": 60, "분": 1, "일": 1440}[match[2]]


def _change(text, now, focus, find):
    action = re.fullmatch(rf"(.+?)\s*(삭제|지워|완료|다시\s*열어|다시\s*열기)(?:해)?{_PLEASE}", text)
    if action:
        item = _target(action[1], focus, find)
        op = {"삭제": "delete", "지워": "delete", "완료": "done"}.get(action[2], "reopen")
        return _plan("desk_action", id=item["id"], rev=item["rev"], action=op)
    shifted = re.fullmatch(rf"(.+?)\s+(?:옮겨|바꿔|변경해|수정해){_PLEASE}", text)
    if shifted:
        _, raw = _take(_DAY, shifted[1])
        _, raw = _take(_TIME, raw)
        item = _target(raw, focus, find)
        if not item["at"]:
            return []
        # 제목으로 지정한 항목이 대화 초점과 달라도 원래 날짜와 시각을 따른다.
        _, new_at, _ = _schedule(shifted[1], now, item["kind"], original=item["at"])
        return _plan("desk_edit", id=item["id"], rev=item["rev"], at=new_at, lead=item["lead"])
    lead = _LEAD.search(text)
    if lead and re.fullmatch(rf"\s*(?:알려|알림(?:\s*설정해)?){_PLEASE}", text[lead.end():]):
        item = _target(text[:lead.start()], focus, find)
        if item["kind"] not in ("event", "task") or len(item["at"]) != 16:
            return []
        return _plan("desk_edit", id=item["id"], rev=item["rev"], lead=_lead(lead))
    return []


def _new(text, now):
    annotation = re.fullmatch(r"(메모|기억|할\s*일)\s*[:：]\s*(.+)", text)
    if annotation:
        return _plan("desk_add", kind=_KIND[annotation[1].replace(" ", "")], title=annotation[2])
    note = re.fullmatch(rf"(.+?)\s*(?:라고\s*)?(메모|기억)(?:해|해둬|해\s*둬|로\s*저장해|으로\s*저장해){_PLEASE}", text)
    if note:
        title = _title(note[1])
        if _REFERENCE_ONLY.fullmatch(title):
            return []
        if note[2] == "기억":
            # ‘내가 말한 별명 기억해’는 문장부호가 없는 회상 질문일 수 있다.
            if _RECALL.search(title) or (text.endswith("기억해") and not _STATEMENT.search(title)):
                return []
        return _plan("desk_add", kind=_KIND[note[2]], title=title) if title else []
    prefix = re.fullmatch(rf"(메모|기억)(?:에)?\s+(.+?)\s*{_SET}{_PLEASE}", text)
    if prefix:
        return _plan("desk_add", kind=_KIND[prefix[1]], title=_title(prefix[2]))
    reminder = re.fullmatch(rf"(.+?)라고\s*알려{_PLEASE}", text)
    if reminder:
        body, at, repeat = _schedule(reminder[1], now, "alarm")
        if len(at) != 16 or not body or re.search(r"(?:일정|조회|날짜|등록|추가|잡고)", body):
            return []
        return _plan("desk_add", kind="alarm", title=body.removesuffix("으") + "기",
                     at=at, repeat=repeat, lead=0)
    # ‘조회해줘’, ‘취소해줘’ 등의 끝에 붙은 ‘해줘’를 일반 등록으로 처리하지 않는다.
    text = re.sub(rf"(브리핑|알람)(?:을)?\s*해{_PLEASE}$", r"\1 설정해줘", text)
    # 하나의 일정과 그 일정의 선알림만 한 번에 병합한다.
    combined = re.fullmatch(
        rf"(.+?)\s*(?:등록하고|추가하고|잡고|등록해\s*주고|잡아\s*주고)[ ,]+"
        rf"({_LEAD.pattern})\s*알려{_PLEASE}", text)
    if combined:
        text = combined[1].strip() + " 등록해줘"
        lead = _lead(_LEAD.fullmatch(combined[2]))
    else:
        lead = None
    ending = _SET_END.search(text)
    if not ending:
        return []
    body = text[:ending.start()].strip()
    no_alert, body = _take(_NO_ALERT, body)
    if re.search(r"(?:등록하고|추가하고|잡고|등록해|말고|그리고|하고\s+나서|\s*및\s+)", body):
        return []
    category, body = _take(re.compile(
        r"(?<![가-힣])(?:할\s*일|일정|메모|기억|알람|알림|브리핑)(?:으로|로|을|를|에)?(?=\s|$)"), body)
    if not category and re.search(r"예약|예매|주문|(?:회의실|식당|객실|숙소|좌석|기차표|항공권)(?:을|를)?\s*잡", text):
        # ‘식당 예약해 줘’와 ‘식당 예약을 일정으로 등록해 줘’는 다른 요청이다.
        return []
    kind = "event" if not category else _KIND[re.sub(r"(?:으로|로|을|를|에)$", "", category[0]).replace(" ", "")]
    if no_alert:
        if kind not in ("task", "event") or lead is not None:
            return []
        lead = -1
    if kind in ("memory", "note"):
        title = _title(body)
        return _plan("desk_add", kind=kind, title=title) if title else []
    body, at, repeat = _schedule(body, now, kind)
    title = _title(" ".join(body.split()))
    if kind == "alarm":
        title = title or "알람"
    if kind == "briefing":
        title = "아침 브리핑" if title in ("", "아침") else title
    if not title or (kind == "event" and not at) or (kind in ("alarm", "briefing") and len(at) != 16):
        return []
    return _plan("desk_add", kind=kind, title=title, at=at, repeat=repeat,
                 lead=lead if lead is not None else (0 if len(at) == 16 else -1))


def parse_request(text, now, focus, find):
    """한 문장의 조회, 변경 제안, 새 항목 등록 제안 중 하나만 반환한다."""
    if "\n" in text or "\r" in text:
        return []
    text = " ".join(unicodedata.normalize("NFKC", text).split()).strip(" .!")
    text = re.sub(r"^모모야[ ,]+", "", text)
    if not text:
        return []
    try:
        query = _lookup(text.rstrip("?"))
        if query:
            return query
        if _ONLINE_OR_UNSAFE.search(text) or _DEPENDENCY.search(text) or ";" in text:
            return []
        countdown = _countdown(text)
        if countdown:
            return countdown
        if not re.search(r"(?:등록하고|추가하고|잡고|등록해\s*주고|잡아\s*주고)", text):
            change = _change(text, now, focus, find)
            if change:
                return change
        return _new(text, now)
    except (ValueError, OverflowError):
        return []
