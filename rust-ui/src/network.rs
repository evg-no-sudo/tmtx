// SPDX-License-Identifier: GPL-3.0-or-later
use crate::profile::{Mode, Profile};
use eframe::egui;
use matrix_sdk::{
    Client, RoomState,
    config::{RequestConfig, SyncSettings},
    reqwest,
    ruma::{
        EventId, OwnedRoomId,
        events::{
            AnySyncMessageLikeEvent as Like, AnySyncTimelineEvent,
            reaction::ReactionEventContent,
            relation::{Annotation, Reply},
            room::{
                message::{MessageType, Relation, RoomMessageEventContent, SyncRoomMessageEvent},
                redaction::SyncRoomRedactionEvent,
            },
        },
    },
};
use std::{sync::mpsc, thread, time::Duration};
use tokio::{
    sync::mpsc as channel,
    time::{sleep, timeout},
};
use zeroize::Zeroizing;

pub type Id = OwnedRoomId;
pub struct Login {
    pub mode: Mode,
    pub server: String,
    pub user: String,
    pub password: Zeroizing<String>,
}

pub fn server(input: &str) -> Option<String> {
    let url = url::Url::parse(input.trim()).ok()?;
    (url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path() == "/")
        .then(|| url.origin().ascii_serialization())
}

pub struct Message {
    pub id: String,
    pub sender: String,
    pub body: String,
    pub reply: Option<String>,
}

pub enum Command {
    Logout,
    Recover(Id, Zeroizing<String>),
    History(Id),
    Send(Id, String, Option<String>),
    React(Id, String, String, Option<String>),
    Read(Id, String),
}

pub enum Update {
    History(Id, Vec<Update>),
    Recovered(usize),
    ReactionDone(Id, bool),
    Reader(Id, String, String),
    Reaction(Id, String, String, String, String),
    Notice(&'static str),
    Identity(String),
    Room(Id, String),
    Left(Id),
    Text(Id, Message),
    Removed(Id, String),
    Sent(Id, Message),
    Failed(Id),
    Online(bool),
    End(&'static str),
}

pub struct Session {
    tx: Option<channel::Sender<Command>>,
    pub events: mpsc::Receiver<Update>,
    task: Option<thread::JoinHandle<()>>,
}

impl Session {
    pub fn start(login: Login, ctx: egui::Context) -> Self {
        let (tx, rx) = channel::channel(8);
        let (out, events) = mpsc::channel();
        let task = thread::spawn(move || {
            let post = |event| {
                if out.send(event).is_ok() {
                    ctx.request_repaint();
                }
            };
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build();
            let status = match runtime {
                Ok(rt) => {
                    let result = rt.block_on(run(login, rx, &post));
                    rt.shutdown_timeout(Duration::from_secs(2));
                    result
                }
                Err(_) => "Не удалось запустить сетевой модуль.",
            };
            post(Update::End(status));
        });
        Self {
            tx: Some(tx),
            events,
            task: Some(task),
        }
    }

    pub fn send(&self, id: Id, text: String, reply: Option<String>) -> bool {
        self.tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(Command::Send(id, text, reply)).is_ok())
    }

    pub fn react(&self, id: Id, target: String, key: String, remove: Option<String>) -> bool {
        self.tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(Command::React(id, target, key, remove)).is_ok())
    }

