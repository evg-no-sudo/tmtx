// SPDX-License-Identifier: GPL-3.0-or-later
//! The SDK owns the per-room FIFO and reuses the same Matrix transaction on
//! retry. Only the local store write is awaited by the command dispatcher.
use super::*;
use matrix_sdk::{
    ruma::events::AnyMessageLikeEventContent,
    send_queue::{LocalEcho, LocalEchoContent, RoomSendQueueUpdate as Change, SendQueueUpdate},
};
use std::collections::BTreeSet;

fn destination(client: &Client, id: &Id) -> Option<matrix_sdk::Room> {
    let room = client.get_room(id)?;
    // The sync state is available offline. The SDK checks the latest
    // encryption state again when actually sending the event.
    (room.state() == RoomState::Joined
        && !room.is_space()
        && room.encryption_state().is_encrypted())
    .then_some(room)
}

fn outgoing(msg: &Message) -> Option<RoomMessageEventContent> {
    let mut text = content(&msg.body, msg.reply.as_deref())?;
    if !msg.mentions.is_empty() {
        let ids = msg
            .mentions
            .iter()
            .map(matrix_sdk::ruma::UserId::parse)
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        text = text.add_mentions(matrix_sdk::ruma::events::Mentions::with_user_ids(ids));
    }
    Some(text)
}

pub(super) async fn enqueue(client: &Client, id: Id, msg: Message) -> Update {
    let queued = async {
        let room = destination(client, &id)?;
        let text = outgoing(&msg)?;
        let handle = room
            .send_queue()
            .send(AnyMessageLikeEventContent::RoomMessage(text))
            .await
            .ok()?;
        Some(handle.transaction_id().to_string())
    }
    .await;
    match queued {
        Some(txn) => Update::Queued(id, msg.id, txn),
        None => Update::Failed(id, msg.id),
    }
}

pub(super) async fn resolve(client: &Client, id: &Id, txn: &str, discard: bool) -> Option<()> {
    let queue = destination(client, id)?.send_queue();
    let (items, _) = queue.subscribe().await.ok()?;
    for item in items {
        if item.transaction_id.as_str() == txn
            && let LocalEchoContent::Event {
                send_handle,
                send_error,
                ..
            } = item.content
            && (discard || send_error.is_some())
        {
            if discard {
                send_handle.abort().await.ok()?.then_some(())?;
            } else {
                send_handle.unwedge().await.ok()?;
            }
            queue.set_enabled(true);
            return Some(());
        }
    }
    None
}

#[derive(Default)]
pub(super) struct Outbox {
    paused: BTreeSet<Id>,
}

impl Outbox {
    pub fn paused(&self) -> bool {
        !self.paused.is_empty()
    }

    pub fn resume(&mut self, client: &Client) {
        for id in std::mem::take(&mut self.paused) {
            if let Some(room) = destination(client, &id) {
                room.send_queue().set_enabled(true);
            }
        }
    }

    pub async fn restore(&mut self, client: &Client, me: &str, post: &impl Fn(Update)) {
        let Ok(rooms) = client.send_queue().local_echoes().await else {
            post(Update::Error(gettext!(
                "Не удалось загрузить очередь отправки."
            )));
            return;
        };
        for (id, items) in rooms {
            let Some(room) = destination(client, &id) else {
                continue;
            };
            for item in items {
                if let Some(update) = echo(id.clone(), item, me, false) {
                    post(update);
                }
            }
            room.send_queue().set_enabled(true);
        }
    }

    pub fn changed(&mut self, change: SendQueueUpdate, me: &str, post: &impl Fn(Update)) {
        let id = change.room_id;
        match change.update {
            Change::NewLocalEvent(item) => {
                if let Some(update) = echo(id, item, me, true) {
                    post(update);
                }
            }
            Change::ReplacedLocalEvent {
                transaction_id,
                new_content,
            } => {
                if let Ok(AnyMessageLikeEventContent::RoomMessage(text)) = new_content.deserialize()
                    && let Some((_, Some(media))) = message_parts(text.msgtype, false)
                {
                    post(Update::FileReady(id, transaction_id.to_string(), media));
                }
            }
            Change::SentEvent {
                transaction_id,
                event_id,
            } => post(Update::Sent(
                id,
                transaction_id.to_string(),
                event_id.to_string(),
            )),
            Change::SendError {
                is_recoverable: true,
                ..
            } => {
                self.paused.insert(id);
            }
            Change::SendError { transaction_id, .. } => {
                post(Update::Failed(id, transaction_id.to_string()))
            }
            Change::CancelledLocalEvent { transaction_id } => {
                post(Update::Discarded(id, transaction_id.to_string()))
            }
            Change::RetryEvent { transaction_id } => {
                post(Update::Retrying(id, transaction_id.to_string()))
            }
            _ => {}
        }
    }
}

