//! Offline. The clock can be moved over a day, month, or year without sleeping.
use super::*;
use chrono::Duration as Delta;
use std::fs;
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicI64, AtomicU64, Ordering},
    Arc, Barrier,
};
use std::thread;

fn stamp(s: &str) -> Stamp {
    if s.len() <= 16 {
        calendar::parse_at(s).unwrap()
    } else {
        Stamp::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").unwrap()
    }
}

#[derive(Clone)]
struct Clock(Arc<AtomicI64>);
impl Clock {
    fn new(s: &str) -> Self {
        Self(Arc::new(AtomicI64::new(
            stamp(s).and_utc().timestamp_micros(),
        )))
    }
    fn set(&self, s: &str) {
        self.0
            .store(stamp(s).and_utc().timestamp_micros(), Ordering::SeqCst);
    }
    fn add(&self, d: Delta) {
        self.0
            .fetch_add(d.num_microseconds().unwrap(), Ordering::SeqCst);
    }
    fn open(&self, path: &Path) -> Planner {
        let t = self.0.clone();
        Planner::with_clock(path, move || {
            chrono::DateTime::from_timestamp_micros(t.load(Ordering::SeqCst))
                .unwrap()
                .naive_utc()
        })
        .unwrap()
    }
}

struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "deskpet-planner-test-{}-{id}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self) -> PathBuf {
        self.0.join("notebook.sqlite3")
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        // This test owns one fresh directory. Never recurse into other locations.
        if self.0.parent() != Some(std::env::temp_dir().as_path()) || self.0.is_symlink() {
            return;
        }
        for entry in fs::read_dir(&self.0).unwrap().flatten() {
            if entry.path().is_file() || entry.path().is_symlink() {
                let _ = fs::remove_file(entry.path());
            }
        }
        let _ = fs::remove_dir(&self.0);
    }
}

struct Fixture {
    p: Planner,
    clock: Clock,
    dir: Sandbox,
}
impl Fixture {
    fn new() -> Self {
        let dir = Sandbox::new();
        let clock = Clock::new("2026-12-28T11:35:00");
        Self {
            p: clock.open(&dir.path()),
            clock,
            dir,
        }
    }
    fn restart(&mut self) {
        self.p.close();
        self.p = self.clock.open(&self.dir.path());
    }
    fn say(&self, text: &str) -> Value {
        let mut steps = self.p.parse(text).unwrap();
        assert_eq!(steps.len(), 1, "expected a single proposal for {text}");
        let (name, args) = steps.pop().unwrap();
        self.p
            .execute(&name, &args)
            .unwrap_or_else(|e| panic!("failed {text}: {e}"))
    }
    fn add(&self, kind: &str, title: &str, at: &str) -> Value {
        self.p
            .execute("desk_add", &json!({"kind":kind,"title":title,"at":at}))
            .unwrap()["item"]
            .take()
    }
    fn list(&self, args: Value) -> Vec<Value> {
        self.p.execute("desk_list", &args).unwrap()["items"]
            .as_array()
            .unwrap()
            .clone()
    }
    fn action(&self, item: &Value, op: &str) -> Result<Value, String> {
        self.p
            .execute(
                "desk_action",
                &json!({"id":item["id"],"rev":item["rev"],"action":op}),
            )
            .map(|mut x| x["item"].take())
    }
}

#[test]
fn handoff_turns_persist_and_do_not_invent_a_forecast() {
    let mut t = Fixture::new();
    let r = t.say("내일 오후 3시에 거래처 미팅 등록해줘.");
    assert_eq!(r["message"], "내일 오후 3시에 거래처 미팅을 등록했어요.");
    assert_eq!(r["item"]["at"], "2026-12-29T15:00");
    assert_eq!(t.p.list().unwrap().len(), 1);
    let changed = t.say("그거 30분 전에 알려줘.");
    assert_eq!(changed["item"]["id"], r["item"]["id"]);
    assert_eq!(changed["item"]["rev"], 2);
    assert_eq!(changed["item"]["notify_at"], "2026-12-29T14:30:00");
    assert!(changed["message"]
        .as_str()
        .unwrap()
        .contains("내일 오후 2시 30분에 알려드릴게요."));
    for text in [
        "내일 성남 날씨 확인해서 비가 오면 아침 8시에 우산 챙기라고 알려줘.",
        "오늘 일정이랑 주요 뉴스 브리핑해줘.",
    ] {
        assert!(t.p.parse(text).unwrap().is_empty());
    }
    assert_eq!(t.p.list().unwrap(), vec![changed["item"].clone()]);
    t.restart();
    t.clock.set("2026-12-29T14:29:59");
    assert!(t.p.due().unwrap().is_empty());
    t.clock.add(Delta::seconds(1));
    let alert = t.p.due().unwrap().pop().unwrap();
    assert_eq!(alert["at"], "2026-12-29T15:00");
    assert_eq!(alert["scheduled"], "2026-12-29T14:30:00");
    t.restart();
    assert_eq!(t.p.due().unwrap(), vec![alert.clone()]);
    let id = alert["id"].as_i64().unwrap();
    assert!(t.p.ack(id).unwrap());
    assert!(!t.p.ack(id).unwrap());
    t.clock.add(Delta::minutes(30));
    t.restart();
    assert!(t.p.due().unwrap().is_empty());
    assert_eq!(
        t.p.get(alert["item_id"].as_i64().unwrap()).unwrap()["done"],
        false
    );
}

