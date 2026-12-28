//! DeskPet stores local KST calendar timestamps. Arithmetic uses a fixed UTC+9
//! offset even on a host with a different time zone or a daylight-saving change.
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};

pub(crate) type Stamp = NaiveDateTime;
pub(crate) type Date = NaiveDate;

pub(crate) const INVALID: &str = "알림 날짜와 수첩 상태를 확인해 주세요.";

pub(crate) fn now() -> Stamp {
    from_utc(Utc::now().naive_utc())
}

pub(crate) fn from_utc(value: Stamp) -> Stamp {
    microseconds(value + Duration::hours(9))
}

pub(crate) fn microseconds(value: Stamp) -> Stamp {
    value
        .with_nanosecond(value.nanosecond() / 1000 * 1000)
        .unwrap_or(value)
}

pub(crate) fn midnight(day: Date) -> Stamp {
    day.and_time(NaiveTime::MIN)
}

pub(crate) fn parse_at(s: &str) -> Result<Stamp, String> {
    let bad = "한국 날짜와 시각을 확인해 주세요.";
    if !matches!(s.len(), 10 | 16)
        || !s.bytes().enumerate().all(|(n, c)| match n {
            4 | 7 => c == b'-',
            10 => c == b'T',
            13 => c == b':',
            _ => c.is_ascii_digit(),
        })
    {
        return Err(bad.into());
    }
    let instant = if s.len() == 10 {
        Date::parse_from_str(s, "%Y-%m-%d").map(midnight)
    } else {
        Stamp::parse_from_str(s, "%Y-%m-%dT%H:%M")
    }
    .map_err(|_| "달력에 없는 날짜나 시각이에요.")?;
    if !(1900..=2200).contains(&instant.year()) {
        return Err("연도를 확인해 주세요.".into());
    }
    Ok(instant)
}

// Legacy timers have either whole seconds or exactly six fractional digits.
pub(crate) fn parse_internal(s: &str) -> Result<Stamp, String> {
    if s.len() <= 16 {
        return parse_at(s);
    }
    if !s.is_ascii() || !matches!(s.len(), 19 | 26) {
        return Err(INVALID.into());
    }
    let stamp = Stamp::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").map_err(|_| INVALID)?;
    if stamp.nanosecond() >= 1_000_000_000 || instant(stamp) != s {
        return Err(INVALID.into());
    }
    Ok(stamp)
}

pub(crate) fn instant(s: Stamp) -> String {
    let format = if s.nanosecond() == 0 {
        "%Y-%m-%dT%H:%M:%S"
    } else {
        "%Y-%m-%dT%H:%M:%S%.6f"
    };
    s.format(format).to_string()
}

pub(crate) fn minute(s: Stamp) -> String {
    s.format("%Y-%m-%dT%H:%M").to_string()
}

pub(crate) fn month_index(date: Date) -> i32 {
    date.year() * 12 + date.month0() as i32
}

fn anchored_month(start: Stamp, index: i32) -> Option<Stamp> {
    let year = index.div_euclid(12);
    let month = index.rem_euclid(12) as u32 + 1;
    let target = (28..=start.day())
        .rev()
        .find_map(|d| Date::from_ymd_opt(year, month, d))
        .or_else(|| Date::from_ymd_opt(year, month, start.day()))?;
    Some(target.and_time(start.time()))
}

/// Inclusive next or previous occurrence, anchored to the first date.
/// No loops over missed days, even after a long outage.
pub(crate) fn occurrence(start: Stamp, repeat: &str, edge: Stamp, forward: bool) -> Option<Stamp> {
    if start >= edge && forward {
        return Some(start);
    }
    if start > edge {
        return None;
    }
    let direction = if forward { 1 } else { -1 };
    let excluded = |s| if forward { s < edge } else { s > edge };
    let mut next = match repeat {
        "none" => return (!forward).then_some(start),
        "monthly" => {
            let month = month_index(edge.date());
            let candidate = anchored_month(start, month)?;
            if excluded(candidate) {
                anchored_month(start, month + direction)?
            } else {
                candidate
            }
        }
        "daily" | "weekly" | "weekdays" => {
            let stride = if repeat == "weekly" { 7 } else { 1 };
            let gap = (edge.date() - start.date()).num_days();
            let candidate = start.checked_add_signed(Duration::days(gap / stride * stride))?;
            if excluded(candidate) {
                candidate.checked_add_signed(Duration::days(i64::from(direction) * stride))?
            } else {
                candidate
            }
        }
        _ => return None,
    };
    let weekday = i64::from(next.weekday().num_days_from_monday());
    if repeat == "weekdays" && weekday >= 5 {
        let skip = if forward { 7 } else { 4 };
        next = next.checked_add_signed(Duration::days(skip - weekday))?;
    }
    (next >= start).then_some(next)
}

pub(crate) fn next_notice(
    start: Option<Stamp>,
    repeat: &str,
    lead: i64,
    edge: Stamp,
) -> Result<String, String> {
    if lead == -1 {
        return Ok(String::new());
    }
    let ahead = Duration::minutes(lead);
    let start = start.ok_or(INVALID)?;
    let edge = edge.checked_add_signed(ahead).ok_or(INVALID)?;
    match occurrence(start, repeat, edge, true) {
        Some(s) => Ok(instant(s.checked_sub_signed(ahead).ok_or(INVALID)?)),
        None => Ok(String::new()),
    }
}

pub(crate) fn spoken(iso: &str, today: Date) -> Result<String, String> {
    if iso.is_empty() {
        return Ok(String::new());
    }
    let s = parse_internal(iso)?;
    let mut label = match (s.date() - today).num_days() {
        -1 => "어제".to_owned(),
        0 => "오늘".to_owned(),
        1 => "내일".to_owned(),
        2 => "모레".to_owned(),
        _ => {
            let year = if today.year() != s.year() {
                format!("{}년 ", s.year())
            } else {
                String::new()
            };
            format!("{year}{}월 {}일", s.month(), s.day())
        }
    };
    if iso.len() != 10 {
        let (pm, hour) = s.hour12();
        let period = if pm { "오후" } else { "오전" };
        label.push_str(&format!(" {period} {hour}시"));
        if s.minute() != 0 {
            label.push_str(&format!(" {}분", s.minute()));
        }
        if s.second() != 0 {
            label.push_str(&format!(" {}초", s.second()));
        }
    }
    Ok(label)
}
