//! Closed notebook selectors and edits shared by the four local grammars.
//! A number is the persistent entry ID, never the position in a sorted view.
use crate::{
    calendar::{self as cal, Date, Stamp},
    foreign,
    records::{string, Entry},
    text, validation,
    Language::{self, En, Ja, Ko, Zh},
    MAX_ID, MAX_LEAD,
};
use chrono::Duration;
use regex::{Captures, Regex};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

pub(super) enum Parsed {
    Other,
    Reject,
    Proposal(&'static str, Value),
}

macro_rules! pattern {
    ($s:expr) => {{
        static PATTERN: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($s).expect("notebook selector grammar"));
        &*PATTERN
    }};
}

macro_rules! localized {
    ($lang:expr, $ko:literal, $en:literal, $ja:literal, $zh:literal $(,)?) => {
        match $lang {
            Ko => pattern!($ko),
            En => pattern!($en),
            Ja => pattern!($ja),
            Zh => pattern!($zh),
        }
    };
}

fn capture<'a>(m: &Captures<'a>, name: &str) -> Option<&'a str> {
    m.name(name).map(|s| s.as_str().trim())
}

fn category(lang: Language, token: &str) -> Option<&'static str> {
    let label = token.to_ascii_lowercase().replace(' ', "");
    match (lang, label.as_str()) {
        (Ko, "수첩" | "수첩항목" | "항목")
        | (En, "item" | "entry" | "entries" | "items" | "notebook")
        | (Ja, "項目" | "手帳")
        | (Zh, "项目" | "记录" | "记事本") => Some(""),
        (Ko, "미팅" | "약속") | (En, "event" | "meeting" | "appointment") => Some("event"),
        (En, "task" | "to-do" | "todo") => Some("task"),
        (En, "note" | "memo") => Some("note"),
        (En, "memory") => Some("memory"),
        (En, "alarm") => Some("alarm"),
        (En, "timer") => Some("timer"),
        (En, "briefing" | "briefings" | "scheduledbriefings")
        | (Ja, "ブリーフィング")
        | (Zh, "简报")
        | (Ko, "아침브리핑") => Some("briefing"),
        (Ko, _) => text::kind(token),
        _ => foreign::categories(token),
    }
}

fn reject_content(s: &str) -> bool {
    text::online_or_unsafe(s) || text::dependency(s) || foreign::blocked(s)
        || pattern!(r"(?i)\b(?:and (?:add|change|complete|delete|edit|move|rename|set|also)|instead|except)\b|그리고|또는|이어서|それから|そして|同時に|并且|同时|再帮我").is_match(s)
}

fn day(lang: Language, raw: &str, now: Stamp) -> Option<Date> {
    if lang == Ko {
        return text::query_day(raw, now.date());
    }
    if raw.len() == 10 && raw.is_ascii() {
        return Some(cal::parse_at(raw).ok()?.date());
    }
    match (lang, raw) {
        (En, s) if s.eq_ignore_ascii_case("the day after tomorrow") => {
            now.date().succ_opt()?.succ_opt()
        }
        (Ja, "明後日") | (Zh, "后天") => now.date().succ_opt()?.succ_opt(),
        (Ja | Zh, _) => {
            let d = pattern!(r"^([0-9]{4})年([0-9]{1,2})月([0-9]{1,2})日$").captures(raw)?;
            Date::from_ymd_opt(d[1].parse().ok()?, d[2].parse().ok()?, d[3].parse().ok()?)
        }
        _ => None,
    }
}

