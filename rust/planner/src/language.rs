//! Localize only generated text. Stored titles and the machine-readable schema
//! stay identical when a user switches language.
use crate::{
    calendar::{self as cal, Date},
    records::string,
    Language,
};
use chrono::Timelike;
use serde_json::Value;

impl Language {
    pub(crate) fn say<'a>(self, ko: &'a str, en: &'a str, ja: &'a str, zh: &'a str) -> &'a str {
        match self {
            Self::Ko => ko,
            Self::En => en,
            Self::Ja => ja,
            Self::Zh => zh,
        }
    }
    pub(crate) fn error(self, msg: String) -> String {
        if self == Self::Ko {
            return msg;
        }
        let translated = match msg.as_str() {
            "같은 항목이 이미 있어요. 기존 항목을 확인해 주세요." => self.say(
                "",
                "This item already exists. Please check the original.",
                "同じ項目がすでにあります。登録内容をご確認ください。",
                "此项目已存在，请检查原记录。",
            ),
            "목록이 변경됐어요. 다시 확인해 주세요." => self.say(
                "",
                "This item changed. Check it again before continuing.",
                "項目が変更されました。もう一度ご確認ください。",
                "项目已更改，请重新确认。",
            ),
            "이미 처리된 항목이에요." => self.say(
                "",
                "This item has already been processed.",
                "この項目はすでに処理されています。",
                "此项目已处理。",
            ),
            "기존 내용과 같아요." => self.say(
                "",
                "There are no changes to save.",
                "変更内容がありません。",
                "没有需要保存的更改。",
            ),
            "인증 정보는 수첩에 입력하지 마세요." => self.say(
                "",
                "Keep passwords and API keys out of the notebook.",
                "パスワードやAPIキーを手帳に入力しないでください。",
                "请勿在记事本中输入密码或 API 密钥。",
            ),
            "항목을 찾지 못했어요. 새 목록을 확인해 주세요." => self.say(
                "",
                "Item not found. Refresh the list.",
                "項目が見つかりません。リストを更新してください。",
                "找不到项目，请刷新列表。",
            ),
            s if s.contains("지났어요") => self.say(
                "",
                "This reminder is in the past. Select a future time.",
                "通知時刻が過ぎました。これからの時刻を指定してください。",
                "提醒时间已过，请选择未来的时间。",
            ),
            s if s.contains("5천") || s.contains("5000") => self.say(
                "",
                "The notebook holds up to 5,000 items.",
                "手帳の保存上限は5,000件です。",
                "记事本最多可保存 5,000 条记录。",
            ),
            s if s.contains("날짜")
                || s.contains("시각")
                || s.contains("반복")
                || s.contains("연도") =>
            {
                self.say(
                    "",
                    "Check the date, time, and repeat settings.",
                    "日付、時刻、繰り返し設定をご確認ください。",
                    "请检查日期、时间和重复设置。",
                )
            }
            s if s.contains("저장공간") || s.contains("무결성") || s.contains("닫혀") => {
                self.say(
                    "",
                    "The notebook is unavailable. Check storage and the backup.",
                    "手帳を利用できません。空き容量とバックアップをご確認ください。",
                    "记事本不可用，请检查存储空间和备份。",
                )
            }
            _ => self.say(
                "",
                "Please check the notebook entry and try again.",
                "手帳の入力内容をご確認ください。",
                "请检查记事本中的内容并重试。",
            ),
        };
        translated.to_owned()
    }
    pub(crate) fn category(self, kind: &str) -> &'static str {
        match kind {
            "event" => self.say("일정", "event", "予定", "日程"),
            "task" => self.say("할 일", "task", "タスク", "待办事项"),
            "note" => self.say("메모", "note", "メモ", "笔记"),
            "memory" => self.say("기억", "memory", "記憶", "记忆"),
            "timer" => self.say("타이머", "Timer", "タイマー", "计时器"),
            "alarm" => self.say("알람", "Alarm", "アラーム", "闹钟"),
            "briefing" => self.say(
                "브리핑",
                "Morning briefing",
                "朝のブリーフィング",
                "早间简报",
            ),
            _ => "",
        }
    }
    fn repeat(self, repeat: &str) -> &'static str {
        match repeat {
            "daily" => self.say("매일", "daily", "毎日", "每天"),
            "weekdays" => self.say("평일마다", "weekdays", "平日", "工作日"),
            "weekly" => self.say("매주", "weekly", "毎週", "每周"),
            "monthly" => self.say("매월", "monthly", "毎月", "每月"),
            _ => self.say("반복 없음", "once", "繰り返しなし", "不重复"),
        }
    }
    fn lead(self, minutes: i64) -> String {
        match minutes {
            -1 => self
                .say("알림 끔", "no reminder", "通知なし", "不提醒")
                .into(),
            0 => self
                .say("정각", "at the scheduled time", "開始時刻", "准时提醒")
                .into(),
            n => match self {
                Self::Ko => format!("{n}분 전"),
                Self::En => format!("{n} min before"),
                Self::Ja => format!("{n}分前"),
                Self::Zh => format!("提前{n}分钟"),
            },
        }
    }
    pub(crate) fn describe(self, item: &Value) -> String {
        let title = string(item, "title");
        let when = string(item, "at").replace('T', " ");
        let kind = self.category(string(item, "kind"));
        let repeat = self.repeat(string(item, "repeat"));
        let lead = self.lead(item["lead"].as_i64().unwrap_or(-1));
        [kind, title, &when, &lead, repeat]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
    pub(crate) fn when(self, value: &str, today: Date) -> Result<String, String> {
        if self == Self::Ko {
            return cal::spoken(value, today);
        }
        if value.is_empty() {
            return Ok(String::new());
        }
        let stamp = cal::parse_internal(value)?;
        let day = match (stamp.date() - today).num_days() {
            -1 => self.say("", "yesterday", "昨日", "昨天").to_string(),
            0 => self.say("", "today", "今日", "今天").to_string(),
            1 => self.say("", "tomorrow", "明日", "明天").to_string(),
            2 => self
                .say("", "the day after tomorrow", "明後日", "后天")
                .to_string(),
            _ => stamp.date().to_string(),
        };
        if value.len() == 10 {
            return Ok(day);
        }
        let seconds = if stamp.second() == 0 {
            String::new()
        } else {
            format!(":{:02}", stamp.second())
        };
        if self == Self::En {
            let (pm, hour) = stamp.hour12();
            Ok(format!(
                "{day} at {hour}:{:02}{seconds} {}",
                stamp.minute(),
                if pm { "PM" } else { "AM" }
            ))
        } else {
            Ok(format!(
                "{day} {:02}:{:02}{seconds}",
                stamp.hour(),
                stamp.minute()
            ))
        }
    }
    pub(crate) fn receipt(self, op: &str, item: &Value, today: Date) -> Result<String, String> {
        let action = match op {
            "add" => self.say("", "Added", "登録しました", "已添加"),
            "edit" => self.say("", "Updated", "変更しました", "已修改"),
            "delete" => self.say("", "Deleted", "削除しました", "已删除"),
            "done" => self.say("", "Completed", "完了しました", "已完成"),
            "reopen" => self.say("", "Reopened", "再開しました", "已重新打开"),
            _ => return Err(crate::store::DB_ERROR.into()),
        };
        let title = string(item, "title");
        let at = if string(item, "exact_at").is_empty() {
            string(item, "at")
        } else {
            string(item, "exact_at")
        };
        let when = self.when(at, today)?;
        let repeat = if item["repeat"] == "none" {
            ""
        } else {
            self.repeat(string(item, "repeat"))
        };
        let details = [when.as_str(), repeat]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let details = if details.is_empty() {
            String::new()
        } else {
            format!(" ({details})")
        };
        let mut message = match self {
            Self::En => format!("{action} “{title}”{details}."),
            Self::Ja => format!("「{title}」{details}を{action}。"),
            Self::Zh => format!("{action}“{title}”{details}。"),
            Self::Ko => unreachable!("Korean receipts are generated in records"),
        };
        if matches!(op, "add" | "edit" | "reopen")
            && item["lead"].as_i64().is_some_and(|v| v > 0)
            && !string(item, "notify_at").is_empty()
        {
            let reminder = self.when(string(item, "notify_at"), today)?;
            let extra = match self {
                Self::En => format!(" I’ll remind you {reminder}."),
                Self::Ja => format!("{reminder}にお知らせします。"),
                Self::Zh => format!("我会在{reminder}提醒你。"),
                Self::Ko => String::new(),
            };
            message.push_str(&extra);
        }
        Ok(message)
    }
    pub(crate) fn briefing(self, scope: &str, events: usize, tasks: usize) -> String {
        let day = if scope == "today" {
            self.say("오늘", "Today", "今日", "今天")
        } else {
            self.say("내일", "Tomorrow", "明日", "明天")
        };
        if events + tasks == 0 {
            return match self {
                Self::Ko => format!("{day}은 등록된 일정과 할 일이 없어요."),
                Self::En => format!("{day} you have no events or tasks."),
                Self::Ja => format!("{day}の予定とタスクはありません。"),
                Self::Zh => format!("{day}没有日程和待办事项。"),
            };
        }
        match self {
            Self::Ko => format!("{day} 일정 {events}건, 할 일 {tasks}건이에요."),
            Self::En => format!(
                "{day} you have {events} {} and {tasks} {}.",
                if events == 1 { "event" } else { "events" },
                if tasks == 1 { "task" } else { "tasks" }
            ),
            Self::Ja => format!("{day}の予定は{events}件、タスクは{tasks}件です。"),
            Self::Zh => format!("{day}有{events}项日程、{tasks}项待办事项。"),
        }
    }
    pub(crate) fn expired(self, title: &str) -> String {
        match self {
            Self::Ko => format!("{title} 시간이 다 됐어요."),
            Self::En => format!("Time’s up for “{title}”."),
            Self::Ja => format!("「{title}」の時間です。"),
            Self::Zh => format!("“{title}”时间到了。"),
        }
    }
}

