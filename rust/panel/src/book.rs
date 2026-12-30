//! Notebook view: one revision-aware hit per row, without allocating a widget per record.
use crate::draw::*;
use crate::input::Target;
use crate::locale::Locale;
use crate::model::{dow, Action, Action::*, Json, Model, Reply};
use crate::view::View;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use serde_json::{json, Value};

pub const TABS: [(&str, &str, &str, Ink); 8] = [
    ("today", "오늘", "sun", 0xf5910a),
    ("all", "전체", "address-book", 0x4182ed),
    ("event", "일정", "calendar-blank", 0xf14558),
    ("task", "할 일", "check-square", 0x16b474),
    ("note", "메모", "note", 0xed9907),
    ("memory", "기억", "bookmark", 0x974bd3),
    ("remind", "알림", "bell", 0xf27619),
    ("done", "완료", "check-circle", 0x77849b),
];
pub const KINDS: [(&str, &str, &str, Ink); 7] = [
    TABS[2],
    TABS[3],
    TABS[4],
    TABS[5],
    ("alarm", "알람", "alarm", 0xd55528),
    ("timer", "타이머", "timer", 0xdb7617),
    ("briefing", "아침 브리핑", "sun-horizon", 0xcb7a06),
];
pub const REPEATS: [(&str, &str); 5] = [
    ("none", "반복 안 함"),
    ("daily", "매일"),
    ("weekdays", "평일마다"),
    ("weekly", "매주"),
    ("monthly", "매월"),
];
fn kind(key: &str) -> (&'static str, &'static str, &'static str, Ink) {
    KINDS
        .iter()
        .copied()
        .find(|t| t.0 == key)
        .unwrap_or(KINDS[0])
}
fn repeat(key: &str) -> &'static str {
    REPEATS
        .iter()
        .find(|t| t.0 == key)
        .map(|t| t.1)
        .unwrap_or("반복 안 함")
}
fn reminder(key: &str) -> bool {
    matches!(key, "alarm" | "timer" | "briefing")
}
fn max_lead(key: &str) -> i64 {
    match key {
        "daily" | "weekdays" => 1439,
        "weekly" => 10079,
        _ => 10080,
    }
}
fn duration(loc: Locale, mut n: i64) -> String {
    let mut parts = Vec::new();
    for (amount, unit) in [
        (86400, "{0}일"),
        (3600, "{0}시간"),
        (60, "{0}분"),
        (1, "{0}초"),
    ] {
        if n / amount > 0 {
            parts.push(loc.fill(unit, &[&(n / amount).to_string()]))
        }
        n %= amount;
    }
    if parts.is_empty() {
        loc.text("0초").into()
    } else {
        parts.join(" ")
    }
}
fn notice(loc: Locale, minutes: i64) -> String {
    match minutes {
        -1 => loc.text("알림 없음").into(),
        0 => loc.text("정각 알림").into(),
        _ => loc.fill("{0} 전", &[&duration(loc, minutes * 60)]),
    }
}
fn calendar_label(loc: Locale, date: NaiveDate) -> String {
    loc.fill(
        "{0}년 {1}월 {2}일 ({3})",
        &[
            &date.year().to_string(),
            &date.month().to_string(),
            &date.day().to_string(),
            loc.text(dow(date.weekday().num_days_from_monday())),
        ],
    )
}
fn fold(t: &str) -> String {
    t.chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| {
            if matches!(ch, '\u{ff01}'..='\u{ff5e}') {
                char::from_u32(ch as u32 - 0xfee0).unwrap()
            } else {
                ch
            }
        })
        .flat_map(char::to_lowercase)
        .collect()
}
fn date_of(value: &str) -> Option<NaiveDate> {
    value.split('T').next()?.parse().ok()
}
fn minute_of(value: &str) -> Option<i32> {
    let (h, m) = value.split_once('T')?.1.split_once(':')?;
    let h = h.parse::<i32>().ok()?;
    let m = m.split(':').next()?.parse::<i32>().ok()?;
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}
fn clock(minutes: i32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}
fn meta(loc: Locale, item: &Value, today: NaiveDate) -> String {
    let mut pieces = vec![loc.text(kind(item.txt("kind")).1).to_owned()];
    let dated = item.txt("at");
    if let Some(day) = date_of(dated) {
        let mut when = match (day - today).num_days() {
            0 => loc.text("오늘").to_owned(),
            1 => loc.text("내일").into(),
            -1 => loc.text("어제").into(),
            _ => loc.fill(
                "{0}월 {1}일",
                &[&day.month().to_string(), &day.day().to_string()],
            ),
        };
        if let Some(m) = minute_of(dated) {
            when.push(' ');
            when.push_str(&clock(m))
        }
        pieces.push(when)
    }
    if item.txt("repeat") != "none" && !item.txt("repeat").is_empty() {
        pieces.push(loc.text(repeat(item.txt("repeat"))).into())
    }
    if item["lead"].as_i64().unwrap_or(-1) >= 0 && !reminder(item.txt("kind")) {
        pieces.push(notice(loc, item.num("lead")))
    }
    if item.yes("done") {
        pieces.push(loc.text("완료").into())
    }
    pieces.join(" · ")
}
fn remaining(item: &Value, now: NaiveDateTime) -> Option<String> {
    if item.txt("kind") != "timer" || item.yes("done") {
        return None;
    }
    let target = NaiveDateTime::parse_from_str(item.txt("exact_at"), "%Y-%m-%dT%H:%M:%S").ok()?;
    let seconds = (target - now).num_seconds().max(0);
    Some(format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    ))
}