fn lookup(lang: Language, request: &str, now: Stamp) -> Option<Value> {
    let query = request.trim_end_matches('?').trim();
    let scheduled = localized!(
        lang,
        r"^(?:예약된\s*|아침\s*)?브리핑\s*목록(?:을)?\s*(?:보여|알려|조회해)\s*(?:줘|주세요)?$",
        r"(?i)^(?:list|show)(?: me)? (?:my )?(?:scheduled )?briefings$",
        r"^(?:登録した|予約した)?ブリーフィング(?:の)?一覧を?(?:見せて|表示して)$",
        r"^(?:列出|查看|显示)(?:已设置的|定时)?简报列表$",
    );
    if scheduled.is_match(query) {
        return Some(json!({"kind":"briefing","scope":"all"}));
    }
    let by_date = localized!(
        lang,
        r"^(?P<day>.+?)\s*(?:의\s*)?(?P<kind>일정|할\s*일|알람|타이머|브리핑|수첩)\s*(?:목록)?(?:을|를)?\s*(?:알려|보여|확인해|조회해)\s*(?:줘|주세요)?$",
        r"(?i)^(?:list|show|read)(?: me)? (?:my )?(?P<kind>events|schedule|appointments|tasks|alarms|timers|briefings|entries) (?:on|for) (?P<day>.+)$",
        r"^(?P<day>.+?)の(?P<kind>予定|タスク|アラーム|タイマー|ブリーフィング|手帳)(?:の一覧)?を?(?:教えて|見せて|表示して)$",
        r"^(?:查看|显示|列出|查询)(?P<day>.+?)的?(?P<kind>日程|任务|待办|闹钟|计时器|简报|记录)$",
    );
    if let Some(m) = by_date.captures(query) {
        if let Some(date) = day(lang, &m["day"], now) {
            let date = date.to_string();
            cal::parse_at(&date).ok()?;
            return Some(json!({"day":date, "scope":"all", "kind":category(lang,&m["kind"])?}));
        }
    }
    let keywords = localized!(
        lang,
        r"^(?P<q>.{1,80}?)\s+(?:관련\s*)?(?P<kind>일정|할\s*일|메모|기억|알람|타이머|브리핑|수첩)(?:을|를)?\s*(?:찾아|검색해)\s*(?:줘|주세요)?$",
        r"(?i)^(?:find|show|search)(?: me)? (?:my )?(?P<kind>events|tasks|notes|memories|alarms|timers|briefings|entries|notebook) (?:about|containing|for) (?P<q>.{1,80})$",
        r"^(?P<q>.{1,80}?)(?:に関する|を含む|の)(?P<kind>予定|タスク|メモ|記憶|アラーム|タイマー|ブリーフィング|項目)を(?:探して|検索して|見せて)$",
        r"^(?:查找|搜索|查询)(?:包含|有关|关于)(?P<q>.{1,80}?)的(?P<kind>日程|任务|待办|笔记|记忆|闹钟|计时器|简报|记录)$",
    );
    let m = keywords.captures(query)?;
    let keyword = validation::clean(&m["q"], 80, false).ok()?;
    // A malformed calendar query must not silently become a title search.
    if reject_content(&keyword)
        || pattern!(r"#\d|\d\s*[번番]|[0-9]{4}[-年][0-9]|(?i)\b(?:today|tomorrow|show|all|dated)\b|오늘|내일|수첩에서|明日|今日|今天|明天").is_match(&keyword)
    {
        return None;
    }
    Some(json!({"kind":category(lang,&m["kind"])?,"query":keyword}))
}

struct Target {
    source: Source,
    kind: &'static str,
}

enum Source {
    Number(i64),
    Title(String),
    Focus,
}

fn named(lang: Language, subject: &str) -> Option<Target> {
    let open = subject.find(['"', '“', '‘', '「', '『', '\''])?;
    let left = subject[open..].chars().next()?;
    let right = match left {
        '“' => '”',
        '‘' => '’',
        '「' => '」',
        '『' => '』',
        c => c,
    };
    let rest = &subject[open + left.len_utf8()..];
    let (title, suffix) = rest.split_once(right)?;
    let label = match (subject[..open].trim(), suffix.trim()) {
        ("", label) if lang == Ja => label.strip_prefix('の').unwrap_or(label),
        (label, "") if lang == Ja => label.strip_suffix('の').unwrap_or(label),
        (label, "") => label,
        ("", label) => label,
        _ => return None,
    };
    let kind = category(lang, label)?;
    if kind.is_empty()
        || reject_content(title)
        || title.contains(['"', '“', '”', '‘', '’', '「', '」', '『', '』'])
    {
        return None;
    }
    Some(Target {
        kind,
        source: Source::Title(validation::clean(title, 240, false).ok()?),
    })
}

