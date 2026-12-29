// SPDX-License-Identifier: GPL-3.0-or-later
mod bridge;
mod classic;
mod leave;
mod rtc;
mod ui;
use crate::network::Id;
use matrix_sdk::{Client, Room, RoomState, ruma::exports::serde_json::Value};
use std::{future::Future, pin::Pin};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep_until},
};
pub use ui::Panel;

type Result<T> = std::result::Result<T, &'static str>;

pub enum Action {
    Rtc(Id, rtc::Options),
    DeclineRtc(Id, matrix_sdk::ruma::OwnedEventId),
    Classic(Id, bool),
    Answer(Id, String, bool),
    Reject(Id, String),
    End,
}
pub enum Status {
    Incoming(Id, String, bool),
    Active(Id),
    Done(&'static str),
    Failed(&'static str),
    RoomCall(Id, bool),
    Ring(Id, matrix_sdk::ruma::OwnedEventId, Instant),
}
struct Pending {
    room: Id,
    peer: String,
    invite: classic::Invite,
}
struct Active {
    room: Id,
    signals: Option<mpsc::Sender<Value>>,
    classic: bool,
    task: Pin<Box<dyn Future<Output = Result<()>>>>,
}

#[derive(Default)]
pub struct Manager {
    pending: Option<Pending>,
    active: Option<Active>,
}

async fn peer(room: &Room) -> Option<String> {
    // Full /sync responses can omit the member count. Never infer a DM
    // from m.direct alone: check the joined members in the local SDK store.
    if !matches!(room.joined_members_count(), 0 | 2) {
        return None;
    }
    let targets = room.direct_targets();
    let mut peers = targets
        .iter()
        .filter_map(|u| u.as_user_id())
        .filter(|u| *u != room.own_user_id());
    let other = peers.next()?;
    if peers.next().is_some() {
        return None;
    }
    let joined = room.joined_user_ids().await.ok()?;
    (joined.len() == 2
        && joined.iter().any(|u| u == room.own_user_id())
        && joined.iter().any(|u| u == other))
    .then(|| other.to_string())
}

impl Manager {
    pub fn clear(&mut self, room: &Id) -> Option<Status> {
        if self.pending.as_ref().is_some_and(|p| &p.room == room)
            || self.active.as_ref().is_some_and(|a| &a.room == room)
        {
            *self = Self::default();
            return Some(Status::Done(gettext!("Звонок завершён.")));
        }
        None
    }

    pub async fn event(&mut self, room: &Room, ty: &str, event: Value) -> Option<Status> {
        let id = room.room_id();
        let other = peer(room).await?;
        let c = &event["content"];
        if event["sender"] == room.own_user_id().as_str() {
            if self
                .pending
                .as_ref()
                .is_some_and(|p| p.room == id && c["call_id"] == p.invite.id)
                && matches!(ty, "m.call.answer" | "m.call.reject" | "m.call.hangup")
            {
                self.pending = None;
                return Some(Status::Done(gettext!("Ответ с другого устройства.")));
            }
            return None;
        }
        if event["sender"] != other {
            return None;
        }
        let now = chrono::Utc::now().timestamp_millis() as u64;
        let age = event["unsigned"]["age"].as_u64().unwrap_or_else(|| {
            now.saturating_sub(event["origin_server_ts"].as_u64().unwrap_or_default())
        });
        if matches!(
            ty,
            "m.rtc.notification" | "org.matrix.msc4075.rtc.notification"
        ) {
            if self.pending.is_some() || self.active.is_some() || c["notification_type"] != "ring" {
                return None;
            }
            let lifetime = c["lifetime"].as_u64()?.min(90_000);
            if age >= lifetime {
                return None;
            }
            let key = matrix_sdk::ruma::EventId::parse(event["event_id"].as_str()?).ok()?;
            return Some(Status::Ring(
                id.to_owned(),
                key,
                Instant::now() + std::time::Duration::from_millis(lifetime - age),
            ));
        }
        if let Some(active) = &self.active {
            if active.room == id
                && active.classic
                && let Some(tx) = &active.signals
            {
                let _ = tx.try_send(event);
            }
            return None;
        }
        if let Some(p) = &mut self.pending {
            if p.room == id
                && p.peer == other
                && c["call_id"] == p.invite.id
                && (p.invite.party.is_none() || p.invite.party.as_deref() == c["party_id"].as_str())
            {
                match ty {
                    "m.call.candidates" if p.invite.candidates.len() < 64 => {
                        p.invite.candidates.push(c.clone())
                    }
                    "m.call.hangup" => {
                        self.pending = None;
                        return Some(Status::Done(gettext!("Вызов завершён.")));
                    }
                    _ => {}
                }
            }
        } else if ty == "m.call.invite" {
            let invite = classic::Invite::parse(c, room.own_user_id().as_str(), age)?;
            let status = Status::Incoming(id.to_owned(), invite.id.clone(), invite.video);
            self.pending = Some(Pending {
                room: id.to_owned(),
                peer: other,
                invite,
            });
            return Some(status);
        }
        None
    }

    pub async fn command(&mut self, client: &Client, action: Action) -> Option<Status> {
        if let Some(a) = &mut self.active {
            if matches!(action, Action::End) {
                if a.signals.take().is_none() {
                    self.active = None;
                    return Some(Status::Done(gettext!("Звонок завершён.")));
                }
            }
            return None;
        }
        let id = match &action {
            Action::DeclineRtc(id, _)
            | Action::Rtc(id, ..)
            | Action::Classic(id, ..)
            | Action::Answer(id, ..)
            | Action::Reject(id, ..) => id.clone(),
            Action::End => return None,
        };
        let invalid = Some(Status::Failed(gettext!("Звонок недоступен в этом чате.")));
        let Some(room) = client
            .get_room(&id)
            .filter(|r| r.state() == RoomState::Joined && r.encryption_state().is_encrypted())
        else {
            return invalid;
        };
        if let Action::DeclineRtc(_, key) = action {
            if self.pending.is_some() {
                return None;
            }
            self.active = Some(Active {
                room: id,
                classic: false,
                signals: None,
                task: Box::pin(async move {
                    let decline =
                        matrix_sdk::ruma::events::rtc::decline::RtcDeclineEventContent::new(key);
                    tokio::time::timeout(std::time::Duration::from_secs(8), async {
                        room.send(decline).await
                    })
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .map(|_| ())
                    .ok_or(gettext!("Не удалось отклонить звонок."))
                }),
            });
            return None;
        }
        let (tx, rx) = mpsc::channel(64);
        let classic = !matches!(action, Action::Rtc(..));
        let task: Pin<Box<dyn Future<Output = Result<()>>>> = match action {
            Action::Rtc(_, options) if self.pending.is_none() => {
                Box::pin(rtc::run(room, options, rx))
            }
            Action::Classic(_, _) | Action::Answer(..) | Action::Reject(..) => {
                let Some(other) = peer(&room).await else {
                    return invalid;
                };
                let (video, call_id, invite) = match action {
                    Action::Classic(_, video) if self.pending.is_none() => {
                        let Ok(key) = bridge::random() else {
                            return invalid;
                        };
                        (video, key, None)
                    }
                    Action::Answer(_, ref key, _) | Action::Reject(_, ref key) => {
                        let Some(p) = self.pending.as_ref() else {
                            return None;
                        };
                        if p.room != id || p.invite.id != *key || p.peer != other {
                            return None;
                        }
                        let invite = self.pending.take().unwrap().invite;
                        if Instant::now() >= invite.expires {
                            return Some(Status::Done(gettext!("Время вызова истекло.")));
                        }
                        if let Action::Answer(_, _, video) = action {
                            (video && invite.video, invite.id.clone(), Some(invite))
                        } else {
                            self.active = Some(Active {
                                room: id,
                                signals: None,
                                classic: true,
                                task: Box::pin(classic::reject(room, invite)),
                            });
                            return Some(Status::Done(gettext!("Вызов отклонён.")));
                        }
                    }
                    _ => return None,
                };

                Box::pin(
                    classic::Call {
                        id: call_id,
                        peer: other,
                        video,
                        invite,
                    }
                    .run(room, rx),
                )
            }
            _ => return None,
        };
        self.active = Some(Active {
            room: id.clone(),
            signals: Some(tx),
            classic,
            task,
        });
        Some(Status::Active(id))
    }

    pub async fn poll(&mut self) -> Status {
        if let Some(a) = &mut self.active {
            let result = (&mut a.task).await;
            self.active = None;
            match result {
                Ok(()) => Status::Done(gettext!("Звонок завершён.")),
                Err(reason) => Status::Failed(reason),
            }
        } else if let Some(p) = &self.pending {
            sleep_until(p.invite.expires).await;
            self.pending = None;
            Status::Done(gettext!("Пропущенный звонок."))
        } else {
            std::future::pending().await
        }
    }
}
