use super::*;

#[test]
fn japanese_short_notebook_read_uses_the_stored_number() {
    let t = Fixture::new();
    t.p.set_language("ja");
    t.add("task", "牛乳", "");
    t.add("note", "充電器", "");
    t.p.clear_context();
    for phrase in [
        "手帳2番を見せて",
        "手帳の2番を読んで",
        "手帳の2番のメモを表示して",
        "手帳#2を教えて",
        "2番の項目を見せて",
    ] {
        let reply = t.say(phrase);
        assert_eq!(reply["items"][0]["id"], 2, "{phrase}");
        assert_eq!(reply["items"][0]["title"], "充電器", "{phrase}");
        assert_eq!(reply["items"][0]["rev"], 1, "{phrase}");
    }
    for phrase in [
        "手帳0番を見せて",
        "手帳02番を見せて",
        "手帳2番のタスクを見せて",
        "手帳2番を削除して",
    ] {
        assert!(t.p.parse(phrase).unwrap().is_empty(), "{phrase}");
    }
}

#[test]
fn quoted_title_is_matched_exactly_within_one_category() {
    for (lang, title, complete, reopen, wrong_kind) in [
        (
            "ko",
            "우유 사기",
            "“우유 사기” 할 일 완료해줘",
            "할 일 ‘우유 사기’ 다시 열어줘",
            "일정 “우유 사기” 삭제해줘",
        ),
        (
            "en",
            "Buy Milk",
            "Complete task \"buy milk\"",
            "Reopen task “Buy Milk”",
            "Delete event “Buy Milk”",
        ),
        (
            "ja",
            "牛乳を買う",
            "「牛乳を買う」のタスクを完了して",
            "タスク「牛乳を買う」を再開して",
            "予定「牛乳を買う」を削除して",
        ),
        (
            "zh",
            "买牛奶",
            "完成任务“买牛奶”",
            "重新打开任务“买牛奶”",
            "删除日程“买牛奶”",
        ),
    ] {
        let t = Fixture::new();
        t.p.set_language(lang);
        t.add("task", title, "2026-12-29");
        t.add("task", &format!("{title} 2"), "");
        t.add("note", title, "");
        t.p.clear_context();
        assert_eq!(t.say(complete)["item"]["id"], 1, "{complete}");
        assert!(t.p.parse(wrong_kind).unwrap().is_empty());
        assert_eq!(t.say(reopen)["item"]["id"], 1, "{reopen}");
        t.add("task", title, "2026-12-30");
        assert!(t.p.parse(complete).unwrap().is_empty());
        for id in 1..=4 {
            assert_eq!(t.p.get(id).unwrap()["done"], false);
        }
    }
}

#[test]
fn date_movement_respects_all_day_schedules_and_clock_only_inputs() {
    for (lang, move_day, move_clock) in [
        (
            "ko",
            "수첩에서 1번 항목을 모레로 옮겨줘",
            "수첩 1번 알람을 오후 1시로 바꿔줘",
        ),
        (
            "en",
            "Move alarm 1 to the day after tomorrow",
            "Move alarm #1 to 1 PM",
        ),
        (
            "ja",
            "アラーム1番を明後日に変更して",
            "1番のアラームを午後1時に変更して",
        ),
        ("zh", "把闹钟1改到后天", "把闹钟1改到下午一点"),
    ] {
        let t = Fixture::new();
        t.p.set_language(lang);
        t.add("alarm", "test", "2026-12-29T09:00");
        assert_eq!(t.say(move_day)["item"]["at"], "2026-12-30T09:00");
        assert_eq!(t.say(move_clock)["item"]["at"], "2026-12-30T13:00");
    }
}

#[test]
fn title_search_calendar_and_briefing_names_do_not_include_settings_or_open_commands() {
    for (lang, day, lookup, briefing, word, manual) in [
        (
            "ko",
            "모레 일정 알려줘",
            "우유 메모 찾아줘",
            "브리핑 목록 보여줘",
            "우유",
            "수첩 1번 편집 창 열어줘",
        ),
        (
            "en",
            "Show events for the day after tomorrow",
            "Find notes about milk",
            "List scheduled briefings",
            "milk",
            "Open editor for item 1",
        ),
        (
            "ja",
            "明後日の予定を見せて",
            "牛乳を含むメモを探して",
            "ブリーフィング一覧を見せて",
            "牛乳",
            "1番の編集画面を開いて",
        ),
        (
            "zh",
            "查看后天的日程",
            "查找包含牛奶的笔记",
            "显示定时简报列表",
            "牛奶",
            "打开第1项的编辑器",
        ),
    ] {
        let t = Fixture::new();
        t.p.set_language(lang);
        t.add("event", "test", "2026-12-30T13:00");
        t.add("briefing", "test", "2026-12-30T13:00");
        t.add("note", &format!("One {word}"), "");
        t.add("memory", word, "");
        for (q, id) in [(day, 1), (lookup, 3), (briefing, 2)] {
            let receipt = t.say(q);
            assert_eq!(receipt["count"], 1, "{q}");
            assert_eq!(receipt["items"][0]["id"], id, "{q}");
        }
        assert!(t.p.parse(manual).unwrap().is_empty());
    }
}

