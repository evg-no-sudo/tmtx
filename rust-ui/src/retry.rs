// SPDX-License-Identifier: GPL-3.pending-or-later
//! Retain only ciphertext until the SDK reports matching inbound room keys.
use crate::network::{Id, Update, timeline};
use matrix_sdk::{
    Client, RoomState,
    deserialized_responses::{TimelineEvent, TimelineEventKind},
    ruma::{
        events::{AnySyncTimelineEvent, room::encrypted::OriginalSyncRoomEncryptedEvent},
        serde::Raw,
    },
};
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone)]
struct Pending {
    room: Id,
    event: String,
    session: String,
    raw: Raw<OriginalSyncRoomEncryptedEvent>,
    ready: bool,
    live: bool,
    archive: bool,
}

#[derive(Default)]
pub struct Queue {
    pending: VecDeque<Pending>,
    displaced: BTreeSet<Id>,
    downloaded: BTreeSet<Id>,
    failed: BTreeSet<Id>,
}

impl Queue {
    pub fn remember(&mut self, room: &Id, ev: &TimelineEvent, live: bool) -> Option<Update> {
        let TimelineEventKind::UnableToDecrypt { utd_info, .. } = &ev.kind else {
            return None;
        };
        let event = ev.event_id()?.to_string();
        if let Some(session) = &utd_info.session_id {
            if let Some(p) = self
                .pending
                .iter_mut()
                .find(|p| p.room == *room && p.event == event)
            {
                p.live |= live;
                p.archive |= !live;
            } else if ev.raw().json().get().len() <= 65536 {
                // Global cap, independent of the number of joined rooms.
                if self.pending.len() >= 512 {
                    if let Some(old) = self.pending.pop_front() {
                        self.displaced.insert(old.room);
                    }
                }
                self.pending.push_back(Pending {
                    room: room.clone(),
                    event: event.clone(),
                    session: session.clone(),
                    raw: Raw::from_json(ev.raw().json().to_owned()),
                    ready: false,
                    live,
                    archive: !live,
                });
            }
        }
        Some(Update::Undecrypted(room.clone(), event))
    }
    pub fn note_eviction(&mut self, room: &Id) -> bool {
        self.displaced.remove(room)
    }
    pub fn note_backup(&mut self, room: &Id) {
        self.downloaded.insert(room.clone());
    }
    pub fn checked(&self, room: &Id) -> bool {
        self.downloaded.contains(room)
    }
    pub fn reset_backup(&mut self) {
        self.downloaded.clear();
    }
    pub fn outside_cache(&self, room: &Id, mut missing: Vec<String>) -> Vec<String> {
        missing.retain(|event| {
            !self
                .pending
                .iter()
                .any(|p| &p.room == room && &p.event == event)
        });
        missing
    }
    pub fn retry_fetched(&mut self, room: &Id, ev: TimelineEvent, post: &impl Fn(Update)) {
        if ev.kind.is_utd() {
            self.remember(room, &ev, true);
            return;
        }
        let Some(id) = ev.event_id() else { return };
        if ev.encryption_info().is_none() {
            return;
        }
        let result = std::cell::RefCell::new(None);
        if let Ok(AnySyncTimelineEvent::MessageLike(event)) = ev.raw().deserialize() {
            timeline(room, event, true, &|u| {
                *result.borrow_mut() = Some(Box::new(u))
            });
        }
        self.forget(room, Some(id.as_str()));
        post(Update::Resolved(
            room.clone(),
            id.to_string(),
            result.into_inner(),
        ));
    }
    pub fn clear_page(&mut self, room: &Id) {
        self.pending.retain_mut(|p| {
            if &p.room == room {
                p.archive = false;
            }
            p.live || p.archive
        });
    }
    pub fn forget(&mut self, room: &Id, event: Option<&str>) {
        if event.is_none() {
            self.displaced.remove(room);
            self.downloaded.remove(room);
            self.failed.remove(room);
        }
        self.pending
            .retain(|p| &p.room != room || event.is_some_and(|id| id != p.event));
    }
    pub fn mark(&mut self, room: &Id, session: &str) {
        for p in &mut self.pending {
            if &p.room == room && p.session == session {
                p.ready = true;
            }
        }
    }
    pub fn recent_sessions(&self, room: &Id) -> Vec<String> {
        let mut ids = Vec::new();
        for p in self
            .pending
            .iter()
            .rev()
            .filter(|p| &p.room == room && p.live)
        {
            if !ids.contains(&p.session) {
                ids.push(p.session.clone());
            }
            if ids.len() == 3 {
                break;
            }
        }
        ids
    }
    pub fn mark_room(&mut self, room: &Id) {
        for event in &mut self.pending {
            if &event.room == room {
                event.ready = true;
            }
        }
    }
    pub fn mark_all(&mut self) {
        for p in &mut self.pending {
            p.ready = true;
        }
    }
    pub fn record_result(&mut self, room: &Id, ok: bool) {
        if ok {
            self.failed.remove(room);
        } else {
            self.failed.insert(room.clone());
        }
    }
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty() || !self.failed.is_empty()
    }
    pub fn ready(&self) -> bool {
        self.pending.iter().any(|p| p.ready)
    }
    pub async fn retry_one(
        queue: &std::cell::RefCell<Self>,
        client: &Client,
        post: &impl Fn(Update),
    ) {
        // Keep the queued event addressable while decryption is pending. A
        // concurrent key wave can re-arm it and a redaction can invalidate it.
        let p = {
            let mut queue = queue.borrow_mut();
            let Some(p) = queue.pending.iter_mut().find(|p| p.ready) else {
                return;
            };
            p.ready = false;
            p.clone()
        };
        let Some(room) = client.get_room(&p.room) else {
            return;
        };
        if room.state() != RoomState::Joined || !room.encryption_state().is_encrypted() {
            return;
        }
        let Ok(Ok(ev)) = tokio::time::timeout(
            std::time::Duration::from_secs(8),
            room.decrypt_event(&p.raw, None),
        )
        .await
        else {
            return;
        };
        if ev.encryption_info().is_none()
            || ev.event_id().as_ref().map(|e| e.as_str()) != Some(p.event.as_str())
            || room.state() != RoomState::Joined
        {
            return;
        }
        {
            let mut queue = queue.borrow_mut();
            let Some(i) = queue
                .pending
                .iter()
                .position(|v| v.room == p.room && v.event == p.event && v.session == p.session)
            else {
                return;
            };
            queue.pending.remove(i);
        }
        let result = std::cell::RefCell::new(None);
        if let Ok(AnySyncTimelineEvent::MessageLike(event)) = ev.raw().deserialize() {
            timeline(&p.room, event, true, &|u| {
                *result.borrow_mut() = Some(Box::new(u))
            });
        }
        post(Update::Resolved(p.room, p.event, result.into_inner()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::{
        deserialized_responses::{UnableToDecryptInfo, UnableToDecryptReason},
        ruma::exports::serde_json::json,
    };
    fn encrypted(i: usize) -> TimelineEvent {
        TimelineEvent::from_utd(
            Raw::new(&json!({"event_id":format!("$e{i}"),"type":"m.room.encrypted","content":{}}))
                .unwrap()
                .cast_unchecked(),
            UnableToDecryptInfo {
                session_id: Some("test".into()),
                reason: UnableToDecryptReason::MissingMegolmSession {
                    withheld_code: None,
                },
            },
        )
    }
    #[test]
    fn only_matching_keys_trigger_retries() {
        let a = Id::try_from("!a:example.org").unwrap();
        let b = Id::try_from("!b:example.org").unwrap();
        let mut q = Queue::default();
        q.remember(&a, &encrypted(1), true);
        q.remember(&a, &encrypted(1), false);
        q.remember(&a, &encrypted(2), false);
        assert_eq!(q.pending.len(), 2);
        q.clear_page(&a);
        assert_eq!(q.pending.len(), 1);
        q.mark(&b, "test");
        q.mark(&a, "other");
        assert!(!q.ready());
        q.mark(&a, "test");
        assert!(q.ready());
        q.forget(&a, Some("$e1"));
        assert!(!q.ready());
    }
    #[test]
    fn backup_retry_is_scoped_to_one_room() {
        let a = Id::try_from("!a:example.org").unwrap();
        let b = Id::try_from("!b:example.org").unwrap();
        let mut q = Queue::default();
        q.remember(&a, &encrypted(1), true);
        q.remember(&a, &encrypted(2), false);
        q.remember(&b, &encrypted(3), true);
        q.mark_room(&a);
        assert!(q.pending.iter().all(|p| p.ready == (p.room == a)));
    }
    #[test]
    fn ciphertext_cache_is_bounded_and_cleared_on_leave() {
        let a = Id::try_from("!a:example.org").unwrap();
        let mut q = Queue::default();
        for i in 0..515 {
            q.remember(&a, &encrypted(i), true);
        }
        assert_eq!(q.pending.len(), 512);
        assert_eq!(q.pending[0].event, "$e3");
        assert!(q.note_eviction(&a));
        assert!(!q.note_eviction(&a));
        assert_eq!(
            q.outside_cache(&a, vec!["$e1".into(), "$e3".into()]),
            ["$e1"]
        );
        q.record_result(&a, false);
        q.note_backup(&a);
        assert!(q.checked(&a));
        q.forget(&a, None);
        assert!(!q.has_pending());
        assert!(!q.checked(&a));
    }
}