#[test]
fn combined_request_and_reschedule_keep_one_event_and_one_lead() {
    let t = Fixture::new();
    let created = t.say("모모야, 내일 오후 3시 미팅을 잡고 30분 전에 알려줘");
    assert_eq!(created["item"]["lead"], 30);
    let moved = t.say("그 미팅을 오후 4시로 옮겨줘");
    assert_eq!(moved["item"]["at"], "2026-12-29T16:00");
    assert_eq!(moved["item"]["notify_at"], "2026-12-29T15:30:00");
    assert_eq!(t.p.list().unwrap().len(), 1);
    let edited =
        t.p.execute(
            "desk_edit",
            &json!({"id":created["item"]["id"],"at":"2026-12-29T17:00"}),
        )
        .unwrap();
    assert_eq!(edited["item"]["lead"], 30);
}

#[test]
fn parse_and_bind_do_not_mutate_and_approval_is_revision_bound() {
    let mut t = Fixture::new();
    assert_eq!(t.p.parse("내일 오후 3시에 회의 등록해줘").unwrap().len(), 1);
    assert!(t.p.list().unwrap().is_empty());
    let item = t.add("event", "팀 회의", "2026-12-29T15:00");
    let plan = t.p.parse("그거 삭제해줘").unwrap();
    assert_eq!(
        plan,
        vec![(
            "desk_action".into(),
            json!({"id":item["id"],"rev":1,"action":"delete"})
        )]
    );
    let (bound, description) =
        t.p.bind("desk_action", &json!({"id":item["id"],"action":"delete"}))
            .unwrap();
    assert_eq!(bound, plan[0].1);
    assert_eq!(
        description,
        "일정 · 팀 회의 · 2026-12-29 15:00 · 정각 · 반복 없음"
    );
    assert_eq!(t.p.list().unwrap(), vec![item.clone()]);
    t.p.lock().unwrap().focus.as_mut().unwrap().since = Instant::now() - Duration::from_secs(901);
    assert!(t.p.parse("그거 30분 전에 알려줘").unwrap().is_empty());
    t.list(json!({"kind":"event"}));
    assert_eq!(t.p.parse("그거 30분 전에 알려줘").unwrap().len(), 1);
    let other = t.clock.open(&t.dir.path());
    other
        .execute("desk_edit", &json!({"id":item["id"],"title":"새 이름"}))
        .unwrap();
    assert!(t.p.parse("그거 30분 전에 알려줘").unwrap().is_empty());
    assert!(t.p.execute("desk_action", &bound).is_err());
    assert!(t.p.bind("desk_action", &bound).is_err());
    assert_eq!(t.list(json!({}))[0]["title"], "새 이름");
    t.p.clear_context();
    assert!(t.p.parse("그거 삭제해줘").unwrap().is_empty());
    t.list(json!({}));
    t.restart();
    assert!(t.p.parse("그거 삭제해줘").unwrap().is_empty());
}

#[test]
fn timers_keep_fractional_seconds_and_clock_rollback_does_not_lose_alerts() {
    let mut t = Fixture::new();
    t.clock.set("2026-12-28T23:59:58.955000");
    let timer = t.say("3초 뒤에 컵라면 알려줘");
    assert_eq!(timer["item"]["exact_at"], "2026-12-29T00:00:01");
    t.restart();
    t.clock.add(Delta::microseconds(2_999_999));
    assert!(t.p.due().unwrap().is_empty());
    t.clock.add(Delta::microseconds(1));
    let alert = t.p.due().unwrap().pop().unwrap();
    assert_eq!(alert["title"], "컵라면");
    assert!(!t.p.ack(alert["item_id"].as_i64().unwrap()).unwrap());
    t.restart();
    t.clock.add(Delta::days(-3));
    assert_eq!(t.p.due().unwrap(), vec![alert.clone()]);
    t.clock.add(Delta::days(3) + Delta::minutes(20));
    assert!(t.p.ack(alert["id"].as_i64().unwrap()).unwrap());
    assert!(t.p.due().unwrap().is_empty());
    assert_eq!(t.p.get(1).unwrap()["done"], true);
    assert_eq!(
        t.say("2시간 30분 타이머")["item"]["exact_at"],
        "2026-12-29T02:50:01"
    );
}

