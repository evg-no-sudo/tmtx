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
            Filter::Unread => r.unread > 0,
        }
    }
}
impl Preview {
    pub fn preferences(&mut self, ctx: &egui::Context) {
        let Some(prefs) = self.settings.then_some(&mut self.appearance) else {
            return;
        };
        let mut open = true;
        egui::Window::new("Настройки")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(360.)
            .vscroll(true)
            .max_height((ctx.screen_rect().height() - 85.).max(200.))
            .anchor(Align2::CENTER_CENTER, vec2(0., 0.))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                if let Some(session) = &self.session {
                    let mut auto = self.auto_index;
                    if ui.checkbox(&mut auto, "Индексировать историю в фоне").changed()
                        && session.request(Command::AutoIndex(auto))
                    {
                        self.auto_index = auto;
                    }
                    if !self.index_status.is_empty() {
                        ui.small(&self.index_status);
                    }
                    if ui
                        .button("Очистить поисковый индекс")
                        .on_hover_text(
                            "Фоновый обход остановится. Новые и открытые сообщения будут добавлены снова",
                        )
                        .clicked()
                        && session.request(Command::ClearIndex)
                    {
                        self.search.invalidate();
                    }
                }
                desktop::settings(ui);
                ui.horizontal(|ui| {
                    ui.heading("Оформление");
                    if ui.button("Готово").clicked() {
                        self.settings = false;
                    }
                });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut prefs.dark, false, "Светлая");
                    ui.selectable_value(&mut prefs.dark, true, "Тёмная");
                });
                for (i, name) in ["Лагуна", "Аврора", "Графит"].into_iter().enumerate()
                {
                    ui.horizontal(|ui| {
                        let palette = i as u8;
                        let c = appearance::Appearance { palette, ..*prefs }.colors();
                        let (r, _) = ui.allocate_exact_size(vec2(53., 22.), Sense::hover());
                        for (i, col) in [c.wall, c.sent, c.button].into_iter().enumerate() {
                            ui.painter().circle_filled(
                                r.left_center() + vec2(10. + 16. * i as f32, 0.),
                                10.,
                                col,
                            );
                        }
                        ui.radio_value(&mut prefs.palette, palette, name);
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("Насыщенность");
                    ui.add(
                        egui::Slider::new(&mut prefs.intensity, 0..=4)
                            .show_value(false)
                            .step_by(1.),
                    );
                    ui.label(
                        ["Мягкая", "Лёгкая", "Обычная", "Яркая", "Глубокая"]
                            [prefs.intensity as usize],
                    );
                });
                ui.checkbox(&mut prefs.gradient, "Градиент фона");
                ui.checkbox(&mut prefs.pattern, "Узор в чате");
                ui.checkbox(&mut prefs.compact, "Только значки в боковой панели");
                if self.save_failed {
                    ui.colored_label(prefs.colors().warning, "Не удалось сохранить настройки.");
                }
                ui.separator();
                if ui.button("Сбросить оформление").clicked() {
                    *prefs = Default::default();
                }
            });
        self.settings &= open && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
    }
    fn scope_changed(&mut self) {
        self.query.clear();
        if !self.nav.includes(&self.rooms[self.current]) {
            if let Some(i) = self.rooms.iter().position(|r| self.nav.includes(r)) {
                self.current = i;
            }
        }
    }
    pub fn sidebar(&mut self, ctx: &egui::Context) -> bool {
        let c = self.appearance.colors();
        let compact = self.appearance.compact;
        let width = if compact { 53. } else { 91. };
        let mut popup = false;
        egui::SidePanel::left("folders")
            .exact_width(width)
            .resizable(false)
            .frame(Frame::new().fill(c.soft))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 4.;
                for (idx, title, f) in [
                    (0, "Меню", None),
                    (1, "Все", Some(Filter::All)),
                    (2, "Личные", Some(Filter::Personal)),
                    (3, "Комнаты", Some(Filter::Groups)),
                    (4, "Новые", Some(Filter::Unread)),
                    (5, "Пространства", None),
                    (6, "Настройки", None),
                ] {
                    if idx == 6 {
                        ui.add_space((ui.available_height() - 62.).max(0.));
                    }
                    let height = if idx == 0 {
                        38.
                    } else {
                        ((ui.max_rect().height() - 66.) / 6.)
                            .clamp(35., if compact { 46. } else { 60. })
                    };
                    let (r, res) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                    let active =
                        f == Some(self.nav.filter) || (idx == 5 && self.nav.space.is_some());
                    if active || res.hovered() {
                        ui.painter().rect_filled(
                            r.shrink(4.),
                            9,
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
                    if show {
                        ui.painter().text(
                            r.center() + vec2(0., 13.),
                            Align2::CENTER_CENTER,
                            title,
                            FontId::proportional(11.5),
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
                            "Свернуть или развернуть панель"
                        } else {
                            title
                        });
                }
            });
        let panel_width = (ctx.screen_rect().width() * 0.27).clamp(216., 326.);
        egui::SidePanel::left("rooms")
            .exact_width(panel_width)
            .resizable(false)
            .frame(Frame::new().fill(c.base).inner_margin(9))
            .show(ctx, |ui| {
                let old = self.nav.space.clone();
                let title = old
                    .as_ref()
                    .and_then(|id| self.nav.spaces.get(id))
                    .map(|s| s.0.as_str())
                    .unwrap_or("Все пространства");
                let res = ui.add_sized(
                    [ui.available_width(), 32.],
                    egui::Button::new(RichText::new(title).size(16.).strong())
                        .truncate()
                        .frame(false),
                );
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
                                    .selectable_label(old.is_none(), "Все пространства")
                                    .clicked()
                                {
                                    self.nav.space = None;
                                    ui.close();
                                }
                                if self.nav.spaces.is_empty() {
                                    ui.label("Нет доступных пространств");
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
                        .hint_text("Поиск по сообщениям"),
                );
                icon(ui, 7, search.rect.left_center() + vec2(15., 0.), 17., c.dim);
                if !self.query.is_empty() || !self.global {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.global, true, "Все чаты");
                        ui.selectable_value(&mut self.global, false, "В комнате");
                    });
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("room-list")
                    .show(ui, |ui| {
                        if self.query.trim().is_empty() {
                            self.search.dismiss();
                            ui.spacing_mut().item_spacing.y = 3.;
                            for (i, room) in self
                                .rooms
                                .iter()
                                .enumerate()
                                .filter(|(_, r)| self.nav.includes(r))
                            {
                                let (r, res) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 61.),
                                    Sense::click(),
                                );
                                let active = self.current == i;
                                if active || res.hovered() {
                                    ui.painter().rect_filled(
                                        r,
                                        10,
                                        if active { c.selected } else { c.soft },
                                    );
                                }
                                avatar(
                                    ui,
                                    r.left_center() + vec2(25., 0.),
                                    &room.title,
                                    !room.direct,
                                );
                                let mut rect =
                                    Rect::from_min_max(r.min + vec2(53., 9.), r.max - vec2(5., 6.));
                                if let Some(last) = room.messages.last() {
                                    ui.painter().text(
                                        r.right_top() + vec2(-7., 11.),
                                        Align2::RIGHT_TOP,
                                        &last.time,
                                        FontId::proportional(11.),
                                        c.dim,
                                    );
                                }
                                if room.unread > 0 {
                                    let at = r.right_center() - vec2(17., -10.);
                                    ui.painter().circle_filled(at, 10., c.button);
                                    ui.painter().text(
                                        at,
                                        Align2::CENTER_CENTER,
                                        if room.unread > 99 {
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
                                    ui.set_max_width(
                                        (w - if room.unread > 0 { 9. } else { 37. }).max(30.),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&room.title).strong().size(15.),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                    ui.set_max_width(w);
                                    let (line, col) = if !room.draft.is_empty() {
                                        ("Черновик".to_string(), c.accent)
                                    } else if let Some(m) = room.messages.last() {
                                        (
                                            format!(
                                                "{}{}",
                                                if m.sender == self.me { "Вы: " } else { "" },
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
                                    } else {
                                        ("Нет сообщений".into(), c.dim)
                                    };
                                    ui.add(
                                        egui::Label::new(RichText::new(line).color(col).size(13.))
                                            .truncate()
                                            .selectable(false),
                                    );
                                }
                                let res = res.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if res.clicked() {
                                    self.current = i;
                                }
                                res.context_menu(|ui| {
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
                                    if ui.button("Копировать название").clicked()
                                    {
                                        ui.ctx().copy_text(room.title.clone());
                                        ui.close();
                                    }
                                });
                            }
                        } else {
                            self.search_panel(ui, c.accent);
                        }
                    });
            });
        self.nav.includes(&self.rooms[self.current])
    }
}
