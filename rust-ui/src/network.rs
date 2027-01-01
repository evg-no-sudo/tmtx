// SPDX-License-Identifier: GPL-3.0-or-later
mod backfill;
pub mod create;
mod jobs;
mod outbox;
mod unread;
use crate::formatting::Body;
use crate::profile::{Mode, Profile};
use crate::retry::Queue;
use crate::verification;
use futures_util::StreamExt;
pub use jobs::{Action, Job, Media, MediaKind, Rights};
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
    pub mentions: Vec<String>,
    pub media: Option<Box<Media>>,
    pub time: String,
    pub id: String,
    pub sender: String,
    pub body: Body,
    pub reply: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Context(String),
    Resume,
    Prepend(Option<String>),
    Recent,
    Older(String),
    Newer(String),
}

impl Page {
    pub fn cursor(&self) -> Option<&str> {
        match self {
            Self::Prepend(token) => token.as_deref(),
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
    pub voice: Option<(Duration, Vec<f32>)>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ReadMode {
    Automatic,
    AutomaticPublic,
    Private,
    Public,
}

pub enum Command {
    Call(crate::calls::Action),
    MentionMembers(Id),
    People(u64, String),
    PublicRooms(u64, String, Option<String>),
    Start(create::Start),
    KeyFile(crate::key_file::Job),
    Find(u64, String, Vec<Id>),
    ClearIndex,
    AutoIndex(bool),
    Job(Id, Job),
    Cancel,
    Upload(Id, Vec<Upload>),
    Verify,
    Logout,
    Recover(Zeroizing<String>),
    RefreshIndex,
    History(Id, Page),
    RoomKeys(Id, bool, Vec<String>, bool),
    Favourite(Id, bool),
    MarkUnread(Id, bool),
    Mute(Id, bool),
    Send(Id, Box<Message>),
    ResolveSend(Id, String, bool),
    React(Id, String, String, Option<String>),
    Read(Id, String, ReadMode),
    ShareReads(bool),
}

// Keep the attribution readable in other clients. It is a sender-supplied
// caption, never a substitute for the authenticated sender of the event.
pub fn forwarded(text: &str) -> (Option<&str>, &str) {
    if let Some((line, rest)) = text.split_once('\n')
        && let Some(author) = line.strip_prefix("Переслано от ")
        && matrix_sdk::ruma::UserId::parse(author).is_ok()
    {
        return (Some(author), rest);
    }
    (None, text)
}
impl Message {
    fn forward(&self, credit: bool) -> Body {
        self.body.forwarded(&self.sender, credit)
    }
}
pub enum Update {
    Call(crate::calls::Status),
    MentionMembers(
        Id,
        Option<std::collections::BTreeMap<String, crate::avatars::Member>>,
    ),
    Profiles(
        Id,
        Option<String>,
        Option<matrix_sdk::ruma::OwnedMxcUri>,
        std::collections::BTreeMap<String, crate::avatars::Member>,
    ),
    Picture(crate::avatars::Source, Option<crate::avatars::Picture>),
    CachedPicture(crate::avatars::Source, crate::avatars::Picture),
    OfferRecovery,
    People(u64, create::Results),
    PublicRooms(u64, create::RoomResults),
    Started(create::Started),
    KeyFile(crate::key_file::Outcome),
    BackupResumed,
    BackupReady(bool),
    RetryKeys {
        changed: bool,
    },
    PreviousBatch(Id, String),
    Recovered(Result<bool, &'static str>),
    ChatFlags(Id, Option<f64>, bool),
    Muted(Id, bool),
    KeysChecked(Id, bool),
    KeysFinished(Id),
    KeysArrived(Id),
    Hits(u64, Vec<crate::search::Hit>),
    IndexFailed,
    Backfill(bool, String),
    Alert,
    Quiet(Id),
    Progress(usize, usize),
    Bytes(Id, String, Vec<u8>),
    Downloaded(Id, String, bool),
    ActionDone(Id, Result<Option<String>, usize>),
    Access(Id, Rights, Vec<String>),
    Edited(Id, String, String, String, Body, u64),
    FilesQueued(Id, usize),
    FileProgress(Id, String, u8),
    FileReady(Id, String, Box<Media>),
    Space(Id, String, Vec<Id>),
    Flags(Id, bool, u64),
    Verification(verification::Dialog),
    History(Id, Page, Option<String>, Vec<Update>),
    Refill(Id, Option<String>, Vec<Update>),
    Undecrypted(Id, String),
    Resolved(Id, String, Option<Box<Update>>),
    HistoryFailed(Id, &'static str),
    ReactionDone(Id, bool),
    ReactionUsage(crate::profile::ReactionUsage),
    Reader(Id, String, String),
    ShareReads(bool),
    Receipt(Id, String, ReadMode, bool),
    Reaction(Id, String, String, String, String),
    Notice(&'static str),
    Error(&'static str),
    Identity(String, String),
    Room(Id, String),
    Left(Id),
    Text(Id, Message),
    Removed(Id, String),
    Queued(Id, String, String),
    Restored(Id, Message, bool),
    Sent(Id, String, String),
    Failed(Id, String),
    Discarded(Id, String),
    Retrying(Id, String),
    Online(bool),
    End(&'static str),
}

pub struct Session {
    pub started: std::time::Instant,
    pub avatars: channel::Sender<crate::avatars::Source>,
    interrupt: Option<tokio::sync::oneshot::Sender<()>>,
    logging_out: std::cell::Cell<bool>,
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
                started: std::time::Instant::now(),
                avatars: channel::channel(1).0,
                tx: Some(tx),
                events,
                interrupt: None,
                logging_out: Default::default(),
                task: None,
            },
            rx,
        )
    }

    pub fn start(login: Login, slot: crate::profile::Slot) -> Self {
        let (tx, rx) = channel::channel(8);
        let (out, events) = mpsc::channel();
        let (avatars, photos) = channel::channel(12);
        let (interrupt, stop) = tokio::sync::oneshot::channel();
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
                    // Background SDK tasks can retain SQLite handles even after
                    // dropping Client. Keep the profile lock until they have stopped.
                    let mut store = SessionStore::default();
                    let result = rt.block_on(run(login, slot, rx, photos, stop, &post, &mut store));
                    rt.shutdown_timeout(Duration::from_secs(2));
                    if store.logout_confirmed && store.profile.is_some_and(|p| p.clear().is_none())
                    {
                        gettext!("Сеанс закрыт, но не удалось удалить локальные данные.")
                    } else {
                        result
                    }
                }
                Err(_) => gettext!("Не удалось запустить сетевой модуль."),
            };
            post(Update::End(status));
        });
        Self {
            started: std::time::Instant::now(),
            avatars,
            tx: Some(tx),
            events,
            task: Some(task),
            interrupt: Some(interrupt),
            logging_out: Default::default(),
        }
    }

    pub fn react(&self, id: Id, target: String, key: String, remove: Option<String>) -> bool {
        self.tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(Command::React(id, target, key, remove)).is_ok())
    }

    pub fn request(&self, cmd: Command) -> bool {
        let logout = matches!(cmd, Command::Logout);
        let sent = self.tx.as_ref().is_some_and(|tx| tx.try_send(cmd).is_ok());
        if sent && logout {
            self.logging_out.set(true);
        }
        sent
    }
    pub fn finished(&self) -> bool {
        self.task.as_ref().is_none_or(|task| task.is_finished())
    }
    pub fn stopping(&self) -> bool {
        self.tx.is_none()
    }
    pub fn stop(&mut self) {
        if !self.logging_out.get()
            && let Some(stop) = self.interrupt.take()
        {
            let _ = stop.send(());
        }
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

fn login_failed() -> &'static str {
    gettext!("Не удалось войти. Проверьте адрес HTTPS, сеть и данные входа.")
}

fn login_error(kind: Option<&matrix_sdk::ruma::api::error::ErrorKind>) -> &'static str {
    use matrix_sdk::ruma::api::error::ErrorKind;
    match kind {
        Some(ErrorKind::Forbidden) => {
            gettext!("Сервер отклонил вход. Проверьте имя пользователя и пароль.")
        }
        Some(ErrorKind::LimitExceeded(_)) => {
            gettext!("Слишком много попыток входа. Попробуйте позже.")
        }
        _ => login_failed(),
    }
}

// Password login can include a server-directed Retry-After inside the SDK.
// Keep the shorter deadline when reopening an existing local session.
fn login_timeout(mode: Mode) -> Duration {
    Duration::from_secs(if mode == Mode::Resume { 60 } else { 300 })
}