fn target(lang: Language, subject: &str) -> Option<Target> {
    let subject = if lang == Ko {
        subject.strip_prefix("수첩에서 ").unwrap_or(subject)
    } else {
        subject
    };
    if let Some(target) = named(lang, subject) {
        return Some(target);
    }
    let m = localized!(
        lang,
        r"^(?:(?P<kind>수첩(?:\s*항목)?|항목|일정|미팅|약속|할\s*일|메모|기억|알람|타이머|브리핑)\s*)?(?:#\s*(?P<hash>[0-9]+)|(?P<id>[0-9]+)\s*번)(?:\s*(?P<after>항목|일정|미팅|약속|할\s*일|메모|기억|알람|타이머|브리핑))?$",
        r"(?i)^(?:the )?(?:(?P<kind>item|entry|task|to-do|event|meeting|appointment|note|memory|alarm|timer|briefing)\s*(?:number |#)?|#)\s*(?P<id>[0-9]+)$",
        r"^(?:(?P<kind>項目|予定|タスク|メモ|記憶|アラーム|タイマー|ブリーフィング)\s*)?(?:#\s*(?P<hash>[0-9]+)|(?P<id>[0-9]+)番)(?:(?:の)?(?P<after>項目|予定|タスク|メモ|記憶|アラーム|タイマー|ブリーフィング))?$",
        r"^(?:(?P<kind>项目|记录|日程|任务|待办|笔记|记忆|闹钟|计时器|简报)\s*(?:#|编号)?\s*(?P<id>[0-9]+)|#\s*(?P<hash>[0-9]+)|第(?P<n>[0-9]+)(?:项|条|个)(?P<after>记录|日程|任务|待办|笔记|记忆|闹钟|计时器|简报)?)$",
    );
    if let Some(m) = m.captures(subject) {
        let id = capture(&m, "id")
            .or_else(|| capture(&m, "hash"))
            .or_else(|| capture(&m, "n"))?;
        if id.starts_with('0') {
            return None;
        }
        let id = id.parse().ok()?;
        if !(1..=MAX_ID).contains(&id) {
            return None;
        }
        let kind = match (capture(&m, "kind"), capture(&m, "after")) {
            (Some(label), None) | (None, Some(label)) => category(lang, label)?,
            (None, None) => "",
            (Some(prefix), Some(suffix)) if category(lang, prefix) == Some("") => {
                category(lang, suffix)?
            }
            (Some(prefix), Some(suffix)) if category(lang, suffix) == Some("") => {
                category(lang, prefix)?
            }
            _ => return None,
        };
        return Some(Target {
            source: Source::Number(id),
            kind,
        });
    }
    let m = localized!(
        lang,
        r"^(?:그거|그것|이거|(?:그|이|직전)\s*(?P<kind>항목|일정|미팅|약속|할\s*일|메모|기억|알람|타이머|브리핑))$",
        r"(?i)^(?:it|that|(?:this|that) (?P<kind>item|entry|task|event|meeting|note|memory|alarm|timer|briefing))$",
        r"^(?:それ|この項目|その(?P<kind>項目|予定|タスク|メモ|記憶|アラーム|タイマー|ブリーフィング))$",
        r"^(?:它|这一项|这条记录|这(?:条|项|个)(?P<kind>日程|任务|待办|笔记|记忆|闹钟|计时器|简报))$",
    ).captures(subject)?;
    let kind = match capture(&m, "kind") {
        Some(label) => category(lang, label)?,
        None => "",
    };
    Some(Target {
        source: Source::Focus,
        kind,
    })
}

