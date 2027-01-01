// SPDX-License-Identifier: GPL-3.0-or-later
mod directory;
use super::*;
use crate::dialogs::{header, sheet};
use appearance::Colors;
use egui::{Sense, Ui, vec2};
use matrix_sdk::ruma::{OwnedUserId, UserId};
use network::create::{Group, History, Person, Results, Start, Started};
use settings::{row, switch};

#[derive(Default, PartialEq, Copy, Clone)]
enum Step {
    #[default]
    People,
    Directory,
    Confirm,
    Members,
    Room,
    Privacy,
}

#[derive(Default)]
pub struct Dialog {
    open: bool,
    step: Step,
    group: Group,
    directory: directory::Directory,
    direct: Option<OwnedUserId>,
    query: String,
    serial: u64,
    due: Option<f64>,
    looking: bool,
    people: Vec<Person>,
    error: Option<&'static str>,
    busy: bool,
    focus: bool,
}
impl Dialog {
    pub fn open(&mut self) {
        if !self.busy {
            *self = Self {
                open: true,
                focus: true,
                serial: self.serial + 1,
                ..Default::default()
            };
        }
    }
    pub fn results(&mut self, n: u64, result: Results) {
        if self.open && self.serial == n && self.looking {
            self.looking = false;
            match result {
                Ok(people) => self.people = people,
                Err(reason) => self.error = Some(reason),
            }
        }
    }
    fn reset_query(&mut self) {
        self.serial += 1;
        self.query.clear();
        self.people.clear();
        self.looking = false;
        self.due = None;
        self.error = None;
    }
    fn people(
        &mut self,
        ui: &mut Ui,
        session: &Session,
        avatars: &mut avatars::Cache,
        me: &str,
        c: Colors,
    ) {
        let members = self.step == Step::Members;
        if !members && row(ui, 3, gettext!("Создать комнату"), false, c) {
            self.reset_query();
            self.step = Step::Members;
            self.focus = true;
            return;
        }
        if !members && row(ui, 7, gettext!("Публичные комнаты"), false, c) {
            self.open_directory();
            return;
        }
        let edit = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .id_salt("people-search")
                .char_limit(255)
                .hint_text(gettext!("Имя или @user:server"))
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(12, 9)),
        );
        if std::mem::take(&mut self.focus) {
            edit.request_focus();
        }
        let now = ui.input(|i| i.time);
        let q = self.query.trim();
        let exact = UserId::parse(q).ok().filter(|id| id.as_str() != me);
        if edit.changed() {
            self.people.clear();
            self.serial += 1;
            self.error = None;
            self.looking = false;
            self.due = (q.chars().count() >= 2 && exact.is_none()).then_some(now + 0.32);
        }
        if let Some(t) = self.due {
            if now < t {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(t - now));
            } else {
                self.due = None;
                self.looking = session.request(Command::People(self.serial, q.into()));
                if !self.looking {
                    self.error = Some(gettext!("Очередь занята. Повторите поиск."));
                }
            }
        }
        let hint = if self.looking {
            gettext!("Поиск…")
        } else if q.is_empty() || self.due.is_some() {
            gettext!("Поиск людей на сервере Matrix")
        } else if exact.is_none() && self.people.is_empty() {
            gettext!("Введите полный Matrix ID или уточните имя")
        } else {
            gettext!("Проверьте Matrix ID собеседника")
        };
        ui.weak(hint);
        let mut selected = None;
        egui::ScrollArea::vertical()
            .id_salt("directory")
            .max_height(176.)
            .show(ui, |ui| {
                let exact = exact.map(|id| Person {
                    photo: None,
                    name: id.localpart().to_owned(),
                    id,
                });
                for p in exact.iter().chain(&self.people) {
                    let active = self.group.invite.contains(&p.id);
                    let (r, b) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::click());
                    if active || b.hovered() {
                        ui.painter().rect_filled(r, 10., c.selected);
                    }
                    let at = r.left_center() + vec2(23., 0.);
                    // Only use URLs returned by the directory, never probe typed IDs.
                    let source = p
                        .photo
                        .as_ref()
                        .map(|photo| avatars::Source::User(p.id.clone(), Some(photo.clone())));
                    if !avatars.paint(ui, at, source, Some(session)) {
                        appearance::avatar(ui, at, &p.name, false);
                    }
                    let text = r.shrink2(vec2(52., 3.));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.;
                        ui.add(
                            egui::Label::new(
                                RichText::new(&p.name).font(appearance::semibold(15.)),
                            )
                            .selectable(false)
                            .truncate()
                            .sense(Sense::hover()),
                        );
                        ui.add(
                            egui::Label::new(RichText::new(p.id.as_str()).color(c.dim))
                                .selectable(false)
                                .truncate()
                                .sense(Sense::hover()),
                        );
                    });
                    if active {
                        appearance::icon(ui, 15, r.right_center() - vec2(19., 0.), 18., c.accent);
                    }
                    if b.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(p.id.as_str())
                        .clicked()
                    {
                        selected = Some(p.id.clone());
                    }
                }
                if q.is_empty() && members {
                    for id in &self.group.invite {
                        if ui.button(format!("×  {id}")).clicked() {
                            selected = Some(id.clone());
                        }
                    }
                }
            });
        if let Some(user) = selected {
            self.reset_query();
            if members {
                if !self.group.invite.remove(&user) {
                    self.group.invite.insert(user);
                }
                self.focus = true;
            } else {
                self.direct = Some(user);
                self.step = Step::Confirm;
            }
        }
    }
    fn submit(&mut self, session: &Session, request: Start) {
        self.busy = session.request(Command::Start(request));
        self.error = (!self.busy).then_some(gettext!("Очередь занята. Повторите попытку."));
    }
    fn show(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        avatars: &mut avatars::Cache,
        me: &str,
        c: Colors,
        online: bool,
    ) {
        if !self.open {
            return;
        }
        let modal = sheet(ctx, "new-chat", c)
            .show(ctx, |ui| self.contents(ui, session, avatars, me, c, online));
        if (modal.should_close() || !self.open) && !self.busy {
            *self = Self {
                serial: self.serial + 1,
                ..Default::default()
            };
        }
    }
    fn privacy(&mut self, ui: &mut Ui, c: Colors) {
        let g = &mut self.group;
        ui.horizontal(|ui| {
            for (v, label) in [
                (false, gettext!("По приглашению")),
                (true, gettext!("Открытая")),
            ] {
                let selected = g.public == v;
                let button = egui::Button::new(RichText::new(label).color(if selected {
                    c.button_text
                } else {
                    c.ink
                }))
                .selected(selected)
                .fill(if selected { c.button } else { c.soft })
                .corner_radius(10);
                if ui.add_sized([189., 34.], button).clicked() {
                    g.public = v;
                    if !v {
                        g.listed = false;
                    }
                }
            }
        });
        if g.public {
            ui.weak(gettext!("Любой пользователь может войти."));
            switch(
                ui,
                &mut g.listed,
                gettext!("Показывать в каталоге сервера"),
                c,
            );
        } else {
            ui.weak(gettext!("Войти можно только по приглашению."));
        }
        switch(
            ui,
            &mut g.local,
            gettext!("Только пользователи моего сервера"),
            c,
        );
        ui.horizontal(|ui| {
            ui.label(gettext!("История"));
            let options = [
                (History::Joined, gettext!("С момента вступления")),
                (History::Invited, gettext!("С момента приглашения")),
                (History::Shared, gettext!("Вся доступная участникам")),
            ];
            egui::ComboBox::from_id_salt("visibility")
                .width(258.)
                .selected_text(options.iter().find(|(h, _)| *h == g.history).unwrap().1)
                .show_ui(ui, |ui| {
                    for (v, text) in options {
                        ui.selectable_value(&mut g.history, v, text);
                    }
                });
        });
        ui.colored_label(c.accent, gettext!("Сквозное шифрование включено"));
        ui.weak(gettext!(
            "Для чтения старых сообщений нужны ключи. Гостевой доступ отключён."
        ));
    }
    fn contents(
        &mut self,
        ui: &mut Ui,
        session: &Session,
        avatars: &mut avatars::Cache,
        me: &str,
        c: Colors,
        online: bool,
    ) {
        ui.set_width(388.);
        ui.spacing_mut().item_spacing.y = 8.;
        let step = self.step;
        header(
            ui,
            if step == Step::Directory { 7 } else { 1 },
            match step {
                Step::Directory => gettext!("Публичные комнаты"),
                Step::People | Step::Confirm => gettext!("Новый чат"),
                Step::Members => gettext!("Участники комнаты"),
                Step::Room => gettext!("Создать комнату"),
                Step::Privacy => gettext!("Доступ к комнате"),
            },
            c,
        );
        if self.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(gettext!("Ждём ответ сервера…"));
            });
            return;
        }
        ui.add_space(4.);
        let mut ok = online;
        let mut next = false;
        match step {
            Step::Directory => {
                self.catalog(ui, session, avatars, me, c, online);
                return;
            }
            Step::People | Step::Members => {
                self.people(ui, session, avatars, me, c);
                if step == Step::Members {
                    ui.small(gettext!(
                        "Выбрано — {0}. Можно создать комнату без приглашений.",
                        self.group.invite.len()
                    ));
                }
            }
            Step::Confirm => {
                if let Some(id) = &self.direct {
                    ui.strong(id.as_str());
                }
                ui.label(gettext!("Если зашифрованный чат уже есть, он откроется. Иначе собеседник получит приглашение."));
            }
            Step::Room => {
                let g = &mut self.group;
                for (field, hint) in [
                    (&mut g.name, gettext!("Название комнаты")),
                    (&mut g.topic, gettext!("Описание (необязательно)")),
                    (
                        &mut g.alias,
                        gettext!("Адрес без # и сервера (необязательно)"),
                    ),
                ] {
                    ui.add(
                        egui::TextEdit::singleline(field)
                            .hint_text(hint)
                            .char_limit(200)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 9)),
                    );
                }
                ui.weak(gettext!("Название, адрес и описание видны серверу."));
                if let Err(reason) = g.validate() {
                    ok = false;
                    if !g.name.is_empty() {
                        ui.colored_label(c.warning, reason);
                    }
                }
            }
            Step::Privacy => {
                self.privacy(ui, c);
            }
        }
        if let Some(e) = self.error {
            ui.colored_label(c.warning, e);
        }
        if !online {
            ui.colored_label(c.warning, gettext!("Нет подключения"));
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .button(if step == Step::People {
                    gettext!("Отмена")
                } else {
                    gettext!("Назад")
                })
                .clicked()
            {
                self.error = None;
                match step {
                    Step::People => self.open = false,
                    Step::Directory | Step::Confirm | Step::Members => {
                        self.reset_query();
                        self.step = Step::People;
                        self.group.invite.clear();
                        self.focus = true;
                    }
                    Step::Room => self.step = Step::Members,
                    Step::Privacy => self.step = Step::Room,
                }
            }
            if step != Step::People {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = match step {
                        Step::Confirm => gettext!("Начать чат"),
                        Step::Privacy => gettext!("Создать"),
                        _ => gettext!("Далее"),
                    };
                    next = ui
                        .add_enabled(
                            ok,
                            egui::Button::new(RichText::new(label).color(c.button_text))
                                .fill(c.button)
                                .corner_radius(16)
                                .min_size(vec2(108., 34.)),
                        )
                        .clicked();
                });
            }
        });
        if next {
            self.reset_query();
            match step {
                Step::Members => self.step = Step::Room,
                Step::Room => self.step = Step::Privacy,
                Step::Privacy => self.submit(session, Start::Group(self.group.clone())),
                Step::Confirm => {
                    if let Some(user) = self.direct.clone() {
                        self.submit(session, Start::Direct(user));
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn pencil(ui: &mut Ui, c: Colors) -> bool {
    let (r, b) = ui.allocate_exact_size(vec2(36., 36.), Sense::click());
    let at = r.center();
    ui.painter().circle_filled(
        at,
        17.,
        if b.hovered() {
            c.button.lerp_to_gamma(c.ink, 0.12)
        } else {
            c.button
        },
    );
    let stroke = egui::Stroke::new(1.7, c.button_text);
    let points = [
        (-7., 7.),
        (-6., 3.),
        (4., -7.),
        (7., -4.),
        (-3., 6.),
        (-7., 7.),
    ];
    ui.painter().line(
        points.into_iter().map(|(x, y)| at + vec2(x, y)).collect(),
        stroke,
    );
    ui.painter()
        .line_segment([at + vec2(2., -5.), at + vec2(5., -2.)], stroke);
    b.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, gettext!("Новый чат"))
    });
    b.on_hover_text(gettext!("Новый чат или комната · Ctrl+N"))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl Preview {
    pub fn creation_window(&mut self, ctx: &egui::Context) {
        let Some(s) = self.session.as_ref() else {
            return;
        };
        if self.stopping {
            return;
        }
        if self.online
            && !self.settings
            && !self.media.viewing()
            && !self.create.open
            && !self.recovery_open
            && !self.offer_recovery
            && self.verification.is_none()
            && self.key_dialog.is_none()
            && !self.confirm_logout
            && self.prompt.is_none()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::N))
        {
            self.create.open();
        }
        self.create.show(
            ctx,
            s,
            &mut self.avatars,
            &self.me,
            self.appearance.colors(),
            self.online,
        );
    }
    pub fn open_created(&mut self, result: Started) {
        self.create.busy = false;
        match result {
            Err(e) => self.create.error = Some(e),
            Ok(network::create::Opened::Unencrypted(id)) => {
                self.create.directory.mark_unencrypted(&id);
            }
            Ok(network::create::Opened::Chat(id, title, direct)) => {
                self.create = Dialog {
                    serial: self.create.serial + 1,
                    ..Default::default()
                };
                if self.by_id(&id).is_none() {
                    self.apply(Update::Room(id.clone(), title));
                }
                let i = self
                    .rooms
                    .iter()
                    .position(|r| r.id.as_ref() == Some(&id))
                    .unwrap();
                self.current = Some(i);
                self.rooms[i].direct = direct;
                if !self.nav.includes(&self.rooms[i]) {
                    self.nav.space = None;
                    self.nav.filter = navigation::Filter::All;
                    self.nav.refresh();
                }
                self.query.clear();
                self.global = true;
                self.search.dismiss();
            }
        }
    }
}
