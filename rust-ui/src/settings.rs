// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use appearance::Colors;
use egui::{Align2, FontId, Rect, Sense, Ui, vec2};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Page {
    #[default]
    Account,
    Look,
    Language,
    Alerts,
    Search,
    Updates,
}
use dialogs::sheet;
pub fn title(ui: &mut Ui, name: &str) {
    ui.label(RichText::new(name).font(appearance::semibold(21.)));
}
pub fn switch(ui: &mut Ui, value: &mut bool, label: &str, c: Colors) -> bool {
    let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    if b.clicked() {
        *value = !*value;
    }
    b.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *value, label)
    });
    let t = ui.ctx().animate_bool_with_time(b.id, *value, 0.12);
    let at = r.right_center() - vec2(21., 0.);
    ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        c.ink,
    );
    ui.painter().rect_filled(
        Rect::from_center_size(at, vec2(39., 22.)),
        11.,
        c.dim.lerp_to_gamma(c.button, t),
    );
    ui.painter()
        .circle_filled(at + vec2(17. * t - 8.5, 0.), 8.5, egui::Color32::WHITE);
    b.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn row(ui: &mut Ui, index: usize, name: &str, active: bool, c: Colors) -> bool {
    let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::click());
    b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name));
    if active || b.hovered() || b.has_focus() {
        ui.painter()
            .rect_filled(r, 10., if active { c.selected } else { c.soft });
    }
    let col = if active { c.accent } else { c.ink };
    appearance::icon(
        ui,
        index,
        r.left_center() + vec2(20., 0.),
        19.,
        if active { c.accent } else { c.dim },
    );
    ui.painter().text(
        r.left_center() + vec2(39., 0.),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(14.),
        col,
    );
    b.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

