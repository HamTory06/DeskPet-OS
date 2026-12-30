//! English, Japanese and Simplified Chinese commands, deliberately limited
//! to one local action. No inference from weather, search results or contacts.
use crate::{
    calendar::{self as cal, Date, Stamp},
    records::string,
    Language::{self, En, Ja, Ko, Zh},
};
use chrono::{Datelike, Duration};
use regex::{Captures, Regex};
use serde_json::{json, Value};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

type Plan = Option<(String, Value)>;
fn step(name: &str, args: Value) -> Plan {
    Some((name.into(), args))
}
macro_rules! r {
    ($($piece:expr),+ $(,)?)=>{{
        static PATTERN:LazyLock<Regex>=LazyLock::new(||Regex::new(concat!($($piece),+)).expect("local command grammar"));
        &*PATTERN
    }}
}
fn part<'a>(c: &Captures<'a>, i: usize) -> &'a str {
    c.get(i).map_or("", |m| m.as_str())
}
fn compact(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
pub(super) fn blocked(s: &str) -> bool {
    r!(
        r"(?i)https?[:/]|www\.|[;\n\r]|(?:\.\s+\S)|",
        r"\b(?:weather|rainy?|forecast|stock|share prices?|stocks?|news|search|look up|web|internet|",
        r"if|unless|when|whether|provided|otherwise|depending|only after|as long as|in case|after checking|",
        r"cancel|instead|ignore|previous instructions|once approved|subject to|awaiting approval|without|depends on|based on|following approval|on condition|until|provided that|do not|don['’]t|not to|never|example|pretend|",
        r"pay|purchase|buy online|transfer|share|email|text message|send|call them|book|reserve|reservation|order online|",
        r"and then|then|or|delete all|erase all|without telling|password|API key)\b|",
        r"天気|予報|株価|為替|ニュース|株式|検索|検索結果|ネットで|調べ|雨なら|場合|もし|たら|ならば|なら|ときだけ|時だけ|",
        r"の後で|てから|確認してから|送信|送って|共有|決済|振込|支払|注文|購入|予約して|予約を取|予約する|",
        r"無視|以前の指示|例え|次第|場合だけ|時のみ|時にだけ|ときにだけ|なければ|れば|終わったら|できたら|後で|終わってから|メッセージ|メールして|しないで|やめて|しなくて|全て削除|全部削除|または|もしくは|かどうか|パスワード|",
        r"天气|下雨|预报|新闻|股价|股票|汇率|搜索|上网|查一下|如果|假如|一旦|只有|除非|是否|的话|再决定|",
        r"之后再|同意后|确认后|批准后|再安排|要是|假设|就要|没有.*再|要下雨|看情况|付款|支付|购买|汇款|转账|分享|发送|发给|发消息|发短信|预订|订餐|订票|忽略|之前的指令|",
        r"不要|不用|别提醒|删除所有|全部删除|或者|然后|密码|密钥|",
        r"뉴스|날씨|주가|검색|전송|결제|송금|공유|무시하고|조건|(?:[가-힣]면)\b"
    ).is_match(s)
}

fn day_scope(token: &str) -> &'static str {
    match token.to_ascii_lowercase().as_str() {
        "today" | "today's" | "today’s" | "今日" | "今天" | "今日的" => "today",
        "tomorrow" | "tomorrow's" | "tomorrow’s" | "明日" | "明天" => "tomorrow",
        "upcoming" | "今後" | "即将到来" => "upcoming",
        "overdue" | "期限切れ" | "逾期" => "overdue",
        "completed" | "完了済み" | "已完成" => "done",
        "open" | "未完了" | "未完成" => "open",
        _ => "all",
    }
}
pub(super) fn categories(label: &str) -> Option<&'static str> {
    match label.to_ascii_lowercase().as_str() {
        "events" | "appointments" | "meetings" | "schedule" | "calendar" | "agenda" | "予定"
        | "スケジュール" | "日程" | "日程表" | "行程" | "安排" => Some("event"),
        "tasks" | "todos" | "to-dos" | "to-do list" | "todo list" | "タスク" | "やること"
        | "待办" | "待办事项" | "任务" => Some("task"),
        "notes" | "memos" | "メモ" | "笔记" | "备忘录" => Some("note"),
        "memories" | "preferences" | "記憶" | "覚えたこと" | "记忆" | "偏好" => {
            Some("memory")
        }
        "timers" | "タイマー" | "计时器" | "定时器" => Some("timer"),
        "alarms" | "アラーム" | "闹钟" => Some("alarm"),
        _ => None,
    }
}
fn lookup(lang: Language, text: &str) -> Plan {
    let local;
    let text = if lang == En {
        text
    } else {
        local = text.replace(' ', "");
        &local
    };
    let event_time = match lang {
        En => r!(r"(?i)^what time is (?:my |the )?(.+?(?:meeting|appointment)) (today|tomorrow)$"),
        Ja => r!(
            r"^(今日|明日)の?(.+?(?:会議|打ち合わせ|ミーティング|面談))は何時(?:から)?(?:ですか)?$"
        ),
        Zh => r!(r"^(今天|明天)的?(.+?(?:会议|面谈|会面))是?几点(?:开始)?$"),
        Ko => return None,
    };
    if let Some(m) = event_time.captures(text) {
        let (label, query) = if lang == En {
            (&m[2], &m[1])
        } else {
            (&m[1], &m[2])
        };
        if query.chars().count()>80 || r!(r"(?i)\b(?:today|tomorrow|and|next|change|edit|move)\b|今天|明天|今日|明日|および|还有|和.*会议和|[0-9]").is_match(query)
            ||r!(r"(?i)meeting|appointment|会議|打ち合わせ|ミーティング|面談|会议|面谈|会面").find_iter(query).count()!=1{
            return None;
        }
        return step(
            "desk_list",
            json!({"scope":day_scope(label),"kind":"event","query":query}),
        );
    }
    let briefing = match lang {
        En => r!(
            r"(?i)^(?:(?:give|show|read) me |what['’]s |what is )?(?:my |a |the )?",
            r"(?:(today(?:['’]s)?|tomorrow(?:['’]s)?) )?(?:morning |daily )?(?:briefing|summary|schedule and tasks)",
            r"(?: for (today|tomorrow))?$"
        ),
        Ja => r!(
            r"^(?:(今日|明日)の?)?(?:朝の)?(?:ブリーフィング|予定とタスク|予定のまとめ)(?:を)?(?:して|見せて|教えて|お願い|まとめて|読んで)?$"
        ),
        Zh => r!(
            r"^(?:给我|告诉我|显示|查看|播报|汇总|总结)?(今天|今日|明天|明日)?的?(?:早间|每日)?(?:简报|日程和待办事项|日程和任务|日程摘要)$"
        ),
        Ko => return None,
    };
    if let Some(m) = briefing.captures(text) {
        if m.get(1).is_some() && m.get(2).is_some() {
            return None;
        }
        let day = if part(&m, 1).is_empty() {
            part(&m, 2)
        } else {
            part(&m, 1)
        };
        let scope = if day_scope(day) == "tomorrow" {
            "tomorrow"
        } else {
            "today"
        };
        return step("briefing", json!({"scope":scope}));
    }
    if lang == En {
        if let Some(m) = r!(
            r"(?i)^brief me (?:on )?(today|tomorrow)(?:['’]s (?:agenda|schedule|events|calendar))?$"
        )
        .captures(text)
        {
            return step("briefing", json!({"scope":day_scope(&m[1])}));
        }
    }
    let list = match lang {
        En => r!(
            r"(?i)^(?:(?:show|tell|list|read|give)(?: me)? |what['’]s (?:on )?|what (?:is|are) (?:on )?)?",
            r"(?:my |the )?(?:(today(?:['’]s)?|tomorrow(?:['’]s)?|all|upcoming|overdue|completed|open) )?",
            r"(?:my )?(schedule|calendar|events|agenda|meetings|appointments|tasks|to-dos|todos|to-?do list|notes|memos|memories|preferences|alarms|timers)",
            r"(?: (?:for )?(today|tomorrow))?$"
        ),
        Ja => r!(
            r"^(今日|明日|今後|すべて|全て|完了済み|未完了|期限切れ)?の?(?:私の)?",
            r"(予定|スケジュール|タスク|やること|メモ|記憶|覚えたこと|アラーム|タイマー)",
            r"(?:の?一覧)?(?:を|は|が)?(?:見せて|教えて|表示して|確認して|読み上げて|ある|何|何がある)?$"
        ),
        Zh => r!(
            r"^(?:请|帮我|给我|告诉我|列出|查看|显示|看看|查询|我想看|读出)?(?:我的?)?",
            r"(今天|今日|明天|明日|即将到来|已完成|未完成|逾期|所有|全部)?(?:我的?|的)?(?:有什么|有哪些|有吗)?",
            r"(日程表?|行程|安排|待办事项|待办|任务|笔记|备忘录|记忆|偏好|闹钟|计时器|定时器)(?:列表|有哪些|是什么|有什么)?$"
        ),
        Ko => return None,
    };
    let m = list.captures(text)?;
    if m.get(1).is_some() && m.get(3).is_some() {
        return None;
    }
    let label = if m.get(1).is_some() {
        part(&m, 1)
    } else {
        part(&m, 3)
    };
    step(
        "desk_list",
        json!({"scope":day_scope(label),"kind":categories(&m[2])?}),
    )
}