#[test]
fn legacy_korean_grammar_accepts_47_and_declines_81_without_any_writes() {
    let t = Fixture::new();
    for name in ["거래처 미팅", "마케팅 미팅"] {
        t.add("event", name, "2026-12-29T15:00");
    }
    let before = t.p.list().unwrap();
    let fixtures: Value = serde_json::from_str(include_str!("tests/legacy_ko.json")).unwrap();
    let mut failures = Vec::new();
    for s in fixtures["decline"].as_array().unwrap() {
        let text = s.as_str().unwrap();
        let actual = t.p.parse(text).unwrap();
        if !actual.is_empty() {
            failures.push(format!("{text} unexpectedly proposed {actual:?}"));
        }
    }
    for row in fixtures["proposals"].as_array().unwrap() {
        let text = row[0].as_str().unwrap();
        let actual = t.p.parse(text).unwrap();
        let wanted = vec![(row[1].as_str().unwrap().to_owned(), row[2].clone())];
        if actual != wanted {
            failures.push(format!("{text} {actual:?}, expected {wanted:?}"));
        }
    }
    assert_eq!(fixtures["decline"].as_array().unwrap().len(), 81);
    assert_eq!(fixtures["proposals"].as_array().unwrap().len(), 47);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(before, t.p.list().unwrap());
    assert!(t.p.parse(&"안".repeat(501)).unwrap().is_empty());
    assert!(t.p.parse("").unwrap().is_empty());
}

#[test]
fn overdue_tasks_and_undated_items_are_not_personal_memory() {
    let mut t = Fixture::new();
    let task = t.say("회의 자료 준비를 할 일로 등록해 줘")["item"].take();
    let memory = t.say("자주 가는 지역은 성남이야. 기억해 줘")["item"].take();
    t.say("메모: 커피 2잔");
    t.say("민트색이 좋아. 기억해 줘");
    t.restart();
    assert_eq!(t.say("성남 관련 기억 알려 줘")["items"], json!([memory]));
    assert_eq!(t.say("메모 보여줘")["items"][0]["title"], "커피 2잔");
    assert_eq!(t.say("오늘 할 일 알려줘")["items"], json!([task]));
    let done = t.action(&task, "done").unwrap();
    assert_eq!(done["done"], true);
    assert_eq!(t.list(json!({"scope":"done"})), vec![done.clone()]);
    assert!(t.list(json!({"scope":"today"})).is_empty());
    let opened = t.action(&done, "reopen").unwrap();
    assert_eq!(t.list(json!({"scope":"today"})), vec![opened.clone()]);
    t.action(&opened, "delete").unwrap();
    assert!(t.list(json!({"kind":"task"})).is_empty());
}

#[test]
fn event_lookup_time_only_and_requested_date() {
    let mut t = Fixture::new();
    let tomorrow = t.say("내일 오후 3시에 거래처 미팅 등록해줘.")["item"].take();
    let today = t.add("event", "거래처 미팅", "2026-12-28T16:00");
    t.add("task", "거래처 미팅", "2026-12-29T13:00");
    let before = t.p.list().unwrap();
    t.restart();
    for (query, item, expected) in [
        ("내일 거래처 미팅 시간 알려줘", &tomorrow, "내일 오후 3시"),
        ("오늘 거래처 미팅이 몇 시야?", &today, "오늘 오후 4시"),
        (
            "모모야, 내일 거래처 미팅의 시각을 보여 주세요.",
            &tomorrow,
            "내일 오후 3시",
        ),
    ] {
        let result = t.say(query);
        assert_eq!(result["items"], json!([item]));
        assert!(result["message"].as_str().unwrap().contains(expected));
    }
    assert_eq!(t.say("내일 부서 회의 시간 알려줘")["count"], 0);
    assert_eq!(before, t.p.list().unwrap());
}

#[test]
fn opt_out_never_becomes_an_alarm() {
    let t = Fixture::new();
    for (i, phrase) in ["알림 없이", "알림은 빼고", "알람 설정 없이", "알림 안 오게"]
        .iter()
        .enumerate()
    {
        let r = t.say(&format!("내일 오후 3시 부서{i} 회의 {phrase} 등록해줘"));
        assert_eq!(r["item"]["title"], format!("부서{i} 회의"));
        assert_eq!(r["item"]["kind"], "event");
        assert_eq!(r["item"]["lead"], -1);
        assert_eq!(r["item"]["notify_at"], "");
    }
    t.clock.set("2026-12-29T15:05");
    assert!(t.p.due().unwrap().is_empty());
}