// Text already has a local bubble from the composer. For attachments we
// display the SDK echo after the user's confirmation and the local cache write.
fn echo(id: Id, item: LocalEcho, me: &str, files_only: bool) -> Option<Update> {
    let LocalEchoContent::Event {
        serialized_event,
        send_error,
        send_handle,
    } = item.content
    else {
        return None;
    };
    let AnyMessageLikeEventContent::RoomMessage(text) = serialized_event.deserialize().ok()? else {
        return None;
    };
    if files_only && matches!(text.msgtype, MessageType::Text(_)) {
        return None;
    }
    let reply = match text.relates_to {
        Some(Relation::Reply(r)) => Some(r.in_reply_to.event_id.to_string()),
        _ => None,
    };
    let (body, media) = message_parts(text.msgtype, reply.is_some())?;
    Some(Update::Restored(
        id,
        Message {
            id: item.transaction_id.to_string(),
            body,
            media,
            reply,
            sender: me.to_owned(),
            mentions: text
                .mentions
                .into_iter()
                .flat_map(|m| m.user_ids)
                .map(|id| id.to_string())
                .collect(),
            time: message_time(send_handle.created_at),
        },
        send_error.is_some(),
    ))
}

// Upload progress is only broadcast on the room-specific channel.
pub(super) struct Batch {
    updates: tokio::sync::broadcast::Receiver<Change>,
    pending: std::collections::BTreeMap<String, u8>,
}
impl Batch {
    pub fn len(&self) -> usize {
        self.pending.len()
    }
    pub async fn progress(mut self, id: Id, post: &impl Fn(Update)) {
        while !self.pending.is_empty() {
            match self.updates.recv().await {
                Ok(Change::MediaUpload {
                    related_to,
                    progress,
                    ..
                }) if progress.total > 0 => {
                    if let Some(prev) = self.pending.get_mut(related_to.as_str()) {
                        let percent =
                            (progress.current.saturating_mul(100) / progress.total).min(100) as u8;
                        if *prev != percent {
                            *prev = percent;
                            post(Update::FileProgress(
                                id.clone(),
                                related_to.to_string(),
                                percent,
                            ));
                        }
                    }
                }
                Ok(
                    Change::SentEvent { transaction_id, .. }
                    | Change::CancelledLocalEvent { transaction_id },
                ) => {
                    self.pending.remove(transaction_id.as_str());
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }
}

pub(super) async fn enqueue_files(client: &Client, id: &Id, files: Vec<Upload>) -> Option<Batch> {
    let queue = destination(client, id)?.send_queue();
    let (_, updates) = queue.subscribe().await.ok()?;
    let mut pending = std::collections::BTreeMap::new();
    for file in files {
        let config = matrix_sdk::attachment::AttachmentConfig::new().info(attachment_info(&file));
        let Ok(handle) = queue
            .send_attachment(
                file.name,
                file.mime,
                std::sync::Arc::unwrap_or_clone(file.data),
                config,
            )
            .await
        else {
            break;
        };
        pending.insert(handle.transaction_id().to_string(), 0);
    }
    Some(Batch { updates, pending })
}

#[test]
fn explicit_mentions_survive_the_matrix_reply_envelope() {
    let user = matrix_sdk::ruma::UserId::parse("@user:example.org").unwrap();
    let label = "@Анна <A> & Б";
    let tag = crate::mentions::Tag {
        range: 0..label.len(),
        user,
    };
    let (body, mentions) = Body::with_mentions(label, &[tag]);
    let msg = Message {
        id: "test".into(),
        sender: "@me:example.org".into(),
        time: String::new(),
        reply: Some("$question".into()),
        media: None,
        body,
        mentions,
    };
    let value = matrix_sdk::ruma::exports::serde_json::to_value(outgoing(&msg).unwrap()).unwrap();
    assert_eq!(value["m.mentions"]["user_ids"][0], "@user:example.org");
    assert_eq!(
        value["m.relates_to"]["m.in_reply_to"]["event_id"],
        "$question"
    );
    assert_eq!(value["body"], label);
    assert_eq!(
        value["formatted_body"],
        r#"<a href="https://matrix.to/#/@user:example.org">@Анна &lt;A&gt; &amp; Б</a>"#
    );
}
