// SPDX-License-Identifier: GPL-3.0-or-later
#![recursion_limit = "256"]
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
#[macro_use]
mod i18n;
mod accounts;
mod actions;
mod appearance;
mod avatars;
mod calls;
mod create;
mod delivery;
mod desktop;
#[cfg(windows)]
mod windows;
use delivery::Delivery;
mod dialogs;
mod emoji;
mod formatting;
mod history;
mod key_file;
mod media;
mod mentions;
mod message_menu;
mod navigation;
mod network;
mod paste;
mod profile;
mod retry;
mod search;
mod settings;
mod signin;
mod verification;
mod voice;
use network::{Command, Page, ReadMode};
use profile::Mode;
mod release;
mod updater;
use eframe::egui::{self, Align, Frame, Layout, RichText};

use network::{Id, Login, Message, Session, Update};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

// Yield to the compositor even while a large initial sync is still arriving.
struct EventBudget {
    start: std::time::Instant,
    left: usize,
}
impl EventBudget {
    fn new() -> Self {
        Self {
            start: std::time::Instant::now(),
            left: 96,
        }
    }
    fn exhausted(&mut self) -> bool {
        self.left -= 1;
        self.left == 0 || self.start.elapsed() >= std::time::Duration::from_millis(5)
    }
}

const REACTIONS: [(&str, &str); 16] = [
    ("👍", gettext_noop!("Нравится")),
    ("❤️", gettext_noop!("Сердце")),
    ("🔥", gettext_noop!("Огонь")),
    ("😂", gettext_noop!("Смешно")),
    ("👎", gettext_noop!("Не нравится")),
    ("🎉", gettext_noop!("Ура")),
    ("👏", gettext_noop!("Браво")),
    ("🙏", gettext_noop!("Спасибо")),
    ("😍", gettext_noop!("Восторг")),
    ("😢", gettext_noop!("Грустно")),
    ("🤔", gettext_noop!("Думаю")),
    ("😮", gettext_noop!("Ого")),
    ("💯", gettext_noop!("Сто")),
    ("✅", gettext_noop!("Готово")),
    ("🚀", gettext_noop!("Ракета")),
    ("🤝", gettext_noop!("Согласен")),
];

// Position = number of visible texts before a missing event. Equal positions
// keep server order even when keys arrive in the opposite order.
#[derive(Default)]
struct Gaps(Vec<(String, usize)>);
impl Gaps {
    fn add(&mut self, id: String, messages: &[Message]) -> Option<String> {
        if messages.iter().any(|m| m.id == id) || self.0.iter().any(|(e, _)| e == &id) {
            return None;
        }
        let evicted = (self.0.len() >= 512).then(|| self.0.remove(0).0);
        self.0.push((id, messages.len()));
        evicted
    }
    fn remove(&mut self, id: &str, messages: &mut Vec<Message>) {
        self.0.retain(|(e, _)| e != id);
        if let Some(idx) = messages.iter().position(|m| m.id == id) {
            messages.remove(idx);
            for (_, pos) in &mut self.0 {
                if *pos > idx {
                    *pos -= 1;
                }
            }
        }
    }
    fn resolve(&mut self, id: &str, msg: Option<&Message>, messages: &mut Vec<Message>) -> bool {
        let Some(i) = self.0.iter().position(|(e, _)| e == id) else {
            return false;
        };
        let (_, pos) = self.0.remove(i);
        if let Some(m) = msg.filter(|m| m.id == id && !messages.iter().any(|v| v.id == id)) {
            messages.insert(pos, m.clone());
            for (_, idx) in &mut self.0[i..] {
                *idx += 1;
            }
        }
        true
    }
}
#[derive(Default)]
struct Archive {
    anchor: Option<String>,
    missing: Gaps,
    messages: Vec<Message>,
    next: Option<String>,
    previous: Vec<Option<String>>,
    current: Option<String>,
}

#[derive(Default)]
struct Room {
    ongoing: bool,
    focus_event: Option<String>,
    open_pin: Option<String>,
    rights: network::Rights,
    pins: Vec<String>,
    selected: BTreeSet<String>,
    edits: BTreeMap<String, actions::Edit>,
    direct: bool,
    unread: u64,
    public_due: Option<String>,
    read_pending: bool,
    read_confirmed: Option<String>,
    read_retry: Option<std::time::Instant>,
    pinned: Option<f64>,
    marked_unread: bool,
    muted: bool,
    removed_during_load: BTreeSet<String>,
    missing: Gaps,
    quiet: bool,
    // A readable /sync tail says nothing about keys needed on older pages.
    sweep: bool,
    repair: bool,
    retry_after_load: bool,
    keys_checked: Option<bool>,
    rows: std::cell::RefCell<history::Rows>,
    download: Option<history::Download>,
    earlier: Option<String>,
    recent_cursors: std::collections::VecDeque<String>,
    at_start: bool,
    prefill: bool,
    want_older: bool,
    paused: bool,
    blank_pages: u8,
    previous_offset: f32,
    loading: bool,
    hydrating: bool,
    archive: Option<Archive>,
    id: Option<Id>,
    // Local transaction IDs never enter the server timeline, search, or receipts.
    outbox: Vec<Message>,
    upload_progress: BTreeMap<String, u8>,
    reveal_tail: bool,
    follow_reaction: bool,
    names_requested: bool,
    jump_unread: history::JumpUnread,
    reacting: bool,
    reply: Option<String>,
    failed: BTreeSet<String>,
    members: BTreeMap<String, avatars::Member>,
    peer: Option<String>,
    picture: Option<matrix_sdk::ruma::OwnedMxcUri>,
    readers: BTreeMap<String, delivery::ReadPosition>,
    reactions: BTreeMap<String, (String, String, String)>,
    title: String,
    messages: Vec<Message>,
    draft: String,
    mentions: mentions::Draft,
}

#[derive(Default)]
struct Preview {
    account: accounts::Account,
    calls: calls::Panel,
    geometry: desktop::Geometry,
    avatars: avatars::Cache,
    offer_recovery: bool,
    phrase: bool,
    search: search::Search,
    auto_index: bool,
    backup_ready: bool,
    sweep_new_rooms: bool,
    index_status: String,
    prompt: Option<(Id, actions::Prompt)>,
    media: media::Gallery,
    working: bool,
    progress: (usize, usize),
    paste: paste::Paste,
    voice: Option<voice::Draft>,
    appearance: appearance::Appearance,
    config: Option<std::path::PathBuf>,
    settings: bool,
    preferences_page: settings::Page,
    confirm_clear: bool,
    create: create::Dialog,
    save_failed: bool,
    login_reveal: bool,
    nav: navigation::Navigation,
    verification: Option<verification::Dialog>,
    temporary: bool,
    login_options: bool,
    resume_pending: bool,
    transition: appearance::ChatTransition,
    reaction_usage: profile::ReactionUsage,
    recovery: Zeroizing<String>,
    reveal: bool,
    recovery_open: bool,
    key_dialog: Option<key_file::Dialog>,
    key_busy: bool,
    confirm_logout: bool,
    logout_blocked: bool,
    unlocking: bool,
    refresh_after_restore: bool,
    updater: updater::Updater,
    session: Option<Session>,
    me: String,
    device_id: String,
    online: bool,
    synced: bool,
    stopping: bool,
    status: String,
    notice: dialogs::Notices,
    server: String,
    user: String,
    password: Zeroizing<String>,
    rooms: Vec<Room>,
    current: Option<usize>,
    share_reads: bool,
    read_candidate: Option<(Id, String, f64)>,
    query: String,
    global: bool,
}

fn date_parts(time: &str) -> (&str, &str) {
    time.split_once(' ').unwrap_or(("", time))
}
fn date_label(day: &str) -> String {
    let Ok(d) = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") else {
        return day.to_owned();
    };
    let today = chrono::Local::now().date_naive();
    let prefix = match (today - d).num_days() {
        0 => gettext!("Сегодня · "),
        1 => gettext!("Вчера · "),
        _ => "",
    };
    format!("{prefix}{}", d.format("%d.%m.%Y"))
}
fn composer_action(
    ui: &egui::Ui,
    rect: egui::Rect,
    button: &egui::Response,
    c: appearance::Colors,
) {
    let fill = if button.hovered() || button.has_focus() {
        c.button.lerp_to_gamma(c.accent, 0.30)
    } else if ui.visuals().dark_mode {
        c.button.lerp_to_gamma(c.accent, 0.16)
    } else {
        c.button
    };
    ui.painter()
        .circle_filled(rect.center(), rect.width() / 2., fill);
}

fn send_arrow(p: &egui::Painter, center: egui::Pos2, ink: egui::Color32) {
    // Two wings leave a narrow cutout down the centre of the paper plane.
    for sign in [-1., 1.] {
        p.add(egui::Shape::convex_polygon(
            [(-10., 9.), (11., 0.), (4., 0.), (-7., 1.3)]
                .map(|(x, y)| center + egui::vec2(x, y * sign))
                .to_vec(),
            ink,
            egui::Stroke::NONE,
        ));
    }
}

// Paint read marks independently of the bundled font's glyph coverage.
fn timestamp(
    ui: &mut egui::Ui,
    inline: Option<egui::Rect>,
    time: &str,
    delivery: Option<Delivery>,
    color: egui::Color32,
) -> egui::Response {
    let label = ui.painter().layout_no_wrap(
        date_parts(time).1.to_owned(),
        egui::FontId::proportional(12.),
        color,
    );
    let size = egui::vec2(
        label.size().x + if delivery.is_some() { 25. } else { 0. },
        label.size().y.max(16.),
    );
    let band = inline.unwrap_or_else(|| {
        ui.allocate_space(egui::vec2(ui.available_width(), size.y))
            .1
    });
    let rect = egui::Align2::RIGHT_CENTER.anchor_size(band.right_center(), size);
    let response = ui.interact(
        rect,
        ui.next_auto_id().with("timestamp"),
        egui::Sense::click(),
    );
    ui.painter().galley(
        rect.left_center() - egui::vec2(0., label.size().y / 2.),
        label,
        color,
    );
    if let Some(status) = delivery {
        status.paint(ui, rect.right_center(), color);
        if status == Delivery::Waiting {
            return response.on_hover_text(status.label());
        }
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{} {} · {}",
            date_label(date_parts(time).0),
            date_parts(time).1,
            delivery.map_or(gettext!("Прочтения и реакции"), Delivery::label)
        ))
}

fn reaction_index(key: &str) -> Option<usize> {
    REACTIONS.iter().position(|(emoji, _)| *emoji == key)
}