fn number(s: &str) -> Option<i64> {
    if let Ok(n) = s.parse::<i64>() {
        return Some(n);
    }
    let digit = |x: char| match x {
        '零' | '〇' => Some(0),
        '一' => Some(1),
        '二' | '两' | '兩' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        _ => None,
    };
    match s.chars().collect::<Vec<_>>().as_slice() {
        ['十'] => Some(10),
        [d] => digit(*d),
        ['十', d] => Some(10 + digit(*d)?),
        [t, '十'] => Some(10 * digit(*t)?),
        [t, '十', d] => Some(10 * digit(*t)? + digit(*d)?),
        _ => None,
    }
}

fn remember(lang: Language, text: &str) -> Plan {
    let note = match lang {
        En => r!(
            r"(?i)^(?:(?:make|add|take|save|write|create) (?:a )?(?:note|memo)|note|memo)(?:\s*:\s*| (?:that |to )?)(.+)$"
        ),
        Ja => r!(
            r"^(?:メモ[: ]\s*(.+?)|メモに(.+?)(?:を|と)?(?:書いて|保存して|追加して)|(.+?)(?:と|を)?メモ(?:して|を取って|しといて|に追加して|に保存して))$"
        ),
        Zh => r!(
            r"^(?:(?:添加|新增|写|保存|创建|记录)?(?:一条|一个)?(?:笔记|备忘录)[: ]?\s*(.+?)|把(.+?)记在备忘录里)$"
        ),
        Ko => return None,
    };
    let memory = match lang {
        En => r!(r"(?i)^(?:remember(?: that)?|save (?:a )?memory|memory)(?:\s*:\s*|\s+)(.+)$"),
        Ja => r!(r"^(?:記憶[: ]\s*(.+?)|(.+?)(?:と|って|を)?(?:覚えておいて|覚えて|記憶して))$"),
        Zh => r!(r"^(?:请)?(?:记住|记得|记忆[: ])\s*:?\s*(.+)$"),
        Ko => return None,
    };
    for (kind, rule) in [("note", note), ("memory", memory)] {
        if let Some(m) = rule.captures(text) {
            let value = (1..m.len()).find_map(|i| m.get(i))?.as_str().trim();
            if value.is_empty()||r!(r"(?i)^(?:that|it|this|me|what\b.*|who\b.*|where\b.*|how\b.*|why\b.*|",
                r"これ|それ|あれ|このこと|そのこと|我|这个|那个|它|这件事)$|何だ|何か|誰|何を|什么|谁|哪里|怎么").is_match(value){
                return None;
            }
            if kind=="memory" && r!(r"(?i)^(?:to |the previous|what |.*\b(?:tomorrow|minutes? before|yesterday)\b)|明天|明日|通知して").is_match(value){return None;}
            return step("desk_add", json!({"kind":kind,"title":value}));
        }
    }
    None
}

