// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use appearance::{avatar, icon};
use egui::{Align2, FontId, Rect, Sense, vec2};

#[derive(Default, Copy, Clone, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Personal,
    Groups,
    Unread,
}
#[derive(Default)]
pub struct Navigation {
    pub spaces: BTreeMap<Id, (String, Vec<Id>)>,
    pub space: Option<Id>,
    pub descendants: BTreeSet<Id>,
    pub filter: Filter,
}
impl Navigation {
    pub fn refresh(&mut self) {
        self.descendants.clear();
        let Some(id) = &self.space else { return };
        if !self.spaces.contains_key(id) {
            self.space = None;
            return;
        }
        let mut todo = vec![id.clone()];
        while let Some(node) = todo.pop() {
            if self.descendants.insert(node.clone()) {
                if let Some((_, children)) = self.spaces.get(&node) {
                    todo.extend(children.iter().cloned())
                }
            }
        }
    }
    pub fn includes(&self, r: &Room) -> bool {
        if self.space.is_some()
            && !r
                .id
                .as_ref()
                .is_some_and(|id| self.descendants.contains(id))
        {
            return false;
        }
        match self.filter {
            Filter::All => true,
            Filter::Personal => r.direct,
            Filter::Groups => !r.direct,
            Filter::Unread => r.unread > 0 || r.marked_unread,
        }
    }
}
impl Preview {
    pub(super) fn chat_order(&self) -> Vec<usize> {
        let mut order: Vec<_> = (0..self.rooms.len())
            .filter(|&i| self.nav.includes(&self.rooms[i]))
            .collect();
        order.sort_by(|&i, &j| {
            let (a, b) = (&self.rooms[i], &self.rooms[j]);
            let pin = match (a.pinned, b.pinned) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                _ => std::cmp::Ordering::Equal,
            };
            pin.then_with(|| {
                b.last_preview()
                    .map(|m| &m.time)
                    .cmp(&a.last_preview().map(|m| &m.time))
            })
        });
        order
    }
    fn check_selection(&mut self) {
        self.current = self.current.filter(|&i| {
            self.rooms
                .get(i)
                .is_some_and(|room| self.nav.includes(room))
        });
        if self.current.is_none() {
            self.global = true;
        }
    }
    fn scope_changed(&mut self) {
        self.query.clear();
        self.check_selection();
    }
    pub fn sidebar(&mut self, ctx: &egui::Context) {
        self.check_selection();
        if self.key_dialog.is_none()
            && !self.recovery_open
            && !self.offer_recovery
            && self.verification.is_none()
            && ctx.input_mut(|input| {
                input.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::F,
                )
            })
        {
            self.global = true;
            ctx.memory_mut(|m| m.request_focus("room-search".into()));
        } else if self.key_dialog.is_none()
            && !self.recovery_open
            && !self.offer_recovery
            && self.verification.is_none()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
        {
            self.global = self.current.is_none();
            ctx.memory_mut(|m| m.request_focus("room-search".into()));
        }
        let c = self.appearance.colors();
        let compact = self.appearance.compact;
        let width = if compact { 58. } else { 92. };
        let panel_width = (ctx.screen_rect().width() * 0.28).clamp(216., 334.);
        let mut popup = false;
        egui::SidePanel::left("folders")
            .exact_width(width)
            .resizable(false)
            .frame(Frame::new().fill(c.soft))
            .show(ctx, |ui| {
                appearance::glass(ui, self.appearance, width + panel_width, true);
                ui.spacing_mut().item_spacing.y = 4.;
                let logged_in = self.session.is_some() && !self.me.is_empty();
                let extra = if !logged_in {
                    0.
                } else if compact {
                    50.
                } else {
                    66.
                };
                for (idx, title, f) in [
                    (0, gettext!("Меню"), None),
                    (1, gettext!("Все"), Some(Filter::All)),
                    (2, gettext!("Личные"), Some(Filter::Personal)),
                    (3, gettext!("Комнаты"), Some(Filter::Groups)),
                    (4, gettext!("Новые"), Some(Filter::Unread)),
                    (5, gettext!("Пространства"), None),
                    (6, gettext!("Настройки"), None),
                ] {
                    let height = if idx == 0 {
                        38.
                    } else {
                        ((ui.max_rect().height() - 66. - extra) / 6.)
                            .clamp(35., if compact { 46. } else { 60. })
                    };
                    if idx == 6 {
                        ui.add_space((ui.available_height() - height - extra - 2.).max(0.));
                        if logged_in {
                            self.account_button(ui, width, extra - 4., c);
                        }
                    }
                    let (r, res) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                    let active =
                        f == Some(self.nav.filter) || (idx == 5 && self.nav.space.is_some());
                    if active || res.hovered() {
                        ui.painter().rect_filled(
                            r.shrink2(vec2(6., 3.)),
                            14,
                            if active { c.selected } else { c.edge },
                        );
                    }
                    let col = if active { c.accent } else { c.dim };
                    let show = !compact && idx != 0 && height >= 43.;
                    icon(
                        ui,
                        idx,
                        r.center() - vec2(0., if show { 9. } else { 0. }),
                        22.,
                        col,
                    );
                    if idx == 6 && self.updater.available() {
                        ui.painter().circle_filled(
                            r.center() + vec2(12., if show { -19. } else { -10. }),
                            4.,
                            c.accent,
                        );
                    }
                    if show {
                        ui.painter().text(
                            r.center() + vec2(0., 13.),
                            Align2::CENTER_CENTER,
                            title,
                            FontId::proportional(10.5),
                            col,
                        );
                    }
                    if res.clicked() {
                        match f {
                            Some(v) => {
                                self.nav.filter = v;
                                self.scope_changed();
                            }
                            None if idx == 0 => self.appearance.compact = !compact,
                            None if idx == 5 => popup = true,
                            _ => self.settings = true,
                        }
                    }
                    res.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if idx == 0 {
                            gettext!("Свернуть или развернуть панель")
                        } else {
                            title
                        });
                }
            });
        egui::SidePanel::left("rooms")
            .exact_width(panel_width)
            .resizable(false)
            .frame(Frame::new().fill(c.base).inner_margin(9))
            .show(ctx, |ui| {
                appearance::glass(ui, self.appearance, width + panel_width, false);
                let old = self.nav.space.clone();
                let title = old
                    .as_ref()
                    .and_then(|id| self.nav.spaces.get(id))
                    .map(|s| s.0.as_str())
                    .unwrap_or(gettext!("Все пространства"));
                let wide = ui.available_width() > 255.;
                let res = ui
                    .horizontal(|ui| {
                        if wide {
                            ui.label(
                                RichText::new(gettext!("Чаты")).font(appearance::semibold(22.)),
                            );
                        }
                        let can_create = self.session.is_some() && self.online;
                        let reserve = if can_create { 44. } else { 0. };
                        let spaces = ui.add_sized(
                            [ui.available_width() - reserve, 36.],
                            egui::Button::new(RichText::new(title).size(12.).color(c.dim))
                                .truncate()
                                .frame(false),
                        );
                        if can_create && create::pencil(ui, c) {
                            self.create.open();
                        }
                        spaces
                    })
                    .inner;
                icon(ui, 13, res.rect.right_center() - vec2(9., 0.), 17., c.dim);
                egui::Popup::menu(&res)
                    .open_memory(if popup {
                        Some(egui::SetOpenCommand::Bool(true))
                    } else if res.clicked() {
                        Some(egui::SetOpenCommand::Toggle)
                    } else {
                        None
                    })
                    .show(|ui| {
                        ui.set_min_width(196.);
                        ui.set_max_width(320.);
                        egui::ScrollArea::vertical()
                            .max_height(280.)
                            .show(ui, |ui| {
                                if ui
                                    .selectable_label(old.is_none(), gettext!("Все пространства"))
                                    .clicked()
                                {
                                    self.nav.space = None;
                                    ui.close();
                                }
                                if self.nav.spaces.is_empty() {
                                    ui.label(gettext!("Нет доступных пространств"));
                                }
                                for (id, (name, _)) in &self.nav.spaces {
                                    if ui
                                        .selectable_label(old.as_ref() == Some(id), name)
                                        .on_hover_text(id.as_str())
                                        .clicked()
                                    {
                                        self.nav.space = Some(id.clone());
                                        ui.close();
                                    }
                                }
                            });
                    });
                if old != self.nav.space {
                    self.nav.refresh();
                    self.scope_changed();
                }
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .id("room-search".into())
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin {
                            left: 31,
                            right: 7,
                            top: 8,
                            bottom: 8,
                        })
                        .hint_text(gettext!("Поиск чатов и сообщений")),
                );
                icon(ui, 7, search.rect.left_center() + vec2(15., 0.), 17., c.dim);
                if self.nav.filter == Filter::Groups
                    && self.online
                    && self.session.is_some()
                    && settings::row(ui, 7, gettext!("Публичные комнаты"), false, c)
                {
                    self.create.open_directory();
                }
                self.session_status(ui, c);
                if !self.query.is_empty() || !self.global {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.global, true, gettext!("Все чаты"));
                        if self.current.is_some() {
                            ui.selectable_value(&mut self.global, false, gettext!("В комнате"));
                        }
                    });
                }
                ui.add_space(1.);
                egui::ScrollArea::vertical()
                    .id_salt(("room-list", !self.query.trim().is_empty()))
                    .show(ui, |ui| {
                        if self.query.trim().is_empty() {
                            self.search.dismiss();
                            ui.spacing_mut().item_spacing.y = 3.;
                            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                            let order = self.chat_order();
                            if order.is_empty() {
                                ui.weak(gettext!("В этой категории нет чатов"));
                            }
                            for i in order {
                                let room = &self.rooms[i];
                                let (r, res) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 62.),
                                    Sense::click(),
                                );
                                let active = self.current == Some(i);
                                if res.hovered() {
                                    ui.painter().rect_filled(r, 13, c.soft.gamma_multiply(0.65));
                                }
                                let selection = ctx.animate_bool_with_time(
                                    ui.id().with(("selected", &room.id)),
                                    active,
                                    0.16,
                                );
                                if selection > 0. {
                                    let fill = c.selected.lerp_to_gamma(
                                        c.accent,
                                        if self.appearance.dark { 0.09 } else { 0.07 },
                                    );
                                    ui.painter()
                                        .rect_filled(r, 13, fill.gamma_multiply(selection));
                                    ui.painter().rect_stroke(
                                        r,
                                        13,
                                        egui::Stroke::new(
                                            1.,
                                            egui::Color32::from_white_alpha(
                                                (selection * 44.) as u8,
                                            ),
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                let at = r.left_center() + vec2(25., 0.);
                                if !self.avatars.paint(
                                    ui,
                                    at,
                                    room.avatar_source(),
                                    self.session.as_ref(),
                                ) {
                                    avatar(ui, at, room.chat_title(), !room.direct);
                                }
                                let mut rect =
                                    Rect::from_min_max(r.min + vec2(53., 9.), r.max - vec2(5., 6.));
                                let mut time_width = 0.;
                                if let Some(last) = room.last_preview() {
                                    let (day, hour) = date_parts(&last.time);
                                    let label = if day.is_empty() || day == today {
                                        hour.to_owned()
                                    } else {
                                        date_label(day).split(" · ").last().unwrap().to_owned()
                                    };
                                    time_width = ui
                                        .painter()
                                        .text(
                                            r.right_top() + vec2(-7., 11.),
                                            Align2::RIGHT_TOP,
                                            label,
                                            FontId::proportional(11.),
                                            c.dim,
                                        )
                                        .width();
                                }
                                if room.unread > 0 || room.marked_unread {
                                    let at = r.right_center() - vec2(17., -10.);
                                    ui.painter().circle_filled(at, 10., c.button);
                                    ui.painter().text(
                                        at,
                                        Align2::CENTER_CENTER,
                                        if room.unread == 0 {
                                            "•".into()
                                        } else if room.unread > 99 {
                                            "99+".into()
                                        } else {
                                            room.unread.to_string()
                                        },
                                        FontId::proportional(11.),
                                        c.button_text,
                                    );
                                    rect.max.x -= 28.;
                                }
                                {
                                    let ui =
                                        &mut ui.new_child(egui::UiBuilder::new().max_rect(rect));
                                    ui.spacing_mut().item_spacing.y = 5.;
                                    let w = ui.available_width();
                                    ui.set_max_width((w - time_width - 9.).max(30.));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(if room.pinned.is_some() {
                                                format!("★ {}", room.chat_title())
                                            } else {
                                                room.chat_title().to_owned()
                                            })
                                            .font(appearance::semibold(14.)),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                    ui.set_max_width(
                                        (w - if room.unread > 0 || room.marked_unread {
                                            28.
                                        } else {
                                            0.
                                        })
                                        .max(30.),
                                    );
                                    let (line, col) = if !room.draft.is_empty() {
                                        (gettext!("Черновик").to_string(), c.accent)
                                    } else if let Some(m) = room.last_preview() {
                                        (
                                            format!(
                                                "{}{}",
                                                if m.sender == self.me {
                                                    gettext!("Вы: ")
                                                } else {
                                                    ""
                                                },
                                                room.body(m)
                                                    .lines()
                                                    .next()
                                                    .unwrap_or("")
                                                    .chars()
                                                    .take(120)
                                                    .collect::<String>()
                                            ),
                                            c.dim,
                                        )
                                    } else if !room.missing.0.is_empty() {
                                        (
                                            gettext!("Не расшифровано · {0}", room.missing.0.len()),
                                            c.warning,
                                        )
                                    } else {
                                        (gettext!("Нет сообщений").into(), c.dim)
                                    };
                                    emoji::label(ui, &line, 13., col, emoji::Kind::Preview);
                                }
                                let res = res.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if res.clicked() {
                                    self.current = Some(i);
                                }
                                res.context_menu(|ui| {
                                    if ui.button(gettext!("Открыть чат")).clicked() {
                                        self.current = Some(i);
                                        ui.close();
                                    }
                                    if ui.button(gettext!("Поиск в комнате")).clicked()
                                    {
                                        self.current = Some(i);
                                        self.global = false;
                                        ui.close();
                                        ui.memory_mut(|m| m.request_focus("room-search".into()));
                                    }
                                    if let (Some(session), Some(id)) = (&self.session, &room.id) {
                                        if ui
                                            .button(if room.pinned.is_some() {
                                                gettext!("Открепить чат")
                                            } else {
                                                gettext!("Закрепить чат")
                                            })
                                            .clicked()
                                        {
                                            session.request(Command::Favourite(
                                                id.clone(),
                                                room.pinned.is_none(),
                                            ));
                                            ui.close();
                                        }
                                        if ui
                                            .button(if room.muted {
                                                gettext!("Включить все уведомления")
                                            } else {
                                                gettext!("Отключить уведомления")
                                            })
                                            .clicked()
                                        {
                                            session.request(Command::Mute(id.clone(), !room.muted));
                                            ui.close();
                                        }
                                        if ui
                                            .button(if room.marked_unread || room.unread > 0 {
                                                gettext!("Отметить прочитанным")
                                            } else {
                                                gettext!("Отметить непрочитанным")
                                            })
                                            .clicked()
                                        {
                                            let unread = room.unread == 0 && !room.marked_unread;
                                            if !unread && let Some(last) = room.messages.last() {
                                                session.request(Command::Read(
                                                    id.clone(),
                                                    last.id.clone(),
                                                    network::ReadMode::Private,
                                                ));
                                            } else {
                                                session.request(Command::MarkUnread(
                                                    id.clone(),
                                                    unread,
                                                ));
                                            }
                                            ui.close();
                                        }
                                    }
                                    if ui.button(gettext!("Копировать название")).clicked()
                                    {
                                        ui.ctx().copy_text(room.chat_title().to_owned());
                                        ui.close();
                                    }
                                });
                            }
                        } else {
                            if self.global {
                                let query = self.query.trim().to_lowercase();
                                let mut first = true;
                                for i in self.chat_order() {
                                    let room = &self.rooms[i];
                                    if !room.chat_title().to_lowercase().contains(&query) {
                                        continue;
                                    }
                                    if first {
                                        ui.strong(gettext!("Чаты"));
                                        first = false;
                                    }
                                    if ui
                                        .selectable_label(
                                            Some(i) == self.current,
                                            room.chat_title(),
                                        )
                                        .clicked()
                                    {
                                        self.current = Some(i);
                                        self.query.clear();
                                        self.search.dismiss();
                                        break;
                                    }
                                }
                                if !first {
                                    ui.separator();
                                    ui.strong(gettext!("Сообщения"));
                                }
                            }
                            if !self.query.is_empty() {
                                self.search_panel(ui, c.accent);
                            }
                        }
                    });
            });
    }
}
