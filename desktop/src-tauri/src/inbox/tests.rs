use super::*;
use std::sync::{Arc, Mutex};

fn item(key: &str, body: &str) -> Value {
    json!({"notification_key":key,"app":"Example","package":"example.chat","title":"Test","body":body,"chat":true,"posted_at_ms":1200})
}

fn frame(mut data: Value, seq: u64) -> Frame {
    data["v"] = json!(1);
    data["epoch"] = json!("e1");
    data["session_id"] = json!("s1");
    data["sequence"] = json!(seq);
    serde_json::from_value(data).unwrap()
}

fn snapshot(items: Vec<Value>, seq: u64, part: usize, parts: usize) -> Frame {
    frame(
        json!({"type":"notification.snapshot","snapshot_id":"batch","part":part,
        "parts":parts,"items":items,"access":true,"enabled":true}),
        seq,
    )
}

fn upsert(seq: u64, body: &str) -> Frame {
    let mut row = item("A", body);
    row["type"] = json!("notification.upsert");
    row["event_id"] = json!(format!("event-{seq}"));
    frame(row, seq)
}

#[test]
fn updates_replays_and_offline_removal_do_not_repeat_toasts() -> Result<()> {
    let actions = Arc::new(Mutex::new(Vec::new()));
    let copy = actions.clone();
    let mut inbox = Inbox::new(
        "phone".into(),
        Some(Arc::new(move |_, event| {
            if let Toast::Show { update, chat, .. } = event {
                copy.lock().unwrap().push((update, chat));
            }
        })),
    );
    inbox.receive("s1", snapshot(vec![], 0, 0, 1))?;
    inbox.receive("s1", upsert(1, "first"))?;
    inbox.receive("s1", upsert(2, "edited"))?;
    let ack = inbox.receive("s1", upsert(2, "edited"))?.unwrap();
    assert_eq!(ack["sequence"], 2);
    assert_eq!(inbox.rows.len(), 1);
    assert_eq!(inbox.rows["A"].body, "edited");
    assert_eq!(
        inbox.item("A").map(|item| item.body.as_str()),
        Some("edited")
    );
    inbox.offline();
    assert!(inbox.item("A").is_none());
    assert_eq!(inbox.cursor("session.resume", "s2")["sequence"], 2);
    inbox.receive("s1", snapshot(vec![], 2, 0, 1))?;
    assert!(inbox.rows.is_empty());
    assert_eq!(*actions.lock().unwrap(), [(false, true), (true, true)]);
    Ok(())
}

#[test]
fn snapshots_are_atomic_and_scoped_to_session() -> Result<()> {
    let mut inbox = Inbox::default();
    inbox.receive("s1", snapshot(vec![item("A", "old")], 0, 0, 1))?;
    assert!(
        inbox
            .receive("s1", snapshot(vec![item("B", "new")], 1, 0, 2))?
            .is_none()
    );
    assert!(inbox.rows.contains_key("A"));
    assert!(inbox.receive("wrong", snapshot(vec![], 1, 1, 2)).is_err());
    inbox.receive("s1", snapshot(vec![item("C", "new")], 1, 1, 2))?;
    assert_eq!(inbox.rows.len(), 2);
    assert!(!inbox.rows.contains_key("A"));
    let response = inbox.receive("s1", upsert(4, "gap"))?.unwrap();
    assert_eq!(response["type"], "session.resume");
    assert_eq!(response["sequence"], 1);
    inbox.offline();
    assert!(inbox.rows.is_empty());
    Ok(())
}

#[test]
fn removal_is_idempotent_and_access_loss_clears_rows() -> Result<()> {
    let mut inbox = Inbox::default();
    inbox.receive("s1", snapshot(vec![item("A", "active")], 0, 0, 1))?;
    for i in 1..=2 {
        let remove = frame(
            json!({"type":"notification.remove","event_id":i.to_string(),"notification_key":"A"}),
            i,
        );
        inbox.receive("s1", remove)?;
    }
    assert!(inbox.rows.is_empty());
    inbox.receive("s1", upsert(3, "another"))?;
    let mut empty = snapshot(vec![], 0, 0, 1);
    empty.epoch = "reset".into();
    if let Event::Snapshot { access, .. } = &mut empty.event {
        *access = false;
    }
    inbox.receive("s1", empty)?;
    assert!(inbox.rows.is_empty());
    assert!(!inbox.access);
    Ok(())
}