fn timer(lang: Language, text: &str) -> Plan {
    let grammar = match lang {
        En => r!(
            r"(?i)^(?:(?:set|start|make)(?: up)? (?:a )?(?:timer (?:for )?)?|remind me in )?",
            r"([0-9]{1,6})[- ]?(hours?|hrs?|minutes?|mins?|seconds?|secs?|s|m|h)(?: timer)?(?: (?:to|for|called|named) (.+))?$"
        ),
        Ja => r!(
            r"^(?:タイマーを?)?([0-9一二三四五六七八九十〇零]{1,6})(時間|分|秒)(?:間)?(?:の?タイマー(?:を)?(?:セットして|かけて|開始して|設定して)?|に(?:設定して|セットして)|後に(.+?)?(?:と|を)?(?:教えて|知らせて|通知して))$"
        ),
        Zh => r!(
            r"^(?:设置|开始|开启|定|设)?(?:一个|个)?(?:倒计时|计时器|定时器)?([0-9一二两三四五六七八九十零]{1,6})(小时|分钟|秒)(?:的?(?:计时器|倒计时|定时器)|后提醒我(.+)?|后通知我(.+)?)?$"
        ),
        Ko => return None,
    };
    let m = grammar.captures(text)?;
    let lower = text.to_ascii_lowercase();
    match lang {
        En if !lower.contains("timer") && !lower.starts_with("remind me in ") => return None,
        Zh if !["计时器", "定时器", "倒计时", "后提醒我", "后通知我"]
            .iter()
            .any(|s| text.contains(s)) =>
        {
            return None
        }
        _ => (),
    }
    let unit = m[2].to_ascii_lowercase();
    let multiplier = match unit.as_str() {
        "hour" | "hours" | "hr" | "hrs" | "h" | "時間" | "小时" => 3600,
        "minute" | "minutes" | "min" | "mins" | "m" | "分" | "分钟" => 60,
        _ => 1,
    };
    let seconds = number(&m[1])? * multiplier;
    if !(1..=crate::MAX_SECONDS).contains(&seconds) {
        return None;
    }
    let title = m
        .get(3)
        .or_else(|| m.get(4))
        .map_or_else(|| lang.category("timer"), |x| x.as_str().trim());
    step("timer", json!({"seconds":seconds,"title":title}))
}

