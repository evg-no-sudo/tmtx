// SPDX-License-Identifier: GPL-3.0-or-later
#![recursion_limit = "256"]
mod actions;
mod appearance;
mod desktop;
mod media;
mod navigation;
mod network;
mod paste;
mod profile;
mod retry;
mod search;
mod signin;
mod verification;
use network::{Command, Page};
use profile::Mode;
mod release;
mod updater;
use eframe::egui::{self, Align, Frame, Layout, RichText};

use network::{Id, Login, Message, Session, Update};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

const REACTIONS: [(&str, &str); 16] = [
    ("👍", "Нравится"),
    ("❤️", "Сердце"),
    ("🔥", "Огонь"),
    ("😂", "Смешно"),
    ("👎", "Не нравится"),
    ("🎉", "Ура"),
    ("👏", "Браво"),
    ("🙏", "Спасибо"),
    ("😍", "Восторг"),
    ("😢", "Грустно"),
    ("🤔", "Думаю"),
    ("😮", "Ого"),
    ("💯", "Сто"),
    ("✅", "Готово"),
    ("🚀", "Ракета"),
    ("🤝", "Согласен"),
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
    focus_event: Option<String>,
    open_pin: Option<String>,
    rights: network::Rights,
    pins: Vec<String>,
    selected: BTreeSet<String>,
    edits: BTreeMap<String, actions::Edit>,
    direct: bool,
    unread: u64,
    removed_during_load: BTreeSet<String>,
    missing: Gaps,
    quiet: bool,
    loading: bool,
    archive: Option<Archive>,
    id: Option<Id>,
    pending: bool,
    reacting: bool,
    reply: Option<String>,
    failed: bool,
    readers: BTreeMap<String, String>,
    reactions: BTreeMap<String, (String, String, String)>,
    title: String,
    messages: Vec<Message>,
    draft: String,
}

#[derive(Default)]
struct Preview {
    search: search::Search,
    auto_index: bool,
    index_status: String,
    prompt: Option<(Id, actions::Prompt)>,
    media: media::Gallery,
    working: bool,
    progress: (usize, usize),
    paste: paste::Paste,
    appearance: appearance::Appearance,
    config: Option<std::path::PathBuf>,
    settings: bool,
    save_failed: bool,
    login_reveal: bool,
    nav: navigation::Navigation,
    verification: Option<verification::Dialog>,
    remember: bool,
    recovery: Zeroizing<String>,
    reveal: bool,
    recover_room: Option<Id>,
    updater: updater::Updater,
    session: Option<Session>,
    me: String,
    device_id: String,
    online: bool,
    stopping: bool,
    status: String,
    notice: String,
    server: String,
    user: String,
    password: Zeroizing<String>,
    rooms: Vec<Room>,
    current: usize,
    query: String,
    global: bool,
}

