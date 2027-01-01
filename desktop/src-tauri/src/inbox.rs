use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

use crate::{
    pairing::Shared,
    toast::{Notify, Toast},
};

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub notification_key: String,
    package: String,
    app: String,
    title: String,
    body: String,
    chat: bool,
    posted_at_ms: u64,
}

impl Item {
    fn validate(&self) -> Result<()> {
        ensure!(!self.notification_key.is_empty() && self.notification_key.len() <= 4096);
        ensure!(!self.package.is_empty() && self.package.len() <= 256 && self.app.len() <= 512);
        ensure!(
            self.title.len() <= 1024
                && self.body.len() <= 4096
                && self.posted_at_ms <= 8_640_000_000_000_000
        );
        Ok(())
    }
}

#[derive(Deserialize)]
struct Row {
    // The newest alert the PC could not receive. The phone marks at most one row.
    #[serde(default)]
    missed: bool,
    #[serde(flatten)]
    item: Item,
}

#[derive(Deserialize)]
pub struct Frame {
    v: u8,
    session_id: String,
    epoch: String,
    sequence: u64,
    #[serde(flatten)]
    event: Event,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Event {
    #[serde(rename = "notification.snapshot")]
    Snapshot {
        snapshot_id: String,
        part: usize,
        parts: usize,
        access: bool,
        enabled: bool,
        items: Vec<Row>,
    },
    #[serde(rename = "notification.upsert")]
    Upsert {
        event_id: String,
        #[serde(default)]
        historical: bool,
        #[serde(flatten)]
        item: Item,
    },
    #[serde(rename = "notification.remove")]
    Remove {
        event_id: String,
        notification_key: String,
    },
}

#[derive(Default)]
struct Batch {
    id: String,
    epoch: String,
    sequence: u64,
    next: usize,
    parts: usize,
    rows: BTreeMap<String, Item>,
    missed: Option<String>,
}

#[derive(Default)]
pub struct Inbox {
    device: String,
    epoch: String,
    sequence: u64,
    seen: VecDeque<String>,
    rows: BTreeMap<String, Item>,
    batch: Option<Batch>,
    access: bool,
    enabled: bool,
    ready: bool,
    notify: Option<Notify>,
}

impl Inbox {
    pub fn new(device: String, notify: Option<Notify>) -> Self {
        Self {
            device,
            notify,
            ..Self::default()
        }
    }

    fn emit(&self, action: Toast) {
        if let Some(notify) = &self.notify {
            notify(&self.device, action);
        }
    }

    pub fn offline(&mut self) {
        self.ready = false;
        self.rows.clear();
        self.batch = None;
        self.seen.clear();
        self.emit(Toast::Clear);
    }

    pub fn item(&self, key: &str) -> Option<&Item> {
        self.rows.get(key).filter(|_| self.ready)
    }

    pub fn cursor(&self, kind: &str, session: &str) -> Value {
        json!({"v":1,"session_id":session,"type":kind,"epoch":self.epoch,"sequence":self.sequence})
    }