#[test]
fn briefing_snapshot_computed_at_alert_and_private_content_excluded() {
    let t = Fixture::new();
    let recurring = t.say("매일 아침 8시에 브리핑 해줘")["item"].take();
    t.add("event", "팀 회의", "2026-12-29T15:00");
    t.add("task", "밀린 세금", "2026-12-27");
    t.add("task", "기한 없음", "");
    t.add("task", "다음 업무", "2026-12-30");
    t.add("note", "사적 메모", "");
    t.add("memory", "차 취향", "");
    let completed = t.add("task", "마친 업무", "2026-12-29");
    t.action(&completed, "done").unwrap();
    t.clock.set("2026-12-29T08:00");
    let alert = t.p.due().unwrap().pop().unwrap();
    assert_eq!(alert["kind"], "briefing");
    let brief = t.say("오늘 일정 브리핑해줘");
    assert_eq!(brief["count"], 3);
    assert_eq!(brief["message"], alert["message"]);
    assert!(brief["message"]
        .as_str()
        .unwrap()
        .contains("일정 1건, 할 일 2건"));
    assert_eq!(brief["items"][0]["title"], "팀 회의");
    assert!(!brief.to_string().contains("사적 메모") && !brief.to_string().contains("차 취향"));
    assert_eq!(t.list(json!({"scope":"overdue"}))[0]["title"], "밀린 세금");
    assert_eq!(t.say("내일 브리핑 해줘")["items"][0]["title"], "다음 업무");
    t.p.ack(alert["id"].as_i64().unwrap()).unwrap();
    let item = t.p.get(recurring["id"].as_i64().unwrap()).unwrap();
    assert_eq!(item["done"], false);
    assert_eq!(item["notify_at"], "2026-12-30T08:00:00");
}

#[test]
fn utc_korean_date_boundary_independent_of_host_tz() {
    let t = Fixture::new();
    let local = calendar::from_utc(stamp("2026-12-31T15:05:00"));
    assert_eq!(local, stamp("2027-01-01T00:05:00"));
    t.clock.set(&calendar::instant(local));
    let item = t.say("내일 오전 세 시에 세차 일정 등록해 줘.");
    assert_eq!(item["item"]["at"], "2027-01-02T03:00");
    t.clock.set(&calendar::instant(calendar::from_utc(stamp(
        "2027-01-01T17:59:59",
    ))));
    assert_eq!(t.list(json!({"scope":"today"}))[0], item["item"]);
    assert!(t.p.due().unwrap().is_empty());
    t.clock.add(Delta::seconds(1));
    assert_eq!(t.p.due().unwrap()[0]["at"], item["item"]["at"]);
}

#[test]
fn twelve_thousand_occurrences_against_daily_calendar_enumeration() {
    use chrono::Datelike;
    let mut seed = 14u64;
    let mut sample = |m: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((seed >> 18) % m) as i64
    };
    for i in 0..500 {
        let mut first =
            stamp("2000-01-01T00:00") + Delta::days(sample(10000)) + Delta::seconds(sample(86400));
        let mode = ["none", "daily", "weekly", "monthly", "weekdays"][i % 5];
        while mode == "weekdays" && first.weekday().num_days_from_monday() > 4 {
            first += Delta::days(1);
        }
        let valid = (0..1250i64)
            .filter_map(|day| {
                let at = first + Delta::days(day);
                let hit = match mode {
                    "none" => day == 0,
                    "daily" => true,
                    "weekly" => day % 7 == 0,
                    "weekdays" => at.weekday().num_days_from_monday() < 5,
                    "monthly" => {
                        at.day() == first.day()
                            || (at.day() < first.day() && (at + Delta::days(1)).day() == 1)
                    }
                    _ => unreachable!(),
                };
                hit.then_some(at)
            })
            .collect::<Vec<_>>();
        for _ in 0..12 {
            let edge = first
                + Delta::days(sample(1250) - 50)
                + Delta::seconds(sample(86400))
                + Delta::microseconds(sample(10000));
            assert_eq!(
                calendar::occurrence(first, mode, edge, true),
                valid.iter().copied().find(|value| *value >= edge)
            );
            assert_eq!(
                calendar::occurrence(first, mode, edge, false),
                valid.iter().rev().copied().find(|value| *value <= edge)
            );
        }
    }
}

#[test]
fn day_query_and_upcoming_are_distinct() {
    let t = Fixture::new();
    let daily =
        t.p.execute(
            "desk_add",
            &json!({"kind":"event","title":"일과","at":"2026-12-28T15:00","repeat":"daily"}),
        )
        .unwrap();
    assert_eq!(t.list(json!({"scope":"today"}))[0], daily["item"]);
    t.clock.set("2026-12-28T15:00:00");
    let id = t.p.due().unwrap()[0]["id"].as_i64().unwrap();
    assert!(t.p.ack(id).unwrap());
    t.clock.add(Delta::seconds(10));
    assert_eq!(
        t.list(json!({"scope":"today"}))[0]["at"],
        "2026-12-28T15:00"
    );
    assert_eq!(
        t.list(json!({"scope":"upcoming"}))[0]["at"],
        "2026-12-29T15:00"
    );
    assert_eq!(
        t.list(json!({"day":"2029-11-21"}))[0]["at"],
        "2029-11-21T15:00"
    );
    assert!(t.list(json!({"day":"2026-12-27"})).is_empty());
    t.clock.add(Delta::days(1));
    let next = t.p.due().unwrap();
    assert!(!t.p.ack(id).unwrap());
    assert_eq!(t.p.due().unwrap(), next);
}

