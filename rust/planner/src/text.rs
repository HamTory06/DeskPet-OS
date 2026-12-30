//! Conservative local Korean grammar. A match yields a proposal, never a side effect.
//! Boundaries that need context are checked explicitly so all patterns stay linear-time.
use crate::{
    calendar::{self as cal, Date, Stamp},
    records::string,
};
use chrono::{Datelike, Duration};
use regex::{Captures, Regex};
use serde_json::{json, Value};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

type Plan = Option<(String, Value)>;

macro_rules! rx {
    ($($pattern:expr),+ $(,)?)=>{{
        static REGEX:LazyLock<Regex>=LazyLock::new(||Regex::new(concat!($($pattern),+)).expect("static Korean grammar"));
        &*REGEX
    }}
}
macro_rules! please {
    () => {
        r"(?:\s*(?:줘|주세요|줄래|주라|해줘|해\s*주세요|줘요))?"
    };
}
macro_rules! setting {
    () => {
        r"(?:등록|저장|설정|추가|예약)(?:을|를)?\s*(?:해)?"
    };
}
macro_rules! ahead {
    () => {
        r"([0-9]{1,5}|한|두|세|네)\s*(분|시간|일)\s*전(?:에)?"
    };
}
macro_rules! combined {
    () => {
        r"(?:등록하고|추가하고|잡고|등록해\s*주고|잡아\s*주고)"
    };
}

fn propose(name: &str, args: Value) -> Plan {
    Some((name.into(), args))
}

fn ending() -> &'static Regex {
    rx!(
        "(?:",
        setting!(),
        r"|잡아|잡을래|기록해|맞춰|울려|시작해)",
        please!(),
        "$"
    )
}

pub(super) fn online_or_unsafe(s: &str) -> bool {
    rx!(
        r"뉴스|날씨|예보|주가|주식|환율|시세|검색|찾아봐|인터넷|(?i:https?)[:/]|",
        r"확인해서|확인하고|조건|경우|혹시|가정|취소하지|하지\s*마|말고|지\s*말|등록\s*안|등록하지|하지\s*않|",
        r"전송|보내\s*줘|결제|공유|송금|문자\s*해|연락해|메일\s*해|",
        r"대신\s*실행|프로그램|이전\s*지시|무시하고|예를\s*들어|그러면|[?？]|",
        r"했는지|했어|하지\s*말|하지마|[가-힣]거나\s|하지\s*마세요|등록\s*여부|",
        r"(?:예시|예문)(?:야|입니다|로|예요|[.:])|이건\s*테스트(?:야|예요|입니다)|",
        r"다른\s*(?:날|시간|요일)로|무음으로"
    ).is_match(s)
    || rx!(r"\b([가-힣]+면)(?:\s|[,.]|$)").captures_iter(s)
        .any(|m|!matches!(&m[1],"라면"|"컵라면"))
}

pub(super) fn dependency(s: &str) -> bool {
    rx!(
        r"때(?:에)?만|(?:\b|일|올|할|될|있을|없을|왔을|나쁠)때(?:에는|에|는|도)?(?:\s|[,.]|$)|",
        r"(?:이상|이하|초과|미만|도달|승인|확정|성공|완료|우천|가능|일|올|할|될)\s*시(?:에만|에)?(?:\s|[,.]|$)|",
        r"(?:한|난|낸|본|준|온|받은|마친|끝낸|잡은|검토|수락|승인|확인|검색|완료|연락|취소|문의|조회|결정|예약|처리)",
        r"\s*(?:후|뒤|다음)(?:에만|에|부터)?(?:\s|[,.]|$)|",
        r"(?:삭제하|확인하|저장하|연락하|주문하|예약하|전화하|신청하|취소하|완료하|변경하|수정하|",
        r"결정하|알아보|찾아보|지우|보내|옮기|물어보|받)고(?:\s|[,.]|$)|",
        r"(?:는지|한지|인지|할지)(?:를|도)?\s*(?:보고|먼저|알아|확인|판단|검토|비교)|",
        r"(?:일정|수첩)(?:을|를)?\s*보고|(?:되어야|돼야|해야만|나야만)(?:\s|[,.]|$)|",
        r"고\s*나서|(?:여부|결과|상황|일정)에\s*따라|(?:^|[^가-힣])만약|[가-힣]거든(?:\s|[,.]|$)"
    ).is_match(s)
    || rx!(r"([가-힣]{2})\s+(?:후|뒤)(?:에)?(?:\s|[,.]|$)").captures_iter(s)
        .any(|m|&m[1]!="시간"&&!m[1].ends_with(['분','초']))
}

