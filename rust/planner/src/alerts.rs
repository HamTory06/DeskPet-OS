use crate::{
    calendar::{self as cal, Stamp, INVALID},
    records::{self, Entry},
    store::Safe,
    ALERT_OFFSET, MAX_ID, MAX_LEAD,
};
use chrono::Duration;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub(crate) fn needs_advance(db: &Connection, now: Stamp) -> Result<bool, String> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM items WHERE next_notice<>'' AND done=0 AND next_notice<=?)",
        [cal::instant(now)],
        |row| row.get(0),
    )
    .safe()
}

pub(crate) fn advance(db: &Connection, now: Stamp) -> Result<(), String> {
    let mut query = db
        .prepare_cached(
            "SELECT * FROM items WHERE next_notice<>'' AND done=0 AND next_notice<=?
         ORDER BY next_notice,id",
        )
        .safe()?;
    let ready = query
        .query_map([cal::instant(now)], Entry::from_row)
        .safe()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .safe()?;
    // Materialize before updating the partial index used to select the pending rows.
    for item in ready {
        let start = item.start()?;
        if !(0..=MAX_LEAD).contains(&item.lead) {
            return Err(INVALID.into());
        }
        let ahead = Duration::minutes(item.lead);
        let stamp = cal::occurrence(
            start,
            &item.repeat,
            now.checked_add_signed(ahead).ok_or(INVALID)?,
            false,
        )
        .ok_or(INVALID)?;
        let scheduled = stamp.checked_sub_signed(ahead).ok_or(INVALID)?;
        let following = cal::next_notice(
            Some(start),
            &item.repeat,
            item.lead,
            now.checked_add_signed(Duration::microseconds(1))
                .ok_or(INVALID)?,
        )?;
        // Replacing the pending row gives each occurrence a fresh AUTOINCREMENT id.
        db.execute("DELETE FROM alerts WHERE item_id=?", [item.id])
            .safe()?;
        db.execute(
            "INSERT INTO alerts(item_id,scheduled,occurrence) VALUES(?,?,?)",
            params![item.id, cal::instant(scheduled), cal::instant(stamp)],
        )
        .safe()?;
        db.execute(
            "UPDATE items SET next_notice=? WHERE id=?",
            params![following, item.id],
        )
        .safe()?;
    }
    Ok(())
}

pub(crate) fn pending(
    db: &Connection,
    now: Stamp,
    language: crate::Language,
) -> Result<Vec<Value>, String> {
    let mut query = db
        .prepare_cached(
            "SELECT a.id,a.item_id,a.scheduled,a.occurrence,i.kind,i.title,i.lead
         FROM alerts a JOIN items i ON a.item_id=i.id ORDER BY a.scheduled,a.id",
        )
        .safe()?;
    let mut rows = query.query([]).safe()?;
    let mut list = Vec::new();
    let mut briefing = None;
    while let Some(row) = rows.next().safe()? {
        let alert_id: i64 = row.get(0).safe()?;
        let id = alert_id
            .checked_add(ALERT_OFFSET)
            .filter(|id| *id <= MAX_ID)
            .ok_or(INVALID)?;
        let item_id: i64 = row.get(1).safe()?;
        let scheduled: String = row.get(2).safe()?;
        let occurrence: String = row.get(3).safe()?;
        let kind: String = row.get(4).safe()?;
        let title: String = row.get(5).safe()?;
        let lead: i64 = row.get(6).safe()?;
        let message = match kind.as_str() {
            "timer" => language.expired(&title),
            "briefing" => {
                if briefing.is_none() {
                    briefing = Some(records::brief(db, now, "today", language)?.1);
                }
                briefing.as_ref().ok_or(INVALID)?.clone()
            }
            _ => format!("{} · {title}", language.when(&occurrence, now.date())?),
        };
        list.push(json!({
            "id":id,"item_id":item_id,"kind":kind,"title":title,"message":message,
            "at":occurrence.get(..16).ok_or(INVALID)?,"exact_at":occurrence.get(..19).ok_or(INVALID)?,
            "scheduled":scheduled.get(..19).ok_or(INVALID)?,"lead":lead
        }));
    }
    Ok(list)
}

pub(crate) fn ack(db: &Connection, id: i64) -> Result<bool, String> {
    let entry:Option<(i64,String,String)>=db.query_row(
        "SELECT item_id,kind,repeat FROM alerts JOIN items ON alerts.item_id=items.id WHERE alerts.id=?",
        [id],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))
    ).optional().safe()?;
    let Some((item, kind, repeat)) = entry else {
        return Ok(false);
    };
    if db.execute("DELETE FROM alerts WHERE id=?", [id]).safe()? != 1 {
        return Err(INVALID.into());
    }
    if repeat == "none" && matches!(kind.as_str(), "alarm" | "timer" | "briefing") {
        let changed = db
            .execute("UPDATE items SET done=1,rev=rev+1 WHERE id=?", [item])
            .safe()?;
        if changed != 1 {
            return Err(INVALID.into());
        }
    }
    Ok(true)
}

/// Called in an IMMEDIATE transaction with sorted, unique database IDs.
pub(crate) fn ack_exact(db: &Connection, now: Stamp, expected: &[i64]) -> Result<bool, String> {
    if needs_advance(db, now)? {
        return Ok(false);
    }
    {
        let mut query = db
            .prepare_cached("SELECT id FROM alerts ORDER BY id")
            .safe()?;
        let mut rows = query.query([]).safe()?;
        for id in expected {
            let Some(row) = rows.next().safe()? else {
                return Ok(false);
            };
            if row.get::<_, i64>(0).safe()? != *id {
                return Ok(false);
            }
        }
        if rows.next().safe()?.is_some() {
            return Ok(false);
        }
    }
    for id in expected {
        if !ack(db, *id)? {
            return Err(INVALID.into());
        }
    }
    Ok(true)
}
