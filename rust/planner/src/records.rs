use chrono::{Datelike, Duration};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Value};

use crate::calendar::{self as cal, Date, Stamp, INVALID};
use crate::store::{Safe, DB_ERROR};
use crate::validation::{self as check, field, kind_label, number, repeat_label, Args};
use crate::Language;
use crate::{MAX_ID, MAX_ITEMS, MAX_LEAD, MAX_SECONDS, RESULT_LIMIT};

#[derive(Debug)]
pub(crate) struct Entry {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub at: String,
    pub exact: String,
    pub lead: i64,
    pub repeat: String,
    pub next: String,
    pub done: bool,
    pub rev: i64,
}

pub(crate) fn string<'a>(val: &'a Value, key: &str) -> &'a str {
    val[key].as_str().unwrap_or_default()
}

fn deadline(item: &Value) -> &str {
    let exact = string(item, "exact_at");
    if exact.is_empty() {
        string(item, "at")
    } else {
        exact
    }
}

impl Entry {
    pub fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get("id")?,
            kind: r.get("kind")?,
            title: r.get("title")?,
            at: r.get("at")?,
            exact: r.get("exact_at")?,
            lead: r.get("lead")?,
            repeat: r.get("repeat")?,
            next: r.get("next_notice")?,
            done: r.get("done")?,
            rev: r.get("rev")?,
        })
    }

    pub fn fetch(db: &Connection, id: i64) -> Result<Option<Self>, String> {
        db.query_row("SELECT * FROM items WHERE id=?", [id], Self::from_row)
            .optional()
            .safe()
    }

    pub fn get(db: &Connection, id: i64) -> Result<Self, String> {
        if !(1..=MAX_ID).contains(&id) {
            return Err("항목 번호를 확인해 주세요.".into());
        }
        Self::fetch(db, id)?.ok_or_else(|| "항목을 찾지 못했어요. 새 목록을 확인해 주세요.".into())
    }

    /// A quoted title must identify a unique item, including completed rows.
    /// Never select whichever member of an ambiguous pair happened to sort first.
    pub fn named(db: &Connection, kind: &str, title: &str) -> Result<Option<Self>, String> {
        let mut lookup = db
            .prepare_cached("SELECT * FROM items WHERE kind=? AND title_key=? LIMIT 2")
            .safe()?;
        let mut found = lookup
            .query_map(params![kind, check::key(title)], Self::from_row)
            .safe()?;
        let first = found.next().transpose().safe()?;
        Ok(if found.next().transpose().safe()?.is_none() {
            first
        } else {
            None
        })
    }

    pub fn bound(db: &Connection, args: &Args) -> Result<Self, String> {
        let id = number(args.get("id"), 1, MAX_ID, "항목 번호")?;
        let old = Self::get(db, id)?;
        if args.contains_key("rev") && number(args.get("rev"), 1, MAX_ID, "변경 번호")? != old.rev
        {
            return Err("목록이 변경됐어요. 다시 확인해 주세요.".into());
        }
        Ok(old)
    }

    pub fn start(&self) -> Result<Stamp, String> {
        cal::parse_internal(if self.exact.is_empty() {
            &self.at
        } else {
            &self.exact
        })
    }

    fn current(&self, day: Date, edge: Option<Stamp>) -> Result<String, String> {
        if self.done || self.repeat == "none" {
            return Ok(self.at.clone());
        }
        let start = cal::parse_at(&self.at)?;
        let at = cal::occurrence(
            start,
            &self.repeat,
            edge.unwrap_or_else(|| cal::midnight(day)),
            true,
        )
        .ok_or(INVALID)?;
        Ok(if self.at.len() == 10 {
            at.date().to_string()
        } else {
            cal::minute(at)
        })
    }

    pub fn public(&self, day: Date, edge: Option<Stamp>) -> Result<Value, String> {
        let at = self.current(day, edge)?;
        Ok(
            json!({"id":self.id,"kind":self.kind,"title":self.title,"at":at,"lead":self.lead,
            "repeat":self.repeat,"rev":self.rev,"done":self.done,"starts_at":self.at,
            "exact_at":self.exact.get(..19).unwrap_or(&self.exact),
            "notify_at":self.next.get(..19).unwrap_or(&self.next)}),
        )
    }

    pub fn description(&self, today: Date) -> Result<String, String> {
        let at = self.current(today, None)?.replace('T', " ");
        let lead = match self.lead {
            -1 => "알림 끔".into(),
            0 => "정각".into(),
            n => format!("{n}분 전"),
        };
        let repeat = repeat_label(&self.repeat)?;
        let repeat = if repeat.is_empty() {
            "반복 없음"
        } else {
            repeat
        };
        Ok([kind_label(&self.kind)?, &self.title, &at, &lead, repeat]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "))
    }

    fn values(
        args: &Args,
        old: Option<&Entry>,
        now: Stamp,
        timer_at: Option<Stamp>,
    ) -> Result<(Self, bool), String> {
        let kind = field(args, "kind", old.map_or("", |e| e.kind.as_str()))?;
        kind_label(kind)?;
        if old.is_some_and(|e| e.kind != kind) {
            return Err("수정할 때 항목 종류를 바꿀 수 없어요.".into());
        }
        let title = check::clean(
            field(args, "title", old.map_or("", |e| e.title.as_str()))?,
            240,
            false,
        )?;
        let mut at = field(args, "at", old.map_or("", |e| e.at.as_str()))?.to_owned();
        let repeat = field(args, "repeat", old.map_or("none", |e| e.repeat.as_str()))?;
        repeat_label(repeat)?;
        if let Some(old) = old {
            // Carry the original 31st-of-month anchor when the UI sends a February occurrence.
            if repeat != "none"
                && repeat == old.repeat
                && at.get(..10).is_some()
                && at.get(..10) == old.current(now.date(), None)?.get(..10)
            {
                at.replace_range(..10, old.at.get(..10).ok_or(INVALID)?);
            }
        }
        let mut start = if at.is_empty() {
            None
        } else {
            Some(cal::parse_at(&at)?)
        };
        let timed = at.len() == 16;
        let lead = if args.contains_key("lead") {
            number(args.get("lead"), -1, MAX_LEAD, "알림 분 수")?
        } else if timed {
            old.filter(|e| e.at.len() == 16).map_or(0, |e| e.lead)
        } else {
            -1
        };
        if matches!(kind, "memory" | "note") && !at.is_empty() {
            return Err("메모와 기억에는 날짜를 넣을 수 없어요.".into());
        }
        if at.is_empty() && (kind == "event" || repeat != "none") {
            return Err("일정과 반복 항목에는 날짜가 필요해요.".into());
        }
        if matches!(kind, "timer" | "alarm" | "briefing") && (!timed || lead != 0) {
            return Err("타이머, 알람, 브리핑은 시각과 정각 알림이 필요해요.".into());
        }
        if kind == "timer" && repeat != "none" {
            return Err("반복하려면 알람을 사용해 주세요.".into());
        }
        if lead >= 0 && !timed {
            return Err("알림을 받으려면 날짜와 시각을 지정해 주세요.".into());
        }
        if repeat == "weekdays" && start.is_some_and(|s| s.weekday().num_days_from_monday() >= 5) {
            return Err("평일 반복은 월요일부터 금요일 사이에 시작해 주세요.".into());
        }
        if (matches!(repeat, "daily" | "weekdays") && lead >= 1440)
            || (repeat == "weekly" && lead >= MAX_LEAD)
        {
            return Err("미리 알릴 시간은 반복 주기보다 짧게 설정해 주세요.".into());
        }
        let exact = if kind == "timer" {
            if timer_at.is_some() {
                start = timer_at;
            } else if let Some(row) = old.filter(|row| row.at == at && !row.exact.is_empty()) {
                start = Some(cal::parse_internal(&row.exact)?);
            }
            cal::instant(start.ok_or(INVALID)?)
        } else {
            String::new()
        };
        let changed = old
            .is_none_or(|e| e.at != at || e.exact != exact || e.lead != lead || e.repeat != repeat);
        let done = old.is_some_and(|e| e.done);
        let next = if !changed {
            old.map(|e| e.next.clone()).unwrap_or_default()
        } else if done {
            String::new()
        } else {
            let next = cal::next_notice(start, repeat, lead, now)?;
            if lead >= 0 && next.is_empty() {
                return Err(
                    "알림 시각이 지났어요. 미래 시각을 지정하거나 알림을 꺼 주세요.".into(),
                );
            }
            next
        };
        Ok((
            Self {
                id: old.map_or(0, |e| e.id),
                kind: kind.into(),
                title,
                at,
                exact,
                lead,
                repeat: repeat.into(),
                next,
                done,
                rev: old.map_or(0, |e| e.rev),
            },
            changed,
        ))
    }
}