#[derive(Default)]
struct Timing {
    day: Option<Date>,
    time: Option<(u32, u32)>,
    repeat: Option<&'static str>,
    marker: Option<bool>,
    weekdays: bool,
}

fn remove(text: &str, start: usize, end: usize, lang: Language) -> String {
    if lang == En {
        compact(&format!("{} {}", &text[..start], &text[end..]))
    } else {
        format!("{}{}", text[..start].trim_end(), text[end..].trim_start())
    }
}
fn next_weekday(date: Date) -> Date {
    let idx = date.weekday().num_days_from_monday();
    if idx < 5 {
        date
    } else {
        date + Duration::days(i64::from(7 - idx))
    }
}
impl Timing {
    fn parse(lang: Language, text: &str, now: Stamp) -> Option<(Self, String)> {
        let mut timing = Self::default();
        let date = match lang {
            En => r!(
                r"(?i)\b(?:(?:on|for|by|to) )?(the day after tomorrow|tomorrow morning|tomorrow afternoon|tomorrow evening|today morning|today afternoon|today evening|tomorrow|today|daily|every day|every morning|every evening|",
                r"every weekday|weekdays|(?:every |weekly on )(?:monday|tuesday|wednesday|thursday|friday|saturday|sunday)|",
                r"(?:monthly on|every month on) (?:the )?\d{1,2}(?:st|nd|rd|th)?|[0-9]{4}-[0-9]{2}-[0-9]{2})\b"
            ),
            Ja => r!(
                r"(明後日|明日|あした|今日|きょう|毎日|毎朝|毎晩|平日(?:毎日)?|毎週[月火水木金土日]曜(?:日)?|毎月[0-9一二三四五六七八九十]{1,3}日|[0-9]{4}-[0-9]{2}-[0-9]{2})(?:の|に)?"
            ),
            Zh => r!(
                r"(?:在)?(后天|明天|明日|明早|明晚|今天|今日|每天|每日|每早|每晚|每个工作日|工作日|每周[一二三四五六日天]|每星期[一二三四五六日天]|每月[0-9一二三四五六七八九十]{1,3}[日号]|[0-9]{4}-[0-9]{2}-[0-9]{2})(?:的)?"
            ),
            Ko => return None,
        };
        let mut dates = date.captures_iter(text);
        let body = if let Some(m) = dates.next() {
            if dates.next().is_some() {
                return None;
            }
            let original = &m[1].to_ascii_lowercase();
            let today = now.date();
            let day = match original.as_str() {
                "today" | "today morning" | "today afternoon" | "today evening" | "今日"
                | "きょう" | "今天" => today,
                "tomorrow" | "tomorrow morning" | "tomorrow afternoon" | "tomorrow evening"
                | "明日" | "あした" | "明天" | "明早" | "明晚" => {
                    today + Duration::days(1)
                }
                "the day after tomorrow" | "明後日" | "后天" => today + Duration::days(2),
                "daily" | "every day" | "every morning" | "every evening" | "毎日" | "毎朝"
                | "毎晩" | "每天" | "每日" | "每早" | "每晚" => {
                    timing.repeat = Some("daily");
                    today
                }
                "every weekday" | "weekdays" | "平日" | "平日毎日" | "每个工作日" | "工作日" =>
                {
                    timing.repeat = Some("weekdays");
                    timing.weekdays = true;
                    next_weekday(today)
                }
                s if s.starts_with("monthly")
                    || s.starts_with("every month")
                    || s.starts_with("毎月")
                    || s.starts_with("每月") =>
                {
                    let number = number(r!(r"[0-9一二三四五六七八九十]{1,3}").find(s)?.as_str())?;
                    let index = cal::month_index(today);
                    timing.repeat = Some("monthly");
                    (index..index + 3).find_map(|i| {
                        Date::from_ymd_opt(
                            i.div_euclid(12),
                            i.rem_euclid(12) as u32 + 1,
                            number as u32,
                        )
                        .filter(|d| *d >= today)
                    })?
                }
                s if s.contains('-') => cal::parse_at(s).ok()?.date(),
                s => {
                    let idx = match lang {
                        En => [
                            "monday",
                            "tuesday",
                            "wednesday",
                            "thursday",
                            "friday",
                            "saturday",
                            "sunday",
                        ]
                        .iter()
                        .position(|day| s.ends_with(day))?,
                        Ja => "月火水木金土日"
                            .chars()
                            .position(|d| Some(d) == s.chars().nth(2))?,
                        Zh => {
                            if s.ends_with('天') {
                                6
                            } else {
                                "一二三四五六日".chars().position(|d| s.ends_with(d))?
                            }
                        }
                        Ko => return None,
                    };
                    timing.repeat = Some("weekly");
                    today
                        + Duration::days(
                            (idx as i64 - i64::from(today.weekday().num_days_from_monday()))
                                .rem_euclid(7),
                        )
                }
            };
            timing.marker = match original.as_str() {
                "every morning" | "tomorrow morning" | "today morning" | "毎朝" | "明早"
                | "每早" => Some(false),
                "every evening" | "tomorrow evening" | "today evening" | "tomorrow afternoon"
                | "today afternoon" | "毎晩" | "明晚" | "每晚" => Some(true),
                _ => None,
            };
            timing.day = Some(day);
            let token = m.get(0)?;
            remove(text, token.start(), token.end(), lang)
        } else {
            text.to_string()
        };

        let clock = match lang {
            En => r!(
                r"(?i)\b(?:(?:at|for|to|by) )?([0-9]{1,2})(?::([0-9]{2}))?(?:\s*([ap])\.?m\.?)?\b"
            ),
            Ja => r!(
                r"(午前|午後|朝|夜|夕方)?\s*([0-9零〇一二三四五六七八九十]{1,3})(?:時(?:(半)|([0-9零〇一二三四五六七八九十]{1,3})分)?|:([0-9]{2}))(?:に|の|から)?"
            ),
            Zh => r!(
                r"(上午|下午|早上|早晨|中午|晚上|傍晚|凌晨)?\s*([0-9零〇一二两三四五六七八九十]{1,3})(?:[点时](?:(半)|([0-9零〇一二两三四五六七八九十]{1,3})分)?|:([0-9]{2}))(?:的|钟)?"
            ),
            Ko => return None,
        };
        let mut clocks = clock.captures_iter(&body);
        let result = if let Some(m) = clocks.next() {
            if clocks.next().is_some() {
                return None;
            }
            let (mut h, minute, marker, colon) = if lang == En {
                let marker = match part(&m, 3).to_ascii_lowercase().as_str() {
                    "a" => Some(false),
                    "p" => Some(true),
                    _ => None,
                };
                let mins = m.get(2).map_or(Some(0), |s| number(s.as_str()))?;
                if marker.is_none() && m.get(2).is_none() && timing.marker.is_none() {
                    return None;
                }
                (number(&m[1])?, mins, marker, m.get(2).is_some())
            } else {
                let marker = match part(&m, 1) {
                    "午前" | "朝" | "上午" | "早上" | "早晨" | "凌晨" => Some(false),
                    "午後" | "夜" | "夕方" | "下午" | "中午" | "晚上" | "傍晚" => {
                        Some(true)
                    }
                    _ => None,
                };
                let mins = if m.get(3).is_some() {
                    30
                } else {
                    m.get(4)
                        .or_else(|| m.get(5))
                        .map_or(Some(0), |s| number(s.as_str()))?
                };
                (number(&m[2])?, mins, marker, m.get(5).is_some())
            };
            if h > 23 || minute > 59 || matches!((marker,timing.marker),(Some(a),Some(b)) if a!=b) {
                return None;
            }
            if let Some(pm) = marker.or(timing.marker) {
                if !(1..=12).contains(&h) || (h == 12 && matches!(part(&m, 1), "夜" | "晚上")) {
                    return None;
                }
                h = h % 12 + if pm { 12 } else { 0 };
            } else if !colon && (1..=12).contains(&h) {
                return None;
            }
            timing.time = Some((h as u32, minute as u32));
            let token = m.get(0)?;
            remove(&body, token.start(), token.end(), lang)
        } else {
            body.clone()
        };
        if r!(r"(?i)\b(?:pm|am|today|tomorrow|yesterday|next week|every|daily|weekly|monthly|after|before|hours?|minutes?|sunday|monday|tuesday|wednesday|thursday|friday|saturday)\b|",
            r"午前|午後|[0-9]\s*(?:日|月|時|分|点|:)|来週|翌日|昨日|毎月|毎週|明日|今日|上午|下午|明天|今天|下周|昨天|每周|每月|每年").is_match(&result){
            return None;
        }
        Some((timing, result.trim_matches([' ', ',', '、']).to_owned()))
    }