#[derive(Clone)]
pub struct Draft {
    pub id: Option<(i64, i64)>,
    pub title: String,
    pub kind: &'static str,
    pub day: Option<NaiveDate>,
    pub minutes: Option<i32>,
    pub lead: i64,
    pub repeat: String,
    pub seconds: i64,
}
impl Draft {
    pub fn blank(k: &str, m: &Model) -> Self {
        let key = kind(k).0;
        let now = m.time;
        let today = now.date_naive();
        let alert = reminder(key);
        Self {
            id: None,
            title: String::new(),
            kind: key,
            day: if matches!(key, "note" | "memory" | "task" | "timer") {
                None
            } else if alert && now.hour() >= 8 {
                today.succ_opt()
            } else {
                Some(today)
            },
            minutes: if alert { Some(480) } else { None },
            lead: if alert { 0 } else { -1 },
            seconds: 300,
            repeat: if key == "briefing" { "daily" } else { "none" }.into(),
        }
    }
    fn existing(row: &Value) -> Self {
        let at = if row.txt("starts_at").is_empty() {
            row.txt("at")
        } else {
            row.txt("starts_at")
        };
        Self {
            id: Some((row.num("id"), row.num("rev"))),
            title: row.txt("title").into(),
            kind: kind(row.txt("kind")).0,
            day: date_of(at),
            minutes: minute_of(at),
            lead: row["lead"].as_i64().unwrap_or(-1),
            repeat: row.txt("repeat").into(),
            seconds: 0,
        }
    }
    fn request(&self, locale: Locale) -> Result<(&'static str, Value), &'static str> {
        let mut title = self.title.trim();
        if title.is_empty() {
            title = locale.text(match self.kind {
                "timer" => "타이머",
                "briefing" => "아침 브리핑",
                _ => return Err("내용을 입력해 주세요."),
            });
        }
        if self.kind == "timer" && self.id.is_none() {
            if !(1..=604800).contains(&self.seconds) {
                return Err("1초부터 7일까지 설정할 수 있어요.");
            }
            return Ok(("timer", json!({"title":title,"seconds":self.seconds})));
        }
        let plain = matches!(self.kind, "note" | "memory");
        if !plain {
            if self.kind != "task" && self.day.is_none() {
                return Err("날짜를 선택해 주세요.");
            }
            if reminder(self.kind) && self.minutes.is_none() {
                return Err("알림을 받을 시각을 선택해 주세요.");
            }
            if self.day.is_none() && self.repeat != "none" {
                return Err("반복을 시작할 날짜가 필요해요.");
            }
            if self.repeat == "weekdays"
                && self
                    .day
                    .is_some_and(|d| d.weekday().num_days_from_monday() >= 5)
            {
                return Err("평일 반복의 시작일은 월요일부터 금요일까지예요.");
            }
            if self.lead > max_lead(&self.repeat) {
                return Err("반복 주기보다 짧은 미리 알림을 정해 주세요.");
            }
        }
        let mut at = if plain {
            String::new()
        } else {
            self.day.map(|d| d.to_string()).unwrap_or_default()
        };
        if !at.is_empty() {
            if let Some(minutes) = self.minutes {
                at.push('T');
                at.push_str(&clock(minutes));
            }
        }
        let mut args = json!({"kind":self.kind,"title":title,"at":at,
            "lead":if plain||self.minutes.is_none(){-1}else{self.lead},
            "repeat":if plain{"none"}else{&self.repeat}});
        if let Some((id, rev)) = self.id {
            args["id"] = json!(id);
            args["rev"] = json!(rev);
            Ok(("desk_edit", args))
        } else {
            Ok(("desk_add", args))
        }
    }
}
pub enum Picker {
    Calendar(NaiveDate),
    Time(i32),
    Duration { amount: i64, advance: bool },
}
pub struct Notebook {
    pub day_view: Option<NaiveDate>,
    pub filter: &'static str,
    pub query: String,
    pub draft: Option<Draft>,
    pub picker: Option<Picker>,
}
impl Default for Notebook {
    fn default() -> Self {
        Self {
            day_view: None,
            filter: "today",
            query: String::new(),
            draft: None,
            picker: None,
        }
    }
}
impl Notebook {
    fn rows<'a>(&self, records: &'a [Value], today: NaiveDate) -> Vec<&'a Value> {
        let find = fold(&self.query);
        records
            .iter()
            .filter(|row| {
                let category = row.txt("kind");
                if !find.is_empty() {
                    return fold(row.txt("title")).contains(&find);
                }
                if row.yes("done") {
                    return self.filter == "done";
                }
                if let Some(day) = self.day_view {
                    return date_of(row.txt("at")) == Some(day);
                }
                match self.filter {
                    "today" => date_of(row.txt("at")) == Some(today),
                    "all" => true,
                    "remind" => reminder(category),
                    x => x == category,
                }
            })
            .collect()
    }
}
impl View<'_> {
    pub fn notebook(&mut self) {
        let m = self.m;
        let book = &m.book;
        if book.draft.is_none() {
            if let Some(Picker::Calendar(month)) = book.picker {
                let mut date = Draft::blank("event", m);
                date.day = book.day_view.or(Some(m.time.date_naive()));
                self.calendar(&date, month);
                return;
            }
        }
        if let Some(draft) = &book.draft {
            match book.picker.as_ref() {
                Some(Picker::Calendar(month)) => self.calendar(draft, *month),
                Some(Picker::Time(mm)) => self.time_picker(draft, *mm),
                Some(Picker::Duration { amount, advance }) => {
                    self.duration_picker(*amount, *advance)
                }
                None => self.book_editor(draft),
            }
            return;
        }
        let body = self.window("비서 수첩", true);
        let rail_filter = if reminder(book.filter) {
            "remind"
        } else {
            book.filter
        };
        self.rail(&TABS, rail_filter, "book-tab");
        if m.state.get("notebookAvailable").and_then(Value::as_bool) == Some(false) {
            self.c.center(
                "수첩을 확인할 수 없어요.",
                r(body.x, body.y + 99, body.w, 42),
                21,
                true,
                INK,
            );
            self.c.center(
                "원본을 보존하고 저장과 알림을 중지했어요.",
                r(body.x, body.y + 144, body.w, 40),
                16,
                false,
                HINT,
            );
            self.btn(
                r(body.cx() - 95, body.y + 204, 190, 49),
                "기기 상태",
                "cpu",
                "quiet",
                Do("health"),
            );
            return;
        }
        self.symbol(
            r(body.right() - 331, body.y - 54, 48, 48),
            "달력 보기",
            "calendar-blank",
            "ghost",
            Do("view-calendar"),
        );
        self.btn(
            r(body.right() - 271, body.y - 54, 119, 48),
            "검색",
            "magnifying-glass",
            "ghost",
            Entry(Target::Filter),
        );
        self.btn(
            r(body.right() - 144, body.y - 54, 125, 48),
            "등록",
            "plus",
            "primary",
            Do("new-record"),
        );
        let today = m.time.date_naive();
        let rows = book.rows(m.state.list("items"), today);
        let caption = if !book.query.is_empty() {
            m.fill("‘{0}’ 검색", &[&book.query])
        } else if let Some(day) = book.day_view {
            calendar_label(m.locale(), day)
        } else if book.filter == "today" {
            m.fill(
                "{0}월 {1}일 ({2})",
                &[
                    &today.month().to_string(),
                    &today.day().to_string(),
                    m.tr(dow(today.weekday().num_days_from_monday())),
                ],
            )
        } else {
            TABS.iter()
                .chain(KINDS.iter())
                .find(|entry| entry.0 == book.filter)
                .map(|v| v.1)
                .unwrap_or("전체")
                .into()
        };
        self.c.left(
            &caption,
            r(body.x + 16, body.y + 4, body.w - 246, 48),
            21,
            true,
            INK,
        );
        if !book.query.is_empty() {
            self.symbol(
                r(body.right() - 232, body.y + 4, 46, 47),
                "검색 지우기",
                "x-circle",
                "ghost",
                Do("book-clear-search"),
            )
        }
        let area = r(body.x + 14, body.y + 57, body.w - 28, body.h - 72);
        self.group(area);
        if rows.is_empty() {
            let text = if !book.query.is_empty() {
                "검색 결과가 없어요."
            } else {
                match book.filter {
                    "today" => "오늘은 비어 있어요.",
                    "done" => "완료한 항목이 없어요.",
                    _ => "수첩이 비어 있어요.",
                }
            };
            self.c
                .icon("notebook", area.cx() - 24, area.y + 54, 48, BLUE);
            self.c
                .center(text, r(area.x, area.y + 108, area.w, 45), 21, true, INK);
            if book.filter != "done" || !book.query.is_empty() {
                let clear = !book.query.is_empty();
                self.btn(
                    r(area.cx() - 94, area.y + 174, 188, 50),
                    if clear {
                        "검색 지우기"
                    } else {
                        "새 항목 등록"
                    },
                    if clear { "x" } else { "plus" },
                    "quiet",
                    Do(if clear {
                        "book-clear-search"
                    } else {
                        "new-record"
                    }),
                )
            }
            return;
        }
        const ROW: i32 = 81;
        let total = rows.len() as i32 * ROW;
        let viewport = area.inset(2);
        let pages = total > viewport.h;
        self.c.right(
            &m.fill("{0}건", &[&rows.len().to_string()]),
            r(
                body.right() - if pages { 219 } else { 118 },
                body.y + 4,
                102,
                48,
            ),
            16,
            false,
            HINT,
        );
        if pages {
            self.symbol(
                r(body.right() - 113, body.y + 5, 47, 46),
                "앞 항목",
                "caret-up",
                "",
                N("rows", -1),
            );
            self.symbol(
                r(body.right() - 61, body.y + 5, 47, 46),
                "다음 항목",
                "caret-down",
                "",
                N("rows", 1),
            )
        }
        let offset = self.scroll(viewport, "book", total);
        for (i, item) in rows.iter().enumerate().skip((offset / ROW) as usize) {
            let rec = r(
                viewport.x,
                viewport.y + i as i32 * ROW - offset,
                viewport.w - if pages { 7 } else { 0 },
                ROW,
            );
            if rec.y >= viewport.bottom() {
                break;
            }
            let id = item.num("id");
            let rev = item.num("rev");
            let done = item.yes("done");
            let open = Action::Row(id, rev, false);
            let finish = Action::Row(id, rev, true);
            if self.pressed(&open) || self.hover(rec) {
                self.c
                    .tint(rec, 10, BLUE, if self.pressed(&open) { 30 } else { 10 })
            }
            let (_, _, glyph, tone) = kind(item.txt("kind"));
            self.c.circle(
                (rec.x + 25) as f32,
                rec.cy() as f32,
                12.,
                if done { BLUE } else { 0x91a1b7 },
                255,
            );
            if done {
                self.c.icon("check", rec.x + 16, rec.cy() - 9, 18, WHITE)
            } else {
                self.c.circle(
                    (rec.x + 25) as f32,
                    rec.cy() as f32,
                    10.,
                    if self.pressed(&finish) { LIGHT } else { WHITE },
                    255,
                )
            }
            self.hit(
                r(rec.x, rec.y, 50, ROW),
                if done {
                    "다시 열기"
                } else {
                    "완료 표시"
                },
                finish,
            );
            self.c.gradient(
                r(rec.x + 52, rec.cy() - 17, 34, 34),
                9,
                mix(tone, WHITE, 0.16),
                tone,
            );
            self.c.icon(glyph, rec.x + 58, rec.cy() - 11, 22, WHITE);
            let counter = remaining(item, m.time.naive_local());
            let width = rec.w - 133 - if counter.is_some() { 98 } else { 0 };
            let title = item.txt("title");
            self.c.literal = true;
            self.c.left(
                title,
                r(rec.x + 100, rec.cy() - 29, width, 30),
                19,
                true,
                if done { HINT } else { INK },
            );
            self.c.literal = false;
            self.c.left(
                &meta(m.locale(), item, today),
                r(rec.x + 100, rec.cy() + 2, width, 26),
                15,
                false,
                HINT,
            );
            if let Some(clock) = counter {
                let b = r(rec.right() - 129, rec.cy() - 17, 93, 34);
                self.c.rect(b, 10, LIGHT);
                self.c.center(&clock, b, 15, true, LINK)
            }
            self.c
                .icon("caret-right", rec.right() - 31, rec.cy() - 10, 19, HINT);
            self.hit(r(rec.x + 50, rec.y, rec.w - 50, ROW), title, open);
            if i + 1 < rows.len() {
                self.c
                    .rect(r(rec.x + 99, rec.bottom() - 1, rec.w - 113, 1), 0, LINE)
            }
        }
        self.end_scroll();
    }

    fn overlay_title(&mut self, title: &str) {
        self.overlay_bar(title, FULL);
    }
    fn overlay_bar(&mut self, title: &str, stage: R) {
        self.c.begin(BG);
        self.c
            .gradient(r(stage.x, stage.y, stage.w, 60), 0, WHITE, 0xf8f9fb);
        self.c
            .tint(r(stage.x, stage.y + 59, stage.w, 1), 0, 0x52617f, 37);
        self.traffic(stage.x + 44, stage.y + 30, "닫기", "back", 0xff605b, 0);
        self.c.left(
            title,
            r(stage.x + 81, stage.y + 4, stage.w - 355, 52),
            22,
            true,
            INK,
        );
    }
    fn option_card(&mut self, b: R, glyph: &'static str, title: &str, text: &str, act: Action) {
        let down = self.pressed(&act);
        self.c.tint(b.shift(0, 1), 15, 0x1c2f48, 16);
        self.c.rect(
            b,
            15,
            if down {
                LIGHT
            } else if self.hover(b) {
                0xf2f6fe
            } else {
                WHITE
            },
        );
        self.c.outline(b, 15, if down { BLUE } else { LINE }, 255);
        self.c.icon(glyph, b.x + 16, b.cy() - 13, 27, BLUE);
        self.c.left(
            title,
            r(b.x + 58, b.cy() - 29, b.w - 100, 25),
            15,
            false,
            HINT,
        );
        self.c
            .left(text, r(b.x + 58, b.cy() - 2, b.w - 100, 31), 20, true, INK);
        self.c
            .icon("caret-right", b.right() - 33, b.cy() - 11, 21, HINT);
        self.hit(b, title, act)
    }
    fn book_editor(&mut self, d: &Draft) {
        self.overlay_title(if d.id.is_some() {
            "항목 수정"
        } else {
            "새 항목"
        });
        let (_, name, glyph, ink) = kind(d.kind);
        if d.id.is_some() {
            self.btn(
                r(652, 6, 128, 48),
                "삭제",
                "trash",
                "warn",
                Do("delete-record"),
            );
        }
        let locked = d.id.is_some();
        if locked {
            self.c.rect(r(20, 79, 165, 50), 13, WHITE);
            self.c.icon(glyph, 37, 91, 25, ink);
            self.c.left(name, r(70, 79, 112, 50), 18, true, INK);
        } else {
            self.btn(r(20, 79, 165, 50), name, glyph, "quiet", Do("choose-kind"))
        }
        let title = r(197, 79, 466, 50);
        self.group(title);
        let hint = match d.kind {
            "timer" => "타이머",
            "briefing" => "아침 브리핑",
            "note" => "메모 내용",
            "memory" => "기억할 내용",
            _ => "제목을 입력하세요",
        };
        self.c.literal = !d.title.is_empty();
        self.c.left(
            if d.title.is_empty() { hint } else { &d.title },
            title.inset(10),
            17,
            false,
            if d.title.is_empty() { HINT } else { INK },
        );
        self.c.literal = false;
        self.hit(title, "수첩 내용", Entry(Target::Title));
        self.symbol(
            r(669, 80, 52, 48),
            "수첩 내용 터치 키보드",
            "keyboard",
            "quiet",
            Entry(Target::Title),
        );
        self.symbol(
            r(728, 80, 52, 48),
            "전체 내용 보기",
            "eye",
            "ghost",
            Do("read-title"),
        );
        let plain = matches!(d.kind, "note" | "memory");
        let timer = d.kind == "timer" && d.id.is_none();
        if plain {
            let area = r(20, 145, 760, 249);
            self.group(area);
            let body = area.inset(15);
            self.c.literal = !d.title.is_empty();
            let words = self.c.wrap(&d.title, 20, false, body.w - 12);
            let offset = self.scroll(body, "draft", words.len() as i32 * 31);
            if d.title.is_empty() {
                self.c.left(
                    "위의 입력란을 누르면 자판이 열려요.",
                    r(body.x, body.y, body.w, 31),
                    17,
                    false,
                    HINT,
                )
            }
            for (i, line) in words.iter().enumerate() {
                self.c.left(
                    line,
                    r(body.x, body.y + i as i32 * 31 - offset, body.w - 12, 31),
                    20,
                    false,
                    INK,
                );
            }
            self.hit(body, "수첩 내용 편집", Entry(Target::Title));
            self.c.literal = false;
            self.end_scroll();
        } else if timer {
            self.option_card(
                r(20, 161, 760, 111),
                "timer",
                "타이머 길이",
                &duration(self.m.locale(), d.seconds),
                Do("pick-duration"),
            );
            for (i, n) in [1, 3, 5, 10, 25, 30].into_iter().enumerate() {
                self.btn(
                    r(20 + i as i32 * 128, 298, 119, 53),
                    &self.m.fill("{0}분", &[&n.to_string()]),
                    "",
                    if d.seconds == n * 60 { "primary" } else { "" },
                    N("timer-seconds", n * 60),
                );
            }
        } else {
            let date = d
                .day
                .map(|date| calendar_label(self.m.locale(), date))
                .unwrap_or_else(|| "기한 없음".into());
            self.option_card(
                r(20, 145, 373, 115),
                "calendar-blank",
                if d.repeat != "none" {
                    "시작 날짜"
                } else {
                    "날짜"
                },
                &date,
                Do("pick-date"),
            );
            self.option_card(
                r(407, 145, 373, 115),
                "clock",
                "시각 · 24시간제",
                &d.minutes.map(clock).unwrap_or_else(|| "종일".into()),
                Do("pick-time"),
            );
            if d.kind != "timer" {
                self.option_card(
                    r(20, 275, 373, 116),
                    "repeat",
                    "반복",
                    repeat(&d.repeat),
                    Do("pick-repeat"),
                );
            }
            if !reminder(d.kind) {
                self.option_card(
                    r(407, 275, 373, 116),
                    if d.lead < 0 { "bell-slash" } else { "bell" },
                    "미리 알림",
                    &notice(self.m.locale(), d.lead),
                    Do("pick-lead"),
                );
            } else {
                self.c.icon("bell", 426, 310, 26, BLUE);
                self.c.lines(
                    "선택한 시각에 알려 드려요.",
                    r(464, 310, 295, 63),
                    17,
                    25,
                    false,
                    HINT,
                );
            }
        }
        let help = if plain {
            self.m.fill(
                "{0} / 240자 · 이 기기에 저장해요.",
                &[&d.title.chars().count().to_string()],
            )
        } else if timer {
            "1초부터 7일까지 설정할 수 있어요.".into()
        } else if d.repeat != "none" {
            "반복 일정 전체에 적용돼요. 한국 시간 기준입니다.".into()
        } else {
            "시각을 지정하면 알림을 설정할 수 있어요.".into()
        };
        self.c.left(&help, r(21, 410, 585, 54), 16, false, HINT);
        self.enabled(
            r(623, 408, 157, 56),
            if locked { "수정 저장" } else { "저장" },
            "check",
            "primary",
            Do("save-record"),
            !self.m.waiting("planner"),
        );
    }
    fn calendar(&mut self, d: &Draft, month: NaiveDate) {
        let stage = self.c.viewport.desktop();
        self.overlay_bar(
            &self.m.fill(
                "{0}년 {1}월",
                &[&month.year().to_string(), &month.month().to_string()],
            ),
            stage,
        );
        for (i, (text, icon, step)) in [
            ("이전 해", "caret-double-left", -12),
            ("이전 달", "caret-left", -1),
            ("다음 달", "caret-right", 1),
            ("다음 해", "caret-double-right", 12),
        ]
        .into_iter()
        .enumerate()
        {
            self.symbol(
                r(stage.right() - 281 + 67 * i as i32, stage.y + 6, 59, 48),
                text,
                icon,
                "quiet",
                N("month", step),
            );
        }
        let today = self.m.time.date_naive();
        let selected = d.day.unwrap_or(today);
        let portrait = self.c.viewport.upright();
        let selected_month = self.m.fill(
            "{0}년 {1}월",
            &[&selected.year().to_string(), &selected.month().to_string()],
        );
        let weekday = self.m.fill(
            "{0}요일",
            &[self.m.tr(dow(selected.weekday().num_days_from_monday()))],
        );
        let task = d.kind == "task";
        let grid = if portrait {
            let height = ((stage.h - 600) / 4).clamp(120, 192);
            let header = r(stage.x + 20, stage.y + 77, stage.w - 40, height);
            self.group(header);
            self.c.center(
                &selected.day().to_string(),
                r(header.x + 12, header.cy() - 52, 147, 104),
                74,
                false,
                INK,
            );
            self.c
                .rect(r(header.x + 161, header.cy() - 38, 1, 76), 0, LINE);
            self.c.left(
                &selected_month,
                r(header.x + 187, header.cy() - 46, 260, 43),
                24,
                true,
                INK,
            );
            self.c.left(
                &weekday,
                r(header.x + 187, header.cy() - 1, 260, 43),
                20,
                false,
                HINT,
            );
            for (i, name) in ["오늘", "내일"].into_iter().enumerate() {
                self.btn(
                    r(
                        header.right() - 300 + i as i32 * 144,
                        header.cy() - if task { 55 } else { 29 },
                        135,
                        58,
                    ),
                    name,
                    "",
                    "quiet",
                    N("relative-day", i as i64),
                );
            }
            if task {
                self.btn(
                    r(header.right() - 299, header.cy() + 7, 276, 47),
                    "기한 없음",
                    "minus",
                    "ghost",
                    Do("no-date"),
                );
            }
            r(
                header.x,
                header.bottom() + 15,
                header.w,
                stage.bottom() - header.bottom() - 32,
            )
        } else {
            let panel = r(stage.x + 19, stage.y + 77, 186, stage.h - 272);
            self.group(panel);
            self.c.center(
                &selected_month,
                r(panel.x + 3, panel.cy() - 80, 180, 37),
                17,
                true,
                INK,
            );
            self.c.center(
                &selected.day().to_string(),
                r(panel.x + 3, panel.cy() - 45, 180, 89),
                64,
                false,
                INK,
            );
            self.c.center(
                &weekday,
                r(panel.x + 3, panel.cy() + 43, 180, 36),
                17,
                true,
                HINT,
            );
            self.btn(
                r(stage.x + 18, stage.bottom() - 184, 188, 50),
                "오늘",
                "",
                "quiet",
                N("relative-day", 0),
            );
            self.btn(
                r(stage.x + 18, stage.bottom() - 125, 188, 51),
                "내일",
                "",
                "quiet",
                N("relative-day", 1),
            );
            if task {
                self.btn(
                    r(stage.x + 18, stage.bottom() - 64, 188, 47),
                    "기한 없음",
                    "minus",
                    "ghost",
                    Do("no-date"),
                );
            }
            r(stage.x + 222, stage.y + 77, stage.w - 242, stage.h - 94)
        };
        self.group(grid);
        let col_width = (grid.w - 19) / 7;
        let row_height = (grid.h - 56) / 6;
        let radius = ((col_width.min(row_height) - 13) / 2).clamp(21, 36);
        let fs = if portrait { 24 } else { 18 };
        for (i, ch) in "일월화수목금토".chars().enumerate() {
            self.c.center(
                &ch.to_string(),
                r(
                    grid.x + 10 + i as i32 * col_width,
                    grid.y + 6,
                    col_width - 1,
                    38,
                ),
                if portrait { 19 } else { 15 },
                false,
                match i {
                    0 => RED,
                    6 => BLUE,
                    _ => HINT,
                },
            );
        }
        let start = month - Duration::days(month.weekday().num_days_from_sunday() as i64);
        for i in 0..42 {
            let date = start + Duration::days(i as i64);
            let b = r(
                grid.x + 11 + i % 7 * col_width,
                grid.y + 48 + i / 7 * row_height,
                col_width - 3,
                row_height - 3,
            );
            let act = N("day", date.num_days_from_ce() as i64);
            let is_selected = Some(date) == d.day;
            let ink = if is_selected {
                WHITE
            } else if date.month() != month.month() {
                0x8995ac
            } else {
                match i % 7 {
                    0 => RED,
                    6 => BLUE,
                    _ => INK,
                }
            };
            if is_selected || self.pressed(&act) || self.hover(b) {
                self.c.circle(
                    b.cx() as f32,
                    b.cy() as f32,
                    radius as f32,
                    if is_selected { BLUE } else { LIGHT },
                    255,
                );
            }
            self.c.center(
                &date.day().to_string(),
                b,
                fs,
                is_selected || date == today,
                ink,
            );
            if date == today && !is_selected {
                self.c
                    .circle(b.cx() as f32, (b.bottom() - 6) as f32, 2.5, BLUE, 255)
            }
            self.hit(b, &calendar_label(self.m.locale(), date), act)
        }
    }
    fn wheel(&mut self, b: R, title: &str, value: i64, step: i64) {
        let unit = match (self.m.locale(), title) {
            (Locale::En, "일") => "Days",
            (Locale::En, "시간" | "시") => "Hours",
            (Locale::En, "분") => "Minutes",
            (Locale::En, "초") => "Seconds",
            (Locale::Zh, "일") => "天",
            (Locale::Ja, "일") => "日",
            _ => title,
        };
        self.c.center(unit, r(b.x, b.y, b.w, 27), 17, true, HINT);
        self.symbol(
            r(b.x, b.y + 32, b.w, 52),
            &format!("{title} 늘리기"),
            "caret-up",
            "quiet",
            N("adjust", step),
        );
        let number = r(b.x, b.y + 90, b.w, 80);
        self.group(number);
        self.c.center(&format!("{value:02}"), number, 40, true, INK);
        self.symbol(
            r(b.x, b.y + 177, b.w, 52),
            &format!("{title} 줄이기"),
            "caret-down",
            "quiet",
            N("adjust", -step),
        );
    }
    fn time_picker(&mut self, d: &Draft, minutes: i32) {
        self.overlay_title("시각 선택");
        self.wheel(r(75, 94, 158, 233), "시", (minutes / 60) as i64, 60);
        self.wheel(r(257, 94, 158, 233), "분", (minutes % 60) as i64, 1);
        for (i, hour) in [8, 9, 12, 15, 18, 21].into_iter().enumerate() {
            self.btn(
                r(458 + i as i32 % 2 * 147, 115 + i as i32 / 2 * 65, 137, 55),
                &format!("{hour:02}:00"),
                "",
                if minutes == hour * 60 { "primary" } else { "" },
                N("clock", hour as i64 * 60),
            );
        }
        self.btn(r(76, 343, 159, 51), "−10분", "", "", N("adjust", -10));
        self.btn(r(256, 343, 159, 51), "+10분", "", "", N("adjust", 10));
        if !reminder(d.kind) {
            self.btn(r(22, 413, 164, 50), "종일", "sun", "ghost", Do("all-day"))
        }
        self.btn(
            r(606, 408, 174, 56),
            "완료",
            "check",
            "primary",
            Do("set-time"),
        );
    }
    fn duration_picker(&mut self, amount: i64, advance: bool) {
        self.overlay_title(if advance {
            "미리 알림 설정"
        } else {
            "타이머 길이"
        });
        let fields = if advance { 3 } else { 4 };
        for (i, (label, unit, radix)) in [
            ("일", 86400, 8),
            ("시간", 3600, 24),
            ("분", 60, 60),
            ("초", 1, 60),
        ]
        .into_iter()
        .enumerate()
        .take(fields)
        {
            self.wheel(
                r(
                    (800 - fields as i32 * 172) / 2 + i as i32 * 172 + 9,
                    94,
                    154,
                    230,
                ),
                label,
                amount / unit % radix,
                unit,
            );
        }
        self.c.center(
            &duration(self.m.locale(), amount),
            r(62, 339, 675, 50),
            22,
            true,
            BLUE,
        );
        self.btn(
            r(22, 408, 192, 56),
            "숫자로 입력",
            "keyboard",
            "quiet",
            Do("duration-type"),
        );
        self.btn(
            r(606, 408, 174, 56),
            "완료",
            "check",
            "primary",
            Do("set-duration"),
        );
    }
}