pub(crate) fn change(
    db: &Connection,
    name: &str,
    args: &Args,
    now: Stamp,
    language: Language,
) -> Result<Value, String> {
    let old = if matches!(name, "desk_edit" | "desk_action") {
        Some(Entry::bound(db, args)?)
    } else {
        None
    };
    if name == "desk_action" {
        let row = old.ok_or(DB_ERROR)?;
        let action = field(args, "action", "")?;
        if action == "delete" {
            let removed = db
                .execute(
                    "DELETE FROM items WHERE id=? AND rev=?",
                    params![row.id, row.rev],
                )
                .safe()?;
            if removed != 1 || Entry::fetch(db, row.id)?.is_some() {
                return Err("삭제 여부를 확인하지 못했어요.".into());
            }
            return receipt(
                "delete",
                row.public(now.date(), None)?,
                now.date(),
                language,
            );
        }
        let done = match action {
            "done" => true,
            "reopen" => false,
            _ => return Err("처리 방법을 확인해 주세요.".into()),
        };
        if row.done == done {
            return Err("이미 처리된 항목이에요.".into());
        }
        let mut next = String::new();
        if !done && row.lead >= 0 {
            next = cal::next_notice(Some(row.start()?), &row.repeat, row.lead, now)?;
            if next.is_empty() && matches!(row.kind.as_str(), "timer" | "alarm" | "briefing") {
                return Err("시각이 지났어요. 먼저 미래 시각으로 수정해 주세요.".into());
            }
        }
        db.execute("DELETE FROM alerts WHERE item_id=?", [row.id])
            .safe()?;
        let count = db
            .execute(
                "UPDATE items SET done=?,next_notice=?,rev=rev+1 WHERE id=? AND rev=?",
                params![done, next, row.id, row.rev],
            )
            .safe()?;
        if count != 1 {
            return Err(DB_ERROR.into());
        }
        return receipt(
            action,
            Entry::get(db, row.id)?.public(now.date(), None)?,
            now.date(),
            language,
        );
    }
    let timer;
    let mut exact = None;
    let fields = if name == "timer" {
        let seconds = number(args.get("seconds"), 1, MAX_SECONDS, "타이머 초 수")?;
        let deadline = now
            .checked_add_signed(Duration::seconds(seconds))
            .ok_or(INVALID)?;
        exact = Some(deadline);
        timer = json!({"kind":"timer","at":cal::minute(deadline),"title":field(args,"title",language.category("timer"))?});
        timer.as_object().ok_or(DB_ERROR)?
    } else {
        args
    };
    if old.is_some()
        && !["kind", "title", "at", "lead", "repeat"]
            .iter()
            .any(|x| fields.contains_key(*x))
    {
        return Err("수정할 내용을 지정해 주세요.".into());
    }
    let (entry, changed) = Entry::values(fields, old.as_ref(), now, exact)?;
    let title_key = check::key(&entry.title);
    let (op, id) = if let Some(old) = old {
        if !changed && old.title == entry.title {
            return Err("기존 내용과 같아요.".into());
        }
        if changed {
            db.execute("DELETE FROM alerts WHERE item_id=?", [old.id])
                .safe()?;
        }
        let count=db.execute(
            "UPDATE items SET title=?,title_key=?,at=?,exact_at=?,lead=?,repeat=?,next_notice=?,rev=rev+1
             WHERE id=? AND rev=?",
            params![entry.title,title_key,entry.at,entry.exact,entry.lead,entry.repeat,entry.next,old.id,old.rev]
        ).safe()?;
        if count != 1 {
            return Err(DB_ERROR.into());
        }
        ("edit", old.id)
    } else {
        let n: i64 = db
            .query_row("SELECT count(*) FROM items", [], |r| r.get(0))
            .safe()?;
        if n >= MAX_ITEMS {
            return Err(format!("수첩에는 {MAX_ITEMS}개까지 저장할 수 있어요."));
        }
        db.execute("INSERT INTO items(kind,title,title_key,at,exact_at,lead,repeat,next_notice) VALUES(?,?,?,?,?,?,?,?)",
            params![entry.kind,entry.title,title_key,entry.at,entry.exact,entry.lead,entry.repeat,entry.next]).safe()?;
        ("add", db.last_insert_rowid())
    };
    receipt(
        op,
        Entry::get(db, id)?.public(now.date(), None)?,
        now.date(),
        language,
    )
}