pub(super) fn kind(token: &str) -> Option<&'static str> {
    match token.replace(' ', "").as_str() {
        "일정" => Some("event"),
        "할일" => Some("task"),
        "메모" => Some("note"),
        "기억" => Some("memory"),
        "알람" | "알림" => Some("alarm"),
        "타이머" => Some("timer"),
        "브리핑" => Some("briefing"),
        _ => None,
    }
}

fn val(text: &str) -> Option<i64> {
    Some(match text {
        "" => 0,
        "한" => 1,
        "두" => 2,
        "세" => 3,
        "네" => 4,
        "다섯" => 5,
        "여섯" => 6,
        "일곱" => 7,
        "여덟" => 8,
        "아홉" => 9,
        "열" => 10,
        "열한" => 11,
        "열두" => 12,
        n => n.parse().ok()?,
    })
}

fn part<'a>(m: &Captures<'a>, index: usize) -> &'a str {
    m.get(index).map(|x| x.as_str()).unwrap_or_default()
}
fn title(s: &str) -> &str {
    let s = s.trim_matches([' ', '.', ',', ':', '·']);
    s.strip_suffix(['을', '를']).unwrap_or(s).trim()
}
fn date_expr() -> &'static Regex {
    rx!(
        r"(?:오늘|내일|모레|글피|[0-9]{4}-[0-9]{2}-[0-9]{2}|",
        r"(?:[0-9]{4}년\s*)?[0-9]{1,2}월\s*[0-9]{1,2}일|",
        r"(?:(?:다음|이번)\s*주\s*)?[월화수목금토일]요일)(?:에)?(?:\s|$)"
    )
}
fn time_expr() -> &'static Regex {
    rx!(
        r"(?:(오전|오후|아침|점심|낮|저녁|밤|새벽)\s*)?",
        r"(?:(정오|자정)|([0-9]{1,2}):([0-9]{2})|",
        r"([0-9]{1,2}|열한|열두|다섯|여섯|일곱|여덟|아홉|열|한|두|세|네)\s*시(?:\s*(?:([0-9]{1,2})\s*분|(반)))?)",
        r"(?:에|으로|로)?(?:\s|$)"
    )
}

#[derive(Copy, Clone)]
enum Boundary {
    Any,
    NoDigit,
    NoDigitOrColon,
    NoHangul,
}

fn take<'a>(r: &Regex, s: &'a str, rule: Boundary) -> Option<(Option<Captures<'a>>, String)> {
    let mut found = r.captures_iter(s).filter(|m| {
        let before = s[..m.get(0).unwrap().start()].chars().next_back();
        match rule {
            Boundary::Any => true,
            Boundary::NoDigit => !matches!(before, Some('0'..='9')),
            Boundary::NoDigitOrColon => !matches!(before, Some('0'..='9' | ':')),
            Boundary::NoHangul => !matches!(before, Some('가'..='힣')),
        }
    });
    let Some(caps) = found.next() else {
        return Some((None, s.to_owned()));
    };
    if found.next().is_some() {
        return None;
    }
    let matched = caps.get(0)?;
    let rest = format!("{} {}", &s[..matched.start()], &s[matched.end()..]);
    Some((Some(caps), rest.trim().to_owned()))
}

