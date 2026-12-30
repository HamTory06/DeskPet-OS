use super::*;

fn pending_ids(planner: &Planner) -> Vec<i64> {
    planner
        .due()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_i64().unwrap())
        .collect()
}

#[test]
fn batch_refuses_incomplete_duplicate_unknown_and_mixed_ids_and_persists_once() {
    let mut t = Fixture::new();
    let event = t.add("event", "식사", "2026-12-28T12:00");
    let alarm = t.add("alarm", "점심", "2026-12-28T12:00");
    let briefing = t.add("briefing", "오늘", "2026-12-28T12:00");
    let timer = t.p.execute("timer", &json!({"seconds":1500})).unwrap()["item"].clone();
    t.clock.set("2026-12-28T12:00");
    let mut ids = pending_ids(&t.p);
    assert_eq!(ids.len(), 4);
    for invalid in [
        vec![],
        vec![ids[0]],
        vec![ids[0], ids[1], ids[2], ids[2]],
        vec![ids[0], ids[1], ids[2], ids[3] + 1],
        vec![ids[0], ids[1], ids[2], 4],
        vec![i64::MIN],
        vec![i64::MAX],
        vec![ALERT_OFFSET],
    ] {
        assert!(!t.p.ack_exact(&invalid).unwrap());
        assert_eq!(pending_ids(&t.p), ids);
    }
    ids.reverse();
    assert!(t.p.ack_exact(&ids).unwrap());
    assert!(!t.p.ack_exact(&ids).unwrap());
    t.restart();
    assert!(pending_ids(&t.p).is_empty());
    assert_eq!(
        t.p.get(event["id"].as_i64().unwrap()).unwrap()["done"],
        false
    );
    for item in [alarm, briefing, timer] {
        let saved = t.p.get(item["id"].as_i64().unwrap()).unwrap();
        assert_eq!(saved["done"], true);
        assert_eq!(saved["rev"], 2);
    }
}

#[test]
fn batch_requires_a_fresh_review_for_new_or_replaced_occurrences() {
    let t = Fixture::new();
    t.p.execute(
        "desk_add",
        &json!({"kind":"alarm","title":"약","repeat":"daily","at":"2026-12-28T12:00"}),
    )
    .unwrap();
    t.add("task", "답장", "2026-12-28T12:01");
    t.clock.set("2026-12-28T12:00");
    let first = pending_ids(&t.p);
    t.clock.add(Delta::minutes(1));
    assert!(!t.p.ack_exact(&first).unwrap());
    let both = pending_ids(&t.p);
    assert_eq!(both.len(), 2);
    t.clock.add(Delta::days(1));
    assert!(!t.p.ack_exact(&both).unwrap());
    let current = pending_ids(&t.p);
    assert_eq!(current.len(), 2);
    assert!(!current.contains(&first[0]));
    assert!(!t.p.ack_exact(&both).unwrap());
    assert!(t.p.ack_exact(&current).unwrap());
    assert_eq!(t.p.get(1).unwrap()["notify_at"], "2026-12-30T12:00:00");
    assert_eq!(t.p.get(2).unwrap()["done"], false);
}

#[test]
fn batch_cannot_acknowledge_more_rows_than_were_presented() {
    let t = Fixture::new();
    for n in 0..=RESULT_LIMIT {
        t.add("alarm", &format!("알람 {n}"), "2026-12-28T12:00");
    }
    t.clock.set("2026-12-28T12:00");
    let all = pending_ids(&t.p);
    assert_eq!(all.len(), RESULT_LIMIT + 1);
    assert!(!t.p.ack_exact(&all).unwrap());
    assert!(!t.p.ack_exact(&all[..RESULT_LIMIT]).unwrap());
    assert!(t.p.ack(all[0]).unwrap());
    assert!(t.p.ack_exact(&all[1..]).unwrap());
    assert!(pending_ids(&t.p).is_empty());
}

#[test]
fn batch_rollback_preserves_earlier_notifications_on_late_storage_error() {
    let t = Fixture::new();
    t.add("alarm", "하나", "2026-12-28T12:00");
    t.add("alarm", "둘", "2026-12-28T12:00");
    t.clock.set("2026-12-28T12:00");
    let ids = pending_ids(&t.p);
    let client = t.clock.open(&t.dir.path());
    let database = Connection::open(t.dir.path()).unwrap();
    database
        .execute_batch(
            "CREATE TRIGGER fail_second BEFORE DELETE ON alerts WHEN OLD.item_id=2
         BEGIN SELECT RAISE(ABORT,'test'); END;",
        )
        .unwrap();
    assert!(t.p.ack_exact(&ids).is_err());
    assert_eq!(pending_ids(&client), ids);
    assert_eq!(client.get(1).unwrap()["done"], false);
    database.execute_batch("DROP TRIGGER fail_second;").unwrap();
    database
        .execute_batch(
            "CREATE TRIGGER ignore_second BEFORE UPDATE ON items WHEN OLD.id=2
         BEGIN SELECT RAISE(IGNORE); END;",
        )
        .unwrap();
    assert!(t.p.ack_exact(&ids).is_err());
    assert_eq!(pending_ids(&client), ids);
    assert_eq!(client.get(1).unwrap()["done"], false);
    database
        .execute_batch("DROP TRIGGER ignore_second;")
        .unwrap();
    assert!(client.ack(ids[1]).unwrap());
    assert!(!t.p.ack_exact(&ids).unwrap());
    assert_eq!(pending_ids(&t.p), vec![ids[0]]);
}