async fn wait_for_login<T>(
    attempt: impl std::future::Future<Output = Result<T, &'static str>>,
    stop: &mut tokio::sync::oneshot::Receiver<()>,
    limit: Duration,
) -> Result<T, &'static str> {
    tokio::select! {
        biased;
        _ = stop => Err(""),
        result = timeout(limit, attempt) => result.unwrap_or_else(|_| Err(gettext!("Время ожидания входа истекло. Попробуйте ещё раз."))),
    }
}

async fn connect(login: Login, profile: &mut Option<Profile>) -> Result<Client, &'static str> {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let http = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| login_failed())?;
    connect_using(login, profile, http).await
}

async fn connect_using(
    login: Login,
    profile: &mut Option<Profile>,
    http: reqwest::Client,
) -> Result<Client, &'static str> {
    let saved = profile.as_mut().and_then(|p| p.saved.take());
    let url = server(
        saved
            .as_ref()
            .map(|s| s.0.as_str())
            .unwrap_or(&login.server),
    )
    .ok_or_else(login_failed)?;
    let builder = Client::builder()
        .homeserver_url(&url)
        .http_client(http)
        .request_config(RequestConfig::short_retry())
        .with_encryption_settings(matrix_sdk::encryption::EncryptionSettings {
            backup_download_strategy:
                matrix_sdk::encryption::BackupDownloadStrategy::AfterDecryptionFailure,
            ..Default::default()
        })
        .with_enable_share_history_on_invite(false);
    let builder = if let Some(p) = profile.as_ref() {
        builder.sqlite_store(&p.db, Some(&p.key))
    } else {
        builder
    };
    let client = builder.build().await.map_err(|_| login_failed())?;
    let policy = matrix_sdk::media::MediaRetentionPolicy::new()
        .with_max_cache_size(Some(128 * 1024 * 1024))
        .with_max_file_size(Some(25 * 1024 * 1024));
    client
        .media()
        .set_media_retention_policy(policy)
        .await
        .map_err(|_| login_failed())?;
    client.media().clean().await.map_err(|_| login_failed())?;
    if let Some((_, session)) = saved {
        client
            .matrix_auth()
            .restore_session(session, Default::default())
            .await
            .map_err(|_| login_failed())?;
        return Ok(client);
    }
    client
        .matrix_auth()
        .login_username(login.user.trim(), &login.password)
        .initial_device_display_name("TMTX")
        .send()
        .await
        .map_err(|err| login_error(err.client_api_error_kind()))?;
    if let Some(p) = profile {
        if p.store(
            &url,
            &client.matrix_auth().session().ok_or_else(login_failed)?,
        )
        .is_none()
        {
            let _ = client.logout().await;
            return Err(gettext!("Не удалось сохранить сеанс на этом устройстве."));
        }
    }
    Ok(client)
}

// A verified peer can upload keys after the initial per-room download.
// Probe the shared backup once per interval, never once per missing message.
async fn watch_late_keys(client: &Client, post: &impl Fn(Update)) {
    use matrix_sdk::ruma::api::client::backup::get_latest_backup_info;
    let mut previous = None;
    for seconds in [20, 40, 120, 360] {
        sleep(Duration::from_secs(seconds)).await;
        let info = timeout(Duration::from_secs(12), async {
            client
                .send(get_latest_backup_info::v3::Request::new())
                .await
        })
        .await;
        if let Ok(Ok(version)) = info {
            let stamp = (version.version, version.etag);
            // The first observation also catches changes during initial recovery.
            let changed = previous.as_ref() != Some(&stamp);
            previous = Some(stamp);
            post(Update::RetryKeys { changed });
        }
    }
}

async fn finish_backup(client: &Client) {
    // Don't discard a temporary store immediately after sending encrypted messages.
    let _ = timeout(Duration::from_secs(10), async {
        let backups = client.encryption().backups();
        if backups.are_enabled().await {
            let _ = backups.wait_for_steady_state().await;
        }
    })
    .await;
}

async fn restore_room_keys(queue: &RefCell<Queue>, client: &Client, id: &Id) -> bool {
    let backups = client.encryption().backups();
    if !backups.are_enabled().await {
        return false;
    }
    let ok = matches!(
        timeout(
            Duration::from_secs(30),
            backups.download_room_keys_for_room(id)
        )
        .await,
        Ok(Ok(()))
    );
    if ok {
        queue.borrow_mut().note_backup(id);
    }
    // A cached key may not generate another SDK room-keys notification.
    queue.borrow_mut().mark_room(id);
    ok
}

async fn restore_visible(
    queue: &RefCell<Queue>,
    client: &Client,
    id: Id,
    refill: bool,
    missing: Vec<String>,
    backup: bool,
    post: &impl Fn(Update),
) {
    let displaced = queue.borrow().outside_cache(&id, missing);
    let restore = async {
        if !backup {
            return true;
        }
        matches!(
            timeout(Duration::from_secs(40), async {
                encrypted_room(client, &id).await?;
                let backups = client.encryption().backups();
                if refill && backups.are_enabled().await {
                    // A large room backup can time out. Prioritize a few distinct recent
                    // sessions first. Never hold a borrow across await.
                    let sessions = queue.borrow().recent_sessions(&id);
                    for session in sessions {
                        if matches!(
                            timeout(
                                Duration::from_secs(2),
                                backups.download_room_key(&id, &session)
                            )
                            .await,
                            Ok(Ok(true))
                        ) {
                            queue.borrow_mut().mark(&id, &session);
                        }
                    }
                }
                restore_room_keys(queue, client, &id).await.then_some(())
            })
            .await,
            Ok(Some(()))
        )
    };
    // Do not wait for the full backup to show locally decryptable messages.
    let refill_page = async {
        if refill {
            return matches!(
                timeout(
                    Duration::from_secs(20),
                    history(queue, client, &id, Page::Resume, &|u| match u {
                        Update::History(r, _, next, items) => post(Update::Refill(r, next, items)),
                        other => post(other),
                    })
                )
                .await,
                Ok(Some(_))
            );
        }
        true
    };
    let (ok, loaded) = tokio::join!(restore, refill_page);
    queue.borrow_mut().mark_room(&id);
    // When the account exceeds the ciphertext cache, retry only the
    // displaced events, without replacing the open page or its scroll cursor.
    let repaired = displaced.is_empty()
        || matches!(
            timeout(
                Duration::from_secs(30),
                repair_displaced(queue, client, &id, displaced, post)
            )
            .await,
            Ok(Some(()))
        );
    if backup {
        let success = ok && repaired && loaded;
        queue.borrow_mut().record_result(&id, success);
        post(Update::KeysChecked(id.clone(), success));
    }
    if loaded {
        post(Update::KeysFinished(id));
    } else {
        post(Update::HistoryFailed(
            id,
            gettext!("Не удалось обновить историю. Повторите попытку."),
        ));
    }
}

