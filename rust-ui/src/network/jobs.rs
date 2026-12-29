// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use matrix_sdk::{
    media::{MediaFormat, MediaRequestParameters},
    ruma::events::room::MediaSource,
};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MediaKind {
    Image,
    File,
    Audio,
    Voice,
    Video,
}
impl MediaKind {
    pub fn playable(self) -> bool {
        cfg!(unix) && matches!(self, Self::Audio | Self::Voice | Self::Video)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => gettext!("Изображение"),
            Self::File => gettext!("Файл"),
            Self::Voice => gettext!("Голосовое сообщение"),
            Self::Audio => gettext!("Аудио"),
            Self::Video => gettext!("Видео"),
        }
    }
}

#[derive(Clone)]
pub struct Media {
    pub waveform: Vec<f32>,
    pub source: MediaSource,
    pub poster: Option<Box<MediaSource>>,
    pub name: String,
    pub kind: MediaKind,
    #[cfg_attr(windows, allow(dead_code))] // Used by the inline player on Linux.
    pub duration: Option<Duration>,
    pub size: Option<u64>,
}
#[derive(Default, Clone, Copy)]
pub struct Rights {
    pub own: bool,
    pub others: bool,
    pub pin: bool,
}
impl Rights {
    pub fn delete(self, owner: bool) -> bool {
        if owner { self.own } else { self.others }
    }
}
pub enum Action {
    Delete(Vec<Message>),
    Forward(Id, Vec<Message>, bool),
    Edit(String, String),
    Pin(String, bool),
}
impl Action {
    fn confirmation(&self, n: usize) -> Option<String> {
        Some(match self {
            Self::Edit(..) => return None,
            Self::Pin(_, true) => gettext!("Сообщение закреплено").into(),
            Self::Pin(_, false) => gettext!("Сообщение откреплено").into(),
            Self::Forward(..) if n == 1 => gettext!("Сообщение переслано").into(),
            Self::Forward(..) => gettext!("Переслано сообщений — {0}", n),
            Self::Delete(_) if n == 1 => gettext!("Сообщение удалено").into(),
            Self::Delete(_) => gettext!("Удалено сообщений — {0}", n),
        })
    }
}
pub enum Job {
    Action(Action),
    Download(String, Media),
}

pub(super) async fn rights(room: &matrix_sdk::Room) -> Rights {
    let Some(me) = room
        .get_member_no_sync(room.own_user_id())
        .await
        .ok()
        .flatten()
    else {
        return Rights::default();
    };
    Rights {
        own: me.can_redact_own(),
        others: me.can_redact_other(),
        pin: me.can_pin_or_unpin_event(),
    }
}

pub(super) fn status(room: &matrix_sdk::Room) -> Vec<String> {
    room.pinned_event_ids()
        .unwrap_or_default()
        .iter()
        .map(ToString::to_string)
        .collect()
}
const LIMIT: usize = 24 * 1024 * 1024;
pub(super) async fn download(
    client: &Client,
    media: &Media,
    post: &impl Fn(Update),
) -> Option<Vec<u8>> {
    if !matches!(media.source, MediaSource::Encrypted(_))
        || media.size.is_some_and(|s| s > LIMIT as u64)
    {
        return None;
    }
    let req = MediaRequestParameters {
        source: media.source.clone(),
        format: MediaFormat::File,
    };
    let api = client.media();
    let mut request = api.get_media_content(&req, true);
    let mut progress = request.subscribe_to_recv_progress();
    let fut = std::future::IntoFuture::into_future(request);
    tokio::pin!(fut);
    let mut last = 0;
    loop {
        tokio::select! {
        Some(p)=progress.next()=>{
        if p.total>LIMIT||p.current>LIMIT{return None}
        if p.current>=last+65536{last=p.current;post(Update::Progress(p.current,p.total));}
        }
        result=&mut fut=>{
        let bytes=result.ok()?;
        if bytes.len()>LIMIT{return None}
        let _=api.clean().await;
        return Some(bytes)
        }
        }
    }
}