fn receipt(op: &str, item: Value, today: Date, language: Language) -> Result<Value, String> {
    if language != Language::Ko {
        let message = language.receipt(op, &item, today)?;
        return Ok(json!({"ok":true,"message":message,"item":item,"operation":op}));
    }
    let action = match op {
        "add" => "등록했어요",
        "edit" => "수정했어요",
        "delete" => "삭제했어요",
        "done" => "완료했어요",
        "reopen" => "다시 열었어요",
        _ => return Err(DB_ERROR.into()),
    };
    let when = cal::spoken(deadline(&item), today)?;
    let title = string(&item, "title");
    let kind = string(&item, "kind");
    let repeat = repeat_label(string(&item, "repeat"))?;
    let mut message = if op == "add" && kind == "event" {
        let suffix = match title.chars().last() {
            Some(c @ '가'..='힣') => {
                if (u32::from(c) - 0xac00) % 28 == 0 {
                    "를"
                } else {
                    "을"
                }
            }
            _ => "",
        };
        format!("{repeat} {when}에 {title}{suffix} 등록했어요.")
            .trim_start()
            .to_owned()
    } else {
        let body = [repeat, &when, title]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        format!("{body} · {} {action}.", kind_label(kind)?)
    };
    let notify = string(&item, "notify_at");
    if matches!(op, "add" | "edit" | "reopen")
        && !notify.is_empty()
        && item["lead"].as_i64().is_some_and(|v| v > 0)
    {
        message.push_str(&format!(" {}에 알려드릴게요.", cal::spoken(notify, today)?));
    }
    Ok(json!({"ok":true,"message":message,"item":item,"operation":op}))
}