async fn repair_displaced(
    queue: &RefCell<Queue>,
    client: &Client,
    id: &Id,
    events: Vec<String>,
    post: &impl Fn(Update),
) -> Option<()> {
    let room = encrypted_room(client, id).await?;
    let mut remaining: std::collections::BTreeSet<_> = events.iter().cloned().collect();
    // Recover a dense set with a single /messages call. Sparse gaps in
    // older pages are fetched directly by event ID, with bounded parallelism.
    if events.len() > 3 {
        let mut options = matrix_sdk::room::MessagesOptions::backward();
        options.limit = 100u32.into();
        if let Ok(page) = room.messages(options).await {
            for ev in page.chunk {
                let Some(event) = ev.event_id() else { continue };
                if remaining.remove(event.as_str()) && room.state() == RoomState::Joined {
                    queue.borrow_mut().retry_fetched(id, ev, post);
                }
            }
        }
    }
    let room = &room;
    let mut work = futures_util::stream::iter(events.iter().filter(|e| remaining.contains(*e)))
        .map(|event| async move {
            let eid = EventId::parse(event).ok()?;
            let ev = room
                .event(&eid, Some(RequestConfig::short_retry()))
                .await
                .ok()?;
            (ev.event_id().as_deref() == Some(eid.as_ref())).then_some(ev)
        })
        .buffer_unordered(2);
    let mut complete = true;
    while let Some(ev) = work.next().await {
        if room.state() != RoomState::Joined || !room.encryption_state().is_encrypted() {
            return None;
        }
        if let Some(ev) = ev {
            queue.borrow_mut().retry_fetched(id, ev, post);
        } else {
            complete = false;
        }
    }
    complete.then_some(())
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
        // A missing backup must not hide messages for which we already have keys.
        let ok = restore_room_keys(queue, client, id).await;
        post(Update::KeysChecked(id.clone(), ok));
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
        options.limit = 100u32.into();
        options.from = page.cursor().map(str::to_owned);
        let response = room.messages(options).await.ok()?;
        if matches!(page, Page::Prepend(_))
            && response
                .end
                .as_deref()
                .is_some_and(|t| !t.is_empty() && (Some(t) == page.cursor() || t == response.start))
        {
            return None;
        }
        let next = response
            .end
            .filter(|t| !t.is_empty() && Some(t.as_str()) != page.cursor() && t != &response.start);
        let mut events = response.chunk;
        events.reverse();
        (events, next)
    };
    if room.state() != RoomState::Joined || !room.encryption_state().is_encrypted() {
        return None;
    }
    queue.borrow_mut().clear_page(id);
    let items = std::cell::RefCell::new(Vec::new());
    for ev in events {
        if ev.kind.is_utd() {
            if let Some(u) = queue.borrow_mut().remember(
                id,
                &ev,
                matches!(page, Page::Resume | Page::Prepend(_)),
            ) {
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

// A missing preference includes upgrades from versions without this switch.
// Keep reads private if the saved value could not be read or is malformed.
fn share_reads<E>(stored: Result<Option<Vec<u8>>, E>) -> bool {
    match stored {
        Ok(None) => true,
        Ok(Some(value)) => value == [1],
        Err(_) => false,
    }
}

async fn send_receipt(
    client: &Client,
    id: Id,
    event: String,
    mode: ReadMode,
    post: &impl Fn(Update),
) {
    use matrix_sdk::ruma::{
        api::client::receipt::create_receipt::v3::ReceiptType, events::receipt::ReceiptThread,
    };
    let receipt = async {
        let room = client.get_room(&id)?;
        if room.state() != RoomState::Joined || !room.encryption_state().is_encrypted() {
            return None;
        }
        let kind = match mode {
            ReadMode::Public | ReadMode::AutomaticPublic => ReceiptType::Read,
            ReadMode::Private | ReadMode::Automatic => ReceiptType::ReadPrivate,
        };
        room.send_single_receipt(
            kind,
            ReceiptThread::Unthreaded,
            EventId::parse(&event).ok()?,
        )
        .await
        .ok()
    };
    let ok = matches!(
        timeout(Duration::from_secs(12), receipt).await,
        Ok(Some(()))
    );
    post(Update::Receipt(id, event, mode, ok));
}

async fn change_chat(client: &Client, cmd: Command, post: &impl Fn(Update)) {
    use matrix_sdk::notification_settings::RoomNotificationMode;
    let work = async {
        match cmd {
            Command::Favourite(id, value) => {
                let room = client.get_room(&id)?;
                room.set_is_favourite(value, Some(0.0)).await.ok()?;
                post(Update::ChatFlags(
                    id,
                    value.then_some(0.0),
                    room.is_marked_unread(),
                ));
            }
            Command::MarkUnread(id, value) => {
                let room = client.get_room(&id)?;
                room.set_unread_flag(value).await.ok()?;
            }
            Command::Mute(id, value) => {
                let mode = if value {
                    RoomNotificationMode::Mute
                } else {
                    RoomNotificationMode::AllMessages
                };
                client
                    .notification_settings()
                    .await
                    .set_room_notification_mode(&id, mode)
                    .await
                    .ok()?;
                post(Update::Muted(id, value));
            }
            _ => return None,
        }
        Some(())
    };
    if !matches!(timeout(Duration::from_secs(15), work).await, Ok(Some(()))) {
        post(Update::Error(gettext!(
            "Не удалось сохранить настройки чата на сервере."
        )));
    }
}

async fn chat_flags(room: &matrix_sdk::Room, post: &impl Fn(Update)) {
    use matrix_sdk::ruma::events::tag::TagName;
    if let Some(mode) = room.user_defined_notification_mode().await {
        post(Update::Muted(
            room.room_id().to_owned(),
            mode == matrix_sdk::notification_settings::RoomNotificationMode::Mute,
        ));
    } else {
        post(Update::Muted(room.room_id().to_owned(), false));
    }
    let order = if room.is_favourite() {
        Some(
            room.tags()
                .await
                .ok()
                .flatten()
                .and_then(|tags| tags.get(&TagName::Favorite).and_then(|info| info.order))
                .unwrap_or(1.0),
        )
    } else {
        None
    };
    post(Update::ChatFlags(
        room.room_id().to_owned(),
        order,
        room.is_marked_unread(),
    ));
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

fn content(text: &Body, reply: Option<&str>) -> Option<RoomMessageEventContent> {
    let mut body = text.content();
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

async fn send(client: &Client, id: &Id, text: &Body, reply: Option<&str>) -> Option<String> {
    let room = encrypted_room(client, id).await?;
    let sent = room.send(content(text, reply)?).await.ok()?;
    sent.encryption_info?;
    Some(sent.response.event_id.to_string())
}

fn attachment_info(file: &Upload) -> matrix_sdk::attachment::AttachmentInfo {
    use matrix_sdk::attachment::{
        AttachmentInfo, BaseAudioInfo, BaseFileInfo, BaseImageInfo, BaseVideoInfo,
    };

    let size = u32::try_from(file.data.len()).ok().map(Into::into);
    if let Some((duration, waveform)) = &file.voice {
        return AttachmentInfo::Voice(BaseAudioInfo {
            duration: Some(*duration),
            waveform: Some(waveform.clone()),
            size,
            ..Default::default()
        });
    }
    match file.dimensions {
        Some((w, h)) => AttachmentInfo::Image(BaseImageInfo {
            width: Some(w.into()),
            height: Some(h.into()),
            size,
            ..Default::default()
        }),
        None if file.mime.type_() == mime::AUDIO => AttachmentInfo::Audio(BaseAudioInfo {
            size,
            ..Default::default()
        }),
        None if file.mime.type_() == mime::VIDEO => AttachmentInfo::Video(BaseVideoInfo {
            size,
            ..Default::default()
        }),
        None => AttachmentInfo::File(BaseFileInfo { size }),
    }
}

async fn upload(
    client: &Client,
    id: &Id,
    files: &[Upload],
    caption: Option<String>,
    done: &std::cell::Cell<usize>,
    post: &impl Fn(Update),
) -> Option<()> {
    use matrix_sdk::attachment::AttachmentConfig;
    for file in files.iter().cloned() {
        let info = attachment_info(&file);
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
                    AttachmentConfig::new()
                        .info(info)
                        .caption(caption.clone().map(
                            matrix_sdk::ruma::events::room::message::TextMessageEventContent::plain,
                        )),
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
    post: &impl Fn(Update),
) {
    if !matches!(
        timeout(
            Duration::from_secs(60),
            history(queue, client, &id, page, post)
        )
        .await,
        Ok(Some(_))
    ) {
        queue.borrow_mut().record_result(&id, false);
        post(Update::HistoryFailed(
            id,
            gettext!("История недоступна. Повторите попытку."),
        ));
    }
}

// SDK errors may include details of account data. Only pass known messages to the UI.
fn recovery_error(error: matrix_sdk::encryption::recovery::RecoveryError) -> &'static str {
    use matrix_sdk::encryption::{
        recovery::RecoveryError as R, secret_storage::SecretStorageError as S,
    };
    use matrix_sdk_crypto::secret_storage::DecodeError as D;
    match error {
        R::SecretStorage(S::SecretStorageKey(
            D::Prefix(..) | D::Parity(..) | D::Base58(_) | D::KeyLength(..),
        )) => gettext!(
            "Проверьте формат ключа восстановления. Вставьте ключ целиком, без названия и кавычек."
        ),
        R::SecretStorage(S::SecretStorageKey(D::Mac(_))) => {
            gettext!("Ключ или фраза не подходят для этого хранилища. Проверьте аккаунт и сервер.")
        }
        R::SecretStorage(S::MissingKeyInfo { .. }) => gettext!(
            "Сервер не вернул данные хранилища. Проверьте настройки восстановления этого аккаунта в Element."
        ),
        R::SecretStorage(S::InconsistentBackupDecryptionKey) => gettext!(
            "Ключ принят, но хранилище не соответствует текущей резервной копии. Проверьте копию на доверенном устройстве."
        ),
        R::SecretStorage(S::MissingOrInvalidBackupDecryptionKey) => {
            gettext!("Хранилище открыто, но ключ активной резервной копии недоступен.")
        }
        R::SecretStorage(S::ImportError { .. } | S::Decryption(_) | S::Verification(_)) => {
            gettext!(
                "Хранилище открыто, но импорт ключей не завершён. Подтвердите устройство в другом сеансе."
            )
        }
        R::Sdk(matrix_sdk::Error::Http(_))
        | R::SecretStorage(S::Sdk(matrix_sdk::Error::Http(_))) => gettext!(
            "Ошибка запроса к серверу Matrix при восстановлении. Проверьте подключение и повторите попытку."
        ),
        _ => gettext!(
            "Не удалось завершить восстановление. Проверьте настройки шифрования в доверенном сеансе."
        ),
    }
}

async fn unlock(client: &Client, key: Zeroizing<String>, post: &impl Fn(Update)) {
    // recover_and_fix_backup can delete the server backup. A login must not reset it.
    let result = timeout(
        Duration::from_secs(60),
        client.encryption().recovery().recover(&key),
    )
    .await;
    drop(key);
    let status = match result {
        Ok(Ok(())) => Ok(client.encryption().backups().are_enabled().await),
        Ok(Err(error)) => Err(recovery_error(error)),
        Err(_) => Err(gettext!(
            "Время ожидания восстановления истекло. Повторите попытку."
        )),
    };
    post(Update::Recovered(status));
}

async fn interruptible<T>(
    drive: impl std::future::Future<Output = T>,
    stop: tokio::sync::oneshot::Receiver<()>,
) -> Option<T> {
    tokio::select! {biased;
        _=stop=>None,
        result=drive=>Some(result),
    }
}

// Even an unsuccessful login can leave SQLite handles open until runtime
// shutdown. On Windows those handles prevent cleanup of a new, unsaved store.
#[derive(Default)]
struct SessionStore {
    profile: Option<Profile>,
    logout_confirmed: bool,
}

// Prefer server-relative age: the local wall clock can be hours off on
// dual-boot machines or VMs. Older homeservers may omit unsigned.age.
fn arrived_in_session(
    age_ms: Option<i64>,
    elapsed: Duration,
    origin_ms: u64,
    start_ms: u64,
) -> bool {
    match age_ms {
        Some(age) => age.max(0) as u128 <= elapsed.as_millis(),
        None => origin_ms >= start_ms,
    }
}

#[test]
fn notification_age_handles_clock_skew_and_history() {
    let elapsed = Duration::from_secs(30);
    assert!(arrived_in_session(Some(201), elapsed, 1_000, 39_601_000));
    assert!(!arrived_in_session(
        Some(40_000),
        elapsed,
        39_601_000,
        1_000
    ));
    assert!(arrived_in_session(Some(-50), elapsed, 0, 100));
    assert!(!arrived_in_session(None, elapsed, 99, 100));
    assert!(arrived_in_session(None, elapsed, 100, 100));
}

async fn run(
    login: Login,
    slot: crate::profile::Slot,
    mut rx: channel::Receiver<Command>,
    photos: channel::Receiver<crate::avatars::Source>,
    mut stop: tokio::sync::oneshot::Receiver<()>,
    post: &impl Fn(Update),
    store: &mut SessionStore,
) -> &'static str {
    let profile = &mut store.profile;
    *profile = if login.mode == Mode::Temporary {
        None
    } else {
        let p = match Profile::open(slot, login.mode, || {
            !matches!(
                stop.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            )
        }) {
            Ok(profile) => profile,
            Err(reason) => return reason,
        };
        Some(p)
    };
    let resuming = login.mode == Mode::Resume;
    let limit = login_timeout(login.mode);
    let client = match wait_for_login(connect(login, profile), &mut stop, limit).await {
        Ok(client) => client,
        Err(reason) => return reason,
    };
    // Report committed credentials before the next await, even if Cancel
    // arrives at the same time as a successful response.
    let me = client.user_id().unwrap().to_string();
    post(Update::Identity(
        me.clone(),
        client.device_id().unwrap().to_string(),
    ));
    // Drop in-flight sync, pagination and backfill before waiting for backup.
    // A close must not queue behind a slow network call. Keep explicit logout distinct.
    let drive = async {
        let (results, mut found) = channel::unbounded_channel();
        let index = crate::search::Worker::new(profile.as_ref(), results);
        let dir = profile.as_ref().map(|p| p.db.as_path());
        let mut usage = dir
            .map(crate::profile::ReactionUsage::load)
            .unwrap_or_default();
        post(Update::ReactionUsage(usage));
        const SHARE_READS: &[u8] = b"dev.tmtx.share_reads";
        let sharing = client.state_store().get_custom_value(SHARE_READS).await;
        post(Update::ShareReads(share_reads(sharing)));
        let post = &|u| {
            index.observe(&u);
            post(u);
        };
        // The UI starts empty even when the SDK has a persisted sync cursor.
        // Request a snapshot once so quiet rooms and recent messages reappear.
        let mut settings = SyncSettings::default()
            .token(matrix_sdk::config::SyncToken::NoToken)
            .timeout(Duration::from_secs(25));
        let queue = RefCell::new(Queue::default());
        // Verification and delivery of the backup secret are independent events.
        // Subscribe before checking existing state to cover restored sessions too.
        let backups = client.encryption().backups();
        let states = backups.state_stream();
        let mut ready = backups.are_enabled().await;
        // The SDK can finish opening the saved backup *after* restore_session.
        // Observe its initial state separately, without delaying sync or the UI.
        let opening = resuming && !ready;
        let states = futures_util::stream::once(async {
            if opening {
                client
                    .encryption()
                    .wait_for_e2ee_initialization_tasks()
                    .await;
            }
            opening
        })
        .chain(states.map(|_| false));
        tokio::pin!(states);
        // A saved backup secret is not a new verification. The local crypto store
        // is already open and missing sessions will surface during sync.
        post(if resuming && ready {
            Update::BackupResumed
        } else {
            Update::BackupReady(ready)
        });
        if !resuming && !ready {
            post(Update::OfferRecovery);
        }
        let mut keys = client.encryption().room_keys_received_stream().await;
        {
            let (verification_tx, requests) = verification::listen(&client);
            let verification = verification::serve(&client, requests, post);
            tokio::pin!(verification);
            let session_start = std::time::Instant::now();
            let started = chrono::Utc::now().timestamp_millis().max(0) as u64;
            let mut snapshot = true;
            let mut auto = index.enabled().await;
            let start_scan = || {
                Box::pin(backfill::run(
                    &client,
                    &index,
                    &queue,
                    profile.is_none(),
                    post,
                ))
            };
            let mut scan = None;
            let mut calls = crate::calls::Manager::default();
            let mut badges = std::collections::HashMap::<Id, unread::Unread>::new();
            let mut changes = futures_util::stream::FuturesUnordered::new();
            let mut receipts = futures_util::stream::FuturesUnordered::new();
            let mut unlocking = None;
            let mut key_file = None;
            let mut outbox = outbox::Outbox::default();
            let send_queue = client.send_queue();
            send_queue.enable_upload_progress(true);
            let mut uploads = futures_util::stream::FuturesUnordered::new();
            let mut outgoing = send_queue.subscribe();
            let mut retry_sends = tokio::time::interval(Duration::from_secs(5));
            retry_sends.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut online = false;
            let mut delay = 0;
            // Keep sync, send and logout responsive while fetching old keys or events.
            // A foreground page can run alongside hydration of another room.
            type Retrieval<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + 'a>>;
            let mut directory: Option<Retrieval<'_>> = None;
            let mut creating: Option<Retrieval<'_>> = None;
            let mut watching: Option<Retrieval<'_>> = None;
            let mut retry = None;
            let mut exhausted = false;
            // Looking up room members must not block or be dropped by history pagination.
            let mut member_requests =
                futures_util::stream::FuturesUnordered::<Retrieval<'_>>::new();
            let mut retrieval = futures_util::stream::FuturesUnordered::<Retrieval<'_>>::new();
            let completed = std::cell::Cell::new(0);
            let mut transfer: Option<
                std::pin::Pin<Box<dyn std::future::Future<Output = bool> + '_>>,
            > = None;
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
                    if !ready || !queue.borrow().has_pending() {
                        watching = None;
                        exhausted = false;
                    } else if watching.is_none() && !exhausted {
                        watching = Some(Box::pin(watch_late_keys(&client, post)));
                    }
                    if retry.is_none() && queue.borrow().ready() {
                        retry = Some(Box::pin(Queue::retry_one(&queue, &client, post)));
                    }
                    tokio::select! {
                        Some(())=uploads.next(), if !uploads.is_empty()=>{},
                        change=outgoing.recv()=>match change {
                            Ok(change)=>outbox.changed(change, &me, post),
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_))=>{
                                outbox.restore(&client,&me,post).await;
                            }
                            Err(_)=>return Err(gettext!("Очередь отправки недоступна.")),
                        },
                        _=retry_sends.tick(), if outbox.paused()=>outbox.resume(&client),
                        ()=async {if let Some(task)=watching.as_mut(){task.await}}, if online && watching.is_some()=>{
                            watching=None;
                            exhausted=true;
                        }
                        result = &mut sync => break result,
                        status=calls.poll()=>post(Update::Call(status)),
                        ()=async {if let Some(job)=directory.as_mut(){job.await}}, if directory.is_some()=>{directory=None;},
                        ()=async {if let Some(job)=creating.as_mut(){job.await}}, if creating.is_some()=>{creating=None;},
                        result=async {if let Some(job)=key_file.as_mut(){Some(job.await)}else{None}},if key_file.is_some()=>{
                            key_file=None;
                            if let Some(result)=result {
                                if matches!(result,Ok(crate::key_file::Done::Imported(..))){
                                    queue.borrow_mut().mark_all();
                                    if auto {scan=Some(start_scan());}
                                }
                                post(Update::KeyFile(result));
                            }
                        }
                        Some(())=changes.next(),if !changes.is_empty()=>{},
                        Some(())=receipts.next(),if !receipts.is_empty()=>{},
                        ()=async {if let Some(task)=unlocking.as_mut(){task.await}},if unlocking.is_some()=>{unlocking=None;},
                        Some(initial) = states.next() => {
                            let enabled=backups.are_enabled().await;
                            if enabled!=ready {
                                ready=enabled;
                                queue.borrow_mut().reset_backup();
                                if ready {scan=None;}
                                post(if initial && ready { Update::BackupResumed } else { Update::BackupReady(ready) });
                            }
                        }
                        Some(h)=found.recv()=>{if matches!(h,Update::IndexFailed){scan=None;auto=false;}post(h)},
                        ()=async {if let Some(task)=scan.as_mut(){task.await}}, if scan.is_some() && online=>{scan=None;},
                        _=&mut verification=>return Err(gettext!("Служба верификации остановлена.")),
                        signal=async {keys.as_mut().unwrap().next().await}, if keys.is_some()=>{
                            match signal {
                                Some(Ok(batch))=>for key in batch{
                                    queue.borrow_mut().mark(&key.room_id,&key.session_id);
                                    if queue.borrow_mut().note_eviction(&key.room_id){
                                        post(Update::KeysArrived(key.room_id));
                                    }
                                },
                                Some(Err(_))=>queue.borrow_mut().mark_all(),
                                None=>keys=None,
                            }
                        }
                        ()=async {if let Some(task)=retry.as_mut(){task.await}}, if retry.is_some()=>{retry=None;}
                        Some(()) = member_requests.next(), if !member_requests.is_empty()=>{},
                        Some(()) = retrieval.next(), if !retrieval.is_empty()=>{},
                        ok=async {transfer.as_mut().unwrap().as_mut().await}, if transfer.is_some()=>{
                            transfer=None;
                            if let Some((id,job))=active.take(){jobs::finish(&id,&job,completed.get(),ok,post);}
                        },
                        cmd = rx.recv() => {
                            // A full command channel can defer history in both window and tray mode.
                            // Wake the scheduler on the transition back to writable.
                            if rx.capacity()==1 {crate::desktop::wake();}
                            match cmd {
                                Some(Command::Upload(id, files))=>{
                                    let batch=outbox::enqueue_files(&client,&id,files).await;
                                    post(Update::FilesQueued(id.clone(),batch.as_ref().map_or(0, |b|b.len())));
                                    if let Some(batch) = batch {
                                        uploads.push(batch.progress(id,post));
                                    }
                                }
                                Some(Command::Call(action))=>{
                                    if let Some(status)=calls.command(&client,action).await{post(Update::Call(status));}
                                    continue;
                                }
                                Some(Command::MentionMembers(id)) => {
                                    if let Some(room) = client.get_room(&id).filter(|r| r.state() == RoomState::Joined)
                                        && member_requests.len() < 3
                                    {
                                        member_requests.push(Box::pin(async move {
                                            let members = timeout(Duration::from_secs(12), room.members(matrix_sdk::RoomMemberships::JOIN))
                                                .await.ok().and_then(Result::ok).map(|list| list.into_iter().map(|m| {
                                                    (m.user_id().to_string(), crate::avatars::Member::new(m.display_name(), m.avatar_url()))
                                                }).collect());
                                            post(Update::MentionMembers(id, members));
                                        }));
                                    } else {
                                        post(Update::MentionMembers(id, None));
                                    }
                                    continue;
                                }
                                Some(Command::People(n,q))=>{
                                    let client=&client;
                                    directory=Some(Box::pin(async move {post(Update::People(n,create::people(client,q).await));}));
                                    continue;
                                }
                                Some(Command::PublicRooms(n,q,since))=>{
                                    let client=&client;
                                    directory=Some(Box::pin(async move {post(Update::PublicRooms(n,create::public_rooms(client,q,since).await));}));
                                    continue;
                                }
                                Some(Command::Start(request))=>{
                                    if creating.is_none(){
                                        let client=&client;
                                        creating=Some(Box::pin(async move {
                                            let outcome=timeout(Duration::from_secs(35),create::start(client,request)).await.unwrap_or(Err(gettext!("Нет ответа сервера. Проверьте список чатов перед повтором.")));
                                            post(Update::Started(outcome));
                                        }));
                                    }
                                    continue;
                                }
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
                                Some(Command::ShareReads(enabled))=>{
                                    if client.state_store().set_custom_value_no_read(SHARE_READS,vec![u8::from(enabled)]).await.is_err(){
                                        post(Update::Error(gettext!("Не удалось сохранить настройку прочтений. Она действует только в этом сеансе.")));
                                    }
                                }
                                Some(Command::Read(id,event,mode))=>{
                                    if receipts.len()<8 {receipts.push(send_receipt(&client,id,event,mode,post));}
                                    else {post(Update::Receipt(id,event,mode,false));}
                                    continue;
                                }
                                Some(cmd @ (Command::Favourite(..)|Command::MarkUnread(..)|Command::Mute(..)))=>{
                                    if changes.len()<8{changes.push(change_chat(&client,cmd,post));}
                                    else{post(Update::Notice(gettext!("Дождитесь сохранения изменений")));}
                                    continue;
                                }
                                Some(Command::Verify)=>{
                                    if verification_tx.try_send(verification::Start::Outgoing).is_err(){
                                        post(Update::Error(gettext!("Очередь проверок занята. Повторите попытку.")));
                                    }
                                    continue;
                                }
                                None => return Ok(false),
                                Some(Command::Logout) => break 'session,
                                Some(Command::History(id,_)|Command::RoomKeys(id,..)) if retrieval.len() >= 3=>{
                                    post(Update::HistoryFailed(id,gettext!("Дождитесь загрузки предыдущей страницы.")));
                                    continue;
                                }
                                Some(Command::RoomKeys(id,refill,missing,backup))=>{
                                    retrieval.push(Box::pin(restore_visible(&queue,&client,id,refill,missing,backup,post)));
                                    continue;
                                }
                                Some(Command::RefreshIndex)=>{
                                    if auto {scan=Some(start_scan());}
                                    continue;
                                }
                                Some(Command::KeyFile(job))=>{
                                    if key_file.is_none(){key_file=Some(Box::pin(crate::key_file::run(&client,job)));}
                                    else{post(Update::KeyFile(Err(gettext!("Дождитесь окончания операции с ключами."))));}
                                    continue;
                                }
                                Some(Command::Recover(key))=>{
                                    if unlocking.is_none(){unlocking=Some(Box::pin(unlock(&client,key,post)));}
                                    continue;
                                }
                                Some(Command::History(id,page))=>{
                                    retrieval.push(Box::pin(fetch_history(&queue,&client,id,page,post)));
                                    continue;
                                }
                                Some(Command::React(id,target,key,remove)) => {
                                    let result=timeout(Duration::from_secs(20),react(&client,&id,target,key,remove,&me)).await;
                                    let ok=if let Ok(Some(update))=result {
                                        // Only a successful add counts. Sync echoes, history and removals do not.
                                        if let Update::Reaction(_,_,_,key,_) = &update {
                                            usage.record(key,dir);
                                            post(Update::ReactionUsage(usage));
                                        }
                                        post(update);
                                        true
                                    } else {false};
                                    post(Update::ReactionDone(id,ok));
                                    continue;
                                }
                                Some(Command::Send(id,msg)) => post(outbox::enqueue(&client,id,*msg).await),
                                Some(Command::ResolveSend(id,txn,discard)) => {
                                    if outbox::resolve(&client,&id,&txn,discard).await.is_none(){
                                        post(Update::Error(gettext!("Не удалось изменить очередь отправки.")));
                                    }
                                }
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
                    badges.remove(&id);
                    queue.borrow_mut().forget(&id, None);
                    if let Some(status) = calls.clear(&id) {
                        post(Update::Call(status));
                    }
                    post(Update::Left(id));
                }
                // The SDK suppresses a duplicate next_batch on resume. Recreate
                // the room list locally so even quiet rooms enter the restore queue.
                if snapshot {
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
                        badges.remove(&id);
                        queue.borrow_mut().forget(&id, None);
                        if let Some(status) = calls.clear(&id) {
                            post(Update::Call(status));
                        }
                        post(Update::Left(id));
                        continue;
                    }
                    let title = room
                        .display_name()
                        .await
                        .map(|n| n.to_string())
                        .unwrap_or_else(|_| id.to_string());
                    post(Update::Room(id.clone(), title));
                    post(Update::Call(crate::calls::Status::RoomCall(
                        id.clone(),
                        room.has_active_room_call(),
                    )));
                    let targets = room.direct_targets();
                    let mut others = targets
                        .iter()
                        .filter_map(|u| u.as_user_id())
                        .filter(|id| id.as_str() != me);
                    let peer = match (others.next(), others.next()) {
                        (Some(other), None) => Some(other),
                        _ => None,
                    };
                    let mut members = crate::avatars::profiles(&update);
                    // Restore the peer's room-specific identity from the SDK store
                    // when the initial sync omitted their membership event.
                    if snapshot
                        && let Some(user) = peer
                        && !members.contains_key(user.as_str())
                        && let Ok(Some(member)) = room.get_member_no_sync(user).await
                    {
                        members.insert(
                            user.to_string(),
                            crate::avatars::Member {
                                joined: *member.membership() == matrix_sdk::ruma::events::room::member::MembershipState::Join,
                                ..crate::avatars::Member::new(member.display_name(), member.avatar_url())
                            },
                        );
                    }
                    post(Update::Profiles(
                        id.clone(),
                        peer.map(ToString::to_string),
                        room.avatar_url(),
                        members,
                    ));
                    chat_flags(&room, post).await;
                    if snapshot
                        && !update
                            .timeline
                            .events
                            .iter()
                            .any(|e| e.kind.is_utd() || e.encryption_info().is_some())
                    {
                        post(Update::Quiet(id.clone()));
                    }
                    post(Update::Access(
                        id.clone(),
                        jobs::rights(&room).await,
                        jobs::status(&room),
                    ));
                    let mut read_markers = std::collections::BTreeSet::new();
                    for item in update.ephemeral {
                        if let Ok(event) = item.deserialize() {
                            read_markers.extend(ephemeral(&id, event, &me, post));
                        }
                    }
                    let mut alert = false;
                    let mut envelopes = Vec::new();
                    let mut recount = update.timeline.limited;
                    if snapshot
                        && let Some(token) = update.timeline.prev_batch.filter(|t| !t.is_empty())
                    {
                        post(Update::PreviousBatch(id.clone(), token));
                    }
                    for ev in update.timeline.events {
                        // A fresh snapshot can also contain already-read messages.
                        // Use the last matching main-timeline receipt in event order.
                        let through_here = !read_markers.is_empty()
                            && ev.event_id().is_some_and(|id| read_markers.contains(id));
                        if through_here {
                            envelopes.clear();
                            recount = true;
                        } else if (ev.encryption_info().is_some() || ev.kind.is_utd())
                            && ev.sender().is_some_and(|sender| sender.as_str() != me)
                        {
                            let signal = ev.encryption_info().is_some()
                                && ev
                                    .raw()
                                    .get_field::<String>("type")
                                    .ok()
                                    .flatten()
                                    .is_some_and(|ty| unread::call_signal(&ty));
                            envelopes.push(signal);
                        }
                        if ev.kind.is_utd() {
                            if let Some(u) = queue.borrow_mut().remember(&id, &ev, true) {
                                post(u);
                            }
                            continue;
                        }
                        let raw = ev.raw();
                        if !snapshot
                            && ev.encryption_info().is_some()
                            && let Ok(Some(ty)) = raw.get_field::<String>("type")
                            && (ty.starts_with("m.call.")
                                || matches!(
                                    ty.as_str(),
                                    "org.matrix.msc4075.rtc.notification" | "m.rtc.notification"
                                ))
                            && raw.json().get().len() <= 65536
                            && let Ok(data) =
                                matrix_sdk::ruma::exports::serde_json::from_str(raw.json().get())
                            && let Some(status) = calls.event(&room, &ty, data).await
                        {
                            post(Update::Call(status));
                        }
                        let Ok(AnySyncTimelineEvent::MessageLike(event)) = raw.deserialize() else {
                            continue;
                        };
                        if !snapshot && ev.encryption_info().is_some() {
                            if let Like::RoomMessage(SyncRoomMessageEvent::Original(msg)) = &event {
                                use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedTimelineEvent::Sync;
                                // /sync can beat the HTTP response, or be its only
                                // surviving confirmation after a dropped connection.
                                if msg.sender.as_str() == me
                                    && let Some(txn) = &msg.unsigned.transaction_id
                                {
                                    post(Update::Sent(
                                        id.clone(),
                                        txn.to_string(),
                                        msg.event_id.to_string(),
                                    ));
                                }
                                let incoming = msg.sender.as_str() != me
                                    && arrived_in_session(
                                        msg.unsigned.age.map(i64::from),
                                        session_start.elapsed(),
                                        u64::from(msg.origin_server_ts.get()),
                                        started,
                                    )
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
                    // Apply the count to the new timeline tail, never to the preceding event.
                    post(Update::Flags(
                        id.clone(),
                        room.direct_targets_length() > 0,
                        badges.entry(id.clone()).or_default().update(
                            room.unread_notification_counts().notification_count,
                            &envelopes,
                            recount,
                        ),
                    ));
                    if alert {
                        post(Update::Alert);
                    }
                }
                if snapshot && auto {
                    post(Update::Backfill(
                        true,
                        gettext!("Подготовка индекса").into(),
                    ));
                    // On restore the UI starts one scan after the room sweep.
                    if !ready {
                        scan = Some(start_scan());
                    }
                }
                if snapshot {
                    outbox.restore(&client, &me, post).await;
                }
                snapshot = false;
                if !online {
                    outbox.resume(&client);
                    post(Update::Online(true));
                    online = true;
                }
            }
            drop(retrieval);
        }
        Ok(true)
    };
    let avatars = crate::avatars::serve(
        &client,
        profile.as_ref().map(|p| p.key.as_bytes()),
        photos,
        post,
    );
    let run_with_avatars = async {
        tokio::pin!(drive);
        tokio::select! {
            result=&mut drive=>result,
            ()=avatars=>drive.await,
        }
    };
    let logout = match interruptible(run_with_avatars, stop).await {
        Some(Err(reason)) => return reason,
        Some(Ok(logout)) => logout,
        None => false,
    };
    if !logout && profile.is_some() {
        // Persistent stores retain pending uploads across restarts.
        let _ = timeout(Duration::from_secs(2), finish_backup(&client)).await;
        return gettext!("Сеанс сохранён.");
    }
    finish_backup(&client).await;
    match timeout(Duration::from_secs(12), client.logout()).await {
        Ok(Ok(())) => {
            store.logout_confirmed = true;
            gettext!("Сеанс завершён.")
        }
        _ => gettext!("Сервер не подтвердил выход. Завершите сеанс TMTX на другом устройстве."),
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
    me: &str,
    post: &impl Fn(Update),
) -> Vec<matrix_sdk::ruma::OwnedEventId> {
    use matrix_sdk::ruma::events::{
        AnySyncEphemeralRoomEvent,
        receipt::{ReceiptThread, ReceiptType},
    };
    let mut markers = Vec::new();
    if let AnySyncEphemeralRoomEvent::Receipt(ev) = item {
        for (event, receipts) in ev.content {
            if [ReceiptType::Read, ReceiptType::ReadPrivate]
                .iter()
                .any(|kind| {
                    receipts.get(kind).is_some_and(|users| {
                        users.iter().any(|(user, receipt)| {
                            user.as_str() == me
                                && matches!(
                                    receipt.thread,
                                    ReceiptThread::Main | ReceiptThread::Unthreaded
                                )
                        })
                    })
                })
            {
                markers.push(event.clone());
            }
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
    markers
}

fn attachment(
    kind: MediaKind,
    duration: Option<Duration>,
    poster: Option<Box<matrix_sdk::ruma::events::room::MediaSource>>,
    filename: Option<String>,
    body: String,
    source: matrix_sdk::ruma::events::room::MediaSource,
    size: Option<u64>,
) -> (Body, Option<Box<Media>>) {
    let name = filename.unwrap_or_else(|| body.clone());
    let prefix = if kind == MediaKind::Voice {
        kind.label().to_owned()
    } else {
        format!("{} · {name}", kind.label())
    };
    let label = if body == name || body.is_empty() {
        prefix
    } else if forwarded(&body).0.is_some() || body.starts_with(&prefix) {
        body
    } else {
        format!("{prefix}\n{body}")
    };
    (
        label.into(),
        Some(Box::new(Media {
            dimensions: None,
            waveform: Vec::new(),
            name,
            source,
            size,
            kind,
            duration,
            poster,
        })),
    )
}

fn message_parts(kind: MessageType, reply: bool) -> Option<(Body, Option<Box<Media>>)> {
    Some(match kind {
        MessageType::Text(t) => {
            let body = if reply
                && let Some((q, body)) = t.body.split_once("\n\n")
                && (q.starts_with("> <@") || q.starts_with("> * <@"))
                && q.lines().all(|l| l.starts_with("> "))
            {
                body.to_owned()
            } else {
                t.body
            };
            (Body::incoming(body, t.formatted), None)
        }
        MessageType::Image(t) => {
            let name = t.filename.unwrap_or_else(|| t.body.clone());
            let label = if t.body == name || t.body.is_empty() {
                gettext!("Изображение · {0}", name)
            } else {
                t.body
            };
            (
                label.into(),
                Some(Box::new(Media {
                    dimensions: t.info.as_ref().and_then(|i| {
                        let width = u32::try_from(u64::from(i.width?)).ok()?;
                        let height = u32::try_from(u64::from(i.height?)).ok()?;
                        (width > 0 && height > 0).then_some((width, height))
                    }),
                    waveform: Vec::new(),
                    name,
                    source: t.source,
                    kind: MediaKind::Image,
                    poster: None,
                    duration: None,
                    size: t.info.and_then(|i| i.size).map(u64::from),
                })),
            )
        }
        MessageType::File(t) => attachment(
            MediaKind::File,
            None,
            None,
            t.filename,
            t.body,
            t.source,
            t.info.and_then(|i| i.size).map(u64::from),
        ),
        MessageType::Audio(t) => {
            let (body, mut file) = attachment(
                if t.voice.is_some() {
                    MediaKind::Voice
                } else {
                    MediaKind::Audio
                },
                t.info
                    .as_ref()
                    .and_then(|i| i.duration)
                    .or_else(|| t.audio.as_ref().map(|a| a.duration)),
                None,
                t.filename,
                t.body,
                t.source,
                t.info.and_then(|i| i.size).map(u64::from),
            );
            if let (Some(file), Some(details)) = (file.as_mut(), t.audio)
                && file.kind == MediaKind::Voice
            {
                file.waveform = details
                    .waveform
                    .iter()
                    .take(1024)
                    .map(|a| u64::from(a.get()) as f32 / 1024.)
                    .collect();
            }
            (body, file)
        }
        MessageType::Video(t) => attachment(
            MediaKind::Video,
            t.info.as_ref().and_then(|i| i.duration),
            t.info.as_ref().and_then(|i| {
                use matrix_sdk::ruma::events::room::MediaSource;
                let source = i.thumbnail_source.as_ref()?;
                if !matches!(source, MediaSource::Encrypted(_))
                    || i.thumbnail_info
                        .as_ref()
                        .and_then(|t| t.size)
                        .is_some_and(|s| u64::from(s) > 2 * 1024 * 1024)
                {
                    return None;
                }
                Some(Box::new(source.clone()))
            }),
            t.filename,
            t.body,
            t.source,
            t.info.and_then(|i| i.size).map(u64::from),
        ),
        _ => return None,
    })
}

fn message_time(ts: matrix_sdk::ruma::MilliSecondsSinceUnixEpoch) -> String {
    chrono::DateTime::from_timestamp_millis(u64::from(ts.get()) as i64)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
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
                            Body::incoming(t.body, t.formatted),
                            msg.origin_server_ts.get().into(),
                        ));
                    }
                    return;
                }
                _ => None,
            };
            {
                let Some((body, media)) = message_parts(msg.content.msgtype, reply.is_some())
                else {
                    return;
                };
                post(Update::Text(
                    id.clone(),
                    Message {
                        mentions: msg
                            .content
                            .mentions
                            .map(|m| m.user_ids.iter().map(ToString::to_string).collect())
                            .unwrap_or_default(),
                        media,
                        time: message_time(msg.origin_server_ts),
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
    fn image_metadata_reserves_a_bounded_slot_before_download() {
        use matrix_sdk::ruma::exports::serde_json::{from_value, json};
        let slot = |info| {
            let raw = json!({"msgtype":"m.image","body":"pic.png","url":"mxc://example.org/pic","info":info});
            let (_, file) = message_parts(from_value(raw).unwrap(), false).unwrap();
            file.unwrap().preview_slot()
        };
        assert_eq!(
            slot(json!({"size":1000,"w":1920,"h":1080})),
            Some(eframe::egui::vec2(330., 185.))
        );
        assert_eq!(
            slot(json!({"size":1000,"w":0,"h":100})),
            Some(eframe::egui::vec2(300., 200.))
        );
        assert_eq!(
            slot(json!({"size":1000})),
            Some(eframe::egui::vec2(300., 200.))
        );
        assert!(slot(json!({"w":640,"h":480})).is_none());
        assert!(slot(json!({"size":9_000_000,"w":640,"h":480})).is_none());
    }

    #[test]
    fn voice_metadata_distinguishes_recordings_from_music() {
        use matrix_sdk::attachment::AttachmentInfo;
        use matrix_sdk::ruma::exports::serde_json::{from_value, json};
        let duration = Duration::from_millis(1500);
        let mut upload = Upload {
            name: "voice.ogg".into(),
            data: Default::default(),
            mime: "audio/ogg".parse().unwrap(),
            dimensions: None,
            voice: Some((duration, vec![0., 0.5, 1.])),
        };
        let AttachmentInfo::Voice(info) = attachment_info(&upload) else {
            panic!()
        };
        assert_eq!(info.duration, Some(duration));
        assert_eq!(info.waveform.unwrap(), [0., 0.5, 1.]);
        upload.voice = None;
        assert!(matches!(attachment_info(&upload), AttachmentInfo::Audio(_)));

        let mut value = json!({"body":"voice.ogg","msgtype":"m.audio","url":"mxc://example.org/a","org.matrix.msc3245.voice":{},"org.matrix.msc1767.audio":{"duration":1500,"waveform":[0,512,1024]}});
        let (_, file) = message_parts(from_value(value.clone()).unwrap(), false).unwrap();
        let file = file.unwrap();
        assert_eq!(file.kind, MediaKind::Voice);
        assert_eq!(file.duration, Some(duration));
        assert_eq!(file.waveform, [0., 0.5, 1.]);
        value
            .as_object_mut()
            .unwrap()
            .remove("org.matrix.msc3245.voice");
        let (_, file) = message_parts(from_value(value).unwrap(), false).unwrap();
        assert_eq!(file.unwrap().kind, MediaKind::Audio);
    }

    #[test]
    fn reply_round_trip() {
        use matrix_sdk::ruma::exports::serde_json::{from_value, json};
        assert!(content(&"answer".into(), Some("invalid")).is_none());
        let data = json!({"type":"m.room.message","content":content(&"answer".into(),Some("$target")).unwrap(),"sender":"@a:example.org","origin_server_ts":3,"event_id":"$response"});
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
            matches!(result.into_inner(),Some(Update::Text(_,Message{reply:Some(target),body,..})) if target=="$target" && &*body=="answer")
        );
    }

    #[test]
    fn formatted_reply_and_edit_keep_relations() {
        use matrix_sdk::ruma::exports::serde_json::{from_value, json};
        let room = Id::try_from("!r:example.org").unwrap();
        let reply = content(&Body::draft("**Ответ**"), Some("$original")).unwrap();
        let mut data = json!({"type":"m.room.message","content":reply,"sender":"@a:example.org","origin_server_ts":3,"event_id":"$response"});
        let result = RefCell::new(None);
        let post = |event| *result.borrow_mut() = Some(event);
        timeline(&room, from_value(data.clone()).unwrap(), true, &post);
        assert!(
            matches!(result.take(), Some(Update::Text(_,Message{body,reply:Some(id),..})) if id=="$original" && body.editable()=="**Ответ**")
        );
        data["content"] = json!({"msgtype":"m.text","body":"* правка",
            "m.new_content":Body::draft("__правка__").content(),
            "m.relates_to":{"rel_type":"m.replace","event_id":"$response"}});
        data["event_id"] = json!("$edit");
        timeline(&room, from_value(data).unwrap(), true, &post);
        assert!(
            matches!(result.take(),Some(Update::Edited(_,id,_,_,body,_)) if id=="$response" && body.editable()=="__правка__")
        );
    }

    #[test]
    fn public_reads_default_on_and_respect_the_saved_choice() {
        assert!(share_reads::<()>(Ok(None)));
        assert!(share_reads::<()>(Ok(Some(vec![1]))));
        assert!(!share_reads::<()>(Ok(Some(vec![0]))));
        assert!(!share_reads::<()>(Ok(Some(vec![2]))));
        assert!(!share_reads(Err(())));
    }

    #[test]
    fn only_public_main_receipts() {
        let room = Id::try_from("!r:example.org").unwrap();
        let data = r#"{"type":"m.receipt","content":{"$test":{
            "m.read":{"@public:example.org":{"ts":1},"@thread:example.org":{"thread_id":"$elsewhere"}},
            "m.read.private":{"@private:example.org":{"ts":2}}
        }}}"#;
        let users = RefCell::new(Vec::new());
        let markers = ephemeral(
            &room,
            from_str(data).unwrap(),
            "@private:example.org",
            &|event| {
                if let Update::Reader(_, user, _) = event {
                    users.borrow_mut().push(user);
                }
            },
        );
        assert_eq!(users.into_inner(), ["@public:example.org"]);
        assert_eq!(markers[0].as_str(), "$test");
        assert!(
            ephemeral(
                &room,
                from_str(data).unwrap(),
                "@thread:example.org",
                &|_| {}
            )
            .is_empty()
        );
        assert_eq!(
            ephemeral(
                &room,
                from_str(data).unwrap(),
                "@public:example.org",
                &|_| {}
            )
            .len(),
            1
        );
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
fn recovery_errors_distinguish_bad_input_from_unavailable_backup() {
    use matrix_sdk::encryption::{
        recovery::RecoveryError, secret_storage::SecretStorageError as S,
    };
    use matrix_sdk_crypto::secret_storage::{DecodeError, SecretStorageKey};
    let message = |e| recovery_error(RecoveryError::SecretStorage(e));
    let key = SecretStorageKey::new();
    let wrong = SecretStorageKey::new();
    let Err(error) =
        SecretStorageKey::from_account_data(&wrong.to_base58(), key.event_content().clone())
    else {
        panic!("different store accepted");
    };
    assert!(message(S::SecretStorageKey(error)).contains("аккаунт"));
    assert!(message(S::SecretStorageKey(DecodeError::KeyLength(35, 1))).contains("формат"));
    let missing = message(S::MissingKeyInfo {
        key_id: Some("private-id".into()),
    });
    assert!(missing.contains("Сервер") && !missing.contains("private-id"));
    assert!(message(S::InconsistentBackupDecryptionKey).contains("Ключ принят"));
    assert!(message(S::MissingOrInvalidBackupDecryptionKey).contains("Хранилище открыто"));
}

#[test]
fn recovery_preserves_unicode_and_significant_spaces() {
    use matrix_sdk_crypto::secret_storage::SecretStorageKey;
    let phrase = "  Синяя лодка  на реке ⛵  ";
    let original = SecretStorageKey::new_from_passphrase(phrase);
    let account_data = original.event_content().clone();
    let restored = SecretStorageKey::from_account_data(phrase, account_data.clone()).unwrap();
    assert!(restored.to_base58() == original.to_base58());
    let via_key =
        SecretStorageKey::from_account_data(&original.to_base58(), account_data.clone()).unwrap();
    assert!(via_key.to_base58() == restored.to_base58());
    assert!(SecretStorageKey::from_account_data(phrase.trim(), account_data).is_err());
}

#[tokio::test]
async fn closing_interrupts_a_stalled_request_even_with_a_full_mailbox() {
    let (mut session, mut rx) = Session::fixture();
    let (tx, stop) = tokio::sync::oneshot::channel();
    session.interrupt = Some(tx);
    for _ in 0..8 {
        assert!(session.request(Command::Verify));
    }
    assert!(!session.request(Command::Logout));
    let blocked = async {
        rx.recv().await;
        std::future::pending::<()>().await
    };
    let close = async {
        tokio::task::yield_now().await;
        session.stop()
    };
    let (result, _) = timeout(Duration::from_secs(1), async {
        tokio::join!(interruptible(blocked, stop), close)
    })
    .await
    .unwrap();
    assert!(result.is_none());
}
#[tokio::test]
async fn normal_close_does_not_cancel_explicit_logout() {
    let (mut session, mut rx) = Session::fixture();
    let (tx, mut stop) = tokio::sync::oneshot::channel();
    session.interrupt = Some(tx);
    assert!(session.request(Command::Logout));
    session.stop();
    assert!(matches!(rx.recv().await, Some(Command::Logout)));
    assert!(matches!(
        stop.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    ));
}

#[test]
fn attributed_forward_round_trip_and_privacy() {
    let mut m = Message {
        sender: "@a:example.org".into(),
        body: "Смета\n2026".into(),
        media: None,
        id: "$a".into(),
        time: String::new(),
        reply: None,
        mentions: vec![],
    };
    let text = m.forward(true);
    assert_eq!(forwarded(&text), (Some("@a:example.org"), &*m.body));
    m.body = text;
    m.sender = "@b:example.org".into();
    assert_eq!(&*m.forward(true), &*m.body);
    assert_eq!(&*m.forward(false), "Смета\n2026");
    assert_eq!(forwarded("Анна: привет").0, None);
}

#[cfg(all(test, windows))]
mod windows_test;

#[tokio::test]
async fn login_stop_interrupts_wait_and_timeout_is_distinct() {
    let pending = std::future::pending::<Result<(), &'static str>>;
    for mode in [Mode::Temporary, Mode::Save, Mode::Resume] {
        let (tx, mut stop) = tokio::sync::oneshot::channel();
        let cancel = async {
            tokio::task::yield_now().await;
            tx.send(()).unwrap();
        };
        let (result, _) = timeout(Duration::from_secs(1), async {
            tokio::join!(
                wait_for_login(pending(), &mut stop, login_timeout(mode)),
                cancel
            )
        })
        .await
        .unwrap();
        assert_eq!(result, Err(""));
    }
    let (_tx, mut stop) = tokio::sync::oneshot::channel();
    assert_eq!(
        wait_for_login(pending(), &mut stop, Duration::ZERO).await,
        Err("Время ожидания входа истекло. Попробуйте ещё раз.")
    );
}

#[tokio::test]
async fn login_respects_server_retry_and_reports_rejection() {
    use axum::{Router, http::StatusCode, routing::post};
    use matrix_sdk::ruma::api::MatrixVersion;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    assert!(login_timeout(Mode::Save) > Duration::from_secs(150));
    let retry_ms = if std::env::var_os("TMTX_TEST_SLOW_LOGIN").is_some() {
        150_000
    } else {
        1_000
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let attempts = calls.clone();
    let routes = Router::new().route(
        "/_matrix/client/v3/login",
        post(move || {
            let n = attempts.fetch_add(1, Ordering::SeqCst);
            async move {
                if n == 0 {
                    (
                        StatusCode::TOO_MANY_REQUESTS,
                        format!(r#"{{"errcode":"M_LIMIT_EXCEEDED","error":"wait","retry_after_ms":{retry_ms}}}"#),
                    )
                } else {
                    (
                        StatusCode::FORBIDDEN,
                        r#"{"errcode":"M_FORBIDDEN","error":"invalid login"}"#.to_owned(),
                    )
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = Client::builder()
        .homeserver_url(&url)
        .server_versions([MatrixVersion::V1_11])
        .build()
        .await
        .unwrap();
    let (_tx, mut stop) = tokio::sync::oneshot::channel();
    let attempt = async {
        client
            .matrix_auth()
            .login_username("tester", "dummy")
            .send()
            .await
            .map(|_| ())
            .map_err(|e| login_error(e.client_api_error_kind()))
    };
    let start = std::time::Instant::now();
    let result = wait_for_login(attempt, &mut stop, login_timeout(Mode::Save)).await;
    assert_eq!(
        result,
        Err("Сервер отклонил вход. Проверьте имя пользователя и пароль.")
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(start.elapsed() >= Duration::from_millis(retry_ms - 50));
    server.abort();
}