impl Model {
    pub fn book_saved(&mut self, item: &Value) {
        self.book.day_view = None;
        self.book.draft = None;
        self.book.picker = None;
        self.book.query.clear();
        self.book.filter = if item.yes("done") {
            "done"
        } else if reminder(item.txt("kind")) {
            "remind"
        } else {
            kind(item.txt("kind")).0
        };
        self.scroll.remove("book");
    }
    pub fn set_duration(&mut self, input: &str, advance: bool) -> bool {
        let Ok(n) = input.trim().parse::<i64>() else {
            self.warning("숫자를 입력해 주세요.");
            return false;
        };
        let Some(d) = &mut self.book.draft else {
            return false;
        };
        let max = if advance { max_lead(&d.repeat) } else { 604800 };
        if !(1..=max).contains(&n) {
            self.warning(self.fill("1부터 {0}까지 입력해 주세요.", &[&max.to_string()]));
            return false;
        }
        self.book.picker = Some(Picker::Duration {
            amount: if advance { n * 60 } else { n },
            advance,
        });
        true
    }
    fn schedule_day(&mut self, day: Option<NaiveDate>) {
        if self.book.draft.is_none() && day.is_some() {
            self.book.day_view = day;
            self.book.filter = "event";
            self.book.query.clear();
            self.scroll.remove("book");
        }
        if let Some(d) = &mut self.book.draft {
            if day.is_none() && d.kind != "task" {
                return;
            }
            d.day = day;
            if day.is_none() {
                d.minutes = None;
                d.lead = -1;
                d.repeat = "none".into()
            }
        }
        self.book.picker = None;
    }
    fn schedule_time(&mut self, mm: Option<i32>) {
        if let Some(d) = &mut self.book.draft {
            if mm.is_none() && reminder(d.kind) {
                return;
            }
            if mm.is_some() && d.day.is_none() {
                d.day = Some(self.time.date_naive())
            }
            if d.minutes.is_none() && mm.is_some() {
                d.lead = 0
            }
            if mm.is_none() {
                d.lead = -1
            }
            d.minutes = mm
        }
        self.book.picker = None;
    }
    fn modification(&mut self, id: i64, rev: i64, verb: &str) {
        if self.waiting("planner") {
            return;
        }
        let args = json!({"name":"desk_action","arguments":{"id":id,"rev":rev,"action":verb}});
        self.request(
            "planner",
            args,
            Reply::Planner {
                close_editor: false,
            },
        );
    }
    pub fn notebook_action(&mut self, action: Action) {
        if self.page != crate::model::Page::Book {
            return;
        }
        if !self.state["notebookAvailable"].as_bool().unwrap_or(true) {
            return;
        }
        let today = self.time.date_naive();
        match action {
            Do("view-calendar") => {
                let initial = self.book.day_view.unwrap_or(today).with_day(1).unwrap();
                self.book.picker = Some(Picker::Calendar(initial))
            }
            S("book-tab", category) => {
                if let Some(row) = TABS.iter().find(|x| x.0 == category) {
                    self.book.day_view = None;
                    self.book.filter = row.0;
                    self.book.query.clear();
                    self.scroll.remove("book");
                }
            }
            Do("book-clear-search") => {
                self.book.query.clear();
                self.scroll.remove("book");
            }
            N("rows", direction) => {
                let old = self.position("book");
                self.scroll
                    .insert("book", old.saturating_add(direction as i32 * 243).max(0));
            }
            Do("new-record") => {
                let key = match self.book.filter {
                    "note" | "task" | "memory" | "event" | "timer" | "alarm" | "briefing" => {
                        self.book.filter
                    }
                    "remind" => "alarm",
                    _ => "event",
                };
                let mut draft = Draft::blank(key, self);
                if self.book.day_view.is_some() {
                    draft.day = self.book.day_view
                }
                self.book.draft = Some(draft);
                self.scroll.remove("draft");
            }
            Row(id, rev, check) => {
                let Some(row) = self
                    .state
                    .list("items")
                    .iter()
                    .find(|x| x.num("id") == id && x.num("rev") == rev)
                else {
                    self.warning("항목이 변경됐어요. 다시 확인해 주세요.");
                    return;
                };
                if !check {
                    self.book.draft = Some(Draft::existing(row));
                    self.scroll.remove("draft");
                } else {
                    let done = row.yes("done");
                    let verb = if done { "reopen" } else { "done" };
                    if row.txt("repeat") == "none" || row.txt("repeat").is_empty() {
                        self.modification(id, rev, verb)
                    } else {
                        let body = self.fill(
                            "{0}\n\n{1} 반복하는 모든 회차에 적용돼요.",
                            &[row.txt("title"), self.tr(repeat(row.txt("repeat")))],
                        );
                        self.ask(
                            if done {
                                "반복을 다시 시작할까요?"
                            } else {
                                "반복을 중지할까요?"
                            },
                            &body,
                            if done {
                                "다시 시작"
                            } else {
                                "반복 중지"
                            },
                            S(verb, format!("{id}/{rev}")),
                            false,
                        );
                    }
                }
            }
            S(verb @ ("done" | "reopen"), reference) => {
                if let Some((id, rev)) = reference.split_once('/') {
                    if let (Ok(id), Ok(rev)) = (id.parse(), rev.parse()) {
                        self.modification(id, rev, verb)
                    }
                }
            }
            _ if self.book.draft.is_none()
                && !matches!(action, N("month" | "relative-day" | "day", _)) => {}
            Do("read-title") => {
                let text = self.book.draft.as_ref().unwrap().title.clone();
                self.info(
                    "전체 내용 보기",
                    if text.is_empty() {
                        "내용이 없어요.".into()
                    } else {
                        text
                    },
                );
            }
            Do("choose-kind") => {
                let d = self.book.draft.as_ref().unwrap();
                if d.id.is_some() {
                    return;
                }
                self.choose(
                    "종류 선택",
                    "kind",
                    KINDS.iter().map(|k| (k.0.into(), k.1.into())).collect(),
                    d.kind,
                )
            }
            S("kind", name) => {
                self.dialog = None;
                let old = self.book.draft.as_ref().unwrap();
                if old.id.is_some() || old.kind == name {
                    return;
                }
                let mut new = Draft::blank(&name, self);
                new.title = old.title.clone();
                self.book.draft = Some(new);
            }
            Do("pick-date") => {
                let day = self.book.draft.as_ref().unwrap().day.unwrap_or(today);
                self.book.picker = Some(Picker::Calendar(day.with_day(1).unwrap()));
            }
            N("month", step) => {
                if let Some(Picker::Calendar(day)) = &mut self.book.picker {
                    let n = day.year() * 12 + day.month0() as i32 + step as i32;
                    if let Some(next) =
                        NaiveDate::from_ymd_opt(n.div_euclid(12), n.rem_euclid(12) as u32 + 1, 1)
                    {
                        if (2000..=2099).contains(&next.year()) {
                            *day = next
                        }
                    }
                }
            }
            N("day", ce) => {
                if let Some(day) = NaiveDate::from_num_days_from_ce_opt(ce as i32) {
                    if (2000..=2099).contains(&day.year()) {
                        self.schedule_day(Some(day))
                    }
                }
            }
            N("relative-day", step) => self.schedule_day(Some(today + Duration::days(step))),
            Do("no-date") => self.schedule_day(None),
            Do("pick-time") => {
                let d = self.book.draft.as_ref().unwrap();
                self.book.picker = Some(Picker::Time(d.minutes.unwrap_or(540)))
            }
            Do("all-day") => self.schedule_time(None),
            N("clock", n) => {
                if let Some(Picker::Time(v)) = &mut self.book.picker {
                    *v = n as i32
                }
            }
            N("adjust", n) => {
                let d = self.book.draft.as_ref().unwrap();
                match &mut self.book.picker {
                    Some(Picker::Time(t)) => *t = (*t + n as i32).rem_euclid(1440),
                    Some(Picker::Duration { amount, advance }) => {
                        let max = if *advance {
                            max_lead(&d.repeat) * 60
                        } else {
                            604800
                        };
                        *amount = (*amount + n).clamp(if *advance { 60 } else { 1 }, max);
                    }
                    _ => {}
                }
            }
            Do("set-time") => {
                if let Some(Picker::Time(t)) = self.book.picker {
                    self.schedule_time(Some(t))
                }
            }
            Do("pick-repeat") => {
                let selected = self.book.draft.as_ref().unwrap().repeat.clone();
                self.choose(
                    "반복 주기",
                    "repeat",
                    REPEATS.iter().map(|k| (k.0.into(), k.1.into())).collect(),
                    &selected,
                )
            }
            S("repeat", v) => {
                self.dialog = None;
                let d = self.book.draft.as_mut().unwrap();
                if d.day.is_none() && v != "none" {
                    d.day = Some(today)
                }
                d.repeat = v;
                if d.lead > max_lead(&d.repeat) {
                    d.lead = 0;
                    self.warning("반복 주기에 맞춰 미리 알림을 다시 정해 주세요.")
                }
            }
            Do("pick-lead") => {
                let d = self.book.draft.as_ref().unwrap();
                if d.minutes.is_none() {
                    self.warning("먼저 시각을 정해 주세요.");
                    return;
                }
                let mut values = [-1, 0, 5, 10, 15, 30, 60, 120, 1440]
                    .into_iter()
                    .filter(|&v| v <= max_lead(&d.repeat))
                    .map(|n| (n.to_string(), notice(self.locale(), n)))
                    .collect::<Vec<_>>();
                values.push(("custom".into(), "직접 설정".into()));
                let selected = d.lead.to_string();
                self.choose("미리 알림", "lead", values, &selected)
            }
            S("lead", v) => {
                self.dialog = None;
                let d = self.book.draft.as_mut().unwrap();
                if v == "custom" {
                    self.book.picker = Some(Picker::Duration {
                        amount: if d.lead > 0 { d.lead * 60 } else { 1800 },
                        advance: true,
                    });
                } else if let Ok(n) = v.parse() {
                    d.lead = n
                }
            }
            Do("pick-duration") => {
                self.book.picker = Some(Picker::Duration {
                    amount: self.book.draft.as_ref().unwrap().seconds,
                    advance: false,
                })
            }
            N("timer-seconds", v) => self.book.draft.as_mut().unwrap().seconds = v,
            Do("duration-type") => {
                if let Some(Picker::Duration { advance, .. }) = self.book.picker {
                    self.begin_edit(if advance {
                        Target::Lead
                    } else {
                        Target::Duration
                    })
                }
            }
            Do("set-duration") => {
                if let Some(Picker::Duration { amount, advance }) = self.book.picker.take() {
                    let d = self.book.draft.as_mut().unwrap();
                    if advance {
                        d.lead = amount / 60
                    } else {
                        d.seconds = amount
                    }
                }
            }
            Do("save-record") if !self.waiting("planner") => {
                match self.book.draft.as_ref().unwrap().request(self.locale()) {
                    Ok((name, args)) => self.request(
                        "planner",
                        json!({"name":name,"arguments":args}),
                        Reply::Planner { close_editor: true },
                    ),
                    Err(message) => self.warning(message),
                }
            }
            Do("delete-record") => {
                if let Some((id, rev)) = self.book.draft.as_ref().unwrap().id {
                    self.modification(id, rev, "delete")
                }
            }
            _ => {}
        }
    }
}