#[derive(Default)]
pub(crate) struct Query<'a> {
    pub scope: &'a str,
    pub kind: &'a str,
    pub query: &'a str,
    pub day: &'a str,
    pub briefing: bool,
}

pub(crate) fn rows(db: &Connection, now: Stamp, view: Query<'_>) -> Result<Vec<Value>, String> {
    let Query {
        scope,
        kind,
        query,
        day,
        briefing,
    } = view;
    if !matches!(
        scope,
        "today" | "tomorrow" | "all" | "upcoming" | "overdue" | "open" | "done"
    ) || (!kind.is_empty() && kind_label(kind).is_err())
    {
        return Err("조회 범위를 확인해 주세요.".into());
    }
    let keyword = check::key(&check::clean(query, 80, true)?);
    let target = if day.is_empty() {
        now.date() + Duration::days(i64::from(scope == "tomorrow"))
    } else {
        if scope != "all" || day.len() != 10 {
            return Err("특정 날짜 조회는 전체 범위에서 날짜만 지정해 주세요.".into());
        }
        cal::parse_at(day)?.date()
    };
    let target_iso = target.to_string();
    let calendar = !day.is_empty() || matches!(scope, "today" | "tomorrow");
    let current_time = cal::instant(now);
    let mut stmt = db
        .prepare_cached(
            "SELECT * FROM items WHERE (?1='' OR kind=?1) AND (?2='' OR instr(title_key,?2)>0)
         AND (?3=0 OR (done=0 AND kind IN ('event','task'))) AND (?4='all' OR done=(?4='done'))",
        )
        .safe()?;
    let entries = stmt
        .query_map(params![kind, keyword, briefing, scope], Entry::from_row)
        .safe()?;
    let mut rows = Vec::new();
    for entry in entries {
        let row = entry.safe()?;
        let edge = (scope == "upcoming" && row.at.len() > 10).then_some(now);
        let item = row.public(target, edge)?;
        let due = deadline(&item);
        let due_day = due.get(..10).unwrap_or(due);
        if calendar
            && due_day != target_iso
            && !(scope == "today" && row.kind == "task" && due_day < target_iso.as_str())
        {
            continue;
        }
        if matches!(scope, "overdue" | "upcoming") {
            if due.is_empty() {
                continue;
            }
            let late = due < current_time.get(..due.len()).ok_or(INVALID)?;
            if (scope == "overdue" && (!late || row.kind != "task"))
                || (scope == "upcoming" && late)
            {
                continue;
            }
        }
        rows.push(item);
    }
    rows.sort_unstable_by(|a, b| {
        a["done"]
            .as_bool()
            .cmp(&b["done"].as_bool())
            .then_with(|| string(a, "at").is_empty().cmp(&string(b, "at").is_empty()))
            .then_with(|| deadline(a).cmp(deadline(b)))
            .then_with(|| b["id"].as_i64().cmp(&a["id"].as_i64()))
    });
    Ok(rows)
}