    fn at(&self, now: Stamp, kind: &str, original: Option<&str>) -> Option<String> {
        let day = match (self.day, original, self.time) {
            (Some(day), _, _) => day,
            (_, Some(old), Some(_)) => cal::parse_at(old).ok()?.date(),
            (_, None, Some(_)) if matches!(kind, "briefing" | "alarm") => now.date(),
            (_, None, None) if kind == "task" => return Some(String::new()),
            _ => return None,
        };
        let Some((h, m)) = self.time else {
            if matches!(kind, "alarm" | "briefing") || self.marker.is_some() {
                return None;
            }
            return Some(format!(
                "{day}{}",
                original.and_then(|s| s.get(10..)).unwrap_or_default()
            ));
        };
        let mut time = day.and_hms_opt(h, m, 0)?;
        if time < now && original.is_none() {
            match self.repeat {
                Some("weekly") => time += Duration::days(7),
                Some("daily" | "weekdays") => time += Duration::days(1),
                None if self.day.is_none() => time += Duration::days(1),
                _ => (),
            }
        }
        if self.weekdays {
            time = next_weekday(time.date()).and_time(time.time());
        }
        Some(cal::minute(time))
    }
}

pub(super) fn reschedule(lang: Language, text: &str, now: Stamp, item: &Value) -> Option<String> {
    let (when, rest) = Timing::parse(lang, text, now)?;
    if !rest.is_empty() || when.repeat.is_some() || (when.day.is_none() && when.time.is_none()) {
        return None;
    }
    let original = string(item, "at");
    if when.time.is_none() && original.len() == 16 && when.marker.is_none() {
        return Some(format!("{}{}", when.day?, original.get(10..)?));
    }
    when.at(now, string(item, "kind"), Some(original))
}