// Paint read marks independently of the bundled font's glyph coverage.
fn timestamp(ui: &mut egui::Ui, time: &str, read: bool, color: egui::Color32) -> egui::Response {
    let label =
        ui.painter()
            .layout_no_wrap(time.to_owned(), egui::FontId::proportional(12.), color);
    let size = egui::vec2(
        label.size().x + if read { 25. } else { 0. },
        label.size().y.max(16.),
    );
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    ui.painter().galley(
        rect.left_center() - egui::vec2(0., label.size().y / 2.),
        label,
        color,
    );
    if read {
        for offset in [0., 5.] {
            let at = rect.right_center() + egui::vec2(offset - 18., 0.);
            ui.painter().add(egui::Shape::line(
                vec![at, at + egui::vec2(3., 3.), at + egui::vec2(11., -4.)],
                egui::Stroke::new(1.6, color),
            ));
        }
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Прочтения и реакции")
}

fn reaction_label(key: &str) -> &str {
    REACTIONS
        .into_iter()
        .find(|(k, _)| *k == key)
        .map(|(_, label)| label)
        .unwrap_or(key)
}

impl Room {
    fn trim(&mut self) {
        while self.messages.len() > 500 {
            let id = self.messages[0].id.clone();
            self.missing.remove(&id, &mut self.messages);
            if !self.has_target(&id) {
                self.reactions.retain(|_, (target, _, _)| target != &id);
            }
        }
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
        let mut archive = self.archive.take().unwrap_or_default();
        match &page {
            Page::Context(target) => {
                archive.previous.clear();
                archive.anchor = Some(target.clone());
            }
            Page::Recent | Page::Resume => {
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
            archive.missing.remove(id, &mut archive.messages);
            self.missing.remove(id, &mut self.messages);
        }
        self.trim();
        if self.reply.as_ref().is_some_and(|id| removed.contains(id)) {
            self.reply = None;
        }
        let targets: BTreeSet<_> = self
            .messages
            .iter()
            .chain(&archive.messages)
            .map(|m| &m.id)
            .chain(
                self.missing
                    .0
                    .iter()
                    .chain(&archive.missing.0)
                    .map(|(id, _)| id),
            )
            .collect();
        self.reactions
            .retain(|id, (t, _, _)| !removed.contains(id) && targets.contains(t));
        if page == Page::Resume {
            let mut initial = archive.messages;
            let ids: BTreeSet<_> = initial.iter().map(|m| m.id.clone()).collect();
            for id in &ids {
                self.missing.remove(id, &mut self.messages);
            }
            for (_, pos) in &mut self.missing.0 {
                *pos += initial.len();
            }
            archive.missing.0.retain(|(e, _)| {
                !self.messages.iter().any(|m| &m.id == e)
                    && !self.missing.0.iter().any(|(id, _)| id == e)
            });
            archive.missing.0.append(&mut self.missing.0);
            self.missing = archive.missing;
            initial.append(&mut self.messages);
            self.messages = initial;
            self.trim();
        } else {
            self.archive = Some(archive);
        }
        self.loading = false;
    }
    fn quote(&self, event: &str) -> String {
        self.visible()
            .iter()
            .chain(&self.messages)
            .find(|m| m.id == event)
            .map(|m| {
                let text: String = self
                    .body(m)
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(64)
                    .collect();
                format!("{} · {text}", m.sender)
            })
            .unwrap_or_else(|| "Исходное сообщение недоступно".into())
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
            .filter(|(who, event)| **who != target.sender && anchors.contains(event))
            .map(|(who, _)| who.as_str())
            .collect()
    }
}

impl Preview {
    fn demo() -> Self {
        let mut app = Self {
            me: "Вы".into(),
            query: String::new(),
            global: true,
            rooms: vec![
                Room {
                    title: "Анна".into(),
                    direct: true,
                    messages: vec![
                        Message {
                            media: None,
                            time: "10:38".into(),
                            id: "$demo0".into(),
                            sender: "Собеседник".into(),
                            reply: None,
                            body: "Какой значок лучше видно в трее?".into(),
                        },
                        Message {
                            media: None,
                            time: "10:39".into(),
                            id: "$demo1".into(),
                            sender: "Вы".into(),
                            reply: None,
                            body: "Мне нравится бирюзовый. А тебе?".into(),
                        },
                        Message {
                            media: None,
                            time: "10:46".into(),
                            id: "$demo2".into(),
                            sender: "Собеседник".into(),
                            reply: None,
                            body: "Давай сравним на светлой панели.".into(),
                        },
                    ],
                    ..Default::default()
                },
                Room {
                    title: "Дизайн TMTX".into(),
                    unread: 2,
                    messages: vec![Message {
                        media: None,
                        time: "10:37".into(),
                        id: "$demo3".into(),
                        sender: "Собеседник".into(),
                        reply: None,
                        body: "Готовы четыре варианта для панели.".into(),
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        for (title, direct, unread, text) in [
            ("Михаил", true, 0, "Скину вечером"),
            ("Походы", false, 6, "Прогноз отличный!"),
            ("Дарья", true, 0, "Спасибо за фото!"),
            ("Команда TMTX", false, 0, "Новая сборка готова"),
            ("Иван", true, 0, "Созвонимся завтра"),
        ] {
            app.rooms.push(Room {
                title: title.into(),
                direct,
                unread,
                messages: vec![Message {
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
            r.id = Some(id(i));
        }
        app.nav
            .spaces
            .insert(id(8), ("Работа".into(), vec![id(1), id(2), id(5)]));
        app.nav
            .spaces
            .insert(id(9), ("Друзья".into(), vec![id(0), id(3), id(4), id(6)]));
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
            if !self.nav.includes(room) || (!self.global && i != self.current) {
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
        let Some(room) = self.rooms.get_mut(self.current) else {
            return;
        };
        if room.draft.trim().is_empty() || room.pending {
            return;
        }
        if let Some(id) = room.id.as_ref().filter(|_| self.session.is_some()) {
            if self.online
                && self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.send(id.clone(), room.draft.clone(), room.reply.clone()))
            {
                room.pending = true;
                room.failed = false;
            }
        } else {
            room.messages.push(Message {
                media: None,
                time: chrono::Local::now().format("%H:%M").to_string(),
                id: format!("$sent{}", room.messages.len()),
                sender: self.me.clone(),
                reply: room.reply.take(),
                body: std::mem::take(&mut room.draft),
            });
        }
    }

    fn apply(&mut self, update: Update) {
        let badge = matches!(
            &update,
            Update::Flags(..) | Update::Left(..) | Update::End(..)
        );
        if matches!(
            &update,
            Update::Text(..)
                | Update::Edited(..)
                | Update::Removed(..)
                | Update::History(..)
                | Update::Resolved(..)
                | Update::Left(..)
        ) {
            self.search.invalidate();
        }
        match update {
            Update::Quiet(id) => {
                if let Some(room) = self.by_id(&id) {
                    room.quiet = true;
                }
            }
            Update::Alert => desktop::alert(),
            Update::Hits(n, h) => self.search.results(n, h),
            Update::Backfill(on, status) => {
                self.auto_index = on;
                self.index_status = status;
                self.search.invalidate();
            }
            Update::IndexFailed => {
                self.auto_index = false;
                self.index_status.clear();
                self.search.failed();
                self.notice = "Ошибка поискового индекса".into();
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
            Update::ActionDone(id, n, ok) => {
                self.working = false;
                self.progress = (0, 0);
                if let Some(room) = self.by_id(&id) {
                    room.selected.clear();
                }
                self.notice = if ok {
                    format!("Готово · {n}")
                } else {
                    format!("Операция остановлена. Подтверждено: {n}. Проверьте чат и права.")
                };
            }
            Update::Uploaded(id, n) => {
                self.progress = (0, 0);
                self.notice = self.paste.complete(&id, n);
                if n > 0 {
                    if let Some(room) = self.by_id(&id) {
                        room.close_history();
                    }
                }
            }
            Update::Verification(dialog) => self.verification = Some(dialog),
            Update::Undecrypted(id, event) => {
                if let Some(room) = self.by_id(&id) {
                    if let Some(old) = room.missing.add(event, &room.messages) {
                        if !room.has_target(&old) {
                            room.reactions.retain(|_, (id, _, _)| id != &old);
                        }
                    }
                }
            }
            Update::Resolved(id, event, update) => {
                if let Some(room) = self.by_id(&id) {
                    let text = match update.as_deref() {
                        Some(Update::Text(r, m)) if r == &id => Some(m),
                        _ => None,
                    };
                    let mut relevant = room.missing.resolve(&event, text, &mut room.messages);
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
            Update::HistoryFailed(id, reason) => {
                if let Some(room) = self.by_id(&id) {
                    room.loading = false;
                    room.removed_during_load.clear();
                    self.notice = reason.into();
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
                        self.notice = "Сообщение удалено или ключ ещё недоступен.".into();
                    } else {
                        self.notice.clear();
                    }
                }
            }
            Update::Notice(text) => self.notice = text.into(),
            Update::ReactionDone(id, ok) => {
                if let Some(room) = self.by_id(&id) {
                    room.reacting = false;
                }
                self.notice = if ok {
                    "Реакция обновлена"
                } else {
                    "Не удалось обновить реакцию"
                }
                .into();
            }
            Update::Reader(id, user, event) => {
                if let Some(room) = self.by_id(&id) {
                    room.readers.insert(user, event);
                }
            }
            Update::Reaction(id, key, target, emoji, user) => {
                if let Some(room) = self.by_id(&id) {
                    if room.has_target(&target) {
                        room.reactions.insert(key, (target, emoji, user));
                    }
                }
            }
            Update::Identity(me, device) => {
                self.device_id = device;
                self.me = me;
                self.status = "Синхронизация…".into();
            }
            Update::Online(ok) => {
                self.online = ok;
                self.status = if ok {
                    "Нет доступных зашифрованных комнат."
                } else {
                    "Нет связи. Повторяем подключение…"
                }
                .into();
            }
            Update::Space(id, title, kids) => {
                self.nav.spaces.insert(id, (title, kids));
                self.nav.refresh();
            }
            Update::Flags(id, direct, unread) => {
                if let Some(room) = self.by_id(&id) {
                    room.direct = direct;
                    room.unread = unread;
                }
            }
            Update::Room(id, title) => {
                if let Some(r) = self.by_id(&id) {
                    r.title = title;
                } else {
                    self.rooms.push(Room {
                        id: Some(id),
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
                    if index <= self.current {
                        self.current = self.current.saturating_sub(1);
                    }
                }
            }
            Update::Text(id, msg) => {
                if let Some(room) = self.by_id(&id) {
                    if !room
                        .missing
                        .resolve(&msg.id, Some(&msg), &mut room.messages)
                        && !room.messages.iter().any(|m| m.id == msg.id)
                    {
                        room.messages.push(msg);
                    }
                    room.trim();
                }
            }
            Update::Sent(id, msg) => {
                if let Some(room) = self.by_id(&id) {
                    room.pending = false;
                    room.close_history();
                    room.draft.clear();
                    room.reply = None;
                }
                self.apply(Update::Text(id, msg));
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
                    room.missing.remove(&event, &mut room.messages);
                    if let Some(a) = &mut room.archive {
                        a.missing.remove(&event, &mut a.messages);
                    }
                    room.reactions
                        .retain(|id, (target, _, _)| id != &event && target != &event);
                }
            }
            Update::Failed(id) => {
                if let Some(room) = self.by_id(&id) {
                    room.pending = false;
                    room.failed = true;
                }
            }
            Update::End(reason) => {
                *self = Self {
                    updater: std::mem::take(&mut self.updater),
                    appearance: self.appearance,
                    config: self.config.take(),
                    status: reason.into(),
                    global: true,
                    ..Default::default()
                };
            }
        }
        if badge {
            desktop::unread(
                self.rooms
                    .iter()
                    .fold(0u64, |sum, r| sum.saturating_add(r.unread)),
            );
        }
    }

    fn by_id(&mut self, id: &Id) -> Option<&mut Room> {
        self.rooms.iter_mut().find(|r| r.id.as_ref() == Some(id))
    }

    fn show(&mut self, ctx: &egui::Context) {
        let before = self.appearance;
        before.apply(ctx);
        self.updater.show(ctx, self.settings);
        self.content(ctx);
        self.preferences(ctx);
        self.action_dialog(ctx);
        self.media.show(ctx, &mut self.notice);
        if let (Some(session), Some(room)) = (&self.session, self.rooms.get(self.current)) {
            self.paste.dialog(
                ctx,
                room.id.as_ref(),
                &room.title,
                session,
                self.online && !self.stopping && !self.working && !self.media.busy(),
                &mut self.notice,
            );
        }
        if self.appearance != before {
            if let Some(path) = &self.config {
                self.save_failed = self.appearance.save(path).is_err();
            }
            ctx.request_repaint();
        }
    }
    fn content(&mut self, ctx: &egui::Context) {
        let c = self.appearance.colors();
        while let Some(event) = self.session.as_ref().and_then(|s| s.events.try_recv().ok()) {
            if matches!(event, Update::End(_)) {
                ctx.memory_mut(|m| m.data.clear());
            }
            self.apply(event);
        }
        let live = self.session.is_some();
        if !live && self.rooms.is_empty() {
            self.login(ctx);
            return;
        }
        if live {
            if self.recover_room.is_some()
                && self.recover_room.as_ref()
                    != self.rooms.get(self.current).and_then(|r| r.id.as_ref())
            {
                self.recovery = Default::default();
                self.reveal = false;
                self.recover_room = None;
            }
            egui::TopBottomPanel::top("session")
                .frame(Frame::new().fill(c.base).inner_margin(8))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!self.stopping, egui::Button::new("Выйти"))
                            .clicked()
                        {
                            self.stopping = self.session.as_ref().unwrap().request(Command::Logout);
                        }
                        if self.me.is_empty() {
                            return;
                        }
                        ui.label(&self.me)
                            .on_hover_text(format!("Это устройство · {}", self.device_id));
                        if ui
                            .add_enabled(
                                self.online && self.verification.is_none() && !self.stopping,
                                egui::Button::new("Проверить устройство"),
                            )
                            .clicked()
                        {
                            if !self.session.as_ref().unwrap().request(Command::Verify) {
                                self.notice = "Очередь запросов занята. Повторите попытку.".into();
                            }
                        }
                        if let Some(id) = self
                            .rooms
                            .get(self.current)
                            .filter(|r| self.nav.includes(r))
                            .and_then(|r| r.id.clone())
                        {
                            let room = &mut self.rooms[self.current];
                            ui.add_enabled_ui(!room.loading && self.recover_room.is_none(), |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("Восстановить").clicked() {
                                        self.recover_room = Some(id.clone());
                                    }
                                    if ui.button("История").clicked() {
                                        room.loading = self
                                            .session
                                            .as_ref()
                                            .unwrap()
                                            .request(Command::History(id, Page::Recent));
                                    }
                                });
                            });
                        }
                    });
                    if self
                        .verification
                        .as_mut()
                        .is_some_and(|dialog| dialog.show(ui, c))
                    {
                        self.verification = None;
                    }
                    if self.working || self.media.busy() || self.paste.sending() {
                        ui.horizontal_wrapped(|ui| {
                            let (cur, total) = self.progress;
                            if total > 0 {
                                ui.add(
                                    egui::ProgressBar::new(cur as f32 / total as f32)
                                        .desired_width(140.)
                                        .show_percentage(),
                                );
                            } else {
                                ui.label("Передача…");
                            }
                            if ui.button("Остановить").clicked() {
                                self.session.as_ref().unwrap().request(Command::Cancel);
                            }
                        });
                    }
                    if !self.notice.is_empty() {
                        ui.label(&self.notice);
                    }
                    if let Some(id) = self.recover_room.clone() {
                        ui.label("Ключ восстановления или парольная фраза Matrix");
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut *self.recovery)
                                .password(!self.reveal)
                                .desired_width(470.),
                        );
                        if let Some(mut state) = egui::text_edit::TextEditState::load(ctx, field.id)
                        {
                            state.clear_undoer();
                            state.store(ctx, field.id);
                        }
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.reveal, "Показать");
                            if ui
                                .add_enabled(
                                    !self.recovery.is_empty(),
                                    egui::Button::new("Восстановить ключи"),
                                )
                                .clicked()
                            {
                                self.notice =
                                    if self.session.as_ref().unwrap().request(Command::Recover(
                                        id.clone(),
                                        std::mem::take(&mut self.recovery),
                                    )) {
                                        self.rooms[self.current].loading = true;
                                        "Восстановление…"
                                    } else {
                                        "Очередь занята"
                                    }
                                    .into();
                                self.recover_room = None;
                                self.reveal = false;
                            }
                            if ui.button("Отмена").clicked() {
                                self.recover_room = None;
                                self.reveal = false;
                                self.recovery = Default::default();
                            }
                        });
                    }
                });
            if self.stopping || self.rooms.is_empty() || !self.online {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if ui.button("Настройки").clicked() {
                        self.settings = true;
                    }
                    ui.label(if self.stopping {
                        "Завершение сеанса…"
                    } else {
                        &self.status
                    });
                });
                return;
            }
        }
        let accent = c.accent;
        if !self.nav.includes(&self.rooms[self.current]) {
            if let Some(i) = self.rooms.iter().position(|r| self.nav.includes(r)) {
                self.current = i;
            }
        }
        if !self.sidebar(ctx) {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label("Нет доступных чатов. Выберите другое пространство или категорию.")
                });
            });
            return;
        }
        if !self.rooms.iter().any(|r| r.loading) {
            let room = &mut self.rooms[self.current];
            if room.quiet && room.archive.is_none() {
                if let (Some(s), Some(id)) = (&self.session, &room.id) {
                    room.loading = s.request(Command::History(id.clone(), Page::Resume));
                    room.quiet = !room.loading;
                }
            }
        }
        egui::TopBottomPanel::bottom("composer")
            .frame(Frame::new().fill(c.base).inner_margin(14))
            .show(ctx, |ui| {
                let room = &mut self.rooms[self.current];
                if let Some(target) = &room.reply {
                    let quote = room.quote(target);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!room.pending, egui::Button::new("Отменить ответ"))
                            .clicked()
                        {
                            room.reply = None;
                        }
                        ui.add(egui::Label::new(RichText::new(quote).color(accent)).truncate());
                    });
                }
                ui.horizontal(|ui| {
                    let room = &mut self.rooms[self.current];
                    let available = !room.pending;
                    let draft_id = ui.make_persistent_id(("draft", self.current, &room.id));
                    if let Some(id) = room.id.as_ref().filter(|_| live && available) {
                        self.paste.input(ui, id, draft_id, &mut self.notice);
                        if ui
                            .add_enabled(!self.paste.busy(), egui::Button::new("+"))
                            .on_hover_text("Вставить из буфера обмена")
                            .clicked()
                        {
                            self.paste.start(ui.ctx(), id.clone(), None, None);
                            ui.memory_mut(|m| m.request_focus(draft_id));
                        }
                    }
                    let field = ui.add_enabled(
                        available,
                        egui::TextEdit::singleline(&mut room.draft)
                            .id(draft_id)
                            .desired_width((ui.available_width() - 120.).max(60.))
                            .margin(egui::Margin::symmetric(10, 9))
                            .hint_text("Сообщение"),
                    );
                    if ui
                        .memory_mut(|m| m.data.remove_temp::<bool>("focus-draft".into()))
                        .is_some()
                    {
                        field.request_focus();
                    }
                    if available {
                        field.context_menu(|ui| {
                            for (label, cmd) in [
                                ("Вырезать", egui::ViewportCommand::RequestCut),
                                ("Копировать", egui::ViewportCommand::RequestCopy),
                                ("Вставить", egui::ViewportCommand::RequestPaste),
                            ] {
                                if ui.button(label).clicked() {
                                    ui.close();
                                    field.request_focus();
                                    if let Some(id) = room.id.as_ref().filter(|_| {
                                        live && matches!(cmd, egui::ViewportCommand::RequestPaste)
                                    }) {
                                        self.paste.start(ui.ctx(), id.clone(), None, None);
                                    } else {
                                        ui.ctx().send_viewport_cmd(cmd);
                                    }
                                }
                            }
                            if ui.button("Выделить всё").clicked() {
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
                    if ui
                        .add_enabled(
                            available,
                            egui::Button::new(
                                RichText::new(if !available {
                                    "Отправка…"
                                } else if live {
                                    "Отправить"
                                } else {
                                    "Добавить"
                                })
                                .color(c.button_text),
                            )
                            .fill(c.button)
                            .corner_radius(17),
                        )
                        .clicked()
                        || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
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
            .frame(
                Frame::new()
                    .fill(c.wall)
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                appearance::background(ui,self.appearance);
                let room = &mut self.rooms[self.current];
                if let (Some(a), Some(id), Some(session)) = (&room.archive, &room.id, &self.session)
                {
                    let mut page = None;
                    let mut close = false;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "История · стр. {} · сообщений {}",
                            a.previous.len() + 1,
                            a.messages.len()
                        ));
                        if ui
                            .add_enabled(
                                !room.loading && a.next.is_some(),
                                egui::Button::new("Раньше"),
                            )
                            .clicked()
                        {
                            page = a.next.clone().map(Page::Older);
                        }
                        if ui
                            .add_enabled(
                                !room.loading && !a.previous.is_empty(),
                                egui::Button::new("Позже"),
                            )
                            .clicked()
                        {
                            page = a
                                .previous
                                .last()
                                .map(|t| t.clone().map_or_else(||a.anchor.clone().map_or(Page::Recent,Page::Context),Page::Newer));
                        }
                        close = ui
                            .add_enabled(!room.loading, egui::Button::new("К чату"))
                            .clicked();
                    });
                    if !a.missing.0.is_empty() {
                        ui.colored_label(c.warning,format!("Не удалось расшифровать событий: {}. Если ключи уже получены, обновите историю.",a.missing.0.len()));
                    }else if a.messages.is_empty(){
                        ui.label("На этой странице нет текстовых сообщений.");
                    }
                    if a.next.is_none(){ui.label("Начало доступной истории");}
                    if let Some(page) = page {
                        room.loading = session.request(Command::History(id.clone(), page));
                    }
                    if close {
                        room.close_history();
                    }
                }
                if room.archive.is_none() && !room.missing.0.is_empty(){
                    ui.colored_label(c.warning,format!("Не удалось расшифровать событий: {}. Откройте «Восстановить» или дождитесь ключей.",room.missing.0.len()));
                }
                if room.loading {
                    ui.label("Загрузка истории…");
                }
                let room = &self.rooms[self.current];
                let header=egui::Rect::from_min_size(ui.max_rect().min-egui::vec2(16.,16.),egui::vec2(ui.max_rect().width()+32.,70.));
                if room.archive.is_none() && !room.loading && room.missing.0.is_empty(){ui.painter().rect_filled(header,0,c.base);}
                ui.horizontal(|ui|{
                    let (r,_)=ui.allocate_exact_size(egui::vec2(40.,40.),egui::Sense::hover());
                    appearance::avatar(ui,r.center(),&room.title,!room.direct);
                    ui.vertical(|ui|{
                        ui.spacing_mut().item_spacing.y=2.;
                        ui.add(egui::Label::new(RichText::new(&room.title).size(18.).strong().color(c.ink)).truncate());
                        if let Some(id)=room.id.as_ref().filter(|_|live){
                            ui.colored_label(c.accent,"Сквозное шифрование").on_hover_text(id.as_str());
                        }else{ui.colored_label(c.dim,"Демонстрация · без подключения к Matrix");}
                    });
                });
                if room.id.is_some() {
                    if room.failed {
                        ui.colored_label(
                            c.warning,
                            "Нет подтверждения отправки. Проверьте чат перед повтором.",
                        );
                    }
                }
                ui.separator();
                actions::bar(ui,&mut self.rooms[self.current],&self.me,&mut prompt);
                let r=&mut self.rooms[self.current];
                if let Some(target)=r.open_pin.take(){
                    if let (Some(s),Some(id))=(&self.session,&r.id){
                        r.loading=s.request(Command::History(id.clone(),Page::Context(target)));
                    }
                }
                let focus=r.focus_event.take();
                let room=&self.rooms[self.current];
                ui.add_space(12.);
                let jump = ui.memory_mut(|m| m.data.remove_temp::<usize>("jump".into()));
                egui::ScrollArea::vertical()
                    .id_salt((
                        "chat",
                        &room.id,
                        self.current,
                        room.archive.as_ref().map(|a| a.previous.len()),
                    ))
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let mut summaries = room.reaction_summary();
                        let marks:BTreeSet<_>=room.readers.iter().filter(|(who,_)|*who!=&self.me).map(|(_,id)|id).collect();
                        let latest_read=room.visible().iter().rposition(|msg|marks.contains(&msg.id));
                        for (j, msg) in room.visible().iter().enumerate() {
                            if room.archive.as_ref().is_some_and(|a|a.previous.is_empty() && a.anchor.as_ref()==Some(&msg.id)){
                                ui.colored_label(c.accent,"Найденное сообщение");
                            }
                            let (layout, fill) = if msg.sender == self.me {
                                (
                                    Layout::right_to_left(Align::Center),
                                    c.sent,
                                )
                            } else {
                                (
                                    Layout::left_to_right(Align::Center),
                                    c.base,
                                )
                            };
                            let reactions = summaries.remove(msg.id.as_str()).unwrap_or_default();
                            let row = ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 0.),
                                layout,
                                |ui| {
                                    let check=(!room.selected.is_empty()).then(||ui.allocate_space(egui::vec2(23.,23.)).1.center().x);
                                    let bubble = Frame::new()
                                        .fill(fill)
                                        .corner_radius(13)
                                        .inner_margin(12)
                                        .show(ui, |ui| {
                                            let limit=ui.available_width()*0.76;
                                            let width=if msg.media.is_none() && room.body(msg).len()<=256 && msg.reply.is_none() && reactions.is_empty() && (!live || msg.sender==self.me || room.direct){
                                                let text=ui.painter().layout_no_wrap(room.body(msg).into(),egui::FontId::proportional(16.),c.ink);
                                                (text.size().x+2.).max(60.).min(limit)
                                            }else{limit};
                                            ui.set_max_width(width);
                                            ui.spacing_mut().item_spacing.y=3.;
                                            ui.vertical(|ui| {
                                                if live && !room.direct && msg.sender != self.me {
                                                    ui.colored_label(accent, &msg.sender);
                                                }
                                                if let Some(target) = &msg.reply {
                                                    if ui.link(room.quote(target)).clicked() {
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
                                                if let Some(id)=&room.id{self.media.inline(ui,id,msg,&mut chosen);}
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(room.body(msg))
                                                            .color(c.ink)
                                                            .size(16.),
                                                    )
                                                    .selectable(true).wrap(),
                                                );
                                                if room.edited(msg).is_some(){ui.small("изменено");}
                                                if !reactions.is_empty() {
                                                    ui.horizontal_wrapped(|ui| {
                                                        for (key, users) in &reactions {
                                                            if let Some(i)=REACTIONS.iter().position(|(k,_)|k==key){ui.add(actions::reaction_icon(ui.ctx(),i));}
                                                            ui.strong(format!(
                                                                "{}  {}",
                                                                reaction_label(key),
                                                                users.len()
                                                            ))
                                                            .on_hover_text(
                                                                users
                                                                    .iter()
                                                                    .copied()
                                                                    .collect::<Vec<_>>()
                                                                    .join("\n"),
                                                            );
                                                        }
                                                    });
                                                }
                                                let read=msg.sender==self.me && latest_read.is_some_and(|last|last>=j);
                                                timestamp(ui, &msg.time, read, if msg.sender==self.me{c.ink}else{c.dim})

                                            })
                                            .inner
                                        });
                                    if let Some(x)=check{
                                        let rect=egui::Rect::from_center_size(egui::pos2(x,bubble.response.rect.center().y),egui::vec2(23.,23.));
                                        let mut checked=room.selected.contains(&msg.id);
                                        if ui.put(rect,egui::Checkbox::without_text(&mut checked)).changed(){toggle=Some(msg.id.clone());}
                                    }
                                    (bubble.response, bubble.inner)
                                },
                            );
                            let (response, button) = row.inner;
                            let mut details = |ui: &mut egui::Ui| {
                                let max_height = (ui.ctx().screen_rect().height() - 48.).min(440.);
                                egui::ScrollArea::vertical().max_height(max_height).show(
                                    ui,
                                    |ui| {
                                        ui.set_min_width(245.);
                                        ui.set_max_width(290.);
                                        if ui
                                            .add_enabled(
                                                !room.pending,
                                                egui::Button::new("Ответить"),
                                            )
                                            .clicked()
                                        {
                                            reply_to = Some(msg.id.clone());
                                            ui.close();
                                        }
                                        if ui.button("Копировать текст").clicked() {
                                            ui.ctx().copy_text(room.body(msg).into());
                                            ui.close();
                                        }
                                        if live{
                                            actions::menu(ui,room,msg,&self.me,&mut prompt,&mut toggle);
                                            if msg.media.as_ref().is_some_and(|m|m.image)&&ui.button("Копировать изображение").clicked(){chosen=Some((msg.id.clone(),media::Goal::Copy));ui.close();}
                                        }
                                        ui.label("Реакции передаются без шифрования.");
                                        ui.add_enabled_ui(!room.reacting, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                for (i,(key, label)) in REACTIONS.into_iter().enumerate() {
                                                    let own =
                                                        room.own_reaction(&msg.id, key, &self.me);
                                                    let icon=actions::reaction_icon(ui.ctx(),i);
                                                    let button=if i==0{egui::Button::image_and_text(icon,label)}else{egui::Button::image(icon)};
                                                    if ui.add(button.selected(own.is_some()))
                                                        .on_hover_text(if own.is_some(){format!("Снять · {label}")}else{label.into()})
                                                        .clicked()
                                                    {
                                                        reaction = Some((
                                                            msg.id.clone(),
                                                            key.to_string(),
                                                            own,
                                                        ));
                                                        ui.close();
                                                    }
                                                }
                                            });
                                        });
                                        ui.separator();
                                        let readers = room.read_by(j);
                                        ui.strong(format!("Прочитали ({})", readers.len()));
                                        if readers.is_empty() {
                                            ui.label("Нет публичных отметок");
                                        }
                                        for who in readers {
                                            ui.label(who);
                                        }
                                        ui.separator();
                                        ui.strong("Реакции");
                                        if reactions.is_empty() {
                                            ui.label("Реакций пока нет");
                                        }
                                        for (key, users) in &reactions {
                                            for user in users {
                                                ui.label(format!(
                                                    "{}   {user}",
                                                    reaction_label(key)
                                                ));
                                            }
                                        }
                                        if let (Some(id), Some(session)) = (&room.id, &self.session)
                                        {
                                            if room.archive.is_none()
                                                && msg.sender != self.me
                                                && j + 1 == room.messages.len()
                                                && ui
                                                    .button("Публично отметить прочитанным")
                                                    .clicked()
                                            {
                                                session.mark_read(id.clone(), msg.id.clone());
                                                ui.close();
                                            }
                                        }
                                    },
                                );
                            };
                            let menu_id = ui.id().with((&room.id, &msg.id));
                            egui::Popup::context_menu(&response)
                                .open_memory(
                                    (ui.rect_contains_pointer(response.rect)
                                        && ui.input(|i| i.pointer.secondary_clicked()))
                                    .then(|| true.into()),
                                )
                                .id(menu_id.with("right"))
                                .width(300.)
                                .show(&mut details);
                            egui::Popup::menu(&button)
                                .id(menu_id.with("details"))
                                .width(300.)
                                .show(details);
                            if focus.as_ref()==Some(&msg.id) || jump==Some(j) {
                                row.response.scroll_to_me(Some(Align::Center));
                            }
                        }
                    });
            });
        let room = &mut self.rooms[self.current];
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
                    if !self.paste.busy() && !self.working && !self.media.busy() {
                        self.media.begin(id, msg, goal, session);
                    } else if goal != media::Goal::Inline {
                        self.notice = "Дождитесь окончания передачи или остановите её.".into();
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
                self.notice = if room.reacting {
                    "Обновляем реакцию…"
                } else {
                    "Очередь отправки занята"
                }
                .into();
            } else if !live {
                if let Some(event) = remove {
                    room.reactions.remove(&event);
                } else {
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
    desktop::start(event_loop.create_proxy());
    let mut previous: Option<std::rc::Rc<std::cell::RefCell<Preview>>> = None;
    loop {
        let slot = std::rc::Rc::new(std::cell::RefCell::new(previous.take()));
        let output = slot.clone();
        let mut window = eframe::create_native(
            "TMTX",
            eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default()
                    .with_app_id("tmtx-rust-preview")
                    .with_inner_size([1000., 700.])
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
                    return Ok(Box::new(desktop::Window(app.clone())));
                }
                let mut app = if !std::env::args().any(|arg| arg == "--demo") {
                    Preview {
                        global: true,
                        ..Default::default()
                    }
                } else {
                    Preview::demo()
                };
                desktop::unread(
                    app.rooms
                        .iter()
                        .fold(0u64, |sum, r| sum.saturating_add(r.unread)),
                );
                app.config = appearance::Appearance::path();
                app.appearance = app
                    .config
                    .as_deref()
                    .and_then(appearance::Appearance::load)
                    .unwrap_or_default();
                let state = std::rc::Rc::new(std::cell::RefCell::new(app));
                *slot.borrow_mut() = Some(state.clone());
                Ok(Box::new(desktop::Window(state)))
            }),
            &event_loop,
        );
        event_loop.run_app_on_demand(&mut window)?;
        drop(window);
        let Some(app) = output.take() else {
            return Ok(());
        };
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
        p.current = 1;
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
        p.global = false;
        assert_eq!(p.matches(), [(0, 2)]);
    }
    #[test]
    fn activity_follows_room_order_and_redactions() {
        let mut p = Preview::default();
        let id = Id::try_from("!r:example.org").unwrap();
        p.apply(Update::Room(id.clone(), "Room".into()));
        let msg = |n: &str| Message {
            media: None,
            time: "12:00".into(),
            id: n.into(),
            sender: "@a:example.org".into(),
            reply: None,
            body: "hello".into(),
        };
        p.apply(Update::Text(id.clone(), msg("$1")));
        p.apply(Update::Sent(id.clone(), msg("$1")));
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
        p.apply(Update::Failed(id.clone()));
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
        let output = ctx.run(Default::default(), |ctx| p.show(ctx));
        assert!(!output.shapes.is_empty());
    }
}