impl Preview {
    pub fn preferences(&mut self, ctx: &egui::Context) {
        if !self.settings {
            self.confirm_clear = false;
            return;
        }
        let c = self.appearance.colors();
        let live = self.session.is_some();
        if !live && matches!(self.preferences_page, Page::Account | Page::Search) {
            self.preferences_page = Page::Look;
        }
        let modal = sheet(ctx, "preferences", c).show(ctx, |ui| {
            ui.set_width(620.);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.y = 5.;
                ui.vertical(|ui| {
                    ui.set_width(186.);
                    title(ui, gettext!("Настройки"));
                    ui.add_space(12.);
                    for (tab, glyph, label) in [
                        (Page::Account, 2, gettext!("Учётная запись")),
                        (Page::Look, 6, gettext!("Оформление")),
                        (Page::Language, 8, gettext!("Язык")),
                        (Page::Alerts, 4, gettext!("Уведомления")),
                        (Page::Search, 7, gettext!("Поиск")),
                        (Page::Updates, 14, gettext!("Обновления")),
                    ] {
                        if !live && matches!(tab, Page::Account | Page::Search) {
                            continue;
                        }
                        if row(ui, glyph, label, self.preferences_page == tab, c) {
                            self.preferences_page = tab;
                            self.confirm_clear = false;
                        }
                        if tab == Page::Updates && self.updater.available() {
                            ui.painter().circle_filled(
                                ui.min_rect().right_bottom() - vec2(14., 19.),
                                4.,
                                c.accent,
                            );
                        }
                    }
                    ui.add_space((318. - ui.min_rect().height()).max(0.));
                    if ui
                        .add_sized(
                            [184., 36.],
                            egui::Button::new(RichText::new(gettext!("Готово")).color(c.button_text))
                                .fill(c.button)
                                .corner_radius(11),
                        )
                        .clicked()
                    {
                        self.settings = false;
                    }
                });
                ui.add_space(4.);
                let (r, _) = ui.allocate_exact_size(vec2(1., 360.), Sense::hover());
                ui.painter().rect_filled(r, 0., c.edge);
                ui.add_space(5.);
                ui.vertical(|ui| {
                    ui.set_width(390.);
                    ui.spacing_mut().item_spacing.y = 7.;
                    match self.preferences_page {
                        Page::Language => {
                            title(ui,gettext!("Язык"));
                            ui.add_space(10.);
                            self.language_picker(ui,false);
                            ui.separator();
                            self.media.speech_settings(ui, &mut self.notice);
                        }
                        Page::Look => self.look(ui, c),
                        Page::Alerts => {
                            title(ui, gettext!("Уведомления и трей"));
                            ui.add_space(10.);
                            desktop::settings(ui, c);
                            if let Some(session) = &self.session && !self.me.is_empty() {
                                ui.separator();
                                if switch(ui, &mut self.share_reads, gettext!("Делиться отметками прочтения"), c)
                                    && !session.request(Command::ShareReads(self.share_reads))
                                {
                                    self.notice.error(gettext!("Очередь занята. Настройка прочтений действует только в этом сеансе."));
                                }
                                ui.weak(gettext!("Участники чата увидят, до какого сообщения вы прочитали переписку."));
                            }
                        }
                        Page::Updates => {
                            title(ui, gettext!("Обновления"));
                            ui.add_space(12.);
                            ui.horizontal(|ui| {
                                ui.image((appearance::texture(ctx, true).id(), vec2(46., 46.)));
                                ui.vertical(|ui| {
                                    ui.strong("TMTX");
                                    ui.weak(gettext!("Канал предварительных выпусков"));
                                });
                            });
                            ui.separator();
                            self.updater.settings(ui, c);
                        }
                        Page::Account => self.account_settings(ui, c),
                        Page::Search => self.search_settings(ui, c),
                    }
                });
            });
        });
        if modal.should_close() {
            self.settings = false;
        }
        if !self.settings {
            self.confirm_clear = false;
        }
    }

    fn account_settings(&mut self, ui: &mut Ui, c: Colors) {
        ui.horizontal(|ui| {
            title(ui, gettext!("Профиль"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.voice.is_none(),
                        egui::Link::new(gettext!("Учётные записи")),
                    )
                    .clicked()
                {
                    self.settings = false;
                    self.account.open = true;
                }
            });
        });
        ui.add_space(5.);
        if !self.me.is_empty() {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(46., 48.), Sense::hover());
                let uri = self
                    .rooms
                    .iter()
                    .find_map(|r| r.members.get(&self.me)?.photo.as_ref());
                if !self.avatars.paint(
                    ui,
                    r.center(),
                    crate::avatars::Source::user(&self.me, uri),
                    self.session.as_ref(),
                ) {
                    appearance::avatar(ui, r.center(), self.me.trim_start_matches('@'), false);
                }
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&self.me).font(appearance::semibold(15.)))
                            .truncate(),
                    )
                    .on_hover_text(&self.me);
                    ui.weak(gettext!("Устройство · {0}", self.device_id));
                });
            });
            ui.separator();
            ui.colored_label(c.accent, gettext!("Безопасность и ключи"));
            if ui
                .add_enabled_ui(
                    self.online && self.verification.is_none() && !self.stopping,
                    |ui| row(ui, 11, gettext!("Проверить устройство"), false, c),
                )
                .inner
            {
                self.start_verification();
            }
            if ui
                .add_enabled_ui(self.online && !self.unlocking && !self.stopping, |ui| {
                    row(ui, 9, gettext!("Восстановить"), false, c)
                })
                .inner
            {
                self.settings = false;
                self.recovery_open = true;
            }
            ui.horizontal(|ui| {
                for (export, title) in [
                    (false, gettext!("Импорт ключей")),
                    (true, gettext!("Экспорт ключей")),
                ] {
                    if ui
                        .add_enabled(
                            !self.stopping && !self.key_busy && !self.unlocking,
                            egui::Button::new(title),
                        )
                        .clicked()
                    {
                        self.key_dialog = Some(key_file::Dialog::new(export));
                        self.settings = false;
                    }
                }
            });
        }
        ui.add_space(14.);
        ui.separator();
        if ui
            .add_enabled(
                !self.stopping,
                egui::Button::new(RichText::new(gettext!("Выйти")).color(c.warning)).frame(false),
            )
            .clicked()
        {
            self.ask_logout();
        }
    }

    fn search_settings(&mut self, ui: &mut Ui, c: Colors) {
        title(ui, gettext!("Поиск по сообщениям"));
        ui.add_space(12.);
        let Some(session) = &self.session else { return };
        let mut auto = self.auto_index;
        if switch(ui, &mut auto, gettext!("Индексировать историю в фоне"), c)
            && session.request(Command::AutoIndex(auto))
        {
            self.auto_index = auto;
        }
        ui.weak(gettext!("Индекс зашифрован и хранится на этом устройстве."));
        if !self.index_status.is_empty() {
            ui.add_space(5.);
            ui.label(&self.index_status);
        }
        ui.add_space(12.);
        ui.separator();
        if self.confirm_clear {
            ui.label(gettext!(
                "Очистить индекс и остановить фоновую индексацию? Переписка останется в чатах."
            ));
            ui.horizontal(|ui| {
                if ui.button(gettext!("Отмена")).clicked() {
                    self.confirm_clear = false;
                }
                if ui
                    .button(RichText::new(gettext!("Очистить")).color(c.warning))
                    .clicked()
                    && session.request(Command::ClearIndex)
                {
                    self.search.invalidate();
                    self.auto_index = false;
                    self.confirm_clear = false;
                }
            });
        } else if ui.button(gettext!("Очистить поисковый индекс")).clicked()
        {
            self.confirm_clear = true;
        }
    }

    fn look(&mut self, ui: &mut Ui, c: Colors) {
        title(ui, gettext!("Оформление"));
        let p = &mut self.appearance;
        ui.horizontal(|ui| {
            for (dark, label) in [(false, gettext!("Светлая")), (true, gettext!("Тёмная"))]
            {
                if ui
                    .add_sized(
                        [184., 34.],
                        egui::Button::new(label)
                            .selected(p.dark == dark)
                            .corner_radius(11),
                    )
                    .clicked()
                {
                    p.dark = dark;
                }
            }
        });
        for group in [
            [
                (0, gettext!("Лагуна")),
                (1, gettext!("Аврора")),
                (2, gettext!("Графит")),
            ],
            [
                (3, gettext!("Океан")),
                (4, gettext!("Сакура")),
                (5, gettext!("Лес")),
            ],
        ] {
            ui.horizontal(|ui| {
                for (palette, label) in group {
                    let col = appearance::Appearance { palette, ..*p }.colors();
                    let (r, b) = ui.allocate_exact_size(vec2(121., 52.), Sense::click());
                    ui.painter().rect_filled(r, 10., col.wall);
                    if p.palette == palette || b.hovered() {
                        ui.painter().rect_stroke(
                            r,
                            10.,
                            egui::Stroke::new(1.6, col.accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    for (i, color) in [col.received, col.sent, col.button].into_iter().enumerate() {
                        ui.painter().circle_filled(
                            r.center() + vec2((i as f32 - 1.) * 16., -9.),
                            10.,
                            color,
                        );
                    }
                    ui.painter().text(
                        r.center() + vec2(0., 12.),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(13.),
                        col.ink,
                    );
                    if b.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        p.palette = palette;
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(gettext!("Насыщенность"));
            ui.add(
                egui::Slider::new(&mut p.intensity, 0..=4)
                    .show_value(false)
                    .step_by(1.),
            );
            ui.label(
                [
                    gettext!("Мягкая"),
                    gettext!("Лёгкая"),
                    gettext!("Обычная"),
                    gettext!("Яркая"),
                    gettext!("Глубокая"),
                ][p.intensity as usize],
            );
        });
        switch(ui, &mut p.gradient, gettext!("Градиент фона"), c);
        switch(ui, &mut p.pattern, gettext!("Узор в чате"), c);
        switch(
            ui,
            &mut p.compact,
            gettext!("Только значки в боковой панели"),
            c,
        );
        if self.save_failed {
            ui.colored_label(c.warning, gettext!("Не удалось сохранить настройки."));
        }
        if ui.link(gettext!("Сбросить оформление")).clicked() {
            *p = Default::default();
        }
    }

    pub(super) fn ask_logout(&mut self) {
        self.settings = false;
        self.logout_blocked = false;
        self.confirm_logout = true;
    }
    pub(super) fn start_verification(&mut self) {
        self.settings = false;
        if !self
            .session
            .as_ref()
            .is_some_and(|s| s.request(Command::Verify))
        {
            self.notice
                .error(gettext!("Очередь запросов занята. Повторите попытку."));
        }
    }
}