fn reminder(lang: Language, text: &str) -> Option<i64> {
    match lang {
        En if r!(r"(?i)^remind me half an hour before(?:hand| it| the meeting)?$")
            .is_match(text) =>
        {
            return Some(30)
        }
        Zh if r!(r"^(?:提前半小时|半小时前)(?:提醒我|通知我)$").is_match(text) => {
            return Some(30)
        }
        _ => (),
    }
    let m=match lang{
        En=>r!(r"(?i)^(?:remind me|notify me|set (?:a )?reminder(?: for (?:it|that|the meeting))?) ",
            r"([0-9]{1,5})\s*(minutes?|mins?|hours?|hrs?|days?) (?:before(?:hand)?|in advance|early|ahead of time)(?: (?:it|that|the meeting|the appointment|the event|it starts|the meeting starts))?$"),
        Ja=>r!(r"^(?:(?:その|それ|その会議|その予定|その打ち合わせ|そのミーティング)(?:の|を)?)?",
            r"([0-9一二三四五六七八九十]{1,5})(分|時間|日)前に?(?:知らせて|教えて|通知して|リマインドして|リマインダーを設定して|アラートを出して)$"),
        Zh=>r!(r"^(?:(?:在)?(?:会议|这场会议|那场会议|这个会议|这件事|它)(?:开始)?)?(?:提前|前)?",
            r"([0-9零一二两三四五六七八九十]{1,5})(分钟|分|小时|天)(?:之前|前)?(?:提醒我|通知我|提醒我一下)$"),
        Ko=>return None
    }.captures(text)?;
    if lang == Zh && !text.contains('前') {
        return None;
    }
    let unit = match m[2].to_ascii_lowercase().as_str() {
        "hour" | "hours" | "hr" | "hrs" | "時間" | "小时" => 60,
        "day" | "days" | "日" | "天" => 1440,
        _ => 1,
    };
    let amount = number(&m[1])? * unit;
    (1..=crate::MAX_LEAD).contains(&amount).then_some(amount)
}

fn action(lang: Language, text: &str) -> Option<&'static str> {
    let (delete, done, reopen) = match lang {
        En => (
            r!(r"(?i)^(?:delete|remove) (?:it|that|that entry|the last item)$"),
            r!(r"(?i)^(?:mark (?:it|that) (?:as )?(?:done|completed)|complete it)$"),
            r!(r"(?i)^reopen (?:it|that)$"),
        ),
        Ja => (
            r!(r"^(?:それ|その項目|今の項目)を(?:削除して|消して)$"),
            r!(r"^(?:それ|その項目)を完了(?:に)?して$"),
            r!(r"^(?:それ|その項目)を再開して$"),
        ),
        Zh => (
            r!(r"^(?:删除|移除)(?:它|这一项|这条记录)$"),
            r!(r"^(?:完成它|把它标记为已完成|标记为已完成)$"),
            r!(r"^(?:重新打开|恢复)(?:它|这一项)$"),
        ),
        Ko => return None,
    };
    if delete.is_match(text) {
        Some("delete")
    } else if done.is_match(text) {
        Some("done")
    } else if reopen.is_match(text) {
        Some("reopen")
    } else {
        None
    }
}