impl Room {
    fn trim(&mut self) {
        while self.download.is_none() && self.messages.len() > 500 {
            self.at_start = false;
            self.earlier = None;
            let id = self.messages[0].id.clone();
            self.jump_unread.forget(&id);
            self.missing.remove(&id, &mut self.messages);
            if !self.has_target(&id) {
                self.reactions.retain(|_, (target, _, _)| target != &id);
            }
        }
    }
    // Keep a useful tail even when the first server page contains mostly
    // state, redactions or inaccessible messages. Older history is indexed
    // independently, without keeping the whole account in the UI.
    fn needs_tail(&self) -> bool {
        self.archive.is_none()
            && !self.paused
            && !self.at_start
            && self.earlier.is_some()
            && self.messages.len() < 40
            && self.keys_checked == Some(true)
    }
    fn needs_keys(&self) -> bool {
        self.keys_checked.is_none() && (self.sweep || self.missing_count() > 0)
    }
    fn needs_restore(&self, ready: bool) -> bool {
        self.repair
            || (ready && self.needs_tail())
            || (self.quiet && self.archive.is_none())
            || (ready && self.needs_keys())
    }
    fn missing_count(&self) -> usize {
        self.archive
            .as_ref()
            .map_or(self.missing.0.len(), |a| a.missing.0.len())
    }
    fn key_hint(&self, ready: bool) -> &'static str {
        if self.loading {
            gettext!("Загружаем историю…")
        } else if !ready {
            gettext!("Ключ резервной копии ещё не получен. Откройте «Восстановить».")
        } else {
            match self.keys_checked {
                None => gettext!("Получаем ключи комнаты…"),
                Some(false) => {
                    gettext!(
                        "Не удалось получить ключи комнаты. Для ручного повтора нажмите «История»."
                    )
                }
                Some(true) => {
                    gettext!(
                        "Для части событий пока нет подходящих ключей. При получении ключей сообщения откроются автоматически."
                    )
                }
            }
        }
    }
    fn readable_tail(&self) -> Option<&str> {
        // Never acknowledge a newer event that is still waiting for keys.
        if self
            .missing
            .0
            .iter()
            .any(|(_, position)| *position >= self.messages.len())
        {
            return None;
        }
        self.messages.last().map(|m| m.id.as_str())
    }

    fn visible(&self) -> &[Message] {
        self.archive
            .as_ref()
            .map_or(&self.messages, |a| &a.messages)
    }
    fn has_target(&self, event: &str) -> bool {
        self.messages
            .iter()
            .chain(self.visible())
            .any(|m| m.id == event)
            || self.missing.0.iter().any(|(id, _)| id == event)
            || self
                .archive
                .as_ref()
                .is_some_and(|a| a.missing.0.iter().any(|(id, _)| id == event))
    }
    fn close_history(&mut self) {
        self.focus_event = None;
        self.archive = None;
        self.reactions.retain(|_, (id, _, _)| {
            self.messages.iter().any(|m| &m.id == id) || self.missing.0.iter().any(|(e, _)| e == id)
        });
    }
    fn load_page(&mut self, page: Page, next: Option<String>, items: Vec<Update>) {
        let prepend = matches!(page, Page::Prepend(_));
        if prepend && !self.accept_cursor(page.cursor(), next.as_deref()) {
            self.loading = false;
            self.hydrating = false;
            self.removed_during_load.clear();
            return;
        }
        let anchor = if prepend && self.download.is_none() && self.messages.len() < 80 {
            self.messages.first().map(|m| m.id.clone())
        } else {
            None
        };
        let mut archive = self.archive.take().unwrap_or_default();
        match &page {
            Page::Context(target) => {
                archive.previous.clear();
                archive.anchor = Some(target.clone());
            }
            Page::Recent | Page::Resume | Page::Prepend(_) => {
                archive.previous.clear();
                archive.anchor = None;
            }
            Page::Older(_) => archive.previous.push(archive.current.take()),
            Page::Newer(_) => {
                archive.previous.pop();
            }
        }
        self.focus_event = if archive.previous.is_empty() {
            archive.anchor.clone()
        } else {
            None
        };
        archive.current = page.cursor().map(str::to_owned);
        archive.next = next.filter(|n| {
            !archive.previous.iter().any(|prev| prev.as_ref() == Some(n))
                && Some(n) != archive.current.as_ref()
        });
        archive.messages.clear();
        archive.missing.0.clear();
        let mut removed = std::mem::take(&mut self.removed_during_load);
        let mut seen = BTreeSet::new();
        for update in items {
            match update {
                Update::Undecrypted(_, event) => {
                    archive.missing.add(event, &archive.messages);
                }
                Update::Text(_, msg) if seen.insert(msg.id.clone()) => {
                    self.missing
                        .resolve(&msg.id, Some(&msg), &mut self.messages);
                    archive.messages.push(msg)
                }
                Update::Reaction(_, id, target, key, user) => {
                    self.reactions.insert(id, (target, key, user));
                }
                Update::Edited(_, target, event, user, text, ts) => {
                    self.edit(target, event, user, text, ts)
                }
                Update::Removed(_, id) => {
                    removed.insert(id);
                }
                _ => {}
            }
        }
        for id in &removed {
            self.edits.retain(|e, edit| e != id && &edit.target != id);
            self.jump_unread.forget(id);
            archive.missing.remove(id, &mut archive.messages);
            self.missing.remove(id, &mut self.messages);
        }
        self.trim();
        if self.reply.as_ref().is_some_and(|id| removed.contains(id)) {
            self.reply = None;
        }
        // A page is usually small compared with the accumulated timeline.
        // Reuse a single membership lookup for reactions, overlaps and gaps.
        let known: std::collections::HashSet<_> =
            self.messages.iter().map(|m| m.id.as_str()).collect();
        if !self.reactions.is_empty() {
            let targets: std::collections::HashSet<_> = archive
                .messages
                .iter()
                .map(|m| &m.id)
                .chain(
                    self.missing
                        .0
                        .iter()
                        .chain(&archive.missing.0)
                        .map(|(id, _)| id),
                )
                .collect();
            self.reactions.retain(|id, (t, _, _)| {
                !removed.contains(id) && (known.contains(t.as_str()) || targets.contains(t))
            });
        }
        if (page == Page::Resume || prepend)
            && (self.download.is_some()
                || !prepend
                || self.messages.len() + archive.messages.len() <= 500)
        {
            if prepend {
                if let Some(cursor) = archive.current.take() {
                    if self.recent_cursors.len() >= 16 {
                        self.recent_cursors.pop_front();
                    }
                    self.recent_cursors.push_back(cursor);
                }
                archive.next = archive
                    .next
                    .filter(|cursor| !self.recent_cursors.contains(cursor));
            } else {
                self.recent_cursors.clear();
            }
            if prepend || self.download.is_none() {
                self.at_start = archive.next.is_none();
                self.earlier = archive.next;
            }
            self.prefill = false;
            // A new scan can overlap the live tail. Keep known messages in their
            // original positions and account for skipped rows in the gap offsets.
            let mut initial = archive.messages;
            if self.download.is_some() {
                let mut offsets = vec![0];
                initial.retain(|m| {
                    let keep = !known.contains(m.id.as_str());
                    offsets.push(offsets.last().unwrap() + usize::from(keep));
                    keep
                });
                for (_, pos) in &mut archive.missing.0 {
                    *pos = offsets[*pos];
                }
            } else {
                for m in &initial {
                    self.missing.remove(&m.id, &mut self.messages);
                }
            }
            if prepend {
                let added = !initial.is_empty();
                self.blank_pages = if added {
                    0
                } else {
                    self.blank_pages.saturating_add(1)
                };
                self.paused = if self.download.is_some() {
                    !self.downloading()
                } else {
                    self.blank_pages >= 5 && !self.messages.is_empty()
                };
                self.want_older =
                    self.download.is_none() && !added && !self.paused && !self.at_start;
                if added && self.previous_offset < 160. {
                    self.focus_event = anchor;
                }
            }
            // The refreshed tail is authoritative for positions of overlapping gaps.
            let fetched: BTreeSet<_> = archive.missing.0.iter().map(|(id, _)| id).collect();
            self.missing.0.retain(|(id, _)| !fetched.contains(id));
            for (_, pos) in &mut self.missing.0 {
                *pos += initial.len();
            }
            archive
                .missing
                .0
                .retain(|(e, _)| !self.messages.iter().any(|m| &m.id == e));
            archive.missing.0.append(&mut self.missing.0);
            if archive.missing.0.len() > 512 {
                archive.missing.0.drain(512..);
            }
            self.missing = archive.missing;
            if !initial.is_empty() {
                // Retain spare capacity across batches rather than reallocate the
                // entire chat for each network response.
                let count = initial.len();
                self.messages.append(&mut initial);
                self.messages.rotate_right(count);
            }
            self.trim();
        } else {
            self.want_older = false;
            self.previous_offset = 0.;
            self.archive = Some(archive);
        }
        self.loading = false;
        self.hydrating = false;
    }
    fn display<'a>(&'a self, sender: &'a str) -> &'a str {
        self.members
            .get(sender)
            .map(|p| p.name.as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(sender)
    }
    fn chat_title(&self) -> &str {
        if let Some(peer) = self.peer.as_deref()
            && (self.title == peer
                || self.title.is_empty()
                || self.id.as_ref().is_some_and(|id| id.as_str() == self.title))
            && !self.display(peer).is_empty()
        {
            return self.display(peer);
        }
        &self.title
    }
    // A name followed by a colon is ordinary text unless Matrix reports a mention.
    fn addressed<'a>(&self, msg: &'a Message, body: &'a str) -> (Option<&'a str>, &'a str) {
        for id in &msg.mentions {
            for prefix in [self.display(id), id.as_str()] {
                if let Some(rest) = body.strip_prefix(prefix).and_then(|s| s.strip_prefix(':')) {
                    return (Some(id), rest.trim_start());
                }
            }
        }
        (None, body)
    }
    fn quoted(&self, event: &str, me: &str) -> (String, String) {
        self.visible()
            .iter()
            .chain(&self.messages)
            .find(|m| m.id == event)
            .map(|m| {
                let text = network::forwarded(self.body(m))
                    .1
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(64)
                    .collect();
                let name = if m.sender == me {
                    gettext!("Вы")
                } else {
                    self.display(&m.sender)
                };
                (name.into(), text)
            })
            .unwrap_or_else(|| {
                (
                    gettext!("Ответ").into(),
                    gettext!("Исходное сообщение недоступно").into(),
                )
            })
    }
    fn quote(&self, event: &str) -> String {
        let (name, text) = self.quoted(event, "");
        format!("{name} · {text}")
    }

    fn reaction_summary(&self) -> BTreeMap<&str, BTreeMap<&str, BTreeSet<&str>>> {
        let mut users = BTreeMap::new();
        for (target, key, user) in self.reactions.values() {
            users
                .entry(target.as_str())
                .or_insert_with(BTreeMap::new)
                .entry(key.as_str())
                .or_insert_with(BTreeSet::new)
                .insert(user.as_str());
        }
        users
    }

    fn own_reaction(&self, target: &str, key: &str, me: &str) -> Option<String> {
        self.reactions
            .iter()
            .find(|(_, (t, k, u))| t == target && k == key && u == me)
            .map(|(id, _)| id.clone())
    }

    fn read_by(&self, index: usize) -> Vec<&str> {
        let target = &self.visible()[index];
        let anchors = self.visible()[index..]
            .iter()
            .map(|m| &m.id)
            .collect::<BTreeSet<_>>();
        self.readers
            .iter()
            .filter(|(who, position)| {
                **who != target.sender && position.events().any(|id| anchors.contains(id))
            })
            .map(|(who, _)| who.as_str())
            .collect()
    }
}