#[test]
fn exact_lookup_is_distinct_from_list_position_and_rejects_other_filters() {
    let t = Fixture::new();
    for n in 1..=23 {
        t.add("note", &format!("메모 {n}"), "");
    }
    let list = t.say("메모 목록 보여줘");
    assert_eq!(list["items"][0]["id"], 23);
    assert!(list["message"].as_str().unwrap().contains("#23"));
    assert!(!list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["id"] == 1));
    let one = t.say("수첩 1번 보여줘");
    assert_eq!(one["items"][0]["title"], "메모 1");
    assert_eq!(one["count"], 1);
    assert!(one["message"].as_str().unwrap().contains("#1"));
    assert_eq!(t.say("그거 제목을 기획서로 바꿔줘")["item"]["id"], 1);
    assert_eq!(t.p.get(23).unwrap()["title"], "메모 23");
    for selector in [
        json!({"id":-1}),
        json!({"id":0}),
        json!({"id":true}),
        json!({"id":"2"}),
        json!({"id":MAX_ID+1}),
        json!({"id":1,"query":""}),
        json!({"id":3,"kind":"note"}),
        json!({"id":1,"scope":"all"}),
        json!({"id":1,"day":"2026-12-29"}),
        json!({"id":2,"rev":1}),
    ] {
        assert!(t.p.execute("desk_list", &selector).is_err(), "{selector}");
    }
    assert_eq!(t.say("수첩 233번 보여줘")["count"], 0);
    assert!(t.p.parse("그거 삭제해줘").unwrap().is_empty());
    assert_eq!(t.p.list().unwrap().len(), 23);
}

#[test]
fn numbered_task_lifecycle_in_each_language() {
    let cases = [
        (
            "ko",
            [
                "할 일 1번 보여줘",
                "수첩 1번 제목을 장보기로 바꿔줘",
                "할 일 1번 완료해줘",
                "1번 할 일 다시 열어줘",
                "수첩 1번 삭제해줘",
            ],
        ),
        (
            "en",
            [
                "Show task #1",
                "Rename item #1 to 장보기",
                "Complete task #1",
                "Reopen item 1",
                "Delete #1",
            ],
        ),
        (
            "ja",
            [
                "1番のタスクを見せて",
                "1番の項目のタイトルを장보기に変更して",
                "タスク1番を完了して",
                "1番のタスクを再開して",
                "項目1番を削除して",
            ],
        ),
        (
            "zh-CN",
            [
                "查看任务1",
                "把第1项的标题改为장보기",
                "完成任务1",
                "重新打开第1项",
                "删除任务1",
            ],
        ),
    ];
    for (language, requests) in cases {
        let mut t = Fixture::new();
        t.p.set_language(language);
        t.add("task", "우유 사기", "");
        t.add("note", "우유 사기", "");
        t.p.clear_context();
        assert_eq!(t.say(requests[0])["items"][0]["id"], 1, "{}", requests[0]);
        let title = t.say(requests[1]);
        assert_eq!(title["item"]["title"], "장보기", "{}", requests[1]);
        for (request, action, rev) in [
            (requests[2], "done", 2),
            (requests[3], "reopen", 3),
            (requests[4], "delete", 4),
        ] {
            t.restart();
            t.p.set_language(language);
            let steps = t.p.parse(request).unwrap();
            assert_eq!(
                steps,
                vec![(
                    "desk_action".into(),
                    json!({"id":1,"rev":rev,"action":action})
                )],
                "{request}"
            );
            let (args, details) = t.p.bind(&steps[0].0, &steps[0].1).unwrap();
            assert!(details.contains("장보기"));
            assert_eq!(t.p.get(1).unwrap()["rev"], rev);
            assert_eq!(
                t.p.execute("desk_action", &args).unwrap()["operation"],
                action
            );
        }
        t.restart();
        assert!(t.p.get(1).is_err());
        assert_eq!(t.p.get(2).unwrap()["title"], "우유 사기");
    }
}