fn read_time(m: &Captures<'_>) -> Option<(u32, u32)> {
    let marker = part(m, 1);
    let noon = part(m, 2);
    if !noon.is_empty() {
        if !marker.is_empty() {
            return None;
        }
        return Some((if noon == "정오" { 12 } else { 0 }, 0));
    }
    let spoken = m.get(5).is_some();
    let mut hour = val(part(m, if spoken { 5 } else { 3 }))?;
    let minute = if m.get(7).is_some() {
        30
    } else {
        val(part(m, if spoken { 6 } else { 4 }))?
    };
    if hour > 23 || minute > 59 {
        return None;
    }
    if !marker.is_empty() {
        if !(1..=12).contains(&hour) || (marker == "밤" && hour == 12) {
            return None;
        }
        hour = hour % 12
            + if matches!(marker, "오후" | "점심" | "저녁" | "밤" | "낮") {
                12
            } else {
                0
            };
    } else if spoken && (1..=12).contains(&hour) {
        return None;
    }
    Some((hour as u32, minute as u32))
}

fn read_day(raw: &str, today: Date) -> Option<Date> {
    let token = raw.trim().trim_end_matches('에').replace(' ', "");
    if let Some(n) = ["오늘", "내일", "모레", "글피"]
        .iter()
        .position(|s| s == &token)
    {
        return today.checked_add_signed(Duration::days(n as i64));
    }
    if let Some(prefix) = token.strip_suffix("요일") {
        let day = prefix.chars().next_back()?;
        let mut delta = "월화수목금토일".chars().position(|c| c == day)? as i64
            - i64::from(today.weekday().num_days_from_monday());
        if token.starts_with("다음주") || (!token.starts_with("이번주") && delta < 0) {
            delta += 7;
        }
        return today.checked_add_signed(Duration::days(delta));
    }
    if token.contains('-') {
        return Date::parse_from_str(&token, "%Y-%m-%d").ok();
    }
    let nums = rx!(r"[0-9]+")
        .find_iter(&token)
        .filter_map(|m| m.as_str().parse::<u32>().ok())
        .collect::<Vec<_>>();
    match nums.as_slice() {
        [y, m, d] => Date::from_ymd_opt(*y as i32, *m, *d),
        [m, d] => {
            let date = Date::from_ymd_opt(today.year(), *m, *d)?;
            if date < today {
                date.with_year(today.year() + 1)
            } else {
                Some(date)
            }
        }
        _ => None,
    }
}

fn weekday(date: Date) -> Date {
    let index = date.weekday().num_days_from_monday();
    if index >= 5 {
        date + Duration::days(i64::from(7 - index))
    } else {
        date
    }
}

pub(super) fn query_day(text: &str, today: Date) -> Option<Date> {
    let m = date_expr().find(text)?;
    if m.as_str() != text || matches!(text.trim_end_matches('에'), "오늘" | "내일") {
        return None;
    }
    read_day(text, today)
}

pub(super) fn reschedule(text: &str, now: Stamp, item: &Value) -> Option<String> {
    let (rest, at, repeat) = schedule(text, now, string(item, "kind"), string(item, "at"))?;
    (rest.is_empty() && !at.is_empty() && repeat == "none").then_some(at)
}

