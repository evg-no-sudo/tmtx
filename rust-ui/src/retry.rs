// SPDX-License-Identifier: GPL-3.0-or-later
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
use std::collections::VecDeque;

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
pub struct Queue(VecDeque<Pending>);

impl Queue {
    pub fn remember(&mut self, room: &Id, ev: &TimelineEvent, live: bool) -> Option<Update> {
        let TimelineEventKind::UnableToDecrypt { utd_info, .. } = &ev.kind else {
            return None;
        };
        let event = ev.event_id()?.to_string();
        if let Some(session) = &utd_info.session_id {
            if let Some(p) = self
                .0
                .iter_mut()
                .find(|p| p.room == *room && p.event == event)
            {
                p.live |= live;
                p.archive |= !live;
            } else if ev.raw().json().get().len() <= 65536 {
                // Global cap, independent of the number of joined rooms.
                if self.0.len() >= 512 {
                    self.0.pop_front();
                }
                self.0.push_back(Pending {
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
    pub fn clear_page(&mut self, room: &Id) {
        self.0.retain_mut(|p| {
            if &p.room == room {
                p.archive = false;
            }
            p.live || p.archive
        });
    }
    pub fn forget(&mut self, room: &Id, event: Option<&str>) {
        self.0
            .retain(|p| &p.room != room || event.is_some_and(|id| id != p.event));
    }
    pub fn mark(&mut self, room: &Id, session: &str) {
        for p in &mut self.0 {
            if &p.room == room && p.session == session {
                p.ready = true;
            }
        }
    }
    pub fn mark_all(&mut self) {
        for p in &mut self.0 {
            p.ready = true;
        }
    }
    pub fn ready(&self) -> bool {
        self.0.iter().any(|p| p.ready)
    }
    pub async fn retry_one(&mut self, client: &Client, post: &impl Fn(Update)) {
        let Some(i) = self.0.iter().position(|p| p.ready) else {
            return;
        };
        let mut p = self.0.remove(i).unwrap();
        let Some(room) = client.get_room(&p.room) else {
            return;
        };
        if room.state() != RoomState::Joined || !room.encryption_state().is_encrypted() {
            return;
        }
        let decrypted = room.decrypt_event(&p.raw, None).await;
        let Some(ev) = decrypted.ok().filter(|e| e.encryption_info().is_some()) else {
            p.ready = false;
            self.0.push_back(p);
            return;
        };
        if ev.event_id().map(|e| e.as_str()) != Some(p.event.as_str()) {
            return;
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
        assert_eq!(q.0.len(), 2);
        q.clear_page(&a);
        assert_eq!(q.0.len(), 1);
        q.mark(&b, "test");
        q.mark(&a, "other");
        assert!(!q.ready());
        q.mark(&a, "test");
        assert!(q.ready());
        q.forget(&a, Some("$e1"));
        assert!(!q.ready());
    }
    #[test]
    fn ciphertext_cache_is_bounded_and_cleared_on_leave() {
        let a = Id::try_from("!a:example.org").unwrap();
        let mut q = Queue::default();
        for i in 0..515 {
            q.remember(&a, &encrypted(i), true);
        }
        assert_eq!(q.0.len(), 512);
        assert_eq!(q.0[0].event, "$e3");
        q.forget(&a, None);
        assert!(q.0.is_empty());
    }
}