    pub fn mark_read(&self, id: Id, event: String) -> bool {
        self.tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(Command::Read(id, event)).is_ok())
    }

    pub fn request(&self, cmd: Command) -> bool {
        self.tx.as_ref().is_some_and(|tx| tx.try_send(cmd).is_ok())
    }
    pub fn stop(&mut self) {
        self.tx.take();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

async fn connect(login: Login, profile: &mut Option<Profile>) -> Option<Client> {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let http = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let saved = profile.as_mut().and_then(|p| p.saved.take());
    let url = server(
        saved
            .as_ref()
            .map(|s| s.0.as_str())
            .unwrap_or(&login.server),
    )?;
    let builder = Client::builder()
        .homeserver_url(&url)
        .http_client(http)
        .request_config(RequestConfig::short_retry())
        .with_enable_share_history_on_invite(false);
    let builder = if let Some(p) = profile.as_ref() {
        builder.sqlite_store(&p.db, Some(&p.key))
    } else {
        builder
    };
    let client = builder.build().await.ok()?;
    if let Some((_, session)) = saved {
        client
            .matrix_auth()
            .restore_session(session, Default::default())
            .await
            .ok()?;
        return Some(client);
    }
    client
        .matrix_auth()
        .login_username(login.user.trim(), &login.password)
        .initial_device_display_name("TMTX Rust Preview")
        .send()
        .await
        .ok()?;
    if let Some(p) = profile {
        if p.store(&url, &client.matrix_auth().session()?).is_none() {
            let _ = client.logout().await;
            return None;
        }
    }
    Some(client)
}

async fn history(client: &Client, id: &Id, post: &impl Fn(Update)) -> Option<usize> {
    let room = encrypted_room(client, id).await?;
    if client.encryption().backups().are_enabled().await {
        client
            .encryption()
            .backups()
            .download_room_keys_for_room(id)
            .await
            .ok()?;
    }
    let mut options = matrix_sdk::room::MessagesOptions::backward();
    options.limit = 100u32.into();
    let events = room.messages(options).await.ok()?.chunk;
    let items = std::cell::RefCell::new(Vec::new());
    for ev in events.into_iter().rev() {
        if let Ok(AnySyncTimelineEvent::MessageLike(event)) = ev.raw().deserialize() {
            timeline(id, event, ev.encryption_info().is_some(), &|u| {
                items.borrow_mut().push(u)
            });
        }
    }
    let items = items.into_inner();
    let n = items
        .iter()
        .filter(|u| matches!(u, Update::Text(..)))
        .count();
    post(Update::History(id.clone(), items));
    Some(n)
}

async fn encrypted_room(client: &Client, id: &Id) -> Option<matrix_sdk::Room> {
    let room = client.get_room(id)?;
    if room.state() != RoomState::Joined
        || room.is_space()
        || !room.latest_encryption_state().await.ok()?.is_encrypted()
    {
        return None;
    }
    Some(room)
}

fn content(text: &str, reply: Option<&str>) -> Option<RoomMessageEventContent> {
    let mut body = RoomMessageEventContent::text_plain(text);
    if let Some(target) = reply {
        body.relates_to = Some(Relation::Reply(Reply::with_event_id(
            EventId::parse(target).ok()?,
        )));
    }
    Some(body)
}

async fn react(
    client: &Client,
    id: &Id,
    target: String,
    key: String,
    remove: Option<String>,
    me: &str,
) -> Option<Update> {
    let room = encrypted_room(client, id).await?;
    if let Some(event) = remove {
        room.redact(EventId::parse(&event).ok()?.as_ref(), None, None)
            .await
            .ok()?;
        return Some(Update::Removed(id.clone(), event));
    }
    let annotation = Annotation::new(EventId::parse(&target).ok()?, key.clone());
    let sent = room
        .send(ReactionEventContent::new(annotation))
        .await
        .ok()?;
    Some(Update::Reaction(
        id.clone(),
        sent.response.event_id.to_string(),
        target,
        key,
        me.to_owned(),
    ))
}

async fn send(client: &Client, id: &Id, text: &str, reply: Option<&str>) -> Option<String> {
    let room = encrypted_room(client, id).await?;
    let sent = room.send(content(text, reply)?).await.ok()?;
    sent.encryption_info?;
    Some(sent.response.event_id.to_string())
}

async fn run(
    login: Login,
    mut rx: channel::Receiver<Command>,
    post: &impl Fn(Update),
) -> &'static str {
    let mut profile = if login.mode == Mode::Temporary {
        None
    } else {
        let Some(p) = Profile::open(login.mode) else {
            return "Профиль занят или недоступен. Проверьте связку ключей и сохранённый сеанс.";
        };
        Some(p)
    };
    let Ok(Some(client)) = timeout(Duration::from_secs(60), connect(login, &mut profile)).await
    else {
        return "Не удалось войти. Проверьте адрес HTTPS, сеть и данные входа.";
    };
    let me = client.user_id().unwrap().to_string();
    post(Update::Identity(me.clone()));
    let mut settings = SyncSettings::default().timeout(Duration::from_secs(25));
    let mut online = false;
    let mut delay = 0;
    'session: loop {
        let next = settings.clone();
        let pause = delay;
        let sync = async {
            if pause != 0 {
                sleep(Duration::from_secs(pause)).await;
            }
            client.sync_once(next).await
        };
        tokio::pin!(sync);
        let result = loop {
            tokio::select! {
                result = &mut sync => break result,
                cmd = rx.recv() => {
                    let (id, body, reply) = match cmd {
                        None if profile.is_some()=>return "Сеанс сохранён.",
                        None|Some(Command::Logout) => break 'session,
                        Some(Command::Recover(id,key))=>{
                            let ok=matches!(timeout(Duration::from_secs(60),client.encryption().recovery().recover(&key)).await,Ok(Ok(())));
                            drop(key);
                            if !ok{post(Update::Notice("Не удалось восстановить ключи. Проверьте ключ или фразу."));continue}
                            match timeout(Duration::from_secs(60),history(&client,&id,post)).await{
                                Ok(Some(n))=>post(Update::Recovered(n)),
                                _=>post(Update::Notice("Ключи импортированы. Повторите загрузку истории.")),
                            }
                            continue;
                        }
                        Some(Command::History(id))=>{
                            match timeout(Duration::from_secs(60),history(&client,&id,post)).await{
                                Ok(Some(n))=>post(Update::Recovered(n)),
                                _=>post(Update::Notice("История недоступна")),
                            }
                            continue;
                        }
                        Some(Command::Read(id,event)) => {
                            use matrix_sdk::ruma::{EventId, api::client::receipt::create_receipt::v3::ReceiptType, events::receipt::ReceiptThread};
                            let receipt = async {
                                let room = client.get_room(&id)?;
                                if room.state() != RoomState::Joined || !room.encryption_state().is_encrypted() { return None; }
                                room.send_single_receipt(ReceiptType::Read,ReceiptThread::Unthreaded,EventId::parse(event).ok()?).await.ok()
                            };
                            let ok = matches!(timeout(Duration::from_secs(12),receipt).await, Ok(Some(_)));
                            post(Update::Notice(if ok {"Публичная отметка отправлена"} else {"Ошибка отправки отметки"}));
                            continue;
                        }
                        Some(Command::React(id,target,key,remove)) => {
                            let result=timeout(Duration::from_secs(20),react(&client,&id,target,key,remove,&me)).await;
                            let ok=if let Ok(Some(update))=result {post(update);true} else {false};
                            post(Update::ReactionDone(id,ok));
                            continue;
                        }
                        Some(Command::Send(id,body,reply)) => (id,body,reply),
                    };
                    match timeout(Duration::from_secs(40), send(&client, &id, &body, reply.as_deref())).await {
                        Ok(Some(event)) => post(Update::Sent(id, Message {
                            id: event, sender: me.clone(), body, reply,
                        })),
                        _ => post(Update::Failed(id)),
                    }
                }
            }
        };
        let Ok(batch) = result else {
            if online || delay == 0 {
                post(Update::Online(false));
            }
            online = false;
            delay = (delay * 2).clamp(2, 60);
            continue;
        };
        delay = 0;
        settings = SyncSettings::default().token(batch.next_batch);
        for id in batch.rooms.left.into_keys() {
            post(Update::Left(id));
        }
        for (id, update) in batch.rooms.joined {
            let Some(room) = client.get_room(&id) else {
                continue;
            };
            if room.is_space() || !room.encryption_state().is_encrypted() {
                post(Update::Left(id));
                continue;
            }
            let title = room
                .display_name()
                .await
                .map(|n| n.to_string())
                .unwrap_or_else(|_| id.to_string());
            post(Update::Room(id.clone(), title));
            for item in update.ephemeral {
                if let Ok(event) = item.deserialize() {
                    ephemeral(&id, event, post);
                }
            }
            for ev in update.timeline.events {
                let raw = ev.raw();
                let Ok(AnySyncTimelineEvent::MessageLike(event)) = raw.deserialize() else {
                    continue;
                };
                timeline(&id, event, ev.encryption_info().is_some(), post);
            }
        }
        if !online {
            post(Update::Online(true));
            online = true;
        }
    }
    match timeout(Duration::from_secs(12), client.logout()).await {
        Ok(Ok(())) => {
            drop(client);
            if let Some(p) = profile {
                if p.clear().is_none() {
                    return "Сеанс закрыт, но не удалось удалить локальные данные.";
                }
            }
            "Сеанс завершён."
        }
        _ => "Сервер не подтвердил выход. Завершите сеанс TMTX Rust Preview на другом устройстве.",
    }
}