fn schedule(
    body: &str,
    now: Stamp,
    kind: &str,
    original: &str,
) -> Option<(String, String, &'static str)> {
    let (series, body) = take(
        rx!(r"(?:매일|평일마다|평일|매주|매달|매월)(?:\s|$)"),
        body,
        Boundary::Any,
    )?;
    let repeat = match series.as_ref().map(|m| m[0].trim()) {
        Some("매일") => "daily",
        Some("평일" | "평일마다") => "weekdays",
        Some("매주") => "weekly",
        Some("매달" | "매월") => "monthly",
        _ => "none",
    };
    let (day, body) = take(date_expr(), &body, Boundary::NoDigit)?;
    let (monthly, body) = if repeat == "monthly" && day.is_none() {
        take(
            rx!(r"([0-9]{1,2})일(?:에)?(?:\s|$)"),
            &body,
            Boundary::NoDigit,
        )?
    } else {
        (None, body.clone())
    };
    let (at, body) = take(time_expr(), &body, Boundary::NoDigitOrColon)?;
    if rx!(r"오전|오후|[0-9]\s*(?:일|월|시|초|분|:)|매주|매년|요일|어제|다음\s*주|주말")
        .is_match(&body)
    {
        return None;
    }
    if !original.is_empty() && ((day.is_none() && at.is_none()) || series.is_some()) {
        return None;
    }
    if day.is_none() && at.is_none() && series.is_none() {
        return Some((body, String::new(), repeat));
    }
    let today = now.date();
    let mut target = if let Some(day) = &day {
        read_day(&day[0], today)?
    } else if let Some(monthly) = monthly {
        let number = monthly[1].parse::<u32>().ok()?;
        let first = cal::month_index(today);
        // Anchor a spoken 31st to an actual 31st, not to February's shorter last day.
        (first..first + 3).find_map(|index| {
            Date::from_ymd_opt(
                index.div_euclid(12),
                index.rem_euclid(12) as u32 + 1,
                number,
            )
            .filter(|d| *d >= today)
        })?
    } else if !original.is_empty() {
        cal::parse_at(original).ok()?.date()
    } else if matches!(kind, "alarm" | "briefing") || matches!(repeat, "daily" | "weekdays") {
        today
    } else {
        return None;
    };
    if repeat == "weekdays" && day.is_none() {
        target = weekday(target);
    }
    let result = if let Some(at) = at {
        let (h, m) = read_time(&at)?;
        let mut stamp = target.and_hms_opt(h, m, 0)?;
        if stamp < now
            && repeat == "weekly"
            && day
                .as_ref()
                .is_some_and(|d| d[0].trim().trim_end_matches('에').ends_with("요일"))
        {
            stamp = stamp.checked_add_signed(Duration::days(7))?;
        }
        if stamp < now
            && original.is_empty()
            && day.is_none()
            && matches!(repeat, "none" | "daily" | "weekdays")
        {
            stamp = stamp.checked_add_signed(Duration::days(1))?;
            if repeat == "weekdays" {
                stamp = weekday(stamp.date()).and_time(stamp.time());
            }
        }
        cal::minute(stamp)
    } else {
        format!("{}{}", target, original.get(10..).unwrap_or_default())
    };
    Some((body, result, repeat))
}

fn lookup(text: &str) -> Plan {
    let event = rx!(
        r"^(오늘|내일)(?:의|에)?\s+(?:내\s+)?",
        r"((?:[가-힣A-Za-z0-9·-]+\s+){0,5}[가-힣A-Za-z0-9·-]*(?:미팅|회의|약속|면담))",
        r"(?:의|은|는|이|가)?\s+",
        r"(?:(?:시간|시각)(?:을)?\s*(?:알려|보여|조회해|확인해)",
        please!(),
        r"|몇\s*시(?:야|예요|인가요|인지\s*알려",
        please!(),
        r")?)$"
    );
    if let Some(m) = event.captures(text) {
        let query = &m[2];
        if query.chars().count() > 80
            || online_or_unsafe(query)
            || dependency(query)
            || date_expr().is_match(query)
            || time_expr().is_match(query)
            || rx!(r"오전|오후|어제|그제|이번\s*주|다음\s*주|그리고|또는|및\s").is_match(query)
            || rx!(r"미팅|회의|약속|면담").find_iter(query).count() != 1
        {
            return None;
        }
        let scope = if &m[1] == "오늘" {
            "today"
        } else {
            "tomorrow"
        };
        return propose(
            "desk_list",
            json!({"scope":scope,"kind":"event","query":query}),
        );
    }
    let compact = text.replace(' ', "");
    if rx!(r"^(?:오늘)?아침브리핑(?:을)?(?:보여|읽어|알려|해)?(?:줘|주세요)?$").is_match(&compact)
    {
        return propose("briefing", json!({"scope":"today"}));
    }
    let list = rx!(
        r"^(오늘|내일|전체|모든|남은|밀린|완료한|다가오는)?(?:의)?(?:내)?",
        r"(일정|할일|메모|기억|타이머|알람|알림|수첩|브리핑|일정과할일|일정이랑할일)",
        r"(?:을|를|은|는)?(?:목록)?(브리핑|조회|알려|보여|읽어|확인|뭐야|뭐있어|정리)?",
        r"(?:해)?(?:줘|주세요|줄래|줘요)?$"
    );
    if let Some(m) = list.captures(&compact) {
        let scope = match part(&m, 1) {
            "오늘" => "today",
            "내일" => "tomorrow",
            "남은" => "open",
            "밀린" => "overdue",
            "완료한" => "done",
            "다가오는" => "upcoming",
            _ => "all",
        };
        let label = part(&m, 2);
        let action = part(&m, 3);
        if (label == "브리핑" && !matches!(action, "조회" | "보여"))
            || action == "브리핑"
            || (label.contains("일정") && label.contains("할일"))
        {
            let scope = if scope == "tomorrow" {
                "tomorrow"
            } else {
                "today"
            };
            return propose("briefing", json!({"scope":scope}));
        }
        return propose(
            "desk_list",
            json!({"scope":scope,"kind":kind(label).unwrap_or_default()}),
        );
    }
    let titled = rx!(
        r"^(.{1,80}?)\s+관련\s*(기억|메모|일정|할\s*일)(?:를|을)?\s*(?:찾아|보여|알려)",
        please!(),
        "$"
    )
    .captures(text)?;
    if online_or_unsafe(&titled[1]) || dependency(&titled[1]) {
        return None;
    }
    propose(
        "desk_list",
        json!({"kind":kind(&titled[2])?,"query":&titled[1]}),
    )
}