enum Change<'a> {
    Read,
    Status(&'static str),
    Title(&'a str),
    Move(&'a str),
    Repeat(&'static str),
    Lead(i64),
    AllDay,
    Undated,
}

fn change(lang: Language, request: &str) -> Option<(Target, Change<'_>)> {
    use Change::*;
    let read = localized!(
        lang,
        r"^(?P<target>.+?)(?:을|를)?\s*(?:보여|알려|읽어|조회해|확인해)\s*(?:줘|주세요)?$",
        r"(?i)^(?:show|read|look at)(?: me)? (?P<target>.+)$",
        r"^(?P<target>.+?)を(?:見せて|表示して|読んで|教えて)$",
        r"^(?:查看|显示|读出)(?P<target>.+)$",
    );
    if let Some(m) = read.captures(request.trim_end_matches('?').trim()) {
        let mut subject = capture(&m, "target")?;
        // 手帳3番 and 手帳の3番 are short forms of 3番の項目. Only
        // normalize an explicit numeric selector, and only for reads.
        if lang == Ja {
            if let Some(rest) = subject.strip_prefix("手帳") {
                let number = rest.strip_prefix('の').unwrap_or(rest).trim_start();
                if matches!(number.as_bytes().first(), Some(b'0'..=b'9' | b'#')) {
                    subject = number;
                }
            }
        }
        if let Some(who) = target(lang, subject) {
            return Some((who, Read));
        }
    }
    if request.contains('?') || reject_content(request) {
        return None;
    }

    macro_rules! command {
        ($ko:literal, $en:literal, $ja:literal, $zh:literal, $op:expr) => {
            if let Some(m) = localized!(lang, $ko, $en, $ja, $zh).captures(request) {
                if let Some(who) = target(lang, capture(&m, "target")?) {
                    return Some((who, $op(&m)?));
                }
            }
        };
    }
    command!(
        r"^(?P<target>.+?)(?:을|를)?\s*(?:완료(?:로)?(?:\s*처리)?|끝내)(?:해)?\s*(?:줘|주세요)?$",
        r"(?i)^(?:complete|finish) (?P<target>.+)$",
        r"^(?P<target>.+?)を完了(?:に)?して$",
        r"^完成(?P<target>.+)$",
        |_| Some(Status("done"))
    );
    command!(
        r"^(?P<target>.+?)(?:을|를)?\s*완료로\s*표시해\s*(?:줘|주세요)?$",
        r"(?i)^mark (?P<target>.+?) (?:as )?(?:done|completed)$",
        r"^(?P<target>.+?)を完了済みにして$",
        r"^把(?P<target>.+?)标记为已完成$",
        |_| Some(Status("done"))
    );
    command!(
        r"^(?P<target>.+?)(?:을|를)?\s*(?:다시\s*(?:열어|열기)|재개해|완료\s*취소해|미완료로\s*바꿔)\s*(?:줘|주세요)?$",
        r"(?i)^reopen (?P<target>.+)$",
        r"^(?P<target>.+?)を(?:再開して|未完了にして)$",
        r"^(?:重新打开|恢复)(?P<target>.+)$",
        |_| Some(Status("reopen"))
    );
    command!(
        r"^(?P<target>.+?)(?:을|를)?\s*(?:삭제(?:해)?|지워)\s*(?:줘|주세요)?$",
        r"(?i)^(?:delete|remove) (?P<target>.+)$",
        r"^(?P<target>.+?)を(?:削除して|消して)$",
        r"^(?:删除|移除)(?P<target>.+)$",
        |_| Some(Status("delete"))
    );
    command!(
        r"^(?P<target>.+?)(?:의)?\s*(?:제목|이름|내용)(?:을|를)?\s+(?P<v>.+?)(?:으로|로)\s*(?:바꿔|수정해|변경해)\s*(?:줘|주세요)?$",
        r"(?i)^(?:rename |(?:set|change) (?:the )?(?:title|name|text) of )(?P<target>.+?) to (?P<v>.+)$",
        r"^(?P<target>.+?)の(?:タイトル|名前|内容)を(?P<v>.+?)に(?:変更して|変えて|して)$",
        r"^把(?P<target>.+?)的(?:标题|名字|名称|内容)(?:改为|改成|修改为)(?P<v>.+)$",
        |m| capture(m, "v").map(Title)
    );
    command!(
        r"^(?P<target>.+?)(?:을|를)?\s*(?P<v>매일|평일(?:마다)?|매주|매월|매달)(?:로)?\s*반복(?:으로)?\s*(?:해|설정해|바꿔|변경해)\s*(?:줘|주세요)?$",
        r"(?i)^(?:repeat |set |make )(?P<target>.+?) (?:to repeat )?(?P<v>daily|every day|weekdays|on weekdays|weekly|monthly)$",
        r"^(?P<target>.+?)を(?P<v>毎日|平日|毎週|毎月)(?:に)?(?:繰り返して|繰り返しにして)$",
        r"^(?:把|将|让)(?P<target>.+?)(?:设置为|设为|改为)?(?P<v>每天|每日|工作日|每周|每月)重复$",
        |m| match capture(m, "v")?.to_ascii_lowercase().as_str() {
            "매일" | "daily" | "every day" | "毎日" | "每天" | "每日" =>
                Some(Repeat("daily")),
            "평일" | "평일마다" | "on weekdays" | "weekdays" | "平日" | "工作日" =>
                Some(Repeat("weekdays")),
            "매주" | "weekly" | "毎週" | "每周" => Some(Repeat("weekly")),
            "매월" | "매달" | "monthly" | "毎月" | "每月" => Some(Repeat("monthly")),
            _ => None,
        }
    );
    command!(
        r"^(?P<target>.+?)(?:의)?\s*반복(?:을)?\s*(?:꺼|취소해|해제해|중지해|끝내)\s*(?:줘|주세요)?$",
        r"(?i)^(?:stop repeating |turn off repeat for |disable repetition for )(?P<target>.+)$",
        r"^(?P<target>.+?)の繰り返しを(?:やめて|解除して|止めて)$",
        r"^(?:取消|关闭|停止)(?P<target>.+?)的重复$",
        |_| Some(Repeat("none"))
    );
    command!(
        r"^(?P<target>.+?)(?:의)?\s*(?:미리\s*)?알림(?:을)?\s*(?:꺼|취소해|해제해|없애)\s*(?:줘|주세요)?$",
        r"(?i)^(?:turn off|disable|remove) (?:the )?reminders? for (?P<target>.+)$",
        r"^(?P<target>.+?)の(?:通知|リマインダー)を(?:オフにして|解除して|消して)$",
        r"^(?:取消|关闭)(?P<target>.+?)的提醒$",
        |_| Some(Lead(-1))
    );
    command!(
        r"^(?P<target>.+?)(?:의)?\s*(?:시작\s*)?(?:정각에\s*알려|알림(?:을)?\s*정각으로\s*바꿔)\s*(?:줘|주세요)?$",
        r"(?i)^remind me (?:at the start of|on time for) (?P<target>.+)$",
        r"^(?P<target>.+?)の(?:開始時刻|定刻)に(?:通知して|知らせて)$",
        r"^(?P<target>.+?)开始时提醒我$",
        |_| Some(Lead(0))
    );
    command!(
        r"^(?P<target>.+?)(?:(?:을|를|의)\s*|\s+)(?P<n>[0-9]{1,5})\s*(?P<u>분|시간|일)\s*전(?:에)?\s*알려\s*(?:줘|주세요)?$",
        r"(?i)^(?:remind|notify) me (?P<n>[0-9]{1,5})\s*(?P<u>minutes?|hours?|days?) before (?P<target>.+)$",
        r"^(?P<target>.+?)の(?P<n>[0-9]{1,5})(?P<u>分|時間|日)前に(?:通知して|知らせて|教えて)$",
        r"^(?:在)?(?P<target>.+?)(?:开始)?提前(?P<n>[0-9]{1,5})(?P<u>分钟|小时|天)提醒我$",
        |m| {
            let multiplier = match capture(m, "u")?.to_ascii_lowercase().as_str() {
                "시간" | "hour" | "hours" | "時間" | "小时" => 60,
                "일" | "day" | "days" | "日" | "天" => 1440,
                _ => 1,
            };
            let value = capture(m, "n")?.parse::<i64>().ok()? * multiplier;
            (1..=MAX_LEAD).contains(&value).then_some(Lead(value))
        }
    );
    command!(
        r"^(?P<target>.+?)(?:을|를)?\s*종일(?:\s*일정)?(?:으로|로)\s*(?:바꿔|설정해|변경해)\s*(?:줘|주세요)?$",
        r"(?i)^(?:make|set) (?P<target>.+?) (?:to )?all[- ]day$",
        r"^(?P<target>.+?)を終日に(?:変更して|して)$",
        r"^把(?P<target>.+?)(?:改为|改成|设为)全天$",
        |_| Some(AllDay)
    );
    command!(
        r"^(?P<target>.+?)(?:의)?\s*(?:기한|마감일|날짜)(?:을|를)?\s*(?:지워|없애|해제해)\s*(?:줘|주세요)?$",
        r"(?i)^(?:clear|remove) (?:the )?due date (?:of|from|for) (?P<target>.+)$",
        r"^(?P<target>.+?)の(?:期限|期日)を(?:解除して|消して)$",
        r"^(?:清除|取消)(?P<target>.+?)的截止日期$",
        |_| Some(Undated)
    );
    let moved = localized!(
        lang,
        r"^(?P<body>.+?)(?:으로|로|에)\s*(?:옮겨|바꿔|변경해|수정해)\s*(?:줘|주세요)?$",
        r"(?i)^(?:move|reschedule) (?P<target>.+?) to (?P<v>.+)$",
        r"^(?P<target>.+?)を(?P<v>.+?)に(?:変更して|移動して|ずらして)$",
        r"^把(?P<target>.+?)(?:改到|移到|改为|改成)(?P<v>.+)$",
    )
    .captures(request)?;
    if let Some(body) = capture(&moved, "body") {
        // Both the Korean selector and its date/time can contain spaces.
        // Prefer the most specific complete selector (e.g. "1번 할 일").
        return body.match_indices(' ').rev().find_map(|(i, _)| {
            let label = body[..i].strip_suffix(['을', '를']).unwrap_or(&body[..i]);
            Some((target(lang, label)?, Move(&body[i + 1..])))
        });
    }
    Some((
        target(lang, capture(&moved, "target")?)?,
        Move(capture(&moved, "v")?),
    ))
}

fn propose(lang: Language, action: Change<'_>, now: Stamp, item: &Value) -> Option<Parsed> {
    let mut args = json!({"id":item["id"],"rev":item["rev"]});
    let kind = string(item, "kind");
    let at = string(item, "at");
    match action {
        Change::Read => return Some(Parsed::Proposal("desk_list", json!({"id":item["id"]}))),
        Change::Status(op) => {
            args["action"] = op.into();
            return Some(Parsed::Proposal("desk_action", args));
        }
        Change::Title(value) => {
            let title = validation::clean(value, 240, false).ok()?;
            if pattern!(r"(?i)[,;!?。#、]|\b(?:and|then|or|to delete)\b|하고\s|삭제해|바꾸고|して|それから|并|然后").is_match(&title) {
                return None;
            }
            args["title"] = title.into();
        }
        Change::Move(value) if !matches!(kind, "memory" | "note") => {
            let target = match lang {
                Ko => text::reschedule(value, now, item)?,
                _ => foreign::reschedule(lang, value, now, item)?,
            };
            if target.len() == 10 && !matches!(kind, "event" | "task") {
                return None;
            }
            args["lead"] = if target.len() == 10 {
                json!(-1)
            } else if at.len() == 16 {
                item["lead"].clone()
            } else {
                json!(0)
            };
            args["at"] = target.into();
        }
        Change::Repeat(frequency) if !at.is_empty() && kind != "timer" => {
            args["repeat"] = frequency.into();
            // Changing a running series must start from the next unelapsed
            // occurrence, not a start date that may be months in the past.
            if item["repeat"] != "none" && item["repeat"] != frequency && item["done"] == false {
                let notice = string(item, "notify_at");
                let next = if notice.is_empty() {
                    at.to_string()
                } else {
                    let occurrence = cal::parse_internal(notice)
                        .ok()?
                        .checked_add_signed(Duration::minutes(item["lead"].as_i64()?))?;
                    cal::minute(occurrence)
                };
                args["at"] = next.into();
            }
        }
        Change::Lead(lead) if matches!(kind, "event" | "task") && at.len() == 16 => {
            args["lead"] = lead.into()
        }
        Change::AllDay if matches!(kind, "event" | "task") && at.len() == 16 => {
            args["at"] = at.get(..10)?.into();
            args["lead"] = json!(-1);
        }
        Change::Undated if kind == "task" && !at.is_empty() && item["repeat"] == "none" => {
            args["at"] = "".into();
            args["lead"] = json!(-1);
        }
        _ => return None,
    }
    Some(Parsed::Proposal("desk_edit", args))
}

pub(super) fn parse(
    lang: Language,
    raw: &str,
    now: Stamp,
    db: &Connection,
    focus: Option<&Value>,
) -> Result<Parsed, String> {
    let normalized = raw
        .nfkc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let prefix = localized!(
        lang,
        r"^모모야[ ,]+",
        r"(?i)^(?:hey )?(?:momo[, ]+)?(?:please )?",
        r"^(?:モモ(?:ちゃん)?[、, ]*)?(?:お願い[、, ]*)?",
        r"^(?:(?:Momo|莫莫)[,、 ]*)?(?:请)?(?:帮我|为我|替我)?",
    );
    let clean = prefix.replace(normalized.trim_matches([' ', '.', '。', '!']), "");
    let text = match lang {
        Ja => clean.trim_end_matches("ください"),
        _ => &clean,
    }
    .trim();
    let Some((target, action)) = change(lang, text) else {
        if let Some(args) = lookup(lang, text, now) {
            return Ok(Parsed::Proposal("desk_list", args));
        }
        // Don't reinterpret a malformed number or unknown numbered command
        // as a free-form title and accidentally edit some other entry.
        let number = localized!(
            lang,
            r"#\s*[0-9]|[0-9]\s*번",
            r"(?i)#\s*[0-9]|\b(?:item|entry|task|event|meeting|note|memory|alarm|timer|briefing)\s+(?:number )?[0-9]",
            r"#\s*[0-9]|[0-9]番",
            r"#\s*[0-9]|第[0-9]+(?:项|条|个)",
        );
        let modifying = pattern!(
            r"(?i)제목|알려|끄기|반복|해제|수정|삭제|지워|완료|다시\s*열|옮겨|바꿔|변경|만들고|\b(?:delete|rename|change|move|remove|repeat|complete|mark|reopen)\b|削除|変更|移動|通知|再開|完了|繰り返し|删除|修改|改到|改成|改为|重复|完成|恢复"
        );
        return Ok(if number.is_match(text) && modifying.is_match(text) {
            Parsed::Reject
        } else {
            Parsed::Other
        });
    };
    let explicit;
    let item = match target.source {
        Source::Number(id) => {
            let Some(row) = Entry::fetch(db, id)? else {
                return Ok(if matches!(action, Change::Read) {
                    Parsed::Proposal("desk_list", json!({"id":id}))
                } else {
                    Parsed::Reject
                });
            };
            explicit = row.public(now.date(), None)?;
            &explicit
        }
        Source::Title(title) => {
            let Some(row) = Entry::named(db, target.kind, &title)? else {
                return Ok(Parsed::Reject);
            };
            explicit = row.public(now.date(), None)?;
            &explicit
        }
        Source::Focus => match focus {
            Some(row) => row,
            None => return Ok(Parsed::Reject),
        },
    };
    if !target.kind.is_empty() && target.kind != item["kind"] {
        return Ok(Parsed::Reject);
    }
    Ok(propose(lang, action, now, item).unwrap_or(Parsed::Reject))
}