#[test]
fn weekday_midnight_and_long_weekend() {
    let t = Fixture::new();
    let row =
        t.p.execute(
            "desk_add",
            &json!({"kind":"event","title":"금요일","at":"2027-01-01T00:15",
                                             "repeat":"weekdays","lead":30}),
        )
        .unwrap();
    assert_eq!(row["item"]["notify_at"], "2026-12-31T23:45:00");
    t.clock.set("2027-01-02T20:00");
    assert!(t.list(json!({"scope":"today"})).is_empty());
    assert!(t.list(json!({"scope":"tomorrow"})).is_empty());
    assert_eq!(t.p.due().unwrap()[0]["at"], "2027-01-01T00:15");
    assert_eq!(t.p.get(1).unwrap()["notify_at"], "2027-01-03T23:45:00");
    t.clock.set("2027-01-03T23:45");
    assert_eq!(t.p.due().unwrap()[0]["at"], "2027-01-04T00:15");
}

#[test]
fn missed_weekly_occurrences_collapse_and_old_ack_does_not_cancel_new_alert() {
    let mut t = Fixture::new();
    t.p.execute(
        "desk_add",
        &json!({"kind":"event","title":"수업","at":"2026-12-29T15:00","repeat":"weekly","lead":10}),
    )
    .unwrap();
    t.clock.set("2026-12-29T14:50");
    let old = t.p.due().unwrap()[0]["id"].as_i64().unwrap();
    t.restart();
    t.clock.set("2030-03-26T14:50");
    let new = t.p.due().unwrap();
    assert_eq!(new.len(), 1);
    assert_eq!(new[0]["at"], "2030-03-26T15:00");
    assert!(!t.p.ack(old).unwrap());
    assert_eq!(t.p.due().unwrap(), new);
    assert_eq!(t.p.get(1).unwrap()["notify_at"], "2030-04-02T14:50:00");
}

#[test]
fn month_end_keeps_original_anchor_through_a_leap_year() {
    let t = Fixture::new();
    t.p.execute(
        "desk_add",
        &json!({"kind":"event","title":"월말","at":"2027-01-31T09:00","repeat":"monthly"}),
    )
    .unwrap();
    t.clock.set("2027-02-01T10:00");
    assert_eq!(t.p.get(1).unwrap()["at"], "2027-02-28T09:00");
    let edited =
        t.p.execute(
            "desk_edit",
            &json!({"id":1,"at":"2027-02-28T10:00","title":"월말 점검"}),
        )
        .unwrap();
    assert_eq!(edited["item"]["starts_at"], "2027-01-31T10:00");
    for (at, following) in [
        ("2027-02-28T10:00", "2027-03-31T10:00:00"),
        ("2028-02-29T10:00", "2028-03-31T10:00:00"),
    ] {
        t.clock.set(at);
        assert_eq!(t.p.due().unwrap()[0]["at"], at);
        assert_eq!(t.p.get(1).unwrap()["notify_at"], following);
    }
}

#[test]
fn completed_alarm_can_reopen_only_after_editing_expired_time() {
    let t = Fixture::new();
    t.add("alarm", "눈 뜨기", "2026-12-29T07:00");
    t.clock.set("2026-12-29T07:01");
    assert!(t
        .p
        .ack(t.p.due().unwrap()[0]["id"].as_i64().unwrap())
        .unwrap());
    let done = t.p.get(1).unwrap();
    assert_eq!(done["done"], true);
    assert!(t.action(&done, "reopen").is_err());
    let after =
        t.p.execute("desk_edit", &json!({"id":1,"at":"2026-12-30T07:00"}))
            .unwrap();
    assert_eq!(after["item"]["notify_at"], "");
    assert_eq!(
        t.action(&after["item"], "reopen").unwrap()["notify_at"],
        "2026-12-30T07:00:00"
    );
}