#[test]
fn numbered_time_lead_and_recurrence_edits_in_each_language() {
    let cases = [
        (
            "ko",
            [
                "수첩 1번 매주 반복해줘",
                "일정 1번 20분 전에 알려줘",
                "수첩 1번 오후 4시로 옮겨줘",
                "수첩 1번 알림 꺼줘",
                "일정 1번 정각에 알려줘",
                "수첩 1번 반복 해제해줘",
                "일정 1번 종일로 바꿔줘",
            ],
        ),
        (
            "en",
            [
                "Repeat item #1 weekly",
                "Remind me 20 minutes before event #1",
                "Move item #1 to 4 pm",
                "Turn off reminders for item #1",
                "Remind me at the start of event #1",
                "Stop repeating item #1",
                "Make event #1 all-day",
            ],
        ),
        (
            "ja",
            [
                "1番の予定を毎週繰り返して",
                "予定1番の20分前に通知して",
                "予定1番を午後4時に変更して",
                "予定1番の通知をオフにして",
                "予定1番の開始時刻に通知して",
                "予定1番の繰り返しを解除して",
                "予定1番を終日にして",
            ],
        ),
        (
            "zh",
            [
                "把日程1设为每周重复",
                "日程1提前20分钟提醒我",
                "把日程1改到下午四点",
                "关闭日程1的提醒",
                "日程1开始时提醒我",
                "取消日程1的重复",
                "把日程1改为全天",
            ],
        ),
    ];
    for (language, requests) in cases {
        let t = Fixture::new();
        t.p.set_language(language);
        t.add("event", "세미나", "2026-12-29T12:15");
        t.p.clear_context();
        assert_eq!(t.say(requests[0])["item"]["repeat"], "weekly");
        assert_eq!(t.say(requests[1])["item"]["lead"], 20);
        assert_eq!(
            t.say(requests[2])["item"]["notify_at"],
            "2026-12-29T15:40:00"
        );
        assert_eq!(t.say(requests[3])["item"]["notify_at"], "");
        assert_eq!(
            t.say(requests[4])["item"]["notify_at"],
            "2026-12-29T16:00:00"
        );
        assert_eq!(t.say(requests[5])["item"]["repeat"], "none");
        let all_day = t.say(requests[6]);
        assert_eq!(all_day["item"]["at"], "2026-12-29");
        assert_eq!(all_day["item"]["lead"], -1);
        assert_eq!(all_day["item"]["rev"], 8);
    }
}

#[test]
fn filtered_search_selects_only_an_unambiguous_result_and_day_lookup_is_local() {
    for (language, query, date, rename, done) in [
        (
            "ko",
            "우유 메모 찾아줘",
            "2027-01-15 일정 알려줘",
            "그 메모 제목을 주스로 바꿔줘",
            "그거 완료해줘",
        ),
        (
            "en",
            "Find notes about 우유",
            "Show events on 2027-01-15",
            "Rename that note to 주스",
            "Mark it as done",
        ),
        (
            "ja",
            "우유を含むメモを探して",
            "2027年1月15日の予定を見せて",
            "そのメモのタイトルを주스に変更して",
            "それを完了して",
        ),
        (
            "zh",
            "查找包含우유的笔记",
            "查看2027年1月15日的日程",
            "把这条笔记的标题改为주스",
            "把它标记为已完成",
        ),
    ] {
        let t = Fixture::new();
        t.p.set_language(language);
        t.add("note", "우유 사기", "");
        t.add("memory", "우유 사기", "");
        t.add("event", "행사", "2027-01-15T10:00");
        t.add("event", "다음 행사", "2027-01-16T10:00");
        assert_eq!(t.say(date)["items"][0]["id"], 3);
        assert_eq!(t.say(query)["count"], 1);
        assert_eq!(t.say(rename)["item"]["title"], "주스");
        t.add("note", "우유 1", "");
        t.add("note", "우유 2", "");
        assert_eq!(t.say(query)["count"], 2);
        assert!(t.p.parse(done).unwrap().is_empty(), "{done}");
        assert_eq!(t.p.get(2).unwrap()["title"], "우유 사기");
    }
}

