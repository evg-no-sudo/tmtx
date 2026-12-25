// SPDX-License-Identifier: GPL-3.0-or-later
mod backfill;
mod jobs;
use crate::profile::{Mode, Profile};
use crate::retry::Queue;
use crate::verification;
use eframe::egui;
use futures_util::StreamExt;
pub use jobs::{Action, Job, Media, Rights};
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
use std::cell::RefCell;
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

#[derive(Clone)]
pub struct Message {
    pub media: Option<Box<Media>>,
    pub time: String,
    pub id: String,
    pub sender: String,
    pub body: String,
    pub reply: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Context(String),
    Resume,
    Recent,
    Older(String),
    Newer(String),
}

impl Page {
    pub fn cursor(&self) -> Option<&str> {
        match self {
            Self::Context(_) | Self::Recent | Self::Resume => None,
            Self::Older(v) | Self::Newer(v) => Some(v),
        }
    }
}

#[derive(Clone)]
pub struct Upload {
    pub name: String,
    pub data: std::sync::Arc<Vec<u8>>,
    pub mime: mime::Mime,
    pub dimensions: Option<(u32, u32)>,
}
pub enum Command {
    Find(u64, String, Vec<Id>),
    ClearIndex,
    AutoIndex(bool),
    Job(Id, Job),
    Cancel,
    Upload(Id, Vec<Upload>),
    Verify,
    Logout,
    Recover(Id, Zeroizing<String>),
    History(Id, Page),
    Send(Id, String, Option<String>),
    React(Id, String, String, Option<String>),
    Read(Id, String),
}