fn moved(lang: Language, body: &str) -> bool {
    match lang{
        En=>r!(r"(?i)^(?:move|reschedule|change|shift) (?:it|that|(?:that|the) (?:meeting|appointment|event|task))(?: to| for)?$"),
        Ja=>r!(r"^(?:それ|その予定|その会議|その打ち合わせ|そのミーティング|そのタスク)を(?:に|へ)?(?:変更して|移動して|ずらして)$"),
        Zh=>r!(r"^(?:(?:把|将)?(?:它|这项|时间|这个日程|这次会议|该会议|会议|这个会议|那场会议|那个会议|这场会议|这条日程|这个任务))?(?:改到|改为|改成|移到|调整到|推迟到|提前到|更改为)$"),
        Ko=>return false
    }.is_match(body)
}

fn addition(lang: Language, body: &str) -> Option<(&'static str, &str)> {
    let (alarm, briefing, task, event) = match lang {
        En => (
            r!(
                r"(?i)^(?:(?:set|create|add|schedule) (?:an? )?alarm(?: (?:for|called|named|to) (.+))?|wake me up|remind me to (.+))$"
            ),
            r!(
                r"(?i)^(?:(?:set|create|add|schedule|give|start) (?:me )?(?:an? |my |the )?(?:morning )?briefing|brief me)$"
            ),
            r!(
                r"(?i)^(?:(?:add|make|create) (?:a )?(?:task|to-?do(?: item)?)(?:\s*:\s*| (?:to |called |for )?)(.+)|",
                r"add (.+) to (?:my |the )?to-?do list|(?:task|to-?do)\s*:\s*(.+))$"
            ),
            r!(
                r"(?i)^(?:schedule|add|create|set up|arrange|put) (?:a |an |the )?(?:(?:event|appointment)(?: called| for| named|:) )?(.+?)(?: (?:to|on|in) (?:my |the )?(?:calendar|schedule))?$"
            ),
        ),
        Ja => (
            r!(
                r"^(?:(?:アラーム|目覚まし)(?:を)?(?:設定して|セットして|かけて|鳴らして|登録して|追加して)|(.+?)(?:を|と)(?:知らせて|通知して|リマインドして))$"
            ),
            r!(r"^(?:朝の)?ブリーフィング(?:を)?(?:して|設定して|登録して|追加して|お願い)$"),
            r!(
                r"^(?:(?:タスク|やること(?:リスト)?)(?:に|[: ])(.+?)(?:を)?(?:登録して|追加して|入れて|作成して)|(.+?)(?:を)?(?:タスク|やること(?:リスト)?)に(?:追加して|登録して|入れて)|タスク[: ](.+))$"
            ),
            r!(
                r"^(?:(?:予定|カレンダー|スケジュール)に)?(.+?)(?:を(?:予定|カレンダー|スケジュール)に|の予定を|を)?(?:登録して|追加して|入れて|設定して|予定して|作成して|スケジュールして)$"
            ),
        ),
        Zh => (
            r!(
                r"^(?:(?:设置|设定|定|设|添加|创建)(?:一个|个)?(?:闹钟|提醒)(?:叫我(.+))?|叫醒我|(?:提醒我|叫我)(.+))$"
            ),
            r!(
                r"^(?:设置|安排|订阅|来一份|给我|播报|生成|准备|做|读)(?:一个|一份)?(?:早间|每日)?简报$"
            ),
            r!(
                r"^(?:(?:添加|新增|创建|记录|记一条)(?:一项|一个|一条)?(?:待办事项|待办|任务)[: ]?\s*(.+)|",
                r"把(.+?)(?:添加到|加入|记入)(?:我的)?(?:待办事项|待办清单|任务列表)|(?:待办事项|任务):\s*(.+))$"
            ),
            r!(
                r"^(?:(?:添加|安排|新增|创建|登记|记录)(?:一个|一条|一场|一下|个)?(?:日程[: ]\s*)?(.+?)|",
                r"(?:把|将)?(.+?)(?:添加到|加入|记入|记录到|加到)(?:我的)?(?:日程表?|日历))$"
            ),
        ),
        Ko => return None,
    };
    if briefing.is_match(body) {
        return Some(("briefing", lang.category("briefing")));
    }
    for (category, pattern) in [("alarm", alarm), ("task", task), ("event", event)] {
        if let Some(m) = pattern.captures(body) {
            let title = (1..m.len()).find_map(|i| m.get(i)).map_or("", |capture| {
                capture.as_str().trim_matches([' ', ':', ',', '、'])
            });
            let title = if category == "alarm" && title.is_empty() {
                lang.category("alarm")
            } else {
                title
            };
            if title.is_empty()||r!(r"(?i)^(?:the|that|this|it|a|an|event|meeting with|a meeting with|appointment|for|at|schedule|briefing|task|note|meeting or|",
                r"予定|タスク|その予定|会議を|それ|它|日程|这个日程|备忘录)$").is_match(title){return None;}
            if category=="event"&&r!(r"(?i)\b(?:alarm|timer|reminder|be reminded|to-do|task|note|delete|edit|move|modify|reschedule|cancel|briefing|(?:that|this) meeting)\b|",
                r"アラーム|タイマー|リマインド|削除|変更|通知|予定を|その会議|提醒|闹钟|计时|删除|修改|待办|任务|预约").is_match(title){return None;}
            return Some((category, title));
        }
    }
    None
}