#[test]
fn duplicate_edit_rolls_back_alert_and_deletion_cascades() {
    let t = Fixture::new();
    t.add("alarm", "첫째", "2026-12-29T07:00");
    t.add("alarm", "둘째", "2026-12-30T07:00");
    t.clock.set("2026-12-29T07:01");
    let before = t.p.due().unwrap();
    let old = t.p.get(1).unwrap();
    assert_eq!(old["notify_at"], "");
    assert!(t
        .p
        .execute(
            "desk_edit",
            &json!({"id":1,"title":"둘째","at":"2026-12-30T07:00"})
        )
        .is_err());
    assert_eq!(before, t.p.due().unwrap());
    assert_eq!(t.p.get(1).unwrap(), old);
    let updated =
        t.p.execute("desk_edit", &json!({"id":1,"title":"이름 변경"}))
            .unwrap();
    let pending = t.p.due().unwrap();
    assert_eq!(pending[0]["id"], before[0]["id"]);
    assert_eq!(pending[0]["title"], "이름 변경");
    t.action(&updated["item"], "delete").unwrap();
    assert!(t.p.due().unwrap().is_empty());
    assert!(t.p.integrity_check().unwrap());
}

#[test]
fn rescheduling_invalidates_reminder_id_and_rollback_clock_does_not_revive_it() {
    let t = Fixture::new();
    t.add("event", "회의", "2026-12-29T15:00");
    t.clock.set("2026-12-29T15:00");
    let old = t.p.due().unwrap()[0]["id"].as_i64().unwrap();
    t.p.execute("desk_edit", &json!({"id":1,"at":"2026-12-29T15:30"}))
        .unwrap();
    assert!(!t.p.ack(old).unwrap());
    assert!(t.p.due().unwrap().is_empty());
    t.clock.add(Delta::minutes(30));
    assert!(t
        .p
        .ack(t.p.due().unwrap()[0]["id"].as_i64().unwrap())
        .unwrap());
    t.clock.add(Delta::hours(-1));
    assert!(t.p.due().unwrap().is_empty());
    t.clock.add(Delta::hours(1));
    assert!(t.p.due().unwrap().is_empty());
}

#[test]
fn duplicate_and_unsafe_payloads_are_rejected_without_leaking_input() {
    let t = Fixture::new();
    t.add("note", "ＡＢＣ  커피", "");
    for bad in [
        json!({"kind":"note","title":"abc 커피"}),
        json!({"kind":"event","title":"날짜 누락"}),
        json!({"kind":"note","title":"날짜","at":"2026-12-30"}),
        json!({"kind":"alarm","title":"시각 없음","at":"2026-12-30"}),
        json!({"kind":"event","title":"과거","at":"2026-12-28T11:37","lead":3}),
        json!({"kind":"event","title":"주말","at":"2027-01-02","repeat":"weekdays"}),
        json!({"kind":"event","title":"종일","at":"2026-12-30","lead":0}),
        json!({"kind":"event","title":"날짜","at":"2026-02-30"}),
        json!({"kind":"event","title":"형식","at":"2027-01-01 12:30"}),
        json!({"kind":"event","title":"형식","at":"2027-01-01T12:30Z"}),
        json!({"kind":"event","title":"중첩","at":"2026-12-30T15:00","repeat":"daily","lead":1440}),
        json!({"kind":"timer","title":"반복","at":"2026-12-30T15:00","repeat":"daily"}),
        json!({"kind":"note","title":"비밀번호: 입력금지"}),
        json!({"kind":"note","title":"인증 키=입력금지"}),
        json!({"kind":"note","title":"줄\u{202e}반전"}),
        json!({"kind":"note","title":"한".repeat(241)}),
        json!({"kind":"note","title":null}),
        json!({"kind":"note","title":"   "}),
        json!({"kind":"note","title":"X","lead":true}),
        json!({"kind":["event"],"title":"X"}),
        json!([]),
    ] {
        let e = t.p.execute("desk_add", &bad).unwrap_err();
        assert!(!e.contains("입력금지") && !e.contains("sqlite"));
    }
    for (name, args) in [
        ("desk_edit", json!({"id":true,"title":"수정"})),
        ("desk_edit", json!({"id":1,"kind":"memory"})),
        ("desk_action", json!({"id":1,"action":"restart"})),
        ("desk_action", json!({"id":1,"action":"delete","rev":false})),
        (
            "desk_action",
            json!({"id":1,"action":"delete","confirmed":false}),
        ),
        ("desk_list", json!({"query":null})),
        ("desk_list", json!({"scope":"day"})),
        ("desk_list", json!({"day":"2026-12-01","scope":"open"})),
        ("briefing", json!({"scope":"all"})),
        ("timer", json!({"seconds":0})),
        ("timer", json!({"seconds":true})),
        ("timer", json!({"seconds":604801})),
        ("timer", json!({"seconds":1,"title":false})),
        ("timer", json!({"seconds":3.0})),
        ("shell", json!({})),
    ] {
        assert!(t.p.execute(name, &args).is_err(), "{name} {args}");
    }
    assert_eq!(t.p.list().unwrap().len(), 1);
    assert!(t.p.integrity_check().unwrap());
}