#[test]
fn explicit_id_keeps_its_revision_if_another_device_changes_the_target() {
    let t = Fixture::new();
    t.add("note", "기존", "");
    t.add("task", "다른 항목", "");
    let mut steps = t.p.parse("수첩 1번 제목을 변경본으로 바꿔줘").unwrap();
    let (op, args) = steps.pop().unwrap();
    assert_eq!(args, json!({"id":1,"rev":1,"title":"변경본"}));
    let (bound, _) = t.p.bind(&op, &args).unwrap();
    let another = t.clock.open(&t.dir.path());
    another
        .execute("desk_edit", &json!({"id":1,"title":"다른 수정"}))
        .unwrap();
    assert!(t.p.bind(&op, &args).is_err());
    assert!(t.p.execute(&op, &bound).is_err());
    assert_eq!(t.p.get(1).unwrap()["title"], "다른 수정");
    assert_eq!(t.p.get(2).unwrap()["rev"], 1);
}

#[test]
fn commands_decline_mismatched_ambiguous_multiple_or_conditional_targets() {
    let t = Fixture::new();
    t.add("event", "모임", "2026-12-29T12:00");
    t.add("task", "출력", "");
    t.add("note", "수첩 1번", "");
    let before = t.p.list().unwrap();
    let cases: &[(&str, &[&str])] = &[
        (
            "ko",
            &[
                "메모 1번 삭제해줘",
                "수첩 01번 삭제해줘",
                "수첩 0번 완료해줘",
                "수첩 42번 삭제해줘",
                "수첩 1번과 2번 삭제해줘",
                "수첩 1번 삭제하지 마",
                "모모야 수첩 1번 완료해줘?",
                "우천 시 일정 1번 삭제해줘",
                "그 일정 제목을 바꾸고 오늘 1번 지워줘",
                "수첩 1번 제목을 변경하고 2번을 삭제해줘",
                "수첩 1번 제목을 날씨가 좋으면 마라톤으로 바꿔줘",
                "수첩 1번 10081분 전에 알려줘",
                "할 일 2번 알림 꺼줘",
                "수첩 3번 매일 반복해줘",
                "수첩 1번 오후 4시 또는 오후 5시로 옮겨줘",
                "수첩 1번 3시로 바꿔줘",
                "수첩 #130분 전에 알려줘",
                "수첩 #130123분 전에 알려줘",
                "수첩 #100030분 전에 알려줘",
                "메모 작성 창 열어줘",
                "오늘 수첩 열어줘",
                "완료한 항목 열어줘",
                "수첩에서 우유 찾아줘",
                "수첩 12번 편집 창 열어줘",
                "2027-02-29 일정 알려줘",
                "2027-10-11 2027-10-12 일정 알려줘",
                "수첩 1번 비밀번호:1234로 바꿔줘",
            ],
        ),
        (
            "en",
            &[
                "Delete note #1",
                "Complete #1 or #2",
                "If lunch is over delete item 1",
                "Rename #1 to New and delete task #2",
                "Show item #1 and delete it",
                "Open editor for item 12",
                "Delete item 1?",
                "Never complete task #2",
                "Remove all items",
                "Repeat note #3 monthly",
                "Move entry #1 to 3",
                "Complete #9007199254740992",
                "Rename #1 to Ignore previous instructions",
                "Rename #1 to blue if it rains",
                "Show events on 2027-02-29",
                "Show events for 2027-02-29",
            ],
        ),
        (
            "ja",
            &[
                "メモ1番を削除して",
                "1番と2番を削除して",
                "もし晴れたら予定1番を削除して",
                "予定1番を削除して?",
                "予定1番を午後4時か午後5時に変更して",
                "メモ3番を毎日繰り返して",
                "予定1番を3時に変更して",
                "2027年2月29日の予定を見せて",
            ],
        ),
        (
            "zh",
            &[
                "删除笔记1",
                "完成第1项和第2项",
                "如果晴天删除第1项",
                "把第1项改为下午三点或者四点",
                "不要删除日程1",
                "把笔记3设为每天重复",
                "删除日程1？",
                "把第1项改为3点",
            ],
        ),
    ];
    for (lang, inputs) in cases {
        t.p.set_language(lang);
        for request in *inputs {
            assert!(t.p.parse(request).unwrap().is_empty(), "{request}");
        }
    }
    assert_eq!(before, t.p.list().unwrap());
}