fn summary(
    items: &[Value],
    today: Date,
    language: Language,
    show_ids: bool,
) -> Result<String, String> {
    if items.is_empty() {
        return Ok(language
            .say(
                "해당하는 항목이 없어요.",
                "No matching items.",
                "該当する項目はありません。",
                "没有匹配的记录。",
            )
            .into());
    }
    let mut examples = Vec::new();
    for item in items.iter().take(5) {
        let when = language.when(deadline(item), today)?;
        let title = string(item, "title");
        let title = if title.chars().count() > 55 {
            format!("{}…", title.chars().take(54).collect::<String>())
        } else {
            title.to_owned()
        };
        let description = if when.is_empty() {
            title
        } else {
            format!("{when} {title}")
        };
        examples.push(if show_ids {
            format!("#{} {description}", item["id"])
        } else {
            description
        });
    }
    let mut result = examples.join(" · ");
    if items.len() > 5 {
        let n = items.len() - 5;
        let extra = match language {
            Language::Ko => format!(" 외 {n}건"),
            Language::En => format!(" and {n} more"),
            Language::Ja => format!(" ほか{n}件"),
            Language::Zh => format!(" 等，另有{n}项"),
        };
        result.push_str(&extra);
    }
    Ok(result)
}

pub(crate) fn brief(
    db: &Connection,
    now: Stamp,
    scope: &str,
    language: Language,
) -> Result<(Vec<Value>, String), String> {
    if !matches!(scope, "today" | "tomorrow") {
        return Err("브리핑은 오늘 또는 내일을 선택해 주세요.".into());
    }
    let mut items = rows(
        db,
        now,
        Query {
            scope,
            briefing: true,
            ..Default::default()
        },
    )?;
    // A backlog should not displace today's meetings from the spoken summary.
    items.sort_by_key(|v| v["kind"] != "event");
    let events = items.iter().filter(|v| v["kind"] == "event").count();
    let mut message = language.briefing(scope, events, items.len() - events);
    if !items.is_empty() {
        message.push(' ');
        message.push_str(&summary(&items, now.date(), language, false)?);
    }
    Ok((items, message))
}

pub(crate) fn query(
    db: &Connection,
    name: &str,
    args: &Args,
    now: Stamp,
    language: Language,
) -> Result<Value, String> {
    let (mut items, message) = if name == "briefing" {
        brief(db, now, field(args, "scope", "today")?, language)?
    } else if args.contains_key("id") {
        if args.len() != 1 {
            return Err(check::BAD_INPUT.into());
        }
        let id = number(args.get("id"), 1, MAX_ID, "항목 번호")?;
        match Entry::fetch(db, id)? {
            Some(entry) => {
                let item = entry.public(now.date(), None)?;
                let status = if entry.done {
                    language.say("완료", "Completed", "完了済み", "已完成")
                } else {
                    language.say("진행 중", "Open", "未完了", "未完成")
                };
                let details = language.describe(&item);
                (vec![item], format!("#{id} · {status} · {details}"))
            }
            None => (vec![], summary(&[], now.date(), language, true)?),
        }
    } else {
        let items = rows(
            db,
            now,
            Query {
                scope: field(args, "scope", "all")?,
                kind: field(args, "kind", "")?,
                query: field(args, "query", "")?,
                day: field(args, "day", "")?,
                briefing: false,
            },
        )?;
        let message = summary(&items, now.date(), language, true)?;
        (items, message)
    };
    let count = items.len();
    items.truncate(RESULT_LIMIT);
    Ok(
        json!({"ok":true,"items":items,"message":message,"count":count,"truncated":count>RESULT_LIMIT}),
    )
}