#[test]
fn unicode_storage_key_and_literal_search() {
    let t = Fixture::new();
    let item = t.add("note", "  모모\r\nStraße  ", "");
    assert_eq!(item["title"], "모모\nStraße");
    assert_eq!(t.list(json!({"query":"모모 STRASSE"})), vec![item]);
    assert!(t
        .p
        .execute(
            "desk_add",
            &json!({"kind":"note","title":"모모   ＳＴＲＡＳＳＥ"})
        )
        .is_err());
    let literal = "'; DROP TABLE items; -- %_";
    t.add("note", literal, "");
    assert_eq!(t.list(json!({"query":"%_"})).len(), 1);
    assert_eq!(t.list(json!({"query":literal}))[0]["title"], literal);
}

#[test]
fn model_view_bounded_and_tools_have_closed_object_schemas() {
    let t = Fixture::new();
    for i in 0..25 {
        t.add("note", &format!("기록 {i}"), "");
    }
    let result = t.p.execute("desk_list", &json!({"kind":"note"})).unwrap();
    assert_eq!(result["count"], 25);
    assert_eq!(result["items"].as_array().unwrap().len(), 20);
    assert_eq!(result["truncated"], true);
    assert_eq!(t.p.list().unwrap().len(), 25);
    assert!(t.p.parse("그거 삭제해줘").unwrap().is_empty());
    let schema = tools();
    assert_eq!(schema.as_array().unwrap().len(), 6);
    for (command, spec) in [
        "desk_list",
        "desk_add",
        "desk_edit",
        "desk_action",
        "briefing",
        "timer",
    ]
    .iter()
    .zip(schema.as_array().unwrap())
    {
        assert_eq!(spec["type"], "function");
        assert_eq!(spec["name"], *command);
        assert_eq!(spec["parameters"]["additionalProperties"], false);
    }
}