pub(super) async fn execute(
    client: &Client,
    id: &Id,
    job: &Job,
    done: &Cell<usize>,
    post: &impl Fn(Update),
) -> Option<()> {
    let room = encrypted_room(client, id).await?;
    match job {
        Job::Download(event, media) => {
            let bytes = download(client, media, post).await?;
            post(Update::Bytes(id.clone(), event.clone(), bytes));
            done.set(1);
        }
        Job::Action(action) => match action {
            Action::Edit(event, text) => {
                use matrix_sdk::{
                    room::edit::EditedContent,
                    ruma::events::room::message::RoomMessageEventContentWithoutRelation,
                };
                let target = EventId::parse(event).ok()?;
                if text.trim().is_empty() {
                    return None;
                }
                let content = room
                    .make_edit_event(
                        &target,
                        EditedContent::RoomMessage(RoomMessageEventContentWithoutRelation::from(
                            Body::draft(text).content(),
                        )),
                    )
                    .await
                    .ok()?;
                room.send(content).await.ok()?;
                done.set(1);
            }
            Action::Pin(event, pin) => {
                if !rights(&room).await.pin {
                    return None;
                }
                let event = EventId::parse(event).ok()?;
                if *pin {
                    room.pin_event(&event).await.ok()?;
                } else {
                    room.unpin_event(&event).await.ok()?;
                }
                done.set(1);
            }
            Action::Delete(items) => {
                let permissions = rights(&room).await;
                if items
                    .iter()
                    .any(|m| !permissions.delete(m.sender == room.own_user_id().as_str()))
                {
                    return None;
                }
                for item in items {
                    let target = EventId::parse(&item.id).ok()?;
                    room.redact(&target, None, None).await.ok()?;
                    post(Update::Removed(id.clone(), item.id.clone()));
                    done.set(done.get() + 1);
                }
            }
            Action::Forward(dest, items, credit) => {
                if dest == id {
                    return None;
                }
                encrypted_room(client, dest).await?;
                for item in items {
                    if let Some(media) = &item.media {
                        let data = download(client, media, post).await?;
                        let name = crate::paste::safe_name(&media.name);
                        let file =
                            tokio::task::spawn_blocking(move || crate::paste::prepare(name, data))
                                .await
                                .ok()??;
                        upload(
                            client,
                            dest,
                            &[file],
                            Some(item.forward(*credit).to_string()),
                            done,
                            post,
                        )
                        .await?;
                    } else {
                        send(client, dest, &item.forward(*credit), None).await?;
                        done.set(done.get() + 1);
                    }
                }
            }
        },
    }
    Some(())
}
pub(super) fn finish(id: &Id, job: &Job, n: usize, ok: bool, post: &impl Fn(Update)) {
    match job {
        Job::Download(event, _) => post(Update::Downloaded(id.clone(), event.clone(), ok)),
        Job::Action(action) => post(Update::ActionDone(
            id.clone(),
            if ok {
                Ok(action.confirmation(n))
            } else {
                Err(n)
            },
        )),
    }
}

#[test]
fn action_confirmations_distinguish_edits_pins_and_batch_operations() {
    let room = Id::try_from("!room:example.org").unwrap();
    assert_eq!(
        Action::Edit("id".into(), "текст".into()).confirmation(1),
        None
    );
    assert_eq!(
        Action::Pin("id".into(), true).confirmation(1).as_deref(),
        Some("Сообщение закреплено")
    );
    assert_eq!(
        Action::Pin("id".into(), false).confirmation(1).as_deref(),
        Some("Сообщение откреплено")
    );
    let forward = Action::Forward(room, vec![], true);
    assert_eq!(
        forward.confirmation(1).as_deref(),
        Some("Сообщение переслано")
    );
    assert_eq!(
        forward.confirmation(3).as_deref(),
        Some("Переслано сообщений — 3")
    );
    assert_eq!(
        Action::Delete(vec![]).confirmation(1).as_deref(),
        Some("Сообщение удалено")
    );
}
