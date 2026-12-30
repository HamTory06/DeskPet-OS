//! Shared authority boundary for local text, Realtime, OpenBot and other providers.
//! Configuration is available to the physical UI through its separate protocol.
use crate::{
    catalog::{Spec, ACTIONS, SCREENS},
    Language,
};
use serde_json::Value;

pub const MANUAL: &str = "Settings must be changed on the device.";

pub fn settings_notice(language: &str) -> &'static str {
    Language::select(language).text([
        "설정은 기기에서 직접 열고 변경해 주세요. 모모는 상태만 조회할 수 있어요.",
        "Open and change settings on the device. Momo can only read their status.",
        "設定は端末で直接開いて変更してください。モモは状態の確認だけができます。",
        "请在设备上亲自打开和更改设置。莫莫只能查看状态。",
    ])
}

// A new settings tab must never become an agent action by default.
pub fn agent_screen(name: &str) -> bool {
    matches!(
        name,
        "home"
            | "dock"
            | "control_center"
            | "capabilities"
            | "chat"
            | "keyboard"
            | "planner"
            | "calendar"
            | "tasks"
            | "notes"
            | "memory"
            | "alarms"
            | "today"
            | "events"
            | "done"
            | "timers"
            | "briefings"
            | "search_chat"
            | "book_search"
            | "notifications"
            | "housing"
            | "touch_check"
    )
}

pub fn agent_control(name: &str) -> bool {
    matches!(
        name,
        "open"
            | "mood"
            | "greet"
            | "sleep"
            | "wake"
            | "photo"
            | "hide_photo"
            | "voice_start"
            | "voice_stop"
            | "stop"
            | "clear_chat"
            | "reboot"
            | "poweroff"
            | "check_update"
            | "apply_update"
            | "rollback"
            | "test_ai"
            | "discover"
            | "models"
            | "ack"
            | "ack_current"
            | "ack_all"
            | "new_entry"
            | "find_entries"
            | "view_day"
            | "view_entry"
            | "find_capability"
            | "maximize"
            | "minimize"
            | "restore_window"
            | "close_window"
            | "scroll_up"
            | "scroll_down"
            | "show_source"
            | "copy_source"
    )
}
pub(crate) fn allowed(args: &Value) -> bool {
    args["action"].as_str().is_some_and(|a| {
        agent_control(a) && (a != "open" || args["value"].as_str().is_some_and(agent_screen))
    })
}

pub(crate) fn controls() -> impl Iterator<Item = &'static Spec> {
    ACTIONS.iter().filter(|s| agent_control(s.name))
}
pub(crate) fn screens() -> impl Iterator<Item = &'static Spec> {
    SCREENS.iter().filter(|s| agent_screen(s.name))
}

pub(crate) fn valid_date(s: &str) -> bool {
    if matches!(s, "tomorrow" | "yesterday" | "today") {
        return true;
    }
    if s.len() != 10
        || !s.as_bytes().iter().enumerate().all(|(i, &c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let (year, month, day) = (
        s[..4].parse::<u32>().unwrap_or(0),
        s[5..7].parse::<u32>().unwrap_or(0),
        s[8..].parse::<u32>().unwrap_or(0),
    );
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100)) => {
            29
        }
        2 => 28,
        _ => 0,
    };
    (1..=last).contains(&day) && (1900..=9999).contains(&year)
}

pub(crate) fn valid_filter(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 80
        && !s.contains("://")
        && !s.contains([';', '|', '<', '>', '$', '\\', '{', '}'])
        && !crate::confidential(s)
}