#[test]
fn real_database_capacity() {
    let t = Fixture::new();
    t.p.lock()
        .unwrap()
        .access(true, |db| {
            let mut stmt = db
                .prepare(
                    "INSERT INTO items(kind,title,title_key,at,exact_at,lead,repeat,next_notice)
            VALUES('note',?1,?1,'','',-1,'none','')",
                )
                .safe()?;
            for i in 0..MAX_ITEMS {
                stmt.execute([format!("수첩 {i}")]).safe()?;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(t.p.list().unwrap().len(), 5000);
    assert!(t
        .p
        .execute("desk_add", &json!({"kind":"note","title":"초과"}))
        .is_err());
    assert_eq!(
        t.list(json!({"query":"수첩 4999"}))[0]["title"],
        "수첩 4999"
    );
    assert!(t.p.integrity_check().unwrap());
}

#[test]
fn backup_reads_uncheckpointed_wal_excludes_later_changes() {
    let t = Fixture::new();
    let memory = t.add("memory", "원본 기억", "");
    t.add("event", "회의", "2026-12-29T15:00");
    t.clock.set("2026-12-29T15:00");
    let alert = t.p.due().unwrap();
    let output = t.dir.0.join("backup.sqlite3");
    assert!(
        t.dir
            .0
            .join("notebook.sqlite3-wal")
            .metadata()
            .unwrap()
            .len()
            > 32
    );
    assert_eq!(t.p.backup(&output).unwrap(), output);
    assert!(t.p.backup(&output).is_err());
    assert!(t.p.ack(alert[0]["id"].as_i64().unwrap()).unwrap());
    t.action(&memory, "delete").unwrap();
    let restored = t.clock.open(&output);
    assert!(restored.integrity_check().unwrap());
    assert_eq!(restored.get(1).unwrap(), memory);
    assert_eq!(restored.due().unwrap(), alert);
    assert!(t.p.due().unwrap().is_empty());
    #[cfg(unix)]
    for path in [t.dir.path(), output] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
}

#[test]
fn refuse_damaged_unrelated_and_newer_databases_without_modifying() {
    let d = Sandbox::new();
    let damaged = d.path();
    let foreign = d.0.join("foreign.sqlite3");
    let newer = d.0.join("newer.sqlite3");
    fs::write(&damaged, b"damaged fixture").unwrap();
    Connection::open(&foreign)
        .unwrap()
        .execute_batch("CREATE TABLE entries(id INTEGER)")
        .unwrap();
    Connection::open(&newer)
        .unwrap()
        .execute_batch("PRAGMA application_id=0x44504c4e; PRAGMA user_version=2")
        .unwrap();
    for path in [damaged, foreign, newer] {
        let before = fs::read(&path).unwrap();
        let e = Planner::open(&path).err().unwrap();
        assert!(!e.contains("deskpet-planner-test"));
        assert_eq!(before, fs::read(&path).unwrap());
    }
    #[cfg(unix)]
    {
        let link = d.0.join("link");
        std::os::unix::fs::symlink(d.path(), &link).unwrap();
        assert!(Planner::open(&link).is_err());
    }
}

#[test]
fn database_close_is_idempotent_and_future_calls_fail() {
    let t = Fixture::new();
    t.p.close();
    t.p.close();
    assert!(t.p.list().is_err() && t.p.due().is_err());
    assert!(t.p.backup(&t.dir.0.join("closed.sqlite3")).is_err());
}

#[test]
fn multiple_connections_twelve_concurrent_writers_and_exactly_one_ack() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<Planner>();
    let t = Fixture::new();
    let other = t.clock.open(&t.dir.path());
    let barrier = Barrier::new(12);
    let ids = thread::scope(|scope| {
        (0..12)
            .map(|i| {
                let p = if i % 2 == 0 { &t.p } else { &other };
                let bar = &barrier;
                scope.spawn(move || {
                    bar.wait();
                    p.execute(
                        "desk_add",
                        &json!({"kind":"alarm","title":"한 번만","at":"2026-12-29T09:00"}),
                    )
                    .is_ok()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|j| j.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(ids.into_iter().filter(|x| *x).count(), 1);
    t.clock.set("2026-12-29T09:00");
    let records = thread::scope(|scope| {
        (0..12)
            .map(|i| {
                let p = if i % 2 == 0 { &t.p } else { &other };
                let bar = &barrier;
                scope.spawn(move || {
                    bar.wait();
                    let a = p.due().unwrap();
                    bar.wait();
                    let success = p.ack(a[0]["id"].as_i64().unwrap()).unwrap();
                    (a, success)
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|j| j.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(records
        .iter()
        .all(|(a, _)| a.len() == 1 && a == &records[0].0));
    assert_eq!(records.iter().filter(|(_, success)| *success).count(), 1);
    assert!(t.p.due().unwrap().is_empty() && t.p.integrity_check().unwrap());
}

#[test]
fn abrupt_termination_preserves_only_committed_items_and_alerts() {
    const CHILD: &str = "DESKPET_PLANNER_FIXTURE_CUT";
    if let Some(path) = std::env::var_os(CHILD) {
        let path = PathBuf::from(path);
        assert_eq!(
            path.parent().unwrap().parent(),
            Some(std::env::temp_dir().as_path())
        );
        assert!(path
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("deskpet-planner-test-"));
        assert!(!path.exists());
        let clock = Clock::new("2026-12-28T08:00");
        let planner = clock.open(&path);
        planner
            .execute("desk_add", &json!({"kind":"memory","title":"보존"}))
            .unwrap();
        planner
            .execute("timer", &json!({"seconds":30,"title":"재개"}))
            .unwrap();
        clock.add(Delta::seconds(60));
        assert_eq!(planner.due().unwrap().len(), 1);
        let locked = planner.lock().unwrap();
        let db = locked.db.as_ref().unwrap();
        db.execute_batch("BEGIN IMMEDIATE; DELETE FROM items;")
            .unwrap();
        assert!(!db.is_autocommit());
        std::process::exit(17);
    }
    let dir = Sandbox::new();
    let mut child = Command::new(std::env::current_exe().unwrap());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        child.creation_flags(0x08000000);
    }
    let result = child
        .args([
            "--exact",
            "tests::abrupt_termination_preserves_only_committed_items_and_alerts",
        ])
        .env(CHILD, dir.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(17),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let planner = Clock::new("2026-12-28T08:02").open(&dir.path());
    assert!(planner.integrity_check().unwrap());
    assert_eq!(planner.list().unwrap().len(), 2);
    assert_eq!(planner.get(1).unwrap()["title"], "보존");
    assert_eq!(planner.due().unwrap()[0]["title"], "재개");
}

#[test]
fn legacy_dump_accepts_alerts_and_preserves_autoincrement() {
    let dir = Sandbox::new();
    Connection::open(dir.path())
        .unwrap()
        .execute_batch(include_str!("tests/v1.sql"))
        .unwrap();
    let p = Clock::new("2026-12-28T10:31").open(&dir.path());
    assert_eq!(p.list().unwrap().len(), 3);
    assert_eq!(p.get(1).unwrap()["notify_at"], "2026-12-29T14:30:00");
    let pending = p.due().unwrap();
    assert_eq!(pending[0]["item_id"], 3);
    assert_eq!(pending[0]["id"], 1_000_000_001);
    assert!(p.ack(1_000_000_001).unwrap());
    assert_eq!(p.get(3).unwrap()["done"], true);
    assert!(p
        .execute("desk_add", &json!({"kind":"memory","title":"abc 커피"}))
        .is_err());
    let new = p
        .execute("desk_add", &json!({"kind":"note","title":"호환 확인"}))
        .unwrap();
    assert_eq!(new["item"]["id"], 4);
    assert!(p.integrity_check().unwrap());
}

mod batches;
mod commands;
mod languages;