pub enum Update {
    Hits(u64, Vec<crate::search::Hit>),
    IndexFailed,
    Backfill(bool, String),
    Alert,
    Quiet(Id),
    Progress(usize, usize),
    Bytes(Id, String, Vec<u8>),
    Downloaded(Id, String, bool),
    ActionDone(Id, usize, bool),
    Access(Id, Rights, Vec<String>),
    Edited(Id, String, String, String, String, u64),
    Uploaded(Id, usize),
    Space(Id, String, Vec<Id>),
    Flags(Id, bool, u64),
    Verification(verification::Dialog),
    History(Id, Page, Option<String>, Vec<Update>),
    Undecrypted(Id, String),
    Resolved(Id, String, Option<Box<Update>>),
    HistoryFailed(Id, &'static str),
    ReactionDone(Id, bool),
    Reader(Id, String, String),
    Reaction(Id, String, String, String, String),
    Notice(&'static str),
    Identity(String, String),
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
    #[cfg(test)]
    pub fn fixture() -> (Self, channel::Receiver<Command>) {
        let (tx, rx) = channel::channel(8);
        let (_, events) = mpsc::channel();
        (
            Self {
                tx: Some(tx),
                events,
                task: None,
            },
            rx,
        )
    }

    pub fn start(login: Login, _ctx: egui::Context) -> Self {
        let (tx, rx) = channel::channel(8);
        let (out, events) = mpsc::channel();
        let task = thread::spawn(move || {
            let post = |event| {
                if out.send(event).is_ok() {
                    crate::desktop::wake();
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
    let policy = matrix_sdk::media::MediaRetentionPolicy::new()
        .with_max_cache_size(Some(128 * 1024 * 1024))
        .with_max_file_size(Some(25 * 1024 * 1024));
    client
        .media()
        .set_media_retention_policy(policy)
        .await
        .ok()?;
    client.media().clean().await.ok()?;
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

async fn history(
    queue: &RefCell<Queue>,
    client: &Client,
    id: &Id,
    page: Page,
    post: &impl Fn(Update),
) -> Option<usize> {
    let room = encrypted_room(client, id).await?;
    if page == Page::Recent && client.encryption().backups().are_enabled().await {
        client
            .encryption()
            .backups()
            .download_room_keys_for_room(id)
            .await
            .ok()?;
    }
    let (events, next) = if let Page::Context(target) = &page {
        let eid = EventId::parse(target).ok()?;
        let response = room
            .event_with_context(&eid, true, 40u32.into(), None)
            .await
            .ok()?;
        let event = response.event?;
        if event.raw().get_field::<String>("event_id").ok()?? != *target {
            return None;
        }
        let mut events = response.events_before;
        events.reverse();
        events.push(event);
        events.extend(response.events_after);
        (events, response.prev_batch_token.filter(|s| !s.is_empty()))
    } else {
        let mut options = matrix_sdk::room::MessagesOptions::backward();
        options.limit = if page == Page::Resume { 20u32 } else { 100u32 }.into();
        options.from = page.cursor().map(str::to_owned);
        let response = room.messages(options).await.ok()?;
        let next = response
            .end
            .filter(|t| !t.is_empty() && Some(t.as_str()) != page.cursor() && t != &response.start);
        let mut events = response.chunk;
        events.reverse();
        (events, next)
    };
    queue.borrow_mut().clear_page(id);
    let items = std::cell::RefCell::new(Vec::new());
    for ev in events {
        if ev.kind.is_utd() {
            if let Some(u) = queue.borrow_mut().remember(id, &ev, page == Page::Resume) {
                items.borrow_mut().push(u);
            }
            continue;
        }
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
    post(Update::History(id.clone(), page, next, items));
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

async fn upload(
    client: &Client,
    id: &Id,
    files: &[Upload],
    done: &std::cell::Cell<usize>,
    post: &impl Fn(Update),
) -> Option<()> {
    use matrix_sdk::attachment::{AttachmentConfig, AttachmentInfo, BaseFileInfo, BaseImageInfo};
    for file in files.iter().cloned() {
        let size = u32::try_from(file.data.len()).ok().map(Into::into);
        let info = match file.dimensions {
            Some((w, h)) => AttachmentInfo::Image(BaseImageInfo {
                width: Some(w.into()),
                height: Some(h.into()),
                size,
                ..Default::default()
            }),
            None => AttachmentInfo::File(BaseFileInfo { size }),
        };
        let request = async {
            let room = encrypted_room(client, id).await?;
            let progress =
                matrix_sdk::SharedObservable::<matrix_sdk::TransmissionProgress>::default();
            let mut rx = progress.subscribe();
            let fut = std::future::IntoFuture::into_future(
                room.send_attachment(
                    file.name.clone(),
                    &file.mime,
                    std::sync::Arc::unwrap_or_clone(file.data),
                    AttachmentConfig::new().info(info),
                )
                .with_send_progress_observable(progress),
            );
            tokio::pin!(fut);
            let mut last = 0;
            loop {
                tokio::select! {
                    Some(p)=rx.next()=>{if p.current>=last+65536{last=p.current;post(Update::Progress(p.current,p.total));}},
                    result=&mut fut=>break result.ok()
                }
            }
        };
        let response = timeout(Duration::from_secs(120), request).await.ok()??;
        let _ = response;
        done.set(done.get() + 1);
    }
    Some(())
}

async fn fetch_history(
    queue: &RefCell<Queue>,
    client: &Client,
    id: Id,
    page: Page,
    key: Option<Zeroizing<String>>,
    post: &impl Fn(Update),
) {
    let recovering = key.is_some();
    if let Some(key) = key {
        let ok = matches!(
            timeout(
                Duration::from_secs(60),
                client.encryption().recovery().recover(&key)
            )
            .await,
            Ok(Ok(()))
        );
        if !ok {
            post(Update::HistoryFailed(
                id,
                "Не удалось восстановить ключи. Проверьте ключ или фразу.",
            ));
            return;
        }
    }
    if !matches!(
        timeout(
            Duration::from_secs(60),
            history(queue, client, &id, page, post)
        )
        .await,
        Ok(Some(_))
    ) {
        let reason = if recovering {
            "Ключи импортированы. Повторите загрузку истории."
        } else {
            "История недоступна. Повторите попытку."
        };
        post(Update::HistoryFailed(id, reason));
    }
}

async fn run(
    login: Login,
    mut rx: channel::Receiver<Command>,
    post: &impl Fn(Update),
) -> &'static str {
    let mut profile = if login.mode == Mode::Temporary {
        None
    } else {
        let p = match Profile::open(login.mode) {
            Ok(profile) => profile,
            Err(reason) => return reason,
        };
        Some(p)
    };
    let Ok(Some(client)) = timeout(Duration::from_secs(60), connect(login, &mut profile)).await
    else {
        return "Не удалось войти. Проверьте адрес HTTPS, сеть и данные входа.";
    };
    let (results, mut found) = channel::unbounded_channel();
    let index = crate::search::Worker::new(profile.as_ref(), results);
    let post = &|u| {
        index.observe(&u);
        post(u);
    };
    let me = client.user_id().unwrap().to_string();
    post(Update::Identity(
        me.clone(),
        client.device_id().unwrap().to_string(),
    ));
    // The UI starts empty even when the SDK has a persisted sync cursor.
    // Request a snapshot once so quiet rooms and recent messages reappear.
    let mut settings = SyncSettings::default()
        .token(matrix_sdk::config::SyncToken::NoToken)
        .timeout(Duration::from_secs(25));
    let queue = RefCell::new(Queue::default());
    let mut keys = client.encryption().room_keys_received_stream().await;
    {
        let (verification_tx, requests) = verification::listen(&client);
        let verification = verification::serve(&client, requests, post);
        tokio::pin!(verification);
        let started = chrono::Utc::now().timestamp_millis().max(0) as u64;
        let mut snapshot = true;
        let mut auto = index.enabled().await;
        let start_scan = || Box::pin(backfill::run(&client, &index, profile.is_none(), post));
        let mut scan = None;
        let mut online = false;
        let mut delay = 0;
        // Keep sync, send and logout responsive while fetching old keys or events.
        let mut retrieval: Option<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + '_>>> =
            None;
        let completed = std::cell::Cell::new(0);
        let mut transfer: Option<std::pin::Pin<Box<dyn std::future::Future<Output = bool> + '_>>> =
            None;
        let mut active: Option<(Id, std::rc::Rc<Job>)> = None;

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
                    Some(h)=found.recv()=>{if matches!(h,Update::IndexFailed){scan=None;auto=false;}post(h)},
                    ()=async {if let Some(task)=scan.as_mut(){task.await}}, if scan.is_some() && online && transfer.is_none() && retrieval.is_none()=>{scan=None;},
                    _=&mut verification=>return "Служба верификации остановлена.",
                    signal=async {keys.as_mut().unwrap().next().await}, if keys.is_some()=>{
                        match signal {
                            Some(Ok(batch))=>for key in batch{queue.borrow_mut().mark(&key.room_id,&key.session_id);},
                            Some(Err(_))=>queue.borrow_mut().mark_all(),
                            None=>keys=None,
                        }
                    }
                    _=tokio::task::yield_now(), if queue.borrow().ready()=>{
                        // Process a single event per turn, letting sync and commands make progress.
                        let mut work=queue.take();
                        work.retry_one(&client,post).await;
                        queue.replace(work);
                    }
                    () = async { if let Some(task)=retrieval.as_mut(){task.await} }, if retrieval.is_some()=>{
                        retrieval=None;
                    },
                    ok=async {transfer.as_mut().unwrap().as_mut().await}, if transfer.is_some()=>{
                        transfer=None;
                        if let Some((id,job))=active.take(){jobs::finish(&id,&job,completed.get(),ok,post);}
                    },
                    cmd = rx.recv() => {
                        let cmd=match cmd{Some(Command::Upload(id,files))=>Some(Command::Job(id,Job::Upload(files))),other=>other};
                        let (id, body, reply) = match cmd {
                            Some(Command::Upload(..))=>unreachable!(),
                            Some(Command::Find(n,q,rooms))=>{index.find(n,q,rooms);continue;}
                            Some(Command::ClearIndex)=>{scan=None;auto=false;index.enable(false);index.clear();post(Update::Backfill(false,String::new()));continue;}
                            Some(Command::AutoIndex(on))=>{auto=on; index.enable(on);scan=(on && !snapshot).then(start_scan);post(Update::Backfill(on,String::new()));continue;}
                            Some(Command::Cancel)=>{
                                transfer=None;
                                if let Some((id,job))=active.take(){jobs::finish(&id,&job,completed.get(),false,post);}
                                continue;
                            }
                            Some(Command::Job(id,job))=>{
                                if transfer.is_some(){jobs::finish(&id,&job,0,false,post);}
                                else{
                                    let client=&client;
                                    let job=std::rc::Rc::new(job);
                                    active=Some((id.clone(),job.clone()));
                                    completed.set(0);
                                    let completed=&completed;
                                    transfer=Some(Box::pin(async move {matches!(timeout(Duration::from_secs(180),jobs::execute(client,&id,&job,completed,post)).await,Ok(Some(())))}));
                                }
                                continue;
                            }
                            Some(Command::Verify)=>{let _=verification_tx.try_send(verification::Start::Outgoing);continue;}
                            None if profile.is_some()=>return "Сеанс сохранён.",
                            None|Some(Command::Logout) => break 'session,
                            Some(Command::Recover(id,_)|Command::History(id,_)) if retrieval.is_some()=>{
                                post(Update::HistoryFailed(id,"Дождитесь загрузки предыдущей страницы."));
                                continue;
                            }
                            Some(Command::Recover(id,key))=>{
                                retrieval=Some(Box::pin(fetch_history(&queue,&client,id,Page::Recent,Some(key),post)));
                                continue;
                            }
                            Some(Command::History(id,page))=>{
                                retrieval=Some(Box::pin(fetch_history(&queue,&client,id,page,None,post)));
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
                                media:None,
                                time:chrono::Local::now().format("%H:%M").to_string(), id: event, sender: me.clone(), body, reply,
                            })),
                            _ => post(Update::Failed(id)),
                        }
                    }
                }
            };
            let Ok(mut batch) = result else {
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
                queue.borrow_mut().forget(&id, None);
                post(Update::Left(id));
            }
            // The SDK suppresses a duplicate next_batch on resume. Recreate
            // the room list locally and fetch timelines only as rooms are opened.
            let quiet = snapshot && batch.rooms.joined.is_empty();
            if quiet {
                for room in client.joined_rooms() {
                    batch
                        .rooms
                        .joined
                        .entry(room.room_id().to_owned())
                        .or_default();
                }
            }
            for (id, update) in batch.rooms.joined {
                let Some(room) = client.get_room(&id) else {
                    continue;
                };
                if room.is_space() {
                    use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
                    let title = room
                        .display_name()
                        .await
                        .map(|s| s.to_string())
                        .unwrap_or_else(|_| id.to_string());
                    let mut children = Vec::new();
                    if let Ok(events) = room
                        .get_state_events_static::<SpaceChildEventContent>()
                        .await
                    {
                        for raw in events {
                            let Ok(ev) = raw.deserialize() else { continue };
                            if ev
                                .as_sync()
                                .and_then(|e| e.as_original())
                                .is_some_and(|e| !e.content.via.is_empty())
                            {
                                children.push(ev.state_key().to_owned());
                            }
                        }
                    }
                    post(Update::Space(id, title, children));
                    continue;
                }
                if !room.encryption_state().is_encrypted() {
                    queue.borrow_mut().forget(&id, None);
                    post(Update::Left(id));
                    continue;
                }
                let title = room
                    .display_name()
                    .await
                    .map(|n| n.to_string())
                    .unwrap_or_else(|_| id.to_string());
                post(Update::Room(id.clone(), title));
                if quiet {
                    post(Update::Quiet(id.clone()));
                }
                post(Update::Access(
                    id.clone(),
                    jobs::rights(&room).await,
                    jobs::status(&room),
                ));
                post(Update::Flags(
                    id.clone(),
                    room.direct_targets_length() > 0,
                    room.unread_notification_counts().notification_count,
                ));
                for item in update.ephemeral {
                    if let Ok(event) = item.deserialize() {
                        ephemeral(&id, event, post);
                    }
                }
                let mut alert = false;
                for ev in update.timeline.events {
                    if ev.kind.is_utd() {
                        if let Some(u) = queue.borrow_mut().remember(&id, &ev, true) {
                            post(u);
                        }
                        continue;
                    }
                    let raw = ev.raw();
                    let Ok(AnySyncTimelineEvent::MessageLike(event)) = raw.deserialize() else {
                        continue;
                    };
                    if !snapshot && ev.encryption_info().is_some() {
                        if let Like::RoomMessage(SyncRoomMessageEvent::Original(msg)) = &event {
                            use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedTimelineEvent::Sync;
                            let incoming = msg.sender.as_str() != me
                                && u64::from(msg.origin_server_ts.get()) >= started
                                && !matches!(
                                    msg.content.relates_to,
                                    Some(Relation::Replacement(_))
                                );
                            if incoming && batch.notifications.get(&id).is_some_and(|notes|notes.iter().any(|note|{
                                matches!(&note.event, Sync(n) if n.get_field::<String>("event_id").ok().flatten().is_some_and(|id| id==msg.event_id.as_str()))
                            })) {alert=true;}
                        }
                    }
                    timeline(&id, event, ev.encryption_info().is_some(), &|u| {
                        if let Update::Removed(_, target) = &u {
                            queue.borrow_mut().forget(&id, Some(target));
                        }
                        post(u)
                    });
                }
                if alert {
                    post(Update::Alert);
                }
            }
            if snapshot && auto {
                post(Update::Backfill(true, "Подготовка индекса".into()));
                scan = Some(start_scan());
            }
            snapshot = false;
            if !online {
                post(Update::Online(true));
                online = true;
            }
        }
        drop(retrieval);
    }
    drop(index);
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

pub(crate) fn timeline(id: &Id, event: Like, encrypted: bool, post: &impl Fn(Update)) {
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
        Like::RoomEncrypted(
            matrix_sdk::ruma::events::room::encrypted::SyncRoomEncryptedEvent::Redacted(msg),
        ) => post(Update::Removed(id.clone(), msg.event_id.to_string())),
        Like::RoomMessage(SyncRoomMessageEvent::Redacted(msg)) => {
            post(Update::Removed(id.clone(), msg.event_id.to_string()))
        }
        Like::RoomMessage(SyncRoomMessageEvent::Original(msg)) if encrypted => {
            let reply = match msg.content.relates_to {
                Some(Relation::Reply(r)) => Some(r.in_reply_to.event_id.to_string()),
                Some(Relation::Replacement(edit)) => {
                    if let MessageType::Text(t) = edit.new_content.msgtype {
                        post(Update::Edited(
                            id.clone(),
                            edit.event_id.to_string(),
                            msg.event_id.to_string(),
                            msg.sender.to_string(),
                            t.body,
                            msg.origin_server_ts.get().into(),
                        ));
                    }
                    return;
                }
                _ => None,
            };
            {
                let (body, media) = match msg.content.msgtype {
                    MessageType::Text(t) => (t.body, None),
                    MessageType::Image(t) => {
                        let name = t.filename.unwrap_or(t.body);
                        (
                            format!("Изображение · {name}"),
                            Some(Box::new(Media {
                                name,
                                source: t.source,
                                image: true,
                                size: t.info.and_then(|i| i.size).map(u64::from),
                            })),
                        )
                    }
                    MessageType::File(t) => {
                        let name = t.filename.unwrap_or(t.body);
                        (
                            format!("Файл · {name}"),
                            Some(Box::new(Media {
                                name,
                                source: t.source,
                                image: false,
                                size: t.info.and_then(|i| i.size).map(u64::from),
                            })),
                        )
                    }
                    _ => return,
                };
                post(Update::Text(
                    id.clone(),
                    Message {
                        media,
                        time: chrono::DateTime::from_timestamp_millis(u64::from(
                            msg.origin_server_ts.get(),
                        )
                            as i64)
                        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
                        .unwrap_or_default(),
                        id: msg.event_id.to_string(),
                        sender: msg.sender.to_string(),
                        body,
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

#[test]
fn recovery_preserves_unicode_and_significant_spaces() {
    use matrix_sdk_crypto::secret_storage::SecretStorageKey;
    let phrase = "  Синяя лодка  на реке ⛵  ";
    let original = SecretStorageKey::new_from_passphrase(phrase);
    let account_data = original.event_content().clone();
    let restored = SecretStorageKey::from_account_data(phrase, account_data.clone()).unwrap();
    assert!(restored.to_base58() == original.to_base58());
    assert!(SecretStorageKey::from_account_data(phrase.trim(), account_data).is_err());
}
