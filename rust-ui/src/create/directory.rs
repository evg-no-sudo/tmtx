// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use matrix_sdk::ruma::room::JoinRuleKind;
use network::create::{Listing, RoomResults};

#[derive(Default)]
pub(super) struct Directory {
    rooms: BTreeMap<network::Id, Listing>,
    visible: Vec<network::Id>,
    error: Option<&'static str>,
    from_groups: bool,
    next: Option<String>,
    selected: Option<network::Id>,
    copied: bool,
}

impl Directory {
    fn filter(&mut self, query: &str) {
        self.next = None;
        self.error = None;
        self.visible.clear();
        // Some servers only fold ASCII in their directory. Keep Unicode matches
        // from this dialog alongside the server's paginated search results.
        let term = query.trim().to_lowercase();
        if !term.is_empty() {
            for (id, item) in &self.rooms {
                if [
                    item.title(),
                    item.address(),
                    item.room.topic.as_deref().unwrap_or_default(),
                ]
                .iter()
                .any(|s| s.to_lowercase().contains(&term))
                {
                    self.visible.push(id.clone());
                }
            }
        }
    }

    pub(super) fn mark_unencrypted(&mut self, id: &network::Id) {
        if let Some(item) = self.rooms.get_mut(id) {
            item.joined = true;
            item.unencrypted = true;
        }
    }
}

impl Listing {
    fn address(&self) -> &str {
        self.room
            .canonical_alias
            .as_ref()
            .map(|a| a.as_str())
            .unwrap_or(self.room.room_id.as_str())
    }

    fn title(&self) -> &str {
        self.room
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(self.address())
    }

    fn row(&self, ui: &mut Ui, session: &Session, avatars: &mut avatars::Cache, c: Colors) -> bool {
        let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::click());
        if !ui.is_rect_visible(r) {
            return false;
        }
        b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, self.title()));
        if b.hovered() || b.has_focus() {
            ui.painter().rect_filled(r, 11., c.soft);
        }
        let at = r.left_center() + vec2(23., 0.);
        let source = self
            .room
            .avatar_url
            .as_ref()
            .filter(|url| url.is_valid())
            .cloned()
            .map(avatars::Source::Room);
        if !avatars.paint(ui, at, source, Some(session)) {
            appearance::avatar(ui, at, self.title(), true);
        }
        let mut text = r.shrink2(vec2(8., 7.));
        text.min.x = r.min.x + 52.;
        ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let stat = if self.joined {
                        RichText::new(gettext!("Вы в комнате")).color(c.accent)
                    } else {
                        RichText::new(self.room.num_joined_members.to_string()).color(c.dim)
                    };
                    ui.add(egui::Label::new(stat.size(12.)).selectable(false));
                    if !self.joined {
                        let (icon, _) = ui.allocate_exact_size(vec2(12., 14.), Sense::hover());
                        appearance::icon(ui, 2, icon.center(), 13., c.dim);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(self.title()).font(appearance::semibold(15.)),
                            )
                            .selectable(false)
                            .truncate(),
                        );
                    });
                });
            });
            let subtitle = self
                .room
                .topic
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(self.address());
            ui.add(
                egui::Label::new(RichText::new(subtitle).color(c.dim))
                    .selectable(false)
                    .truncate(),
            );
        });
        b.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.address())
            .clicked()
    }
}

impl Dialog {
    pub fn open_directory(&mut self) {
        if !self.busy {
            let from_groups = !self.open;
            self.open();
            self.directory.from_groups = from_groups;
            self.step = Step::Directory;
            self.due = Some(0.);
        }
    }

    pub fn public_results(&mut self, serial: u64, result: RoomResults) {
        if !self.open || self.step != Step::Directory || !self.looking || serial != self.serial {
            return;
        }
        self.looking = false;
        let d = &mut self.directory;
        match result {
            Err(e) => d.error = Some(e),
            Ok((rooms, next)) => {
                let mut ids: BTreeSet<_> = d.visible.iter().cloned().collect();
                for item in rooms {
                    let id = item.room.room_id.clone();
                    if ids.insert(id.clone()) {
                        d.visible.push(id.clone());
                    }
                    d.rooms.insert(id, item);
                }
                d.next = next;
            }
        }
    }

    fn load_rooms(&mut self, session: &Session) {
        self.due = None;
        self.serial += 1;
        self.looking = session.request(Command::PublicRooms(
            self.serial,
            self.query.trim().to_owned(),
            self.directory.next.clone(),
        ));
        self.directory.error =
            (!self.looking).then_some(gettext!("Очередь занята. Повторите поиск."));
    }