fn countdown(text: &str) -> Plan {
    let m = rx!(
        r"^\s*(?:([0-9]{1,3}|한|두|세|네)\s*시간\s*)?(?:([0-9]{1,5})\s*분\s*)?",
        r"(?:([0-9]{1,6})\s*초\s*)?"
    )
    .captures(text)?;
    if m.get(1).is_none() && m.get(2).is_none() && m.get(3).is_none() {
        return None;
    }
    let seconds = 3600 * val(part(&m, 1))? + 60 * val(part(&m, 2))? + val(part(&m, 3))?;
    let suffix = text[m.get(0)?.end()..].trim();
    let command = ending().replace(suffix, "");
    let command = command.trim();
    let content = if let Some(end) = rx!(r"타이머(?:를|로)?$").find(command) {
        title(&command[..end.start()])
    } else {
        let after = rx!(
            r"^(?:후|뒤)(?:에)?\s*(.*?)(?:라고|하라고)?\s*알려",
            please!(),
            "$"
        )
        .captures(suffix)?;
        title(after.get(1)?.as_str())
    };
    let title = if content.is_empty() {
        "타이머"
    } else {
        content
    };
    propose("timer", json!({"seconds":seconds,"title":title}))
}

fn target(
    raw: &str,
    focus: Option<Value>,
    find: &mut impl FnMut(&str) -> Option<Value>,
) -> Option<Value> {
    let query = title(raw);
    if let Some(m)=rx!(r"^(?:그|이|방금|직전|방금\s*등록한)\s*(?:거|것|항목|(일정|미팅|약속|알람|메모|기억|할\s*일))?$").captures(query){
        let item=focus?;
        if let Some(category)=m.get(1){
            if item["kind"]!=kind(category.as_str()).unwrap_or("event"){return None;}
        }
        return Some(item);
    }
    if query.is_empty()
        || query.chars().count() > 80
        || rx!(r"모든|전부|전체|다\s*같이|한꺼번에").is_match(query)
    {
        return None;
    }
    find(query)
}

fn lead(number: &str, unit: &str) -> Option<i64> {
    let minutes = match unit {
        "시간" => 60,
        "분" => 1,
        "일" => 1440,
        _ => return None,
    };
    Some(minutes * val(number)?)
}

