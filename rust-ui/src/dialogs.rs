// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use appearance::Colors;
use egui::{Button, Color32, Sense, Stroke, Ui, vec2};

pub fn sheet(ctx: &egui::Context, id: &str, c: Colors) -> egui::Modal {
    egui::Modal::new(egui::Id::new(id))
        .backdrop_color(Color32::from_black_alpha(124))
        .frame(
            Frame::window(&ctx.style())
                .fill(c.base)
                .inner_margin(20)
                .corner_radius(22),
        )
}

pub fn dismiss(ui: &mut Ui, c: Colors) -> bool {
    let (r, b) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
    ui.painter().circle_filled(
        r.center(),
        14.,
        if b.hovered() || b.has_focus() {
            c.selected
        } else {
            c.soft
        },
    );
    for dx in [-4.5, 4.5] {
        let v = vec2(dx, 4.5);
        ui.painter()
            .line_segment([r.center() - v, r.center() + v], Stroke::new(1.6, c.dim));
    }
    b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Закрыть"));
    b.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Закрыть")
        .clicked()
}

pub fn header(ui: &mut Ui, glyph: usize, title: &str, c: Colors) {
    ui.set_width(ui.available_width());
    ui.spacing_mut().item_spacing.y = 9.;
    let close = ui
        .horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
            ui.painter().rect_filled(r, 12., c.selected);
            appearance::icon(ui, glyph, r.center(), 21., c.accent);
            settings::title(ui, title);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| dismiss(ui, c))
                .inner
        })
        .inner;
    if close {
        ui.close();
    }
    ui.add_space(4.);
}

pub fn primary(ui: &mut Ui, label: &str, enabled: bool, c: Colors) -> bool {
    ui.add_enabled(
        enabled,
        Button::new(RichText::new(label).color(c.button_text))
            .fill(c.button)
            .corner_radius(11)
            .min_size(vec2(112., 36.)),
    )
    .clicked()
}

pub fn actions(ui: &mut Ui, label: &str, enabled: bool, c: Colors) -> bool {
    ui.add_space(4.);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 36.),
        Layout::right_to_left(Align::Center),
        |ui| {
            let ok = primary(ui, label, enabled, c);
            if ui
                .add(Button::new("Отмена").frame(false).min_size(vec2(80., 36.)))
                .clicked()
            {
                ui.close();
            }
            ok
        },
    )
    .inner
}

fn methods(ui: &mut Ui, phrase: &mut bool, c: Colors) {
    Frame::new()
        .fill(c.soft)
        .inner_margin(3)
        .corner_radius(13)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let w = (ui.available_width() - 2.) / 2.;
                for (p, name) in [(false, "Ключ восстановления"), (true, "Парольная фраза")]
                {
                    let selected = *phrase == p;
                    let b = Button::new(RichText::new(name).size(14.).color(if selected {
                        c.accent
                    } else {
                        c.dim
                    }))
                    .fill(if selected {
                        c.base
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if selected {
                        Stroke::new(1., c.edge)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(10);
                    if ui.add_sized([w, 33.], b).clicked() {
                        *phrase = p;
                    }
                }
            });
        });
}

