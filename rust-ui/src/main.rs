// SPDX-License-Identifier: GPL-3.0-or-later
mod network;
mod profile;
use network::Command;
use profile::Mode;
mod release;
mod updater;
use eframe::egui::{self, Align, Color32, Frame, Layout, RichText};

use network::{Id, Login, Message, Session, Update};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

const REACTIONS: [(&str, &str); 5] = [
    ("👍", "Нравится"),
    ("❤️", "Сердце"),
    ("🔥", "Огонь"),
    ("😂", "Смешно"),
    ("👎", "Не нравится"),
];

#[derive(Default)]
struct Room {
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
    remember: bool,
    recovery: Zeroizing<String>,
    reveal: bool,
    recover_room: Option<Id>,
    updater: updater::Updater,
    session: Option<Session>,
    me: String,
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

fn reaction_label(key: &str) -> &str {
    REACTIONS
        .into_iter()
        .find(|(k, _)| *k == key)
        .map(|(_, label)| label)
        .unwrap_or(key)
}

impl Room {
    fn quote(&self, event: &str) -> String {
        self.messages
            .iter()
            .find(|m| m.id == event)
            .map(|m| {
                let text: String = m
                    .body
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
        let target = &self.messages[index];
        let anchors = self.messages[index..]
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
        Self {
            me: "Вы".into(),
            query: String::new(),
            global: true,
            rooms: vec![
                Room {
                    title: "Анна".into(),
                    messages: vec![
                        Message {
                            id: "$demo0".into(),
                            sender: "Собеседник".into(),
                            reply: None,
                            body: "Какой значок лучше видно в трее?".into(),
                        },
                        Message {
                            id: "$demo1".into(),
                            sender: "Вы".into(),
                            reply: None,
                            body: "Мне нравится бирюзовый. А тебе?".into(),
                        },
                        Message {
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
                    messages: vec![Message {
                        id: "$demo3".into(),
                        sender: "Собеседник".into(),
                        reply: None,
                        body: "Готовы четыре варианта для панели.".into(),
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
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
            if !self.global && i != self.current {
                continue;
            }
            for (j, msg) in room.messages.iter().enumerate() {
                if msg.body.to_lowercase().contains(&q) {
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
        if let Some(id) = &room.id {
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
                id: format!("$sent{}", room.messages.len()),
                sender: self.me.clone(),
                reply: room.reply.take(),
                body: std::mem::take(&mut room.draft),
            });
        }
    }

    fn apply(&mut self, update: Update) {
        match update {
            Update::Recovered(n) => {
                self.notice = format!("Прочитано текстовых сообщений из истории: {n}")
            }
            Update::History(id, items) => {
                if let Some(room) = self.by_id(&id) {
                    let mut old = std::mem::take(&mut room.messages);
                    for update in items {
                        if let Update::Removed(_, event) = &update {
                            old.retain(|m| m.id != *event);
                        }
                        self.apply(update);
                    }
                    for msg in old {
                        self.apply(Update::Text(id.clone(), msg));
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
                    if room.messages.iter().any(|m| m.id == target) {
                        room.reactions.insert(key, (target, emoji, user));
                    }
                }
            }
            Update::Identity(me) => {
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
                if let Some(index) = self.rooms.iter().position(|r| r.id.as_ref() == Some(&id)) {
                    self.rooms.remove(index);
                    if index <= self.current {
                        self.current = self.current.saturating_sub(1);
                    }
                }
            }
            Update::Text(id, msg) => {
                if let Some(room) = self.by_id(&id) {
                    if !room.messages.iter().any(|m| m.id == msg.id) {
                        if room.messages.len() >= 500 {
                            let old = room.messages.remove(0);
                            room.reactions.retain(|_, (id, _, _)| id != &old.id);
                        }
                        room.messages.push(msg);
                    }
                }
            }
            Update::Sent(id, msg) => {
                if let Some(room) = self.by_id(&id) {
                    room.pending = false;
                    room.draft.clear();
                    room.reply = None;
                }
                self.apply(Update::Text(id, msg));
            }
            Update::Removed(id, event) => {
                if let Some(room) = self.by_id(&id) {
                    if room.reply.as_ref() == Some(&event) {
                        room.reply = None;
                    }
                    room.messages.retain(|m| m.id != event);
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
                    status: reason.into(),
                    global: true,
                    ..Default::default()
                };
            }
        }
    }

    fn by_id(&mut self, id: &Id) -> Option<&mut Room> {
        self.rooms.iter_mut().find(|r| r.id.as_ref() == Some(id))
    }

    fn login(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.16);
                ui.heading("TMTX   /   Rust");
                ui.label("Тестовый сеанс Matrix");
                ui.add_space(12.);
                ui.add(
                    egui::TextEdit::singleline(&mut self.server)
                        .desired_width(330.)
                        .hint_text("https://matrix.example.org"),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.user)
                        .desired_width(330.)
                        .hint_text("Имя пользователя"),
                );
                let field = ui.add(
                    egui::TextEdit::singleline(&mut *self.password)
                        .desired_width(330.)
                        .password(true)
                        .hint_text("Пароль"),
                );
                if let Some(mut state) = egui::text_edit::TextEditState::load(ctx, field.id) {
                    state.clear_undoer();
                    state.store(ctx, field.id);
                }
                ui.checkbox(
                    &mut self.remember,
                    "Сохранить новый сеанс в системной связке ключей",
                );
                let ready = network::server(&self.server).is_some()
                    && !self.user.trim().is_empty()
                    && !self.password.is_empty();
                if ui.add_enabled(ready, egui::Button::new("Войти")).clicked()
                    || (ready
                        && field.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    self.session = Some(Session::start(
                        Login {
                            mode: if self.remember {
                                Mode::Save
                            } else {
                                Mode::Temporary
                            },
                            server: self.server.clone(),
                            user: self.user.clone(),
                            password: std::mem::take(&mut self.password),
                        },
                        ctx.clone(),
                    ));
                    self.status = "Подключение…".into();
                }
                ui.label(&self.status);
                if ui.button("Продолжить сохранённый сеанс").clicked() {
                    self.password = Zeroizing::new(String::new());
                    self.remember = true;
                    self.session = Some(Session::start(
                        Login {
                            mode: Mode::Resume,
                            server: String::new(),
                            user: String::new(),
                            password: Default::default(),
                        },
                        ctx.clone(),
                    ));
                    self.status = "Открываем связку ключей…".into();
                }
                ui.label("Тестовая версия. Без сохранения ключи хранятся до выхода.");
            });
        });
    }

    fn show(&mut self, ctx: &egui::Context) {
        self.updater.show(ctx);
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
            egui::TopBottomPanel::top("session").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.stopping, egui::Button::new("Выйти"))
                        .clicked()
                    {
                        self.stopping = self.session.as_ref().unwrap().request(Command::Logout);
                    }
                    ui.label(&self.me);
                    ui.label("Проверка устройства недоступна");
                    if let Some(id) = self.rooms.get(self.current).and_then(|r| r.id.clone()) {
                        if ui.button("Восстановить").clicked() {
                            self.recover_room = Some(id.clone());
                        }
                        if ui.button("История").clicked()
                            && self.session.as_ref().unwrap().request(Command::History(id))
                        {
                            self.notice = "Загрузка…".into();
                        }
                    }
                });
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
                    if let Some(mut state) = egui::text_edit::TextEditState::load(ctx, field.id) {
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
                                    id,
                                    std::mem::take(&mut self.recovery),
                                )) {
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
                    ui.label(if self.stopping {
                        "Завершение сеанса…"
                    } else {
                        &self.status
                    });
                });
                return;
            }
        }
        let accent = Color32::from_rgb(90, 229, 205);
        egui::SidePanel::left("rooms")
            .default_width(270.)
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(25, 36, 51))
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                ui.heading(RichText::new("TMTX").size(23.).color(accent));
                ui.label(if live {
                    "Зашифрованные комнаты"
                } else {
                    "Локальная демонстрация"
                });
                ui.add_space(16.);
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .id("room-search".into())
                        .hint_text("Найти сообщение"),
                );
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.global, true, "Все чаты");
                    ui.selectable_value(&mut self.global, false, "В комнате");
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if self.query.trim().is_empty() {
                        for (i, room) in self.rooms.iter().enumerate() {
                            let row = ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&room.title).size(18.).color(
                                        if self.current == i {
                                            accent
                                        } else {
                                            Color32::WHITE
                                        },
                                    ))
                                    .truncate(),
                                );
                                if !room.draft.is_empty() {
                                    ui.colored_label(accent, "Черновик");
                                } else if let Some(last) = room.messages.last() {
                                    ui.add(egui::Label::new(&last.body).truncate());
                                }
                            });
                            let r = ui
                                .interact(
                                    row.response.rect,
                                    ui.id().with(("room", &room.id, i)),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if r.clicked() {
                                self.current = i;
                            }
                            r.context_menu(|ui| {
                                if ui.button("Открыть чат").clicked() {
                                    self.current = i;
                                    ui.close();
                                }
                                if ui.button("Поиск в комнате").clicked() {
                                    self.current = i;
                                    self.global = false;
                                    ui.close();
                                    ui.memory_mut(|m| m.request_focus("room-search".into()));
                                }
                                if ui.button("Копировать название").clicked() {
                                    ui.ctx().copy_text(room.title.clone());
                                    ui.close();
                                }
                            });
                            ui.separator();
                        }
                    } else {
                        let hits = self.matches();
                        if hits.is_empty() {
                            ui.label("Совпадений нет");
                        }
                        for (i, j) in hits {
                            ui.colored_label(accent, &self.rooms[i].title);
                            if ui.link(&self.rooms[i].messages[j].body).clicked() {
                                self.current = i;
                                self.query.clear();
                                ui.memory_mut(|m| m.data.insert_temp("jump".into(), j));
                            }
                        }
                    }
                });
            });
        egui::TopBottomPanel::bottom("composer")
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(25, 36, 51))
                    .inner_margin(14),
            )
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
                    let field = ui.add_enabled(
                        available,
                        egui::TextEdit::singleline(&mut room.draft)
                            .id_salt(("draft", self.current, &room.id))
                            .desired_width((ui.available_width() - 120.).max(60.))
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
                                    ui.ctx().send_viewport_cmd(cmd);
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
                            egui::Button::new(if !available {
                                "Отправка…"
                            } else if live {
                                "Отправить"
                            } else {
                                "Добавить"
                            }),
                        )
                        .clicked()
                        || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        self.send();
                        field.request_focus();
                    }
                });
            });
        let mut reply_to = None;
        let mut reaction = None;
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(15, 23, 35))
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                let room = &self.rooms[self.current];
                ui.heading(RichText::new(&room.title).color(Color32::WHITE));
                if let Some(id) = &room.id {
                    ui.label(format!("Сквозное шифрование  ·  {id}"));
                    if room.failed {
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            "Нет подтверждения отправки. Проверьте чат перед повтором.",
                        );
                    }
                } else {
                    ui.label("Без подключения к Matrix");
                }
                ui.separator();
                ui.add_space(12.);
                let jump = ui.memory_mut(|m| m.data.remove_temp::<usize>("jump".into()));
                egui::ScrollArea::vertical()
                    .id_salt(("chat", &room.id, self.current))
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let mut summaries = room.reaction_summary();
                        for (j, msg) in room.messages.iter().enumerate() {
                            let (layout, fill) = if msg.sender == self.me {
                                (
                                    Layout::right_to_left(Align::Center),
                                    Color32::from_rgb(14, 101, 103),
                                )
                            } else {
                                (
                                    Layout::left_to_right(Align::Center),
                                    Color32::from_rgb(45, 55, 78),
                                )
                            };
                            let reactions = summaries.remove(msg.id.as_str()).unwrap_or_default();
                            let row = ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 0.),
                                layout,
                                |ui| {
                                    let bubble = Frame::new()
                                        .fill(fill)
                                        .corner_radius(13)
                                        .inner_margin(12)
                                        .show(ui, |ui| {
                                            ui.set_max_width(ui.available_width() * 0.76);
                                            ui.vertical(|ui| {
                                                if live && msg.sender != self.me {
                                                    ui.colored_label(accent, &msg.sender);
                                                }
                                                if let Some(target) = &msg.reply {
                                                    if ui.link(room.quote(target)).clicked() {
                                                        if let Some(i) = room
                                                            .messages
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
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&msg.body)
                                                            .color(Color32::WHITE)
                                                            .size(16.),
                                                    )
                                                    .wrap(),
                                                );
                                                if !reactions.is_empty() {
                                                    ui.horizontal_wrapped(|ui| {
                                                        for (key, users) in &reactions {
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
                                                ui.button("Прочтения и реакции")
                                            })
                                            .inner
                                        });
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
                                            ui.ctx().copy_text(msg.body.clone());
                                            ui.close();
                                        }
                                        ui.label("Реакции передаются без шифрования.");
                                        ui.add_enabled_ui(!room.reacting, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                for (key, label) in REACTIONS {
                                                    let own =
                                                        room.own_reaction(&msg.id, key, &self.me);
                                                    if ui
                                                        .selectable_label(own.is_some(), label)
                                                        .on_hover_text(if own.is_some() {
                                                            "Снять реакцию"
                                                        } else {
                                                            "Поставить реакцию"
                                                        })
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
                                            if msg.sender != self.me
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
                            if jump == Some(j) {
                                row.response.scroll_to_me(Some(Align::Center));
                            }
                        }
                    });
            });
        let room = &mut self.rooms[self.current];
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
impl eframe::App for Preview {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.show(ctx);
    }
}
#[cfg(test)]
mod ui_tests;
fn configure(ctx: &egui::Context) {
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8., 10.);
        s.spacing.button_padding = egui::vec2(10., 6.);
        s.spacing.interact_size.y = 30.;
        s.visuals.override_text_color = Some(Color32::from_rgb(195, 207, 220));
        s.visuals.selection.bg_fill = Color32::from_rgb(14, 101, 103);
        s.visuals.extreme_bg_color = Color32::from_rgb(15, 23, 35);
    });
}
fn main() -> eframe::Result {
    eframe::run_native(
        "TMTX · Rust",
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
        Box::new(|cc| {
            configure(&cc.egui_ctx);
            Ok(Box::new(if !std::env::args().any(|arg| arg == "--demo") {
                Preview {
                    global: true,
                    ..Default::default()
                }
            } else {
                Preview::demo()
            }))
        }),
    )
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