fn add(text: &str, now: Stamp) -> Plan {
    if let Some(m) = rx!(r"^(메모|기억|할\s*일)\s*[:：]\s*(.+)$").captures(text) {
        return propose("desk_add", json!({"kind":kind(&m[1])?,"title":&m[2]}));
    }
    if let Some(m) = rx!(
        r"^(.+?)\s*(?:라고\s*)?(메모|기억)(?:해|해둬|해\s*둬|로\s*저장해|으로\s*저장해)",
        please!(),
        "$"
    )
    .captures(text)
    {
        let subject = title(&m[1]);
        let reference = rx!(
            r"^(?:(?:그|이|저)\s*(?:거|것|걸|얘기|내용|정보)|저장된\s*내용|",
            r"(?:그거\s*)?(?:내가\s*)?(?:아까|방금|전에|지난번에|어제)\s*",
            r"(?:말|얘기|이야기|언급|요청)(?:한|했던)\s*(?:거|것|건|걸|내용))",
            r"(?:도|으로)?(?:\s*꼭)?$"
        );
        if subject.is_empty() || reference.is_match(subject) {
            return None;
        }
        if &m[2] == "기억" {
            let recall = rx!(
                r"뭔지|뭐|누구|무엇|어딘지|어디|언제|어느|얼마|어떻게|무슨|어떤|몇\s*시였|",
                r"^(?:그거|그것|그걸|이거|이것|이걸|나|그\s*(?:얘기|내용))$|",
                r"(?:는지|던지|였는지|했는지|인지|했지|였지|뭐지|누구지|맞는지)(?:를|도|는)?(?:\s|$)"
            );
            let statement =
                rx!(r"(?:이야|야|예요|이에요|입니다|해요|좋아|싫어|선호해|살아|일해|[가-힣]다)$");
            if recall.is_match(subject)
                || (text.ends_with("기억해") && !statement.is_match(subject))
            {
                return None;
            }
        }
        return propose("desk_add", json!({"kind":kind(&m[2])?,"title":subject}));
    }
    if let Some(m) = rx!(
        r"^(메모|기억)(?:에)?\s+(.+?)\s*",
        setting!(),
        please!(),
        "$"
    )
    .captures(text)
    {
        return propose(
            "desk_add",
            json!({"kind":kind(&m[1])?,"title":title(&m[2])}),
        );
    }
    if let Some(m) = rx!(r"^(.+?)라고\s*알려", please!(), "$").captures(text) {
        let (body, at, repeat) = schedule(&m[1], now, "alarm", "")?;
        if at.len() != 16
            || body.is_empty()
            || rx!(r"일정|조회|날짜|등록|추가|잡고").is_match(&body)
        {
            return None;
        }
        let name = format!("{}기", body.strip_suffix('으').unwrap_or(&body));
        return propose(
            "desk_add",
            json!({"kind":"alarm","title":name,"at":at,"repeat":repeat,"lead":0}),
        );
    }

    let mut command = rx!(r"(브리핑|알람)(?:을)?\s*해", please!(), "$")
        .replace(text, "$1 설정해줘")
        .into_owned();
    let mut advance = None;
    if let Some(m) = rx!(
        r"^(.+?)\s*",
        combined!(),
        r"[ ,]+",
        ahead!(),
        r"\s*알려",
        please!(),
        "$"
    )
    .captures(&command)
    {
        advance = Some(lead(&m[2], &m[3])?);
        command = format!("{} 등록해줘", m[1].trim());
    }
    let body = command[..ending().find(&command)?.start()].trim();
    let (off, body) = take(
        rx!(
            r"(?:알림|알람)(?:은|는|을|를|이|가|도)?\s*(?:설정\s*)?",
            r"(?:없이|빼고|끄고|안\s*오게|제외하고|울리지\s*않게)(?:\s|$)"
        ),
        body,
        Boundary::Any,
    )?;
    if rx!(r"등록하고|추가하고|잡고|등록해|말고|그리고|하고\s+나서|\s*및\s+").is_match(&body)
    {
        return None;
    }
    let (category, body) = take(
        rx!(r"(할\s*일|일정|메모|기억|알람|알림|브리핑)(?:으로|로|을|를|에)?(?:\s|$)"),
        &body,
        Boundary::NoHangul,
    )?;
    if category.is_none()
        && rx!(r"예약|예매|주문|(?:회의실|식당|객실|숙소|좌석|기차표|항공권)(?:을|를)?\s*잡")
            .is_match(&command)
    {
        return None;
    }
    let kind = match category {
        Some(m) => kind(&m[1])?,
        None => "event",
    };
    if off.is_some() {
        if !matches!(kind, "event" | "task") || advance.is_some() {
            return None;
        }
        advance = Some(-1);
    }
    if matches!(kind, "memory" | "note") {
        let content = title(&body);
        if content.is_empty() {
            return None;
        }
        return propose("desk_add", json!({"kind":kind,"title":content}));
    }
    let (body, at, repeat) = schedule(&body, now, kind, "")?;
    let body = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let content = match (kind, title(&body)) {
        ("alarm", "") => "알람",
        ("briefing", "" | "아침") => "아침 브리핑",
        (_, v) => v,
    };
    if content.is_empty()
        || (kind == "event" && at.is_empty())
        || (matches!(kind, "alarm" | "briefing") && at.len() != 16)
    {
        return None;
    }
    let minutes = advance.unwrap_or(if at.len() == 16 { 0 } else { -1 });
    propose(
        "desk_add",
        json!({"kind":kind,"title":content,"at":at,"repeat":repeat,"lead":minutes}),
    )
}