#[test]
fn https_only() {
    assert_eq!(
        server("https://example.org:8448/").as_deref(),
        Some("https://example.org:8448")
    );
    for s in [
        "http://example.org",
        "https://u:p@example.org",
        "https://example.org/?q",
        "https://example.org/a",
    ] {
        assert!(server(s).is_none());
    }
}

fn ephemeral(
    id: &Id,
    item: matrix_sdk::ruma::events::AnySyncEphemeralRoomEvent,
    post: &impl Fn(Update),
) {
    use matrix_sdk::ruma::events::{
        AnySyncEphemeralRoomEvent,
        receipt::{ReceiptThread, ReceiptType},
    };
    if let AnySyncEphemeralRoomEvent::Receipt(ev) = item {
        for (event, receipts) in ev.content {
            if let Some(users) = receipts.get(&ReceiptType::Read) {
                for (user, receipt) in users {
                    if matches!(
                        receipt.thread,
                        ReceiptThread::Main | ReceiptThread::Unthreaded
                    ) {
                        post(Update::Reader(
                            id.clone(),
                            user.to_string(),
                            event.to_string(),
                        ));
                    }
                }
            }
        }
    }
}

fn timeline(id: &Id, event: Like, encrypted: bool, post: &impl Fn(Update)) {
    match event {
        Like::Reaction(matrix_sdk::ruma::events::reaction::SyncReactionEvent::Original(
            reaction,
        )) => {
            let relation = reaction.content.relates_to;
            post(Update::Reaction(
                id.clone(),
                reaction.event_id.to_string(),
                relation.event_id.to_string(),
                relation.key,
                reaction.sender.to_string(),
            ));
        }
        Like::RoomRedaction(SyncRoomRedactionEvent::Original(redaction)) => {
            if let Some(target) = redaction.content.redacts.or(redaction.redacts) {
                post(Update::Removed(id.clone(), target.to_string()));
            }
        }
        Like::RoomMessage(SyncRoomMessageEvent::Original(msg)) if encrypted => {
            let reply = match msg.content.relates_to {
                Some(Relation::Reply(r)) => Some(r.in_reply_to.event_id.to_string()),
                Some(Relation::Replacement(_)) => return,
                _ => None,
            };
            if let MessageType::Text(text) = msg.content.msgtype {
                post(Update::Text(
                    id.clone(),
                    Message {
                        id: msg.event_id.to_string(),
                        sender: msg.sender.to_string(),
                        body: text.body,
                        reply,
                    },
                ));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::ruma::exports::serde_json::from_str;
    use std::cell::RefCell;

    #[test]
    fn reply_round_trip() {
        use matrix_sdk::ruma::exports::serde_json::{from_value, json};
        assert!(content("answer", Some("invalid")).is_none());
        let data = json!({"type":"m.room.message","content":content("answer",Some("$target")).unwrap(),"sender":"@a:example.org","origin_server_ts":3,"event_id":"$response"});
        assert_eq!(
            data["content"]["m.relates_to"]["m.in_reply_to"]["event_id"],
            "$target"
        );
        let room = Id::try_from("!r:example.org").unwrap();
        let result = RefCell::new(None);
        timeline(&room, from_value(data).unwrap(), true, &|event| {
            *result.borrow_mut() = Some(event)
        });
        assert!(
            matches!(result.into_inner(),Some(Update::Text(_,Message{reply:Some(target),body,..})) if target=="$target" && body=="answer")
        );
    }

    #[test]
    fn only_public_main_receipts() {
        let room = Id::try_from("!r:example.org").unwrap();
        let data = r#"{"type":"m.receipt","content":{"$test":{
            "m.read":{"@public:example.org":{"ts":1},"@thread:example.org":{"thread_id":"$elsewhere"}},
            "m.read.private":{"@private:example.org":{"ts":2}}
        }}}"#;
        let users = RefCell::new(Vec::new());
        ephemeral(&room, from_str(data).unwrap(), &|event| {
            if let Update::Reader(_, user, _) = event {
                users.borrow_mut().push(user);
            }
        });
        assert_eq!(users.into_inner(), ["@public:example.org"]);
    }

    #[test]
    fn reaction_identity_and_plaintext_filter() {
        let room = Id::try_from("!r:example.org").unwrap();
        let msg = r#"{"type":"m.room.message","content":{"msgtype":"m.text","body":"plain"},"sender":"@a:example.org","origin_server_ts":3,"event_id":"$original"}"#;
        let reaction = r#"{"type":"m.reaction","content":{"m.relates_to":{"rel_type":"m.annotation","event_id":"$original","key":"👍"}},"sender":"@b:example.org","origin_server_ts":5,"event_id":"$reaction"}"#;
        let updates = RefCell::new(Vec::new());
        for raw in [msg, reaction] {
            timeline(&room, from_str(raw).unwrap(), false, &|event| {
                updates.borrow_mut().push(event)
            });
        }
        let updates = updates.into_inner();
        assert_eq!(updates.len(), 1);
        assert!(
            matches!(&updates[0],Update::Reaction(_,_,target,key,user) if target == "$original" && key=="👍" && user=="@b:example.org")
        );
    }
}