    // The phone serializes snapshot parts and only then sends new deltas.
    // On a gap request a fresh snapshot instead of acknowledging partial state.
    pub fn receive(&mut self, session: &str, frame: Frame) -> Result<Option<Value>> {
        let Frame {
            v,
            session_id,
            epoch,
            sequence,
            event,
        } = frame;
        ensure!(v == 1 && session_id == session && !epoch.is_empty() && epoch.len() <= 64);
        if let Event::Snapshot {
            snapshot_id,
            part,
            parts,
            items,
            access,
            enabled,
        } = event
        {
            ensure!(
                (1..=64).contains(&parts)
                    && part < parts
                    && !snapshot_id.is_empty()
                    && snapshot_id.len() <= 64
            );
            ensure!(items.is_empty() || (access && enabled));
            ensure!(epoch != self.epoch || sequence >= self.sequence);
            if part == 0 {
                self.batch = Some(Batch {
                    id: snapshot_id.clone(),
                    epoch: epoch.clone(),
                    sequence,
                    parts,
                    ..Default::default()
                });
            }
            let batch = self
                .batch
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("missing first part"))?;
            ensure!(
                batch.id == snapshot_id
                    && batch.parts == parts
                    && batch.next == part
                    && batch.epoch == epoch
                    && batch.sequence == sequence
                    && batch.rows.len() + items.len() <= 512
            );
            for Row { missed, item } in items {
                item.validate()?;
                if missed {
                    batch.missed = Some(item.notification_key.clone());
                }
                ensure!(
                    batch
                        .rows
                        .insert(item.notification_key.clone(), item)
                        .is_none()
                );
            }
            batch.next += 1;
            if batch.next < parts {
                return Ok(None);
            }
            let Batch {
                rows: next, missed, ..
            } = self.batch.take().unwrap();
            ensure!(next.is_empty() || (access && enabled));
            for key in self.rows.keys().filter(|key| !next.contains_key(*key)) {
                self.emit(Toast::Remove(key.clone()));
            }
            self.rows = next;
            if epoch != self.epoch {
                self.seen.clear();
            }
            self.epoch = epoch;
            self.sequence = sequence;
            self.access = access;
            self.enabled = enabled;
            // Later in a session the PC has already alerted for what it received.
            let first = !std::mem::replace(&mut self.ready, true);
            if let Some(key) = missed.filter(|_| first) {
                let chat = self.rows[&key].chat;
                self.emit(Toast::Show {
                    key,
                    update: false,
                    chat,
                });
            }
            self.emit(Toast::Refresh);
        } else {
            if self.batch.is_some()
                || self.epoch != epoch
                || sequence > self.sequence.saturating_add(1)
            {
                self.batch = None;
                return Ok(Some(self.cursor("session.resume", session)));
            }
            if sequence > self.sequence {
                let (id, key, item, historical) = match event {
                    Event::Upsert {
                        event_id,
                        historical,
                        item,
                    } => {
                        item.validate()?;
                        (
                            event_id,
                            item.notification_key.clone(),
                            Some(item),
                            historical,
                        )
                    }
                    Event::Remove {
                        event_id,
                        notification_key,
                    } => (event_id, notification_key, None, true),
                    Event::Snapshot { .. } => unreachable!(),
                };
                ensure!(!id.is_empty() && id.len() <= 64 && key.len() <= 4096);
                ensure!(self.ready || historical);
                if !self.seen.contains(&id) {
                    if self.seen.len() == 256 {
                        self.seen.pop_front();
                    }
                    self.seen.push_back(id);
                    if let Some(item) = item {
                        ensure!(self.access && self.enabled);
                        ensure!(self.rows.len() < 512 || self.rows.contains_key(&key));
                        let changed = self.rows.get(&key) != Some(&item);
                        let chat = item.chat;
                        let update = self.rows.insert(key.clone(), item).is_some();
                        if changed && !historical {
                            self.emit(Toast::Show { key, update, chat });
                        }
                    } else if self.rows.remove(&key).is_some() {
                        self.emit(Toast::Remove(key));
                    }
                    if self.ready {
                        self.emit(Toast::Refresh);
                    }
                }
                self.sequence = sequence;
            }
        }
        Ok(Some(self.cursor("notification.ack", session)))
    }

    pub fn combined<'a>(inboxes: impl Iterator<Item = &'a Self>) -> Value {
        #[derive(Serialize)]
        struct FromDevice<'a> {
            device: &'a str,
            #[serde(flatten)]
            item: &'a Item,
        }

        let mut rows = Vec::new();
        let (mut ready, mut access, mut enabled) = (false, false, false);
        for inbox in inboxes.filter(|inbox| inbox.ready) {
            ready = true;
            access |= inbox.access;
            enabled |= inbox.access && inbox.enabled;
            rows.extend(inbox.rows.values().map(|item| FromDevice {
                device: &inbox.device,
                item,
            }));
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.item.posted_at_ms));
        json!({"ready":ready,"access":access,"enabled":enabled,"items":rows})
    }
}

#[tauri::command]
pub fn notifications(hub: tauri::State<'_, Shared>) -> Value {
    Inbox::combined(hub.lock().unwrap().inboxes.values())
}