    pub(super) fn catalog(
        &mut self,
        ui: &mut Ui,
        session: &Session,
        avatars: &mut avatars::Cache,
        me: &str,
        c: Colors,
        online: bool,
    ) {
        let height = (ui.ctx().screen_rect().height() - 280.).clamp(112., 315.);
        if !online {
            ui.colored_label(c.warning, gettext!("Нет подключения"));
        }
        if self.directory.selected.is_some() {
            self.room_details(ui, session, c, online, height, me);
            return;
        }
        if let Ok(id) = UserId::parse(me) {
            ui.add(
                egui::Label::new(RichText::new(id.server_name().as_str()).color(c.dim)).truncate(),
            );
        }
        let edit = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .id_salt("public-room-query")
                .char_limit(255)
                .hint_text(gettext!("Название, адрес или описание"))
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(12, 9)),
        );
        if std::mem::take(&mut self.focus) {
            edit.request_focus();
        }
        let now = ui.input(|i| i.time);
        if edit.changed() {
            self.serial += 1;
            self.looking = false;
            self.directory.filter(&self.query);
            self.due = Some(now + 0.32);
        }
        if online {
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                edit.request_focus();
                self.directory.filter(&self.query);
                self.due = Some(now);
            }
            if let Some(t) = self.due {
                if now >= t {
                    self.load_rooms(session);
                } else {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs_f64(t - now));
                }
            }
        }
        let mut list = egui::ScrollArea::vertical().id_salt("public-rooms");
        if edit.changed() {
            list = list.vertical_scroll_offset(0.);
        }
        list.max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                for id in &self.directory.visible {
                    if self.directory.rooms[id].row(ui, session, avatars, c) {
                        self.directory.selected = Some(id.clone());
                    }
                }
                if let Some(e) = self.directory.error {
                    ui.colored_label(c.warning, e);
                } else if self.directory.visible.is_empty() && !self.looking && self.due.is_none() {
                    ui.weak(if self.query.trim().is_empty() {
                        gettext!("В каталоге пока нет комнат")
                    } else {
                        gettext!("Комнаты не найдены")
                    });
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if self.directory.from_groups {
                if ui.button(gettext!("Закрыть")).clicked() {
                    self.open = false;
                }
            } else if ui.button(gettext!("Назад")).clicked() {
                self.open();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.looking || (online && self.due.is_some()) {
                    ui.label(gettext!("Поиск…"));
                    ui.spinner();
                } else if online
                    && (self.directory.error.is_some() || self.directory.next.is_some())
                {
                    let label = if self.directory.error.is_some() {
                        gettext!("Повторить")
                    } else {
                        gettext!("Показать ещё")
                    };
                    if ui.button(label).clicked() {
                        self.load_rooms(session);
                    }
                }
            });
        });
    }

    fn room_details(
        &mut self,
        ui: &mut Ui,
        session: &Session,
        c: Colors,
        online: bool,
        height: f32,
        me: &str,
    ) {
        let Some(id) = &self.directory.selected else {
            return;
        };
        let item = &self.directory.rooms[id];
        let room = &item.room;
        let allowed = !item.unencrypted && (item.joined || room.join_rule == JoinRuleKind::Public);
        egui::ScrollArea::vertical()
            .id_salt(("room-details", &room.room_id))
            .max_height(height + 72.)
            .show(ui, |ui| {
                ui.label(RichText::new(item.title()).font(appearance::semibold(17.)));
                if let Some(alias) = &room.canonical_alias {
                    ui.colored_label(c.accent, alias.as_str());
                }
                ui.weak(room.room_id.as_str());
                ui.label(gettext!("Участников — {0}", room.num_joined_members));
                if let Some(topic) = &room.topic {
                    ui.label(topic);
                }
                let copy = if self.directory.copied {
                    gettext!("Ссылка скопирована")
                } else {
                    gettext!("Скопировать ссылку")
                };
                if ui.link(copy).clicked() {
                    let via = UserId::parse(me).ok().map(|id| id.server_name().to_owned());
                    ui.ctx().copy_text(room.room_id.matrix_to_uri_via(via).to_string());
                    self.directory.copied = true;
                }
                if item.unencrypted {
                    ui.colored_label(c.warning, gettext!(
                        "Вы в комнате. Здесь нет сквозного шифрования, поэтому чат доступен только в других клиентах Matrix."
                    ));
                } else if !allowed {
                    ui.weak(gettext!("Свободный вход в эту комнату закрыт."));
                } else if !item.joined {
                    ui.weak(gettext!(
                        "Участники увидят ваш Matrix ID. Если в комнате нет сквозного шифрования, вы вступите в неё, но чат не появится в TMTX."
                    ));
                }
                if let Some(e) = self.error {
                    ui.colored_label(c.warning, e);
                }
            });
        ui.separator();
        let mut request = None;
        ui.horizontal(|ui| {
            if ui.button(gettext!("Назад")).clicked() {
                self.directory.selected = None;
                self.directory.copied = false;
                self.error = None;
            }
            if allowed {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if item.joined {
                        gettext!("Открыть")
                    } else {
                        gettext!("Вступить")
                    };
                    if dialogs::primary(ui, label, online, c) {
                        request = Some(Start::Public {
                            id: room.room_id.clone(),
                            title: item.title().to_owned(),
                            join: !item.joined,
                        });
                    }
                });
            }
        });
        if let Some(request) = request {
            self.submit(session, request);
        }
    }
}