impl Preview {
    fn demo() -> Self {
        let mut app = Self {
            me: gettext!("Вы").into(),
            query: String::new(),
            global: true,
            rooms: vec![
                Room {
                    title: gettext!("Анна").into(),
                    direct: true,
                    messages: vec![
                        Message {
                            mentions: vec![],
                            media: None,
                            time: "10:38".into(),
                            id: "$demo0".into(),
                            sender: gettext!("Собеседник").into(),
                            reply: None,
                            body: gettext!("Какой значок лучше видно в трее?").into(),
                        },
                        Message {
                            mentions: vec![],
                            media: None,
                            time: "10:39".into(),
                            id: "$demo1".into(),
                            sender: gettext!("Вы").into(),
                            reply: None,
                            body: gettext!("Мне нравится бирюзовый. А тебе?").into(),
                        },
                        Message {
                            mentions: vec![],
                            media: None,
                            time: "10:46".into(),
                            id: "$demo2".into(),
                            sender: gettext!("Собеседник").into(),
                            reply: None,
                            body: gettext!("Давай сравним на светлой панели.").into(),
                        },
                    ],
                    ..Default::default()
                },
                Room {
                    title: gettext!("Дизайн TMTX").into(),
                    unread: 2,
                    messages: vec![Message {
                        mentions: vec![],
                        media: None,
                        time: "10:37".into(),
                        id: "$demo3".into(),
                        sender: gettext!("Собеседник").into(),
                        reply: None,
                        body: gettext!("Готовы четыре варианта для панели.").into(),
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        for (title, direct, unread, text) in [
            (gettext!("Михаил"), true, 0, gettext!("Скину вечером")),
            (gettext!("Походы"), false, 6, gettext!("Прогноз отличный!")),
            (gettext!("Дарья"), true, 0, gettext!("Спасибо за фото!")),
            (
                gettext!("Команда TMTX"),
                false,
                0,
                gettext!("Новая сборка готова"),
            ),
            (gettext!("Иван"), true, 0, gettext!("Созвонимся завтра")),
        ] {
            app.rooms.push(Room {
                title: title.into(),
                direct,
                unread,
                messages: vec![Message {
                    mentions: vec![],
                    media: None,
                    time: ["10:14", "09:52", "09:08", "08:48", "08:20"][app.rooms.len() - 2].into(),
                    id: format!("$demo{}", app.rooms.len() + 4),
                    sender: title.into(),
                    body: text.into(),
                    reply: None,
                }],
                ..Default::default()
            });
        }
        let id = |i: usize| Id::try_from(format!("!demo{i}:example.org")).unwrap();
        for (i, r) in app.rooms.iter_mut().enumerate() {
            r.at_start = true;
            r.id = Some(id(i));
        }
        app.nav.spaces.insert(
            id(8),
            (gettext!("Работа").into(), vec![id(1), id(2), id(5)]),
        );
        app.nav.spaces.insert(
            id(9),
            (gettext!("Друзья").into(), vec![id(0), id(3), id(4), id(6)]),
        );
        app
    }
}

impl Preview {
    fn matches(&self) -> Vec<(usize, usize)> {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for (i, room) in self.rooms.iter().enumerate() {
            if !self.nav.includes(room) || (!self.global && Some(i) != self.current) {
                continue;
            }
            for (j, msg) in room.visible().iter().enumerate() {
                if room.body(msg).to_lowercase().contains(&q) {
                    hits.push((i, j));
                }
            }
        }
        hits
    }

    fn send(&mut self) {
        const SEND_FAILED: &str =
            gettext_noop!("Сообщение не отправлено. Черновик сохранён, повторите попытку.");
        let Some(room) = self.current.and_then(|i| self.rooms.get_mut(i)) else {
            return;
        };
        if room.draft.trim().is_empty() || self.stopping {
            return;
        }
        let (body, mentions) = room.mentions.message(&room.draft);
        let msg = Message {
            mentions,
            media: None,
            time: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
            id: format!("local:{}", matrix_sdk::ruma::TransactionId::new()),
            sender: self.me.clone(),
            reply: room.reply.clone(),
            body,
        };
        if let Some(session) = &self.session {
            let Some(id) = &room.id else { return };
            if !session.request(Command::Send(id.clone(), Box::new(msg.clone()))) {
                self.notice.error(crate::i18n::gettext(SEND_FAILED));
                return;
            }
            room.outbox.push(msg);
        } else {
            room.messages.push(Message {
                id: format!("$sent{}", room.messages.len()),
                ..msg
            });
        }
        room.draft.clear();
        room.mentions.clear();
        room.reply = None;
        if room.archive.is_some() {
            room.close_history();
        }
        room.reveal_tail = true;
    }

    fn apply(&mut self, update: Update) {
        let badge = matches!(
            &update,
            Update::Flags(..) | Update::Receipt(..) | Update::Left(..) | Update::End(..)
        );
        self.search.observe(&update);
        match update {
            Update::Call(state) => self.call_status(state),
            Update::People(n, result) => self.create.results(n, result),
            Update::Started(result) => self.open_created(result),
            Update::KeyFile(result) => {
                self.key_busy = false;
                match result {
                    Ok(key_file::Done::Imported(n, total)) => {
                        self.search.refresh();
                        // The bounded retry cache may have evicted every event of a
                        // quiet room. Fetch its tail with the newly imported keys.
                        if n > 0 {
                            for room in &mut self.rooms {
                                if room.missing_count() > 0 {
                                    room.repair = true;
                                    room.paused = false;
                                }
                            }
                        }
                        self.notice
                            .info(gettext!("Импортировано ключей — {0} из {1}", n, total));
                    }
                    Ok(key_file::Done::Exported(n)) => {
                        self.notice.info(gettext!("Экспортировано ключей — {0}", n))
                    }
                    Err(reason) => self.notice.error(reason),
                }
            }
            Update::Recovered(status) => {
                self.unlocking = false;
                match status {
                    Some(true) => {
                        self.apply(Update::BackupReady(true));
                        self.sweep_new_rooms = true;
                        self.refresh_after_restore = true;
                        for room in &mut self.rooms {
                            room.keys_checked = None;
                            room.sweep = true;
                        }
                        self.notice.info(gettext!("Ключ резервной копии получен."));
                    }
                    Some(false) => self.notice.error(gettext!(
                        "Хранилище открыто, но ключ активной резервной копии недоступен."
                    )),
                    None => self.notice.error(gettext!(
                        "Не удалось открыть хранилище. Проверьте соединение и ключ или фразу."
                    )),
                }
            }
            Update::BackupResumed => {
                self.offer_recovery = false;
                self.backup_ready = true;
                self.sweep_new_rooms = false;
                // The worker still expects the UI to start indexing after the snapshot.
                self.refresh_after_restore = true;
            }
            Update::BackupReady(ready) => {
                if ready {
                    self.offer_recovery = false;
                }
                if self.backup_ready != ready {
                    self.backup_ready = ready;
                    self.sweep_new_rooms = ready;
                    self.refresh_after_restore = ready;
                    for room in &mut self.rooms {
                        room.keys_checked = None;
                        room.sweep = ready;
                    }
                }
            }
            Update::RetryKeys { changed } => {
                if self.backup_ready {
                    for room in &mut self.rooms {
                        if (changed && room.missing_count() > 0) || room.keys_checked == Some(false)
                        {
                            self.refresh_after_restore = true;
                            if room.loading {
                                room.retry_after_load = true;
                            } else {
                                room.keys_checked = None;
                                room.paused = false;
                                room.sweep = true;
                            }
                        }
                    }
                }
            }
            Update::KeysArrived(id) => {
                if let Some(r) = self.by_id(&id)
                    && r.missing_count() > 0
                    && !r.hydrating
                {
                    r.repair = true;
                }
            }
            Update::KeysFinished(id) => {
                if let Some(room) = self.by_id(&id) {
                    room.loading = false;
                    room.hydrating = false;
                    room.removed_during_load.clear();
                }
            }
            Update::KeysChecked(id, ok) => {
                if let Some(room) = self.by_id(&id) {
                    room.keys_checked = Some(ok);
                    room.sweep = false;
                }
            }
            Update::Quiet(id) => {
                if let Some(room) = self.by_id(&id) {
                    room.quiet = true;
                }
            }
            Update::Alert => desktop::alert(self.account.background),
            Update::Hits(n, h) => self.search.results(n, h),
            Update::Backfill(on, status) => {
                self.auto_index = on;
                self.index_status = status;
            }
            Update::IndexFailed => {
                self.auto_index = false;
                self.index_status.clear();
                self.search.failed();
                self.notice.error(gettext!("Ошибка поискового индекса"));
            }
            Update::Access(id, rights, pins) => {
                if let Some(room) = self.by_id(&id) {
                    room.rights = rights;
                    room.pins = pins;
                }
            }
            Update::Progress(cur, total) => self.progress = (cur, total),
            Update::Edited(id, target, event, user, text, ts) => {
                if let Some(room) = self.by_id(&id) {
                    room.edit(target, event, user, text, ts);
                }
            }
            Update::Bytes(id, event, bytes) => self.media.data(id, event, bytes),
            Update::Downloaded(id, event, ok) => {
                self.progress = (0, 0);
                self.media.finished(id, event, ok, &mut self.notice);
            }
            Update::ActionDone(id, result) => {
                self.working = false;
                self.progress = (0, 0);
                if let Some(room) = self.by_id(&id) {
                    room.selected.clear();
                }
                match result {
                    Ok(Some(text)) => self.notice.info(text),
                    Ok(None) => (),
                    Err(n) => self.notice.error(gettext!(
                        "Операция остановлена. Подтверждено: {0}. Проверьте чат и права.",
                        n
                    )),
                }
            }
            Update::FileProgress(id, txn, percent) => {
                if let Some(room) = self.by_id(&id)
                    && room.outbox.iter().any(|m| m.id == txn)
                {
                    room.upload_progress.insert(txn, percent);
                }
            }
            Update::FileReady(id, txn, media) => {
                if let Some(room) = self.by_id(&id)
                    && let Some(msg) = room.outbox.iter_mut().find(|m| m.id == txn)
                {
                    msg.media = Some(media);
                }
            }
            Update::FilesQueued(id, n) => {
                self.paste.complete(&id, n, &mut self.notice);
                if n > 0 {
                    if let Some(room) = self.by_id(&id) {
                        room.close_history();
                    }
                }
            }
            Update::Verification(dialog) => self.verification = Some(dialog),
            Update::Undecrypted(id, event) => {
                if let Some(room) = self.by_id(&id) {
                    if room.jump_unread.tracking && !room.has_target(&event) {
                        room.jump_unread.pending.insert(event.clone());
                    }
                    if let Some(old) = room.missing.add(event, &room.messages) {
                        room.jump_unread.forget(&old);
                        if !room.has_target(&old) {
                            room.reactions.retain(|_, (id, _, _)| id != &old);
                        }
                    }
                }
            }
            Update::Resolved(id, event, update) => {
                let text = match update.as_deref() {
                    Some(Update::Text(r, m)) if r == &id && m.id == event => Some(m),
                    _ => None,
                };
                let incoming = text.is_some_and(|m| m.sender != self.me);
                if let Some(room) = self.by_id(&id) {
                    let mut relevant = room.missing.resolve(&event, text, &mut room.messages);
                    room.jump_unread.resolve(&event, relevant && incoming);
                    if let Some(a) = &mut room.archive {
                        relevant |= a.missing.resolve(&event, text, &mut a.messages);
                    }
                    room.trim();
                    if relevant && text.is_none() {
                        room.reactions.retain(|_, (id, _, _)| id != &event);
                        if let Some(u) = update {
                            if matches!(
                                &*u,
                                Update::Reaction(..) | Update::Removed(..) | Update::Edited(..)
                            ) {
                                self.apply(*u);
                            }
                        }
                    }
                }
            }
            Update::Refill(id, next, items) => {
                self.apply(Update::History(id.clone(), Page::Resume, next, items));
                if let Some(room) = self.by_id(&id) {
                    room.loading = true;
                    room.hydrating = true;
                }
            }
            Update::HistoryFailed(id, reason) => {
                if let Some(room) = self.by_id(&id) {
                    room.loading = false;
                    if room.hydrating {
                        room.keys_checked = Some(false);
                    }
                    room.hydrating = false;
                    room.removed_during_load.clear();
                    room.paused = true;
                    if room.downloading() {
                        room.pause_download(true);
                    }
                    room.want_older = false;
                    self.notice.error(reason);
                }
            }
            Update::History(id, page, next, items) => {
                if let Some(room) = self.by_id(&id) {
                    room.load_page(page, next, items);
                    if room
                        .focus_event
                        .as_ref()
                        .is_some_and(|e| !room.visible().iter().any(|m| &m.id == e))
                    {
                        self.notice
                            .error(gettext!("Сообщение удалено или ключ ещё недоступен."));
                    }
                }
            }
            Update::Notice(text) => self.notice.info(text),
            Update::Error(text) => self.notice.error(text),
            Update::ReactionUsage(usage) => self.reaction_usage = usage,
            Update::ReactionDone(id, ok) => {
                if let Some(room) = self.by_id(&id) {
                    room.reacting = false;
                }
                if ok {
                    self.notice.info(gettext!("Реакция обновлена"));
                } else {
                    self.notice.error(gettext!("Не удалось обновить реакцию"));
                }
            }
            Update::ShareReads(enabled) => self.share_reads = enabled,
            Update::Reader(id, user, event) => {
                if let Some(room) = self.by_id(&id) {
                    room.record_read(user, event);
                }
            }
            Update::Reaction(id, key, target, emoji, user) => {
                if let Some(room) = self.by_id(&id) {
                    if room.has_target(&target) {
                        // A reaction can add a row without changing the last event ID.
                        if !room.jump_unread.tracking
                            && room.archive.is_none()
                            && room.messages.last().is_some_and(|m| m.id == target)
                        {
                            room.follow_reaction = true;
                        }
                        room.reactions.insert(key, (target, emoji, user));
                    }
                }
            }
            Update::Identity(me, device) => {
                self.device_id = device;
                self.me = me;
                if !self.account.background && !self.temporary && !self.resume_pending {
                    self.account.slot.remember();
                }
                self.status.clear();
            }
            Update::Online(ok) => {
                if ok {
                    self.resume_pending = false;
                }
                if ok && !self.online {
                    for room in &mut self.rooms {
                        if room.keys_checked == Some(false) {
                            room.keys_checked = None;
                            room.sweep = true;
                            room.quiet = room.messages.is_empty();
                            room.paused = false;
                        }
                    }
                }
                self.synced |= ok;
                self.online = ok;
                if ok {
                    self.status.clear();
                } else {
                    self.status = gettext!("Нет связи. Повторяем подключение…").into();
                }
            }
            Update::Space(id, title, kids) => {
                self.nav.spaces.insert(id, (title, kids));
                self.nav.refresh();
            }
            Update::Muted(id, value) => {
                if let Some(room) = self.by_id(&id) {
                    room.muted = value;
                }
            }
            Update::ChatFlags(id, order, marked) => {
                if let Some(room) = self.by_id(&id) {
                    room.pinned = order;
                    room.marked_unread = marked;
                }
            }
            Update::Flags(id, direct, unread) => {
                if let Some(room) = self.by_id(&id) {
                    room.direct = direct;
                    // A sync already in flight can still carry the pre-receipt count.
                    if unread == 0 || room.read_confirmed.as_deref() != room.readable_tail() {
                        room.read_confirmed = None;
                    }
                    room.unread = if room.read_confirmed.is_some() {
                        0
                    } else {
                        unread
                    };
                }
            }
            Update::Receipt(id, event, mode, ok) => {
                if let Some(room) = self.by_id(&id) {
                    let automatic = matches!(mode, ReadMode::Automatic | ReadMode::AutomaticPublic);
                    if automatic {
                        room.read_pending = false;
                        room.read_retry = (!ok).then(|| {
                            std::time::Instant::now() + std::time::Duration::from_secs(30)
                        });
                    }
                    if ok && room.readable_tail() == Some(&event) {
                        room.public_due = None;
                        room.read_confirmed = Some(event);
                        room.unread = 0;
                        room.marked_unread = false;
                    }
                    if !ok && !automatic {
                        self.notice.error(gettext!("Ошибка отправки отметки"));
                    } else if ok && mode == ReadMode::Public {
                        self.notice.info(gettext!("Публичная отметка отправлена"));
                    }
                }
            }
            Update::PreviousBatch(id, token) => {
                if let Some(r) = self.by_id(&id)
                    && r.prefill
                    && !r.at_start
                    && r.earlier.is_none()
                {
                    r.earlier = Some(token);
                }
            }
            Update::OfferRecovery => self.offer_recovery = !self.backup_ready,
            Update::CachedPicture(source, photo) => self.avatars.warm(source, photo),
            Update::Picture(source, image) => self.avatars.finish(source, image),
            Update::MentionMembers(id, members) => {
                if let Some(room) = self.by_id(&id) {
                    room.mentions.loaded = members.is_some();
                    if let Some(members) = members {
                        // Membership events received during this request take precedence.
                        for (id, member) in members {
                            room.members.entry(id).or_insert(member);
                        }
                        room.mentions.refresh();
                    }
                }
            }
            Update::Profiles(id, peer, picture, members) => {
                if let Some(room) = self.by_id(&id) {
                    if !members.is_empty() {
                        room.mentions.refresh();
                    }
                    room.members.extend(members);
                    room.peer = peer;
                    room.picture = picture;
                }
            }
            Update::Room(id, title) => {
                if let Some(r) = self.by_id(&id) {
                    r.title = title;
                } else {
                    self.rooms.push(Room {
                        id: Some(id),
                        prefill: true,
                        sweep: self.sweep_new_rooms,
                        title,
                        ..Default::default()
                    });
                }
            }
            Update::Left(id) => {
                self.media.clear(&id, None);
                if self.nav.spaces.remove(&id).is_some() {
                    self.nav.refresh();
                }
                if let Some(index) = self.rooms.iter().position(|r| r.id.as_ref() == Some(&id)) {
                    self.rooms.remove(index);
                    self.current = match self.current {
                        Some(i) if i == index => None,
                        Some(i) if i > index => Some(i - 1),
                        other => other,
                    };
                }
            }
            Update::Text(id, msg) => {
                let incoming = msg.sender != self.me;
                let public_due = self.synced && self.share_reads && incoming;
                if let Some(room) = self.by_id(&id) {
                    if let Some(existing) = room.messages.iter_mut().find(|m| m.id == msg.id) {
                        if msg.media.is_some() && existing.media.is_none() {
                            *existing = msg;
                        }
                    } else if room
                        .missing
                        .resolve(&msg.id, Some(&msg), &mut room.messages)
                    {
                        room.jump_unread.resolve(&msg.id, incoming);
                    } else {
                        if incoming && room.jump_unread.tracking {
                            room.jump_unread.messages.insert(msg.id.clone());
                        }
                        // Muted rooms may have a zero notification count.
                        room.public_due = public_due.then(|| msg.id.clone());
                        room.messages.push(msg);
                    }
                    room.trim();
                }
            }
            Update::Queued(id, local, txn) => {
                if let Some(room) = self.by_id(&id)
                    && let Some(msg) = room.outbox.iter_mut().find(|m| m.id == local)
                {
                    msg.id = txn;
                }
            }
            Update::Restored(id, msg, failed) => {
                if let Some(room) = self.by_id(&id)
                    && !room.outbox.iter().any(|m| m.id == msg.id)
                {
                    if failed {
                        room.failed.insert(msg.id.clone());
                    }
                    room.reveal_tail |= msg.media.is_some();
                    room.outbox.push(msg);
                }
            }
            Update::Sent(id, txn, event) => {
                if let Some(mut msg) = self.by_id(&id).and_then(|room| room.take_outgoing(&txn)) {
                    msg.id = event;
                    // During upload the SDK uses a cache-only local URI. Never
                    // pass this URI on to downloads or another room.
                    if msg.media.as_ref().is_some_and(|media| {
                        !matches!(
                            media.source,
                            matrix_sdk::ruma::events::room::MediaSource::Encrypted(_)
                        )
                    }) {
                        msg.media = None;
                    }
                    self.apply(Update::Text(id, msg));
                }
            }
            Update::Discarded(id, txn) => {
                if let Some(room) = self.by_id(&id) {
                    room.take_outgoing(&txn);
                }
            }
            Update::Retrying(id, txn) => {
                if let Some(room) = self.by_id(&id) {
                    room.failed.remove(&txn);
                }
            }
            Update::Removed(id, event) => {
                self.media.clear(&id, Some(&event));
                if let Some(room) = self.by_id(&id) {
                    room.edits
                        .retain(|e, edit| e != &event && edit.target != event);
                    room.selected.remove(&event);
                    if room.loading {
                        room.removed_during_load.insert(event.clone());
                    }
                    if room.reply.as_ref() == Some(&event) {
                        room.reply = None;
                    }
                    room.jump_unread.forget(&event);
                    room.missing.remove(&event, &mut room.messages);
                    if let Some(a) = &mut room.archive {
                        a.missing.remove(&event, &mut a.messages);
                    }
                    room.reactions
                        .retain(|id, (target, _, _)| id != &event && target != &event);
                }
            }
            Update::Failed(id, txn) => {
                if let Some(room) = self.by_id(&id)
                    && room.outbox.iter().any(|m| m.id == txn)
                {
                    room.failed.insert(txn);
                }
            }
            Update::End(reason) => {
                let cancelled = self.session.as_ref().is_some_and(Session::stopping);
                let before_login = self.me.is_empty() && !self.synced && !self.stopping;
                let saved = cancelled && !self.temporary && !self.me.is_empty();
                *self = Self {
                    account: accounts::Account {
                        slot: self.account.slot,
                        background: self.account.background,
                        ..Default::default()
                    },
                    geometry: self.geometry,
                    updater: std::mem::take(&mut self.updater),
                    appearance: self.appearance,
                    config: self.config.take(),
                    status: reason.into(),
                    global: true,
                    server: if before_login {
                        std::mem::take(&mut self.server)
                    } else {
                        String::new()
                    },
                    user: if before_login {
                        std::mem::take(&mut self.user)
                    } else {
                        String::new()
                    },
                    resume_pending: (self.resume_pending || saved) && !self.stopping,
                    temporary: self.temporary && self.me.is_empty(),
                    login_options: self.temporary && self.me.is_empty(),
                    ..Default::default()
                };
            }
        }
        if badge {
            self.update_badge();
        }
    }

    fn by_id(&mut self, id: &Id) -> Option<&mut Room> {
        self.rooms.iter_mut().find(|r| r.id.as_ref() == Some(id))
    }

    fn show(&mut self, ctx: &egui::Context) {
        let before = self.appearance;
        before.apply(ctx);
        self.updater.poll();
        let active = self
            .current
            .and_then(|i| self.rooms.get(i))
            .and_then(|r| r.id.as_ref())
            .filter(|_| !self.stopping);
        self.media.poll_player(ctx, active, &mut self.notice);
        let mut tail_visible = false;
        self.content(ctx, &mut tail_visible);
        let c = before.colors();
        if let Some(dialog) = &mut self.verification {
            if let verification::Stage::Finished(status) = dialog.stage {
                match status {
                    verification::SUCCESS | verification::CANCELLED => {
                        self.notice.info(i18n::gettext(status))
                    }
                    _ => self.notice.error(status),
                }
                self.verification = None;
            }
        }
        self.call_window(ctx, c);
        self.recovery_window(ctx);
        self.recovery_offer(ctx, c);
        if let (Some(dialog), Some(session)) = (&mut self.key_dialog, &self.session)
            && (self.stopping || dialog.show(ctx, session, &mut self.key_busy, c))
        {
            self.key_dialog = None;
        }
        if self.confirm_logout {
            let dialog = dialogs::sheet(ctx,"logout",c).show(ctx, |ui| {
                ui.set_width(410.);
                dialogs::header(ui,2,gettext!("Выйти из аккаунта?"),c);
                ui.label(gettext!("Выход завершит сеанс и удалит его локальные ключи. Чтобы сохранить постоянный сеанс, просто закройте окно приложения."));
                if self.logout_blocked {ui.colored_label(c.warning,gettext!("Очередь запросов занята. Повторите выход."));}
                if dialogs::actions(ui,gettext!("Выйти из аккаунта"),true,appearance::Colors{button:c.warning,button_text:c.base,..c}){
                    self.stopping=self.session.as_ref().is_some_and(|s|s.request(Command::Logout));
                    self.confirm_logout=!self.stopping;
                    self.logout_blocked = !self.stopping;
                }
            });
            if dialog.should_close() {
                self.confirm_logout = false;
            }
        }
        self.preferences(ctx);
        self.creation_window(ctx);
        self.action_dialog(ctx);
        self.media
            .show(ctx, &mut self.notice, &self.rooms, self.session.as_ref(), c);
        if let (Some(session), Some(room)) =
            (&self.session, self.current.and_then(|i| self.rooms.get(i)))
        {
            self.paste.dialog(
                ctx,
                room.id.as_ref(),
                room.chat_title(),
                session,
                !self.stopping,
                &mut self.notice,
                c,
            );
        }
        if let Some(dialog) = &mut self.verification {
            dialog.window(ctx, c);
        }
        if self.updater.prompt_pending() && !self.stopping && !self.key_busy {
            self.updater.restart_dialog(
                ctx,
                c,
                {
                    let recording = self.voice.is_some() || self.account.other_drafts;
                    recording || self.rooms.iter().any(|r| !r.draft.is_empty())
                },
                self.account.other_temporary || (self.temporary && self.session.is_some()),
            );
        }
        self.mark_visible_read(ctx, tail_visible);
        if self.session.is_some() {
            self.notice.show(ctx, c);
        }
        if self.appearance != before {
            if let Some(path) = &self.config {
                self.save_failed = self.appearance.save(path).is_err();
            }
            ctx.request_repaint();
        }
    }
    fn request_visible_history(&mut self) {
        if self.rooms.is_empty()
            || !self.online
            || self.stopping
            || self.unlocking
            || self.rooms.iter().filter(|r| r.loading).count() >= 3
        {
            return;
        }
        let Some(s) = &self.session else {
            return;
        };
        for room in &mut self.rooms {
            if !room.loading
                && std::mem::take(&mut room.retry_after_load)
                && (room.missing_count() > 0 || room.keys_checked == Some(false))
            {
                room.keys_checked = None;
                room.sweep = true;
            }
        }
        if let Some(r) = self.rooms.iter_mut().find(|r| {
            r.downloading()
                && !r.loading
                && !r.quiet
                && r.archive.is_none()
                && !r.at_start
                && !r.needs_restore(self.backup_ready)
        }) && let Some(id) = &r.id
        {
            r.loading = s.request(Command::History(
                id.clone(),
                Page::Prepend(r.earlier.clone()),
            ));
            if !r.loading {
                r.pause_download(true);
            }
            return;
        }
        let eligible = |room: &Room| !room.loading && room.needs_restore(self.backup_ready);
        let target = if self
            .current
            .and_then(|i| self.rooms.get(i))
            .is_some_and(eligible)
        {
            self.current
        } else if self.rooms.iter().filter(|r| r.hydrating).count() >= 2 {
            return;
        } else {
            self.rooms
                .iter()
                .enumerate()
                .filter(|(_, r)| eligible(r))
                .min_by_key(|(_, r)| {
                    (
                        r.needs_tail(),
                        r.pinned.is_none(),
                        !r.quiet && r.missing_count() == 0,
                    )
                })
                .map(|(i, _)| i)
        };
        let Some(i) = target else {
            if self.refresh_after_restore && !self.rooms.iter().any(|r| r.loading) {
                self.refresh_after_restore = !s.request(Command::RefreshIndex);
            }
            return;
        };
        let room = &mut self.rooms[i];
        if let Some(id) = room.id.clone() {
            let backup = self.backup_ready && room.needs_keys();
            let cmd = if backup || room.repair {
                let gaps = room.archive.as_ref().map_or(&room.missing, |a| &a.missing);
                let missing = gaps
                    .0
                    .iter()
                    .rev()
                    .map(|(event, _)| event.clone())
                    .collect();
                let refill = room.archive.is_none()
                    && (room.quiet
                        || (room.prefill && !room.at_start && room.sweep)
                        || (room.messages.is_empty() && room.earlier.is_none()));
                Command::RoomKeys(id, refill, missing, backup)
            } else if room.needs_tail() {
                Command::History(id, Page::Prepend(room.earlier.clone()))
            } else {
                Command::History(id, Page::Resume)
            };
            room.loading = s.request(cmd);
            room.hydrating = room.loading;
            if room.loading {
                room.quiet = false;
                room.repair = false;
            }
        }
    }
    fn mark_visible_read(&mut self, ctx: &egui::Context, visible: bool) {
        let previous = self.read_candidate.take();
        if !visible
            || !self.online
            || self.stopping
            || self.settings
            || self.account.open
            || self.offer_recovery
            || self.verification.is_some()
            || self.recovery_open
            || self.media.viewing()
            || !ctx.input(|i| i.focused && i.viewport().minimized != Some(true))
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        let Some(room) = self.current.and_then(|i| self.rooms.get_mut(i)) else {
            return;
        };
        if room.archive.is_some() || room.read_pending {
            return;
        }
        let (Some(id), Some(event)) = (&room.id, room.readable_tail()) else {
            return;
        };
        let share = self.share_reads && room.messages.last().is_some_and(|m| m.sender != self.me);
        if room.unread == 0 && !(share && room.public_due.as_deref() == Some(event)) {
            return;
        }
        let mode = if share {
            ReadMode::AutomaticPublic
        } else {
            ReadMode::Automatic
        };
        if let Some(wait) = room
            .read_retry
            .and_then(|t| t.checked_duration_since(std::time::Instant::now()))
        {
            ctx.request_repaint_after(wait);
            return;
        }
        // Ignore quick switches through chats and the first layout pass.
        let now = ctx.input(|i| i.time);
        let candidate = previous
            .filter(|(r, e, _)| r == id && e == event)
            .unwrap_or_else(|| (id.clone(), event.to_owned(), now + 0.35));
        if candidate.2 > now {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(candidate.2 - now));
            self.read_candidate = Some(candidate);
        } else if session.request(Command::Read(candidate.0, candidate.1, mode)) {
            room.read_pending = true;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(350));
        }
    }

    fn content(&mut self, ctx: &egui::Context, tail_visible: &mut bool) {
        let c = self.appearance.colors();
        let mut budget = EventBudget::new();
        while let Some(event) = self.session.as_ref().and_then(|s| s.events.try_recv().ok()) {
            if matches!(event, Update::End(_)) {
                ctx.memory_mut(|m| m.data.clear());
            }
            self.apply(event);
            if budget.exhausted() {
                ctx.request_repaint();
                break;
            }
        }
        let live = self.session.is_some();
        if !live && self.rooms.is_empty() {
            self.login(ctx);
            return;
        }
        if live {
            let waiting = self.stopping
                || self.session.as_ref().is_some_and(Session::stopping)
                || (!self.synced && !self.online)
                || self.rooms.is_empty();
            if waiting {
                self.voice = None;
                self.media.stop_preview();
                self.session_screen(ctx);
                return;
            }
        }
        let accent = c.accent;
        self.sidebar(ctx);
        appearance::background(ctx, self.appearance);
        self.check_voice();
        let Some(current) = self.current else {
            // Sync order is not a user selection. Continue recovery without
            // displaying a conversation or creating a hidden composer.
            self.request_visible_history();
            egui::CentralPanel::default()
                .frame(Frame::new().inner_margin(16))
                .show(ctx, |ui| {
                    let size = (ui.max_rect().size().min_elem() * 0.19).clamp(72., 112.);
                    let rect = egui::Rect::from_center_size(
                        ui.max_rect().center(),
                        egui::Vec2::splat(size),
                    );
                    egui::Image::new(&appearance::texture(ctx, true)).paint_at(ui, rect);
                });
            return;
        };
        // Reserve capacity for a visible history request before advancing the backlog.
        if self.rooms[current].needs_restore(self.backup_ready) {
            self.request_visible_history();
        }
        let fade = self
            .transition
            .opacity(ctx, self.rooms[current].id.as_ref());
        egui::TopBottomPanel::bottom("composer")
            .show_separator_line(false)
            .default_height(70.)
            .frame(Frame::new().inner_margin(egui::Margin {
                left: 14,
                right: 14,
                top: 8,
                bottom: 14,
            }))
            .show(ctx, |ui| {
                if self.voice_bar(ui, c) {
                    return;
                }
                let room = &mut self.rooms[current];
                if let Some(target) = &room.reply {
                    let quote = room.quote(target);
                    ui.horizontal(|ui| {
                        if ui.button(gettext!("Отменить ответ")).clicked() {
                            room.reply = None;
                        }
                        emoji::label(ui, &quote, 14., accent, emoji::Kind::Preview);
                    });
                }
                ui.scope(|ui| {
                    let room = &mut self.rooms[current];
                    let available = !self.stopping;
                    let draft_id = ui.make_persistent_id(("draft", current, &room.id));
                    let attachment_room = room.id.as_ref().filter(|_| {
                        live && available
                            && self.key_dialog.is_none()
                            && !self.recovery_open
                            && !self.offer_recovery
                            && self.verification.is_none()
                    });
                    if let Some(id) = attachment_room {
                        self.paste.input(ui, id, draft_id, &mut self.notice);
                    }
                    if available {
                        formatting::shortcuts(ui, draft_id, &mut room.draft);
                        room.mentions.keys(ui, draft_id);
                    }
                    let emoji::Composer {
                        field,
                        clip,
                        action,
                    } = emoji::composer(
                        ui,
                        draft_id,
                        &mut room.draft,
                        &room.mentions,
                        c,
                        available,
                        live,
                    );
                    if let Some(id) = attachment_room
                        && let Some(source) =
                            message_menu::attachments(ui, clip, draft_id, !self.paste.busy(), c)
                    {
                        self.paste.start(ui.ctx(), id.clone(), source);
                        field.request_focus();
                    }
                    if ui
                        .memory_mut(|m| m.data.remove_temp::<bool>("focus-draft".into()))
                        .is_some()
                    {
                        field.request_focus();
                    }
                    if available {
                        field.context_menu(|ui| {
                            formatting::menu(ui, field.id, &mut room.draft);
                            for (label, cmd) in [
                                (gettext!("Вырезать"), egui::ViewportCommand::RequestCut),
                                (gettext!("Копировать"), egui::ViewportCommand::RequestCopy),
                                (gettext!("Вставить"), egui::ViewportCommand::RequestPaste),
                            ] {
                                if ui.button(label).clicked() {
                                    ui.close();
                                    field.request_focus();
                                    if let Some(id) = room.id.as_ref().filter(|_| {
                                        live && matches!(cmd, egui::ViewportCommand::RequestPaste)
                                    }) {
                                        self.paste.start(
                                            ui.ctx(),
                                            id.clone(),
                                            paste::Source::Clipboard(None),
                                        );
                                    } else {
                                        ui.ctx().send_viewport_cmd(cmd);
                                    }
                                }
                            }
                            if ui.button(gettext!("Выделить всё")).clicked() {
                                ui.close();
                                field.request_focus();
                                if let Some(mut state) =
                                    egui::text_edit::TextEditState::load(ctx, field.id)
                                {
                                    state.cursor.set_char_range(Some(
                                        egui::text::CCursorRange::two(
                                            egui::text::CCursor::new(0),
                                            egui::text::CCursor::new(room.draft.chars().count()),
                                        ),
                                    ));
                                    state.store(ctx, field.id);
                                }
                            }
                        });
                    }
                    if let Some(id) = attachment_room
                        && room.draft.is_empty()
                        && room.reply.is_none()
                        && !self.paste.busy()
                        && !self.paste.confirming()
                    {
                        if let Some(draft) = voice::Draft::microphone(ui, action, id, c) {
                            self.media.stop_playback();
                            self.voice = Some(draft);
                        }
                        return;
                    }
                    let send = ui.interact(action, draft_id.with("send"), egui::Sense::click());
                    composer_action(ui, action, &send, c);
                    if available {
                        send_arrow(ui.painter(), action.center(), c.button_text);
                    } else {
                        egui::Spinner::new()
                            .color(c.button_text)
                            .paint_at(ui, action.shrink(12.));
                    }
                    send.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            available,
                            if live {
                                gettext!("Отправить")
                            } else {
                                gettext!("Добавить")
                            },
                        )
                    });
                    let send = send
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if live {
                            gettext!("Отправить  Enter")
                        } else {
                            gettext!("Добавить")
                        });
                    let enter = emoji::send_on_enter(ui, &field);
                    let picked = available
                        && room.mention_picker(
                            ui,
                            &field,
                            enter,
                            &self.me,
                            &mut self.avatars,
                            self.session.as_ref(),
                            c,
                        );
                    if available
                        && !self.paste.confirming()
                        && (send.clicked() || (enter && !picked))
                    {
                        self.send();
                        field.request_focus();
                    }
                });
            });
        let mut prompt = None;
        let mut toggle = None;
        let mut chosen = None;
        let mut reply_to = None;
        let mut reaction = None;
        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(16))
            .show(ctx, |ui| {
                let room = &mut self.rooms[current];
                if let (Some(a), Some(id), Some(session)) = (&room.archive, &room.id, &self.session)
                {
                    let mut all = false;
                    let mut page = None;
                    let mut close = false;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(gettext!(
                            "История · стр. {0} · сообщений {1}",
                            a.previous.len() + 1,
                            a.messages.len()
                        ));
                        if ui
                            .add_enabled(
                                !room.loading && a.next.is_some(),
                                egui::Button::new(gettext!("Раньше")),
                            )
                            .clicked()
                        {
                            page = a.next.clone().map(Page::Older);
                        }
                        if ui
                            .add_enabled(
                                !room.loading && !a.previous.is_empty(),
                                egui::Button::new(gettext!("Позже")),
                            )
                            .clicked()
                        {
                            page = a.previous.last().map(|t| {
                                t.clone().map_or_else(
                                    || a.anchor.clone().map_or(Page::Recent, Page::Context),
                                    Page::Newer,
                                )
                            });
                        }
                        all = ui
                            .add_enabled(
                                !room.loading,
                                egui::Button::new(gettext!("Загрузить всю историю")),
                            )
                            .clicked();
                        close = ui
                            .add_enabled(!room.loading, egui::Button::new(gettext!("К чату")))
                            .clicked();
                    });
                    if !a.missing.0.is_empty() {
                        ui.colored_label(
                            c.warning,
                            gettext!(
                                "Не удалось расшифровать событий: {0}. {1}",
                                a.missing.0.len(),
                                room.key_hint(self.backup_ready)
                            ),
                        );
                    } else if a.messages.is_empty() {
                        ui.label(gettext!("На этой странице нет текстовых сообщений."));
                    }
                    if a.next.is_none() {
                        ui.label(gettext!("Начало доступной истории"));
                    }
                    if let Some(page) = page {
                        room.loading = session.request(Command::History(id.clone(), page));
                    }
                    if all {
                        room.start_download();
                    }
                    if close {
                        room.close_history();
                    }
                }
                if room.archive.is_none() && !room.missing.0.is_empty() {
                    ui.colored_label(
                        c.warning,
                        gettext!(
                            "Не удалось расшифровать событий: {0}. {1}",
                            room.missing.0.len(),
                            room.key_hint(self.backup_ready)
                        ),
                    );
                }
                room.progress(ui);
                if room.loading
                    && room.download.is_none()
                    && (room.visible().is_empty() || room.archive.is_some())
                {
                    ui.label(gettext!("Загрузка истории…"));
                }
                let room = &self.rooms[current];
                let header = egui::Rect::from_min_size(
                    ui.max_rect().min - egui::vec2(16., 16.),
                    egui::vec2(ui.max_rect().width() + 32., 70.),
                );
                if room.download.is_none()
                    && room.archive.is_none()
                    && !room.loading
                    && room.missing.0.is_empty()
                {
                    ui.painter().rect_filled(header, 0, c.base);
                }
                let (bar, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 40.),
                    egui::Sense::hover(),
                );
                let at = bar.left_center() + egui::vec2(20., 0.);
                if !self
                    .avatars
                    .paint(ui, at, room.avatar_source(), self.session.as_ref())
                {
                    appearance::avatar(ui, at, room.chat_title(), !room.direct);
                }
                let search = egui::Rect::from_center_size(
                    bar.right_center() - egui::vec2(17., 0.),
                    egui::Vec2::splat(34.),
                );
                let res = ui
                    .interact(search, ui.id().with("find-room"), egui::Sense::click())
                    .on_hover_text(gettext!("Поиск в чате  Ctrl+F"));
                ui.painter().rect_filled(
                    search,
                    17,
                    if res.hovered() { c.selected } else { c.soft },
                );
                appearance::icon(ui, 7, search.center(), 18., c.ink);
                if res.clicked() {
                    self.global = false;
                    ctx.memory_mut(|m| m.request_focus("room-search".into()));
                }
                let call = search.translate(egui::vec2(-40., 0.));
                if let Some(id) = room.id.as_ref().filter(|_| live) {
                    self.calls.button(ui, call, id, room.ongoing, c);
                }
                let history = egui::Rect::from_center_size(
                    call.left_center() - egui::vec2(46., 0.),
                    egui::vec2(80., 32.),
                );
                let show_all = live
                    && room.id.is_some()
                    && room.archive.is_none()
                    && room.download.is_none()
                    && !room.at_start;
                let compact = bar.width() < 530.;
                let w = if compact { 48. } else { 108. };
                let full_rect = egui::Rect::from_center_size(
                    history.left_center() - egui::vec2(w * 0.5 + 6., 0.),
                    egui::vec2(w, 32.),
                );
                let start = show_all
                    && ui
                        .add_enabled_ui(!room.loading, |ui| {
                            ui.put(
                                full_rect,
                                egui::Button::new(if compact {
                                    gettext!("Вся")
                                } else {
                                    gettext!("Вся история")
                                })
                                .corner_radius(16),
                            )
                            .on_hover_text(gettext!("Загрузить всю историю в этот чат"))
                        })
                        .inner
                        .clicked();
                let mut title = bar;
                title.min.x += 50.;
                title.max.x = if show_all {
                    full_rect.left()
                } else if live {
                    history.left()
                } else {
                    search.left()
                } - 6.;
                ui.scope_builder(egui::UiBuilder::new().max_rect(title), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ui.add(
                        egui::Label::new(
                            RichText::new(room.chat_title()).font(appearance::semibold(16.)),
                        )
                        .truncate(),
                    );
                    let label = if live {
                        gettext!("Сквозное шифрование")
                    } else {
                        gettext!("Демонстрация · без подключения к Matrix")
                    };
                    let response = ui.add(
                        egui::Label::new(RichText::new(label).size(12.).color(if live {
                            c.accent
                        } else {
                            c.dim
                        }))
                        .truncate(),
                    );
                    if let Some(id) = room.id.as_ref().filter(|_| live) {
                        response.on_hover_text(id.as_str());
                    }
                });
                if start {
                    self.rooms[current].start_download();
                } else if live
                    && room.id.is_some()
                    && ui
                        .add_enabled_ui(!room.loading && !room.downloading(), |ui| {
                            ui.put(
                                history,
                                egui::Button::new(gettext!("История")).corner_radius(16),
                            )
                        })
                        .inner
                        .clicked()
                {
                    let id = room.id.clone().unwrap();
                    self.rooms[current].loading = self
                        .session
                        .as_ref()
                        .unwrap()
                        .request(Command::History(id, Page::Recent));
                }
                if let Some(session) = &self.session {
                    self.rooms[current].send_error(ui, session, c, &mut self.notice);
                }
                ui.add_space(6.);
                actions::bar(ui, &mut self.rooms[current], &self.me, &mut prompt);
                let r = &mut self.rooms[current];
                if !r.loading
                    && !r.downloading()
                    && let Some(target) = r.open_pin.take()
                {
                    if let (Some(s), Some(id)) = (&self.session, &r.id) {
                        r.loading = s.request(Command::History(id.clone(), Page::Context(target)));
                    }
                }
                let reveal = std::mem::take(&mut r.reveal_tail);
                let follow_reaction = std::mem::take(&mut r.follow_reaction);
                let focus = r.focus_event.take();
                let room = &self.rooms[current];
                ui.add_space(12.);
                let jump = ui.memory_mut(|m| m.data.remove_temp::<usize>("jump".into()));
                let reveal = reveal
                    || (follow_reaction
                        && jump.is_none()
                        && focus.is_none()
                        && room.archive.is_none()
                        && !room.jump_unread.tracking
                        && !ui.input(|i| {
                            i.raw_scroll_delta.y > 0.
                                || i.smooth_scroll_delta.y > 0.
                                || i.pointer.is_decidedly_dragging()
                        }));
                let mut manual = false;
                let virtualized = room.archive.is_none()
                    && (room.visible().len() >= 80 || room.download.is_some());
                let mut rows = room.rows.borrow_mut();
                // Let the floating scrollbar expand into the panel's right margin.
                // Keep the same line width for layout, cached heights and hover.
                let timeline_bounds = ui.available_rect_before_wrap();
                let message_width = ui.available_width();
                let bar = ui.spacing().scroll;
                ui.set_max_width(message_width + bar.bar_width + bar.bar_inner_margin);
                let mut scroll = egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .id_salt((
                        "chat",
                        &room.id,
                        current,
                        room.archive.as_ref().map(|a| a.previous.len()),
                    ))
                    .stick_to_bottom(jump.is_none() && focus.is_none())
                    .animated(!virtualized && jump.is_none() && focus.is_none());
                if virtualized && let Some(y) = rows.prepare(room.visible(), message_width, jump) {
                    scroll = scroll.vertical_scroll_offset(y);
                }
                if reveal && virtualized && !room.visible().is_empty() {
                    scroll = scroll.vertical_scroll_offset(rows.y(room.visible().len()));
                }
                let missing = |id: &str| id.starts_with('@') && !room.members.contains_key(id);
                let lookup = !room.names_requested && !room.mentions.loaded && self.online && live;
                let mut need_names = lookup && room.readers.keys().any(|id| missing(id));
                let timeline = scroll.show_viewport(ui, |ui, viewport| {
                    ui.set_max_width(message_width);
                    ui.multiply_opacity(fade);
                    if room.archive.is_none()
                        && room.download.is_none()
                        && room.id.is_some()
                        && self.online
                    {
                        ui.vertical_centered(|ui| {
                            if room.at_start {
                                ui.weak(gettext!("Начало переписки"));
                            } else {
                                manual = ui
                                    .add_enabled(
                                        !room.loading,
                                        egui::Button::new(gettext!("Загрузить раньше")),
                                    )
                                    .clicked();
                            }
                        });
                    }
                    ui.spacing_mut().item_spacing.y = 5.;
                    let mut summaries = room.reaction_summary();
                    let latest_read = room.latest_read(&self.me);
                    let pending = if room.archive.is_none() {
                        &room.outbox[..]
                    } else {
                        &[]
                    };
                    let messages = room.visible();
                    let origin = ui.cursor().top();
                    let header = origin - ui.max_rect().top();
                    let first = if virtualized {
                        rows.first_visible(viewport.top() - header)
                    } else {
                        0
                    };
                    let start = first.saturating_sub(2);
                    if start > 0 {
                        ui.add_space(rows.y(start));
                    }
                    let mut previous_day = start
                        .checked_sub(1)
                        .map(|i| date_parts(&messages[i].time).0)
                        .unwrap_or("");
                    let mut end = start;
                    let mut delta = 0.;
                    let mut correction = 0.;
                    for (j, msg) in messages.iter().chain(pending).enumerate().skip(start) {
                        let local = j >= messages.len();
                        let top = ui.cursor().top();
                        if virtualized
                            && !local
                            && !reveal
                            && top - origin > viewport.bottom() + 240.
                            && j > first
                        {
                            break;
                        }
                        ui.push_id(&msg.id, |ui| {
                            let day = date_parts(&msg.time).0;
                            if !day.is_empty() && day != previous_day {
                                previous_day = day;
                                ui.vertical_centered(|ui| {
                                    let label = ui.painter().layout_no_wrap(
                                        date_label(day),
                                        egui::FontId::proportional(12.),
                                        c.ink,
                                    );
                                    let (rect, _) = ui.allocate_exact_size(
                                        label.size() + egui::vec2(22., 8.),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(rect, 12., c.soft);
                                    ui.painter().galley(
                                        rect.center() - label.size() * 0.5,
                                        label,
                                        c.ink,
                                    );
                                });
                            }
                            if room.archive.as_ref().is_some_and(|a| {
                                a.previous.is_empty() && a.anchor.as_ref() == Some(&msg.id)
                            }) {
                                ui.colored_label(c.accent, gettext!("Найденное сообщение"));
                            }
                            let (layout, fill) = if msg.sender == self.me {
                                (Layout::right_to_left(Align::Center), c.sent)
                            } else {
                                (Layout::left_to_right(Align::Center), c.received)
                            };
                            let reactions = summaries.remove(msg.id.as_str()).unwrap_or_default();
                            if lookup && !need_names {
                                need_names = missing(&msg.sender)
                                    || reactions.values().flatten().any(|id| missing(id));
                            }
                            let row = ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 0.),
                                layout,
                                |ui| {
                                    let check = (!local && !room.selected.is_empty()).then(|| {
                                        ui.allocate_space(egui::vec2(23., 23.)).1.center().x
                                    });
                                    if live && ui.available_width() >= 300. {
                                        let (r, _) = ui.allocate_exact_size(
                                            egui::Vec2::splat(38.),
                                            egui::Sense::hover(),
                                        );
                                        if !self.avatars.paint(
                                            ui,
                                            r.center(),
                                            room.sender_source(&msg.sender),
                                            self.session.as_ref(),
                                        ) {
                                            appearance::avatar(
                                                ui,
                                                r.center(),
                                                room.avatar_label(&msg.sender),
                                                false,
                                            );
                                        }
                                    }
                                    let bubble = Frame::new()
                                        .fill(fill)
                                        .stroke(egui::Stroke::new(
                                            1.,
                                            fill.lerp_to_gamma(c.ink, 0.12),
                                        ))
                                        .corner_radius(if msg.sender == self.me {
                                            egui::CornerRadius {
                                                se: 5,
                                                ..egui::CornerRadius::same(16)
                                            }
                                        } else {
                                            egui::CornerRadius {
                                                sw: 5,
                                                ..egui::CornerRadius::same(16)
                                            }
                                        })
                                        .inner_margin(egui::Margin::symmetric(11, 8))
                                        .show(ui, |ui| {
                                            let limit =
                                                (ui.available_width() * 0.76).clamp(64., 640.);
                                            let thumb = room
                                                .id
                                                .as_ref()
                                                .and_then(|id| self.media.thumbnail_width(id, msg));
                                            let formatted = room.formatted(msg);
                                            let (source, body) = network::forwarded(formatted);
                                            let (recipient, body) = room.addressed(msg, body);
                                            let rich =
                                                formatting::Display::new(ui, formatted, body, c);
                                            let forwarded = source.map(|id| {
                                                gettext!("Переслано · {0}", room.display(id))
                                            });
                                            let sender = if msg.sender == self.me {
                                                gettext!("Вы")
                                            } else {
                                                room.display(&msg.sender)
                                            };
                                            let hide_name = !local
                                                && msg.media.as_ref().is_some_and(|m| {
                                                    (m.kind == network::MediaKind::Voice
                                                        && body == m.kind.label())
                                                        || (thumb.is_some()
                                                            || m.kind.audio_or_video())
                                                            && body
                                                                .strip_prefix(m.kind.label())
                                                                .and_then(|s| s.strip_prefix(" · "))
                                                                == Some(m.name.as_str())
                                                });
                                            let quote = msg
                                                .reply
                                                .as_ref()
                                                .map(|target| room.quoted(target, &self.me));
                                            let author = (!room.direct && msg.sender != self.me)
                                                || source.is_some();
                                            let delivery = (msg.sender == self.me && live)
                                                .then(|| room.delivery(j, latest_read));
                                            let measure = |text: &str, font| {
                                                ui.painter()
                                                    .layout(text.to_owned(), font, c.ink, limit)
                                                    .size()
                                                    .x
                                                    .ceil()
                                            };
                                            let stamp =
                                                measure(
                                                    date_parts(&msg.time).1,
                                                    egui::FontId::proportional(12.),
                                                ) + if delivery.is_some() { 26. } else { 1. };
                                            let body_width = if hide_name {
                                                0.
                                            } else {
                                                emoji::body_width(ui, body, rich.as_ref(), limit)
                                                    + 2.
                                            };
                                            let mut width = stamp.max(body_width);
                                            if author {
                                                width = width.max(
                                                    measure(sender, appearance::semibold(14.)) + 3.,
                                                );
                                            }
                                            if let Some(id) = recipient {
                                                width = width.max(
                                                    measure(
                                                        &gettext!("Кому · {0}", room.display(id)),
                                                        appearance::semibold(13.),
                                                    ) + 18.,
                                                );
                                            }
                                            if let Some(name) = &forwarded {
                                                width = width.max(
                                                    measure(name, appearance::semibold(14.)) + 3.,
                                                );
                                            }
                                            if let Some((name, q)) = &quote {
                                                width = width
                                                    .max(emoji::width(ui, q, 14., limit) + 22.)
                                                    .max(
                                                        measure(name, appearance::semibold(13.))
                                                            + 22.,
                                                    );
                                            }
                                            if local && msg.media.is_some() {
                                                width = width.max(168.);
                                            } else if let Some(m) = &msg.media {
                                                width = width.max(thumb.unwrap_or_default()).max(
                                                    match m.kind {
                                                        network::MediaKind::Image => 76.,
                                                        network::MediaKind::Video => 364.,
                                                        network::MediaKind::Audio
                                                        | network::MediaKind::Voice => 310.,
                                                        network::MediaKind::File => {
                                                            (body_width + 42.).max(96.)
                                                        }
                                                    },
                                                );
                                            }
                                            let chips = emoji::ReactionRow::new(
                                                ui, &reactions, &self.me, stamp, c,
                                            );
                                            width = width.max(chips.width());
                                            if room.edited(msg).is_some() {
                                                width = width.max(78.);
                                            }
                                            let inline_width = body_width + stamp + 10.;
                                            if msg.media.is_none()
                                                && !body.contains('\n')
                                                && room.edited(msg).is_none()
                                                && reactions.is_empty()
                                                && inline_width <= limit
                                            {
                                                width = width.max(inline_width);
                                            }
                                            ui.set_width(width.min(limit));
                                            ui.spacing_mut().item_spacing.y = 3.;
                                            ui.vertical(|ui| {
                                                if author {
                                                    let color = appearance::sender_color(
                                                        &msg.sender,
                                                        self.appearance.dark,
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(sender)
                                                                .font(appearance::semibold(14.))
                                                                .color(color),
                                                        )
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(&msg.sender);
                                                }
                                                if let (Some(name), Some(id)) = (&forwarded, source)
                                                {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(name)
                                                                .font(appearance::semibold(14.))
                                                                .color(
                                                                    accent
                                                                        .lerp_to_gamma(c.ink, 0.35),
                                                                ),
                                                        )
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(gettext!(
                                                        "Автор по данным отправителя · {0}",
                                                        id
                                                    ));
                                                }
                                                if let (Some(target), Some((name, q))) =
                                                    (&msg.reply, quote)
                                                {
                                                    let quote = Frame::new()
                                                        .fill(fill.lerp_to_gamma(c.ink, 0.065))
                                                        .inner_margin(egui::Margin::symmetric(
                                                            10, 5,
                                                        ))
                                                        .corner_radius(7)
                                                        .show(ui, |ui| {
                                                            ui.set_width(ui.available_width());
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(name)
                                                                        .font(appearance::semibold(
                                                                            13.,
                                                                        ))
                                                                        .color(
                                                                            accent.lerp_to_gamma(
                                                                                c.ink, 0.4,
                                                                            ),
                                                                        ),
                                                                )
                                                                .truncate(),
                                                            );
                                                            emoji::label(
                                                                ui,
                                                                &q,
                                                                14.,
                                                                c.ink,
                                                                emoji::Kind::Preview,
                                                            );
                                                        })
                                                        .response;
                                                    let rect = quote.rect;
                                                    ui.painter().rect_filled(
                                                        egui::Rect::from_min_size(
                                                            rect.min,
                                                            egui::vec2(3., rect.height()),
                                                        ),
                                                        2.,
                                                        accent,
                                                    );
                                                    if quote
                                                        .interact(egui::Sense::click())
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .clicked()
                                                    {
                                                        if let Some(i) = room
                                                            .visible()
                                                            .iter()
                                                            .position(|m| m.id == *target)
                                                        {
                                                            ui.memory_mut(|m| {
                                                                m.data.insert_temp("jump".into(), i)
                                                            });
                                                            ui.ctx().request_repaint();
                                                        }
                                                    }
                                                }
                                                if let Some(id) = recipient {
                                                    let color = if id == self.me {
                                                        c.warning
                                                    } else {
                                                        accent.lerp_to_gamma(c.ink, 0.28)
                                                    };
                                                    Frame::new()
                                                        .fill(fill.lerp_to_gamma(color, 0.12))
                                                        .corner_radius(8)
                                                        .inner_margin(egui::Margin::symmetric(7, 3))
                                                        .show(ui, |ui| {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(gettext!(
                                                                        "Кому · {0}",
                                                                        room.display(id)
                                                                    ))
                                                                    .font(appearance::semibold(13.))
                                                                    .color(color),
                                                                )
                                                                .truncate(),
                                                            )
                                                            .on_hover_text(id);
                                                        });
                                                }
                                                let text_rect = if !local
                                                    && msg.media.as_ref().is_some_and(|m| {
                                                        m.kind == network::MediaKind::File
                                                    }) {
                                                    if media::file_row(ui, body, rich.as_ref(), c) {
                                                        chosen = Some((
                                                            msg.id.clone(),
                                                            media::Goal::Save,
                                                        ));
                                                    }
                                                    None
                                                } else if hide_name || body.is_empty() {
                                                    None
                                                } else {
                                                    Some(
                                                        emoji::body(ui, body, rich.as_ref(), c.ink)
                                                            .rect,
                                                    )
                                                };
                                                if local && msg.media.is_some() {
                                                    if let Some(session) = &self.session {
                                                        room.pending_file(
                                                            ui,
                                                            &msg.id,
                                                            session,
                                                            &mut self.notice,
                                                        );
                                                    }
                                                } else if let Some(id) = &room.id {
                                                    self.media.inline(ui, id, msg, &mut chosen, c);
                                                }
                                                if room.edited(msg).is_some() {
                                                    ui.small(gettext!("изменено"));
                                                }
                                                let band = if !reactions.is_empty() {
                                                    chips.show(ui, fill, c, room)
                                                } else {
                                                    text_rect
                                                        .filter(|_| msg.media.is_none())
                                                        .filter(|r| {
                                                            r.right() + stamp + 8.
                                                                <= ui.max_rect().right()
                                                                && r.height() <= 23.
                                                                && room.edited(msg).is_none()
                                                        })
                                                        .map(|r| {
                                                            egui::Rect::from_min_max(
                                                                r.min,
                                                                egui::pos2(
                                                                    ui.max_rect().right(),
                                                                    r.bottom(),
                                                                ),
                                                            )
                                                        })
                                                };
                                                timestamp(
                                                    ui,
                                                    band,
                                                    &msg.time,
                                                    delivery,
                                                    if msg.sender == self.me {
                                                        c.ink
                                                    } else {
                                                        c.dim
                                                    },
                                                )
                                            })
                                            .inner
                                        });
                                    if let Some(x) = check {
                                        let rect = egui::Rect::from_center_size(
                                            egui::pos2(x, bubble.response.rect.center().y),
                                            egui::vec2(23., 23.),
                                        );
                                        let mut checked = room.selected.contains(&msg.id);
                                        if ui
                                            .put(rect, egui::Checkbox::without_text(&mut checked))
                                            .changed()
                                        {
                                            toggle = Some(msg.id.clone());
                                        }
                                    }
                                    (bubble.response, bubble.inner)
                                },
                            );
                            if j + 1 == messages.len()
                                && room.archive.is_none()
                                && jump.is_none()
                                && focus.is_none()
                            {
                                *tail_visible = ui.clip_rect().contains(
                                    row.response.rect.center_bottom() - egui::vec2(0., 1.),
                                );
                            }
                            if local {
                                row.response.context_menu(|ui| {
                                    if ui.button(gettext!("Копировать текст")).clicked()
                                    {
                                        ui.ctx().copy_text(msg.body.to_string());
                                        ui.close();
                                    }
                                });
                                return;
                            }
                            let (response, button) = row.inner;
                            use message_menu::Choice;
                            let menu = message_menu::Menu {
                                room,
                                msg,
                                index: j,
                                me: &self.me,
                                live,
                                colors: c,
                                usage: &self.reaction_usage,
                                reactions: &reactions,
                            };
                            match menu.show(ui, &response, &button) {
                                Some(Choice::Reply) => reply_to = Some(msg.id.clone()),
                                Some(Choice::Select) => toggle = Some(msg.id.clone()),
                                Some(Choice::CopyImage) => {
                                    chosen = Some((msg.id.clone(), media::Goal::Copy))
                                }
                                Some(Choice::Prompt(p)) => prompt = Some(p),
                                Some(Choice::React(key)) => {
                                    reaction = Some((
                                        msg.id.clone(),
                                        key.to_string(),
                                        room.own_reaction(&msg.id, key, &self.me),
                                    ))
                                }
                                Some(Choice::Read) => {
                                    if let (Some(id), Some(s)) = (&room.id, &self.session) {
                                        s.request(Command::Read(
                                            id.clone(),
                                            msg.id.clone(),
                                            ReadMode::Public,
                                        ));
                                    }
                                }
                                None => {}
                            }
                            if focus.as_ref() == Some(&msg.id) || jump == Some(j) {
                                row.response.scroll_to_me(Some(Align::Center));
                            }
                        });
                        if virtualized && !local {
                            let change = rows.measure(msg, j, ui.cursor().top() - top);
                            delta += change;
                            if j < first {
                                correction += change;
                            }
                            end = j + 1;
                        }
                    }
                    if reveal {
                        ui.scroll_to_cursor(Some(Align::BOTTOM));
                    }
                    if virtualized && !messages.is_empty() {
                        rows.finish(messages, start, end, delta);
                        ui.expand_to_include_y(origin + rows.y(messages.len()));
                        if correction.abs() > 0.1 && jump.is_none() {
                            ui.scroll_with_delta(egui::vec2(0., -correction));
                            ctx.request_discard("timeline anchor");
                        }
                    }
                });
                let offset = timeline.state.offset.y;
                if virtualized {
                    rows.remember(room.visible(), offset);
                }
                drop(rows);
                let upward = offset < room.previous_offset
                    || ui.input(|input| {
                        input.raw_scroll_delta.y > 0.
                            && input
                                .pointer
                                .hover_pos()
                                .is_some_and(|p| timeline.inner_rect.contains(p))
                    });
                let near_top = offset < timeline.inner_rect.height().max(160.);
                let short = timeline.content_size.y <= timeline.inner_rect.height() + 1.;
                let capacity = self.rooms.iter().filter(|r| r.loading).count() < 3;
                let room = &mut self.rooms[current];
                // A resumed sync may omit membership events. Reuse the @ picker request
                // once per open room, never on every repaint or for every sender.
                if need_names && let (Some(session), Some(id)) = (&self.session, &room.id) {
                    room.names_requested = true;
                    room.mentions.loaded = session.request(Command::MentionMembers(id.clone()));
                }
                room.previous_offset = offset;
                let below = timeline.content_size.y - timeline.inner_rect.height() - offset;
                let away = room.archive.is_some() || below > 8.;
                room.jump_unread.set_tracking(away);
                if !reveal
                    && away
                    && history::jump_button(
                        ui,
                        timeline_bounds,
                        c,
                        room.archive.is_none() || !room.loading,
                        room.jump_unread.messages.len(),
                    )
                {
                    if room.archive.is_some() {
                        room.close_history();
                    }
                    room.want_older = false;
                    room.focus_event = None;
                    room.reveal_tail = true;
                    ctx.request_repaint();
                    return;
                }
                if !self.recovery_open && self.online && !self.stopping && !self.unlocking {
                    if manual {
                        room.paused = false;
                        room.blank_pages = 0;
                    }
                    if room.download.is_none()
                        && !room.paused
                        && (!room.loading || room.hydrating)
                        && (manual
                            || (near_top && upward)
                            || (room.archive.is_none()
                                && !room.at_start
                                && (room.prefill || short)
                                && !room.loading))
                    {
                        room.want_older = true;
                    }
                    if room.download.is_none()
                        && room.want_older
                        && capacity
                        && !room.loading
                        && !room.quiet
                        && let (Some(s), Some(id)) = (&self.session, &room.id)
                    {
                        let page = match &room.archive {
                            Some(a) => a.next.clone().map(Page::Older),
                            None if !room.at_start => Some(Page::Prepend(room.earlier.clone())),
                            _ => None,
                        };
                        room.want_older = false;
                        if let Some(page) = page {
                            room.loading = s.request(Command::History(id.clone(), page));
                            room.want_older = !room.loading;
                        }
                    }
                }
            });
        self.request_visible_history();
        let room = &mut self.rooms[current];
        if let Some(id) = &room.id {
            if let Some(p) = prompt {
                self.prompt = Some((id.clone(), p));
            }
            if let Some(e) = toggle {
                if !room.selected.remove(&e) {
                    room.selected.insert(e);
                }
            }
            if let Some((event, goal)) = chosen {
                if let (Some(session), Some(msg)) =
                    (&self.session, room.visible().iter().find(|m| m.id == event))
                {
                    if !self.paste.busy()
                        && !self.working
                        && !self.media.busy()
                        && !self.media.viewing()
                    {
                        self.media.begin(id, msg, goal, session);
                    } else if !matches!(goal, media::Goal::Inline | media::Goal::Poster) {
                        self.notice
                            .info(gettext!("Дождитесь окончания передачи или остановите её."));
                    }
                }
            }
        }
        if let Some(target) = reply_to {
            room.reply = Some(target);
            ctx.memory_mut(|m| m.data.insert_temp("focus-draft".into(), true));
        }
        if let Some((target, key, remove)) = reaction {
            if let (Some(session), Some(id)) = (&self.session, &room.id) {
                room.reacting = session.react(id.clone(), target, key, remove);
                if room.reacting {
                    self.notice.info(gettext!("Обновляем реакцию…"));
                } else {
                    self.notice.error(gettext!("Очередь отправки занята"));
                }
            } else if !live {
                if let Some(event) = remove {
                    room.reactions.remove(&event);
                } else {
                    self.reaction_usage.record(&key, None);
                    room.reactions.insert(
                        format!("demo-{target}-{key}"),
                        (target, key, self.me.clone()),
                    );
                }
            }
        }
    }
}
#[cfg(test)]
mod ui_tests;
fn configure(ctx: &egui::Context) {
    appearance::fonts(ctx);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8., 10.);
        s.spacing.button_padding = egui::vec2(10., 6.);
        s.spacing.interact_size.y = 30.;
    });
}
fn main() -> eframe::Result {
    use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
    let mut event_loop =
        winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event().build()?;
    i18n::initialize();
    desktop::start(event_loop.create_proxy());
    #[cfg(windows)]
    let _tray = desktop::TrayWindow::new();
    let mut restart_failed = false;
    let mut previous: Option<std::rc::Rc<std::cell::RefCell<accounts::Accounts>>> = None;
    loop {
        let slot = std::rc::Rc::new(std::cell::RefCell::new(previous.take()));
        let output = slot.clone();
        let geometry = slot
            .borrow()
            .as_ref()
            .map(|app| app.borrow().active.geometry)
            .unwrap_or_default();
        let mut window = eframe::create_native(
            "TMTX",
            eframe::NativeOptions {
                viewport: geometry
                    .builder()
                    .with_app_id("tmtx")
                    .with_min_inner_size([720., 480.])
                    .with_icon(
                        eframe::icon_data::from_png_bytes(include_bytes!("../icon.png"))
                            .expect("embedded icon"),
                    ),
                ..Default::default()
            },
            Box::new(move |cc| {
                configure(&cc.egui_ctx);
                desktop::attach(&cc.egui_ctx);
                if let Some(app) = slot.borrow().as_ref() {
                    return Ok(Box::new(desktop::Window {
                        app: app.clone(),
                        quitting: false,
                        frame_dark: None,
                        maximize: geometry.maximized,
                    }));
                }
                let mut app = if !std::env::args().any(|arg| arg == "--demo") {
                    Preview {
                        global: true,
                        ..Default::default()
                    }
                } else {
                    Preview::demo()
                };
                if restart_failed {
                    app.updater.restart_failed();
                    app.settings = true;
                    app.preferences_page = settings::Page::Updates;
                }
                app.config = appearance::Appearance::path();
                app.appearance = app
                    .config
                    .as_deref()
                    .and_then(appearance::Appearance::load)
                    .unwrap_or_default();
                let demo = !app.rooms.is_empty();
                let state =
                    std::rc::Rc::new(std::cell::RefCell::new(accounts::Accounts::new(app, demo)));
                *slot.borrow_mut() = Some(state.clone());
                Ok(Box::new(desktop::Window {
                    app: state,
                    quitting: false,
                    frame_dark: None,
                    maximize: false,
                }))
            }),
            &event_loop,
        );
        event_loop.run_app_on_demand(&mut window)?;
        drop(window);
        let Some(app) = output.take() else {
            return Ok(());
        };
        #[cfg(windows)]
        if app.borrow().active.updater.restart_requested() {
            let path = app.borrow().active.updater.restart_path();
            drop(app);
            if path.is_some_and(|p| std::process::Command::new(p).spawn().is_ok()) {
                return Ok(());
            }
            restart_failed = true;
            continue;
        }
        #[cfg(unix)]
        if app.borrow().active.updater.restart_requested() {
            // Window::update has stopped the session and flushed its index. The old
            // executable can already be unlinked, so use the installed package path.
            use std::os::unix::process::CommandExt;
            drop(app);
            let error = std::process::Command::new("/usr/bin/tmtx").exec();
            eprintln!("TMTX restart: {error}");
            restart_failed = true;
            continue;
        }
        if !desktop::background(&mut app.borrow_mut(), &mut event_loop)? {
            return Ok(());
        }
        previous = Some(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_drafts_and_local_messages() {
        let mut p = Preview::demo();
        p.rooms[0].draft = "черновик".into();
        p.current = Some(1);
        p.rooms[1].draft = "текст".into();
        p.send();
        p.send();
        assert_eq!(p.rooms[1].messages.len(), 2);
        assert!(p.rooms[1].draft.is_empty());
        assert_eq!(p.rooms[0].draft, "черновик");
    }
    #[test]
    fn search_scopes() {
        let mut p = Preview::demo();
        p.query = " ПАНЕЛИ ".into();
        assert_eq!(p.matches(), [(0, 2), (1, 0)]);
        p.current = Some(0);
        p.global = false;
        assert_eq!(p.matches(), [(0, 2)]);
    }
    #[test]
    fn activity_follows_room_order_and_redactions() {
        let mut p = Preview::default();
        let id = Id::try_from("!r:example.org").unwrap();
        p.apply(Update::Room(id.clone(), "Room".into()));
        let msg = |n: &str| Message {
            mentions: vec![],
            media: None,
            time: "12:00".into(),
            id: n.into(),
            sender: "@a:example.org".into(),
            reply: None,
            body: "hello".into(),
        };
        p.apply(Update::Text(id.clone(), msg("$1")));
        p.apply(Update::Sent(id.clone(), "old".into(), "$1".into()));
        p.apply(Update::Text(id.clone(), msg("$2")));
        p.apply(Update::Reader(
            id.clone(),
            "@a:example.org".into(),
            "$2".into(),
        ));
        p.apply(Update::Reader(
            id.clone(),
            "@b:example.org".into(),
            "$1".into(),
        ));
        assert_eq!(p.rooms[0].messages.len(), 2);
        assert!(p.rooms[0].read_by(1).is_empty());
        p.apply(Update::Reader(
            id.clone(),
            "@b:example.org".into(),
            "$2".into(),
        ));
        assert_eq!(p.rooms[0].read_by(0), ["@b:example.org"]);
        p.apply(Update::Reaction(
            id.clone(),
            "$3".into(),
            "$1".into(),
            "👍".into(),
            "@c:example.org".into(),
        ));
        assert_eq!(p.rooms[0].reactions.len(), 1);
        assert_eq!(p.rooms[0].read_by(0), ["@b:example.org"]);
        p.apply(Update::Removed(id.clone(), "$3".into()));
        assert!(p.rooms[0].reactions.is_empty());
        p.apply(Update::Left(id));
        assert!(p.rooms.is_empty());
    }
    #[test]
    fn reactions_are_scoped_to_author_and_target() {
        let mut r = Room::default();
        for (event, user) in [("$a", "alice"), ("$b", "bob"), ("$c", "bob")] {
            r.reactions
                .insert(event.into(), ("$m".into(), "👍".into(), user.into()));
        }
        assert_eq!(r.reaction_summary()["$m"]["👍"].len(), 2);
        assert_eq!(r.own_reaction("$m", "👍", "alice").as_deref(), Some("$a"));
        assert!(r.own_reaction("$m", "👍", "eve").is_none());
        assert!(r.own_reaction("$other", "👍", "bob").is_none());
    }
    #[test]
    fn reply_survives_failure_and_forgets_deleted_text() {
        let mut p = Preview::default();
        let id = Id::try_from("!r:example.org").unwrap();
        p.apply(Update::Room(id.clone(), "Room".into()));
        p.apply(Update::Text(
            id.clone(),
            Message {
                mentions: vec![],
                media: None,
                time: "12:00".into(),
                id: "$m".into(),
                sender: "a".into(),
                body: "original".into(),
                reply: None,
            },
        ));
        p.rooms[0].reply = Some("$m".into());
        p.rooms[0].draft = "response".into();
        p.apply(Update::Failed(id.clone(), "old".into()));
        assert_eq!(p.rooms[0].reply.as_deref(), Some("$m"));
        assert!(p.rooms[0].quote("$m").contains("original"));
        p.apply(Update::Removed(id, "$m".into()));
        assert!(p.rooms[0].reply.is_none());
        assert_eq!(p.rooms[0].draft, "response");
        assert!(!p.rooms[0].quote("$m").contains("original"));
    }
    #[test]
    fn logout_discards_drafts_and_history() {
        let mut p = Preview::demo();
        p.rooms[1].draft = "secret".into();
        p.apply(Update::End("logout"));
        assert!(p.rooms.is_empty() && p.me.is_empty() && p.query.is_empty());
    }
    #[test]
    fn render_without_display() {
        let mut p = Preview::demo();
        let ctx = egui::Context::default();
        configure(&ctx);
        let output = ctx.run(Default::default(), |ctx| p.show(ctx));
        assert!(!output.shapes.is_empty());
    }
}