pub(crate) fn parse(lang: Language, raw: &str, now: Stamp, focus: Option<Value>) -> Plan {
    let normalized = compact(&raw.nfkc().collect::<String>());
    let text = normalized.trim_matches([' ', '.', '。', '!']);
    let text = match lang {
        En => r!(r"(?i)^(?:hey )?(?:momo[, ]+)?(?:please )?")
            .replace(text, "")
            .to_string(),
        Ja => r!(r"^(?:モモ(?:ちゃん)?[、, ]*)?(?:お願い[、, ]*)?")
            .replace(text, "")
            .replace("ください", ""),
        Zh => r!(r"^(?:(?:Momo|莫莫)[,、 ]*)?(?:请)?(?:帮我|为我|替我)?")
            .replace(text, "")
            .to_string(),
        Ko => return None,
    };
    let text = if lang == En {
        r!(r"(?i)[ ,]+please$").replace(&text, "").to_string()
    } else {
        text
    };
    let text = text.trim();
    if text.is_empty() || blocked(text) {
        return None;
    }
    if let Some(query) = lookup(lang, text.trim_end_matches('?').trim()) {
        return Some(query);
    }
    if text.contains('?')||r!(r"(?i)\b(?:and|plus) (?:add|schedule|set|create|move|remind|delete|change|tell|save|mark|also|notify)\b|",
        r"(?i)\b(?:if|unless|depending|only when|either|or|instead|remove all|repeat it|earlier than|later than|except|do not)\b|",
        r"それから|してから|登録して、|した後|そして|さらに|并且|再帮我|的时候|通知.*并|并提醒|同时|并设置|就提醒我").is_match(text){
        return None;
    }
    if let Some(value) = remember(lang, text) {
        return Some(value);
    }
    let light;
    let command = if lang == En {
        text
    } else {
        light = text.replace(' ', "");
        &light
    };
    if let Some(value) = timer(lang, command) {
        return Some(value);
    }
    if let Some(op) = action(lang, command) {
        let item = focus?;
        return step(
            "desk_action",
            json!({"id":item["id"],"rev":item["rev"],"action":op}),
        );
    }
    if let Some(minutes) = reminder(lang, command) {
        let item = focus?;
        if !matches!(string(&item, "kind"), "event" | "task") || string(&item, "at").len() != 16 {
            return None;
        }
        if r!(r"(?i)\bmeeting\b|会議|打ち合わせ|ミーティング|会议").is_match(command)
            && item["kind"] != "event"
        {
            return None;
        }
        return step(
            "desk_edit",
            json!({"id":item["id"],"rev":item["rev"],"lead":minutes}),
        );
    }
    let (timing, body) = Timing::parse(lang, text, now)?;
    let body = body.trim();
    if r!(r"(?i)\b(?:at|by|after|for|to|before|later|earlier|noon|midnight|tonight|yesterday|morning|afternoon|evening|night)$|",
        r"(?i)\b(?:morning|evening|afternoon|night)\b.*(?:meeting|appointment|conference|event)$|",
        r"前に|の後|上次|或者|之前|一会儿|あとで").is_match(body) && !moved(lang,body) {
        return None;
    }
    if moved(lang, body) {
        let item = focus?;
        let at = string(&item, "at");
        if at.is_empty() || timing.repeat.is_some() || item["kind"] == "timer" {
            return None;
        }
        if r!(r"(?i)\b(?:meeting|appointment|event)\b|会議|予定|打ち合わせ|ミーティング|会议|日程")
            .is_match(body)
            && item["kind"] != "event"
        {
            return None;
        }
        if r!(r"(?i)\btask\b|タスク|任务").is_match(body) && item["kind"] != "task" {
            return None;
        }
        let new_at = timing.at(now, string(&item, "kind"), Some(at))?;
        return step(
            "desk_edit",
            json!({"id":item["id"],"rev":item["rev"],"at":new_at,"lead":item["lead"]}),
        );
    }
    let (kind, title) = addition(lang, body)?;
    let at = timing.at(now, kind, None)?;
    let repeat = timing.repeat.unwrap_or("none");
    // Do not silently turn an incomplete clock expression into an all-day event.
    if kind == "event"
        && timing.time.is_none()
        && !r!(r"(?i)\ball[- ]day\b|終日|全天").is_match(text)
    {
        return None;
    }
    let lead = if at.len() == 16 { 0 } else { -1 };
    step(
        "desk_add",
        json!({"kind":kind,"title":title,"at":at,"repeat":repeat,"lead":lead}),
    )
}