/// Keep the original parameter types, limits, IDs and order. Only documentation changes.
pub fn tools_for(locale: &str) -> Value {
    let language = Language::select(locale);
    let mut schema = crate::tools();
    if language == Language::Ko {
        return schema;
    }
    let say = |en: &'static str, ja: &'static str, zh: &'static str| language.say("", en, ja, zh);
    let docs=[
        say("Find entries before changing them. For a specific ID, send id alone. Ask which one if there are multiple matches. Avoid unnecessary personal data.",
            "変更前に手帳で対象を確認します。番号を指定する際はidのみ送ります。複数の場合はどれか質問し、不要な個人情報を取得しません。",
            "修改前先查询记事本。按编号查找时只传id。若有多条匹配，请询问用户，避免读取无关隐私。"),
        say("Add one requested item. Events require a date. Alarms and briefings need a time. Notes and memories have no date. Use timer for countdowns.",
            "明示された項目を1件登録します。予定には日付、アラームとブリーフィングには時刻が必要です。メモと記憶は日付なしで、カウントダウンはtimerを使用します。",
            "只添加用户明确指定的一项。日程需日期，闹钟和简报需时间，笔记和记忆不含日期，倒计时使用timer。"),
        say("Edit only specified fields of a selected item. Changes affect the whole recurring series.",
            "指定した項目の変更部分のみ更新します。繰り返し予定は全体が対象です。",
            "只修改选中记录中指定的字段。重复日程会修改整个系列。"),
        say("Complete, reopen or delete a selected item, including its repetitions. Obtain confirmation.",
            "選択した項目を完了、再開または削除します。繰り返し全体に適用されるため確認が必要です。",
            "完成、重新打开或删除指定记录。操作会影响全部重复项，请先确认。"),
        say("Summarize today’s or tomorrow’s events and tasks. Search separately for weather or news.",
            "今日または明日の予定とタスクを要約します。天気やニュースは別途検索してください。",
            "汇总今天或明天的日程和待办事项。天气和新闻需另外查询。"),
        say("Start a countdown from now. Supply a duration in seconds from one second to seven days.",
            "今からカウントダウンを開始します。1秒から7日まで秒単位で指定します。",
            "从现在开始倒计时，时长为1秒至7天，以秒为单位。"),
    ];
    if let Some(tools) = schema.as_array_mut() {
        for (tool, doc) in tools.iter_mut().zip(docs) {
            tool["description"] = doc.into();
            for (key,description) in [
                ("day",say("YYYY-MM-DD or blank. Use with scope=all.","特定日 YYYY-MM-DD または空欄。scope=allで使用。","指定日期 YYYY-MM-DD 或空字符串，使用 scope=all。")),
                ("at",say("Korea time (UTC+9) YYYY-MM-DDTHH:MM, YYYY-MM-DD for all day, or blank if undated.",
                    "韓国時間（UTC+9）YYYY-MM-DDTHH:MM、終日は YYYY-MM-DD、日付なしは空文字。",
                    "韩国时间（UTC+9）YYYY-MM-DDTHH:MM，全天为 YYYY-MM-DD，无日期留空。")),
                ("lead",say("Minutes before the event. -1 disables reminders, 0 means on time. Use 0 for alarms and briefings.",
                    "何分前に通知するかを指定します。-1でオフ、0で定刻。アラームとブリーフィングは0。",
                    "提前提醒的分钟数。-1表示关闭，0表示准时。闹钟与简报请使用0。")),
                ("rev",say("Revision read from the selected item.","対象を照会したときの変更番号。","查询记录时读取的版本号。"))
            ]{
                if let Some(field)=tool["parameters"]["properties"].get_mut(key){field["description"]=description.into();}
            }
        }
    }
    schema
}