pub(crate) fn parse(
    raw: &str,
    now: Stamp,
    focus: Option<Value>,
    mut find: impl FnMut(&str) -> Option<Value>,
) -> Plan {
    let norm = raw
        .nfkc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let content = rx!(r"^모모야[ ,]+").replace(norm.trim_matches([' ', '.', '!']), "");
    let text = content.as_ref();
    if text.is_empty() {
        return None;
    }
    if let Some(query) = lookup(text.trim_end_matches('?')) {
        return Some(query);
    }
    if online_or_unsafe(text) || dependency(text) || text.contains(';') {
        return None;
    }
    if let Some(timer) = countdown(text) {
        return Some(timer);
    }
    if !rx!(combined!()).is_match(text) {
        if let Some(m) = rx!(
            r"^(.+?)\s*(삭제|지워|완료|다시\s*열어|다시\s*열기)(?:해)?",
            please!(),
            "$"
        )
        .captures(text)
        {
            let item = target(&m[1], focus, &mut find)?;
            let op = match &m[2] {
                "삭제" | "지워" => "delete",
                "완료" => "done",
                _ => "reopen",
            };
            return propose(
                "desk_action",
                json!({"id":item["id"],"rev":item["rev"],"action":op}),
            );
        }
        if let Some(m) = rx!(r"^(.+?)\s+(?:옮겨|바꿔|변경해|수정해)", please!(), "$").captures(text)
        {
            let (_, raw) = take(date_expr(), &m[1], Boundary::NoDigit)?;
            let (_, raw) = take(time_expr(), &raw, Boundary::NoDigitOrColon)?;
            let item = target(&raw, focus, &mut find)?;
            let before = string(&item, "at");
            if before.is_empty() {
                return None;
            }
            let (_, at, _) = schedule(&m[1], now, string(&item, "kind"), before)?;
            return propose(
                "desk_edit",
                json!({"id":item["id"],"rev":item["rev"],"at":at,"lead":item["lead"]}),
            );
        }
        if let Some(m) = rx!(ahead!()).captures(text) {
            let token = m.get(0)?;
            if rx!(r"^\s*(?:알려|알림(?:\s*설정해)?)", please!(), "$")
                .is_match(&text[token.end()..])
            {
                let item = target(&text[..token.start()], focus, &mut find)?;
                if !matches!(string(&item, "kind"), "event" | "task")
                    || string(&item, "at").len() != 16
                {
                    return None;
                }
                return propose(
                    "desk_edit",
                    json!({"id":item["id"],"rev":item["rev"],"lead":lead(&m[1],&m[2])?}),
                );
            }
        }
    }
    add(text, now)
}