impl Preview {
    pub fn recovery_window(&mut self, ctx: &egui::Context) {
        if !self.recovery_open {
            return;
        }
        let c = self.appearance.colors();
        let mut close = self.stopping || self.session.is_none();
        let modal = sheet(ctx,"account-recovery",c).show(ctx, |ui| {
            ui.set_width(448.);
            header(ui,9,"Восстановление переписки",c);
            ui.colored_label(c.dim,"Доступная история всех чатов расшифруется автоматически.");
            ui.add_space(4.);
            let was=self.phrase;
            methods(ui,&mut self.phrase,c);
            if was!=self.phrase{
                self.recovery=Default::default();
                self.reveal=false;
            }
            ui.label(if self.phrase{"Введите фразу хранилища Matrix с сохранением пробелов. Пароль для входа не подходит."}else{"Вставьте ключ восстановления из Element или другого клиента Matrix."});
            let field=signin::input(ui,&mut self.recovery,if self.phrase{"Парольная фраза Matrix"}else{"Ключ Matrix"},9,Some(&mut self.reveal),c);
            let submit=actions(ui,"Восстановить ключи",!self.recovery.is_empty(),c)
                || (field.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter)));
            if submit && !self.recovery.is_empty() && !close {
                self.unlocking=self.session.as_ref().is_some_and(|s|s.request(Command::Recover(std::mem::take(&mut self.recovery))));
                self.notice=if self.unlocking{String::new()}else{"Очередь занята".into()};
                close=true;
            }
            ui.separator();
            if ui.add_enabled_ui(self.verification.is_none()&&self.online,|ui|settings::row(ui,11,"Подтвердить с другого устройства",false,c)).inner{
                self.start_verification();
                close=true;
            }
        });
        if close || modal.should_close() {
            self.recovery_open = false;
            self.reveal = false;
            self.recovery = Default::default();
        }
    }

    pub fn session_status(&mut self, ui: &mut Ui, c: Colors) {
        if self.session.is_none() {
            return;
        }
        let pending = self
            .rooms
            .iter()
            .filter(|r| r.needs_restore(true) || r.hydrating)
            .count();
        let transfer = self.working || self.media.user_transfer() || self.paste.sending();
        if self.unlocking || self.key_busy || (self.backup_ready && pending > 0) || transfer {
            Frame::new()
                .fill(c.selected)
                .corner_radius(12)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(15.).color(c.accent));
                        let text = if transfer {
                            let (n, total) = self.progress;
                            if total > 0 {
                                format!("Передача · {:.0}%", 100. * n as f64 / total as f64)
                            } else {
                                "Передача…".into()
                            }
                        } else if self.unlocking {
                            "Открываем копию…".into()
                        } else if self.key_busy {
                            "Обработка ключей…".into()
                        } else {
                            format!("Восстановление · {pending}")
                        };
                        ui.label(RichText::new(text).size(13.));
                    });
                    if transfer && ui.small_button("Остановить").clicked() {
                        if let Some(session) = &self.session {
                            session.request(Command::Cancel);
                        }
                    }
                })
                .response
                .on_hover_text(if transfer {
                    "Передача данных".to_owned()
                } else if self.key_busy {
                    "Обработка файла ключей".to_owned()
                } else {
                    format!("Восстановление переписки. Осталось чатов — {pending}")
                });
        }
        if !self.backup_ready && !self.unlocking && !self.me.is_empty() {
            if settings::row(ui, 9, "Восстановить", true, c) {
                self.recovery_open = true;
            }
        }
    }

    pub fn notifications(&mut self, ctx: &egui::Context, c: Colors) {
        if self.session.is_none() {
            return;
        }
        let now = ctx.input(|i| i.time);
        if self.feedback.is_some_and(|(_, until)| until <= now) {
            self.feedback = None;
        }
        let text = if let Some((status, until)) = self.feedback {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
            status
        } else if !self.notice.is_empty() && !self.paste.sending() {
            &self.notice
        } else {
            return;
        };
        let close = egui::Area::new("session-notice".into())
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(0., -82.))
            .movable(false)
            .show(ctx, |ui| {
                Frame::window(ui.style())
                    .fill(c.base)
                    .stroke(Stroke::new(1., c.edge))
                    .corner_radius(18)
                    .inner_margin(9)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_max_width(390.);
                            let (r, _) = ui.allocate_exact_size(vec2(22., 28.), Sense::hover());
                            appearance::icon(
                                ui,
                                if text == verification::SUCCESS { 11 } else { 4 },
                                r.center(),
                                18.,
                                c.accent,
                            );
                            ui.scope(|ui| {
                                ui.set_max_width(306.);
                                ui.add(egui::Label::new(text).wrap());
                            });
                            dismiss(ui, c)
                        })
                        .inner
                    })
                    .inner
            })
            .inner;
        if close && self.feedback.take().is_none() {
            self.notice.clear();
        }
    }
}

impl Preview {
    pub fn recovery_offer(&mut self, ctx: &egui::Context, c: Colors) {
        if !self.offer_recovery
            || self.stopping
            || self.session.is_none()
            || self.verification.is_some()
        {
            return;
        }
        let modal = sheet(ctx, "welcome-recovery", c).show(ctx, |ui| {
            ui.set_width(424.);
            header(ui, 11, "Подтвердите устройство", c);
            ui.label("Выберите способ подтверждения, чтобы восстановить доступную историю чатов.");
            ui.add_space(6.);
            if ui
                .add_sized(
                    [ui.available_width(), 42.],
                    Button::new(
                        RichText::new("Использовать другое устройство").color(c.button_text),
                    )
                    .fill(c.button)
                    .corner_radius(12),
                )
                .clicked()
            {
                self.offer_recovery = false;
                self.start_verification();
            }
            for (phrase, label) in [(false, "Ключ восстановления"), (true, "Парольная фраза")]
            {
                if ui
                    .add_sized(
                        [ui.available_width(), 42.],
                        Button::new(label).corner_radius(12),
                    )
                    .clicked()
                {
                    self.phrase = phrase;
                    self.recovery_open = true;
                    self.offer_recovery = false;
                }
            }
            ui.add_space(2.);
            if ui
                .add_sized(
                    [ui.available_width(), 30.],
                    Button::new(RichText::new("Позже").color(c.dim)).frame(false),
                )
                .clicked()
            {
                self.offer_recovery = false;
            }
        });
        if modal.should_close() {
            self.offer_recovery = false;
        }
    }
}