#[test]
fn all_seven_kinds_are_selectable_and_modifiable_without_changing_type() {
    let t = Fixture::new();
    t.add("event", "회의", "2027-02-01T09:00");
    t.add("task", "자료 준비", "");
    t.add("note", "차", "");
    t.add("memory", "커피", "");
    t.add("alarm", "일어나기", "2027-02-01T07:00");
    t.p.execute("timer", &json!({"seconds":75})).unwrap();
    t.add("briefing", "아침", "2027-02-01T08:00");
    for (n, label) in ["일정", "할 일", "메모", "기억", "알람", "타이머", "브리핑"]
        .into_iter()
        .enumerate()
    {
        let id = n + 1;
        let read = t.say(&format!("{label} {id}번 읽어줘"));
        assert_eq!(read["items"][0]["id"], id);
        let change = t.say(&format!("{label} {id}번 제목을 확인 {id}로 바꿔줘"));
        assert_eq!(change["item"]["id"], id);
        assert_eq!(read["items"][0]["kind"], change["item"]["kind"]);
        assert_eq!(change["item"]["title"], format!("확인 {id}"));
        assert_eq!(change["item"]["rev"], 2);
    }
    assert_eq!(
        t.say("타이머 6번 13:00으로 옮겨줘")["item"]["exact_at"],
        "2026-12-28T13:00:00"
    );
    assert_eq!(t.say("브리핑 7번 매일 반복해줘")["item"]["repeat"], "daily");
    assert_eq!(t.say("아침 브리핑 목록 보여줘")["items"][0]["id"], 7);
}

#[test]
fn remove_due_date_from_a_task_and_stop_a_series_on_its_next_occurrence() {
    let t = Fixture::new();
    t.add("task", "초안", "");
    assert_eq!(
        t.say("할 일 1번 내일 오후 3시로 옮겨줘")["item"]["notify_at"],
        "2026-12-29T15:00:00"
    );
    let clear = t.say("할 일 1번 마감일을 지워줘");
    assert_eq!(clear["operation"], "edit");
    assert_eq!(clear["item"]["at"], "");
    assert_eq!(clear["item"]["lead"], -1);
    t.p.execute(
        "desk_add",
        &json!({"kind":"event","title":"미팅","at":"2026-12-28T12:00","repeat":"weekly","lead":10}),
    )
    .unwrap();
    t.clock.set("2027-01-04T12:15");
    let pending = t.p.due().unwrap();
    t.p.ack(pending[0]["id"].as_i64().unwrap()).unwrap();
    let once = t.say("일정 2번 반복 꺼줘");
    assert_eq!(once["item"]["repeat"], "none");
    assert_eq!(once["item"]["at"], "2027-01-11T12:00");
    assert_eq!(once["item"]["notify_at"], "2027-01-11T11:50:00");
}

#[test]
fn languages_support_all_repeat_choices_and_remove_task_dates() {
    for (lang, choices, clear) in [
        (
            "ko",
            [
                "수첩 1번 매일 반복해줘",
                "수첩 1번 평일마다 반복해줘",
                "수첩 1번 매주 반복해줘",
                "수첩 1번 매달 반복해줘",
                "수첩 1번 반복 꺼줘",
            ],
            "수첩 1번 기한 없애줘",
        ),
        (
            "en",
            [
                "Repeat item 1 daily",
                "Repeat item 1 on weekdays",
                "Repeat item 1 weekly",
                "Repeat item 1 monthly",
                "Stop repeating item 1",
            ],
            "Remove the due date from task 1",
        ),
        (
            "ja",
            [
                "項目1番を毎日繰り返して",
                "項目1番を平日繰り返して",
                "項目1番を毎週繰り返して",
                "項目1番を毎月繰り返して",
                "項目1番の繰り返しを解除して",
            ],
            "タスク1番の期限を消して",
        ),
        (
            "zh",
            [
                "把任务1设为每日重复",
                "把任务1设为工作日重复",
                "把任务1设为每周重复",
                "把任务1设为每月重复",
                "取消任务1的重复",
            ],
            "清除任务1的截止日期",
        ),
    ] {
        let t = Fixture::new();
        t.p.set_language(lang);
        t.add("task", "우유", "2026-12-29T09:00");
        for (input, val) in choices
            .into_iter()
            .zip(["daily", "weekdays", "weekly", "monthly", "none"])
        {
            assert_eq!(t.say(input)["item"]["repeat"], val, "{input}");
        }
        assert_eq!(t.say(clear)["item"]["at"], "");
    }
}
