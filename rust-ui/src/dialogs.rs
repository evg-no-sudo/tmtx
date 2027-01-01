// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use appearance::Colors;
use egui::{Button, Color32, Sense, Stroke, Ui, vec2};
use std::time::{Duration, Instant};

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
    b.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, gettext!("Закрыть"))
    });
    b.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(gettext!("Закрыть"))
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
                .add(
                    Button::new(gettext!("Отмена"))
                        .frame(false)
                        .min_size(vec2(80., 36.)),
                )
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
                for (p, name) in [
                    (false, gettext!("Ключ восстановления")),
                    (true, gettext!("Парольная фраза")),
                ] {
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
            header(ui,9,gettext!("Восстановление переписки"),c);
            if !self.me.is_empty() {
                ui.colored_label(c.accent, &self.me);
            }
            ui.add_space(4.);
            let was=self.phrase;
            methods(ui,&mut self.phrase,c);
            if was!=self.phrase{
                self.recovery=Default::default();
                self.reveal=false;
            }
            ui.label(if self.phrase{gettext!("Введите фразу хранилища Matrix с сохранением пробелов. Пароль для входа не подходит.")}else{gettext!("Вставьте ключ восстановления из Element или другого клиента Matrix.")});
            let field=signin::input(ui,&mut self.recovery,if self.phrase{gettext!("Парольная фраза Matrix")}else{gettext!("Ключ Matrix")},9,Some(&mut self.reveal),c);
            let submit=actions(ui,gettext!("Восстановить ключи"),!self.recovery.is_empty(),c)
                || (field.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter)));
            if submit && !self.recovery.is_empty() && !close {
                // Some editors add an invisible BOM or wrap marker when copying a key.
                // A passphrase must reach the SDK verbatim.
                if !self.phrase {
                    self.recovery.retain(|c| !matches!(c, '\u{feff}' | '\u{200b}' | '\u{2060}'));
                }
                self.unlocking=self.session.as_ref().is_some_and(|s|s.request(Command::Recover(std::mem::take(&mut self.recovery))));
                if !self.unlocking {self.notice.error(gettext!("Очередь занята"));}
                close=true;
            }
            ui.separator();
            if ui.add_enabled_ui(self.verification.is_none()&&self.online,|ui|settings::row(ui,11,gettext!("Подтвердить с другого устройства"),false,c)).inner{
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
        if !self.online {
            ui.label(
                egui::RichText::new(gettext!("Нет связи · повторяем подключение…"))
                    .size(13.)
                    .color(c.accent),
            );
            return;
        }
        let pending = self
            .rooms
            .iter()
            // Fetching recent messages for a quiet room is ordinary sync.
            .filter(|r| r.needs_keys() || r.repair || (r.hydrating && r.missing_count() > 0))
            .count();
        let transfer = self.working || self.media.user_transfer();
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
                                gettext!(
                                    "Передача · {0}%",
                                    format_args!("{:.0}", 100. * n as f64 / total as f64)
                                )
                            } else {
                                gettext!("Передача…").into()
                            }
                        } else if self.unlocking {
                            gettext!("Открываем копию…").into()
                        } else if self.key_busy {
                            gettext!("Обработка ключей…").into()
                        } else {
                            gettext!("Восстановление · {0}", pending)
                        };
                        ui.label(RichText::new(text).size(13.));
                    });
                    if transfer && ui.small_button(gettext!("Остановить")).clicked() {
                        if let Some(session) = &self.session {
                            session.request(Command::Cancel);
                        }
                    }
                })
                .response
                .on_hover_text(if transfer {
                    gettext!("Передача данных").to_owned()
                } else if self.key_busy {
                    gettext!("Обработка файла ключей").to_owned()
                } else {
                    gettext!("Восстановление переписки. Осталось чатов — {0}", pending)
                });
        }
        if !self.backup_ready && !self.unlocking && !self.me.is_empty() {
            if settings::row(ui, 9, gettext!("Восстановить"), true, c) {
                self.recovery_open = true;
            }
        }
    }
}

pub const NOTICE_TIME: Duration = Duration::from_secs(3);
const FADE: Duration = Duration::from_millis(240);

#[derive(Default)]
pub struct Notices {
    info: Option<(String, Instant)>,
    errors: std::collections::VecDeque<String>,
}

impl Notices {
    pub fn info(&mut self, text: impl Into<String>) {
        self.info = Some((text.into(), Instant::now() + NOTICE_TIME));
    }

    pub fn error(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.errors.contains(&text) {
            self.errors.push_back(text);
        }
    }

    #[cfg(test)]
    pub fn has_error(&self, part: &str) -> bool {
        self.errors.iter().any(|e| e.contains(part))
    }

    #[cfg(test)]
    pub fn advance_time(&mut self, delta: Duration) {
        if let Some((_, end)) = &mut self.info {
            *end -= delta;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.info.is_none() && self.errors.is_empty()
    }

    fn opacity(&mut self, ctx: &egui::Context, now: Instant) -> f32 {
        let Some((_, end)) = &self.info else {
            return 0.;
        };
        let remaining = end.saturating_duration_since(now);
        if remaining.is_zero() {
            self.info = None;
            0.
        } else if remaining <= FADE {
            ctx.request_repaint();
            remaining.as_secs_f32() / FADE.as_secs_f32()
        } else {
            ctx.request_repaint_after(remaining - FADE);
            1.
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, c: Colors) {
        let opacity = self.opacity(ctx, Instant::now());
        if self.is_empty() {
            return;
        }
        let area = egui::Area::new("session-notice".into())
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(0., -82.))
            .movable(false);
        ctx.move_to_top(area.layer());
        area.show(ctx, |ui| {
            if let Some((text, _)) = &self.info {
                let close = ui
                    .scope(|ui| {
                        ui.multiply_opacity(opacity);
                        notification(ui, text, c, false)
                    })
                    .inner;
                if close {
                    self.info = None;
                }
            }
            if let Some(text) = self.errors.front()
                && ui
                    .push_id("error", |ui| notification(ui, text, c, true))
                    .inner
            {
                self.errors.pop_front();
            }
        });
    }
}

fn notification(ui: &mut Ui, text: &str, c: Colors, error: bool) -> bool {
    Frame::window(ui.style())
        .fill(c.base)
        .stroke(Stroke::new(1., if error { c.warning } else { c.edge }))
        .corner_radius(18)
        .inner_margin(9)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_max_width(390.);
                let (r, _) = ui.allocate_exact_size(vec2(22., 28.), Sense::hover());
                appearance::icon(
                    ui,
                    if text == i18n::gettext(verification::SUCCESS) {
                        11
                    } else {
                        4
                    },
                    r.center(),
                    18.,
                    if error { c.warning } else { c.accent },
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
}

#[test]
fn repeated_notice_gets_three_seconds_and_errors_survive_expiry() {
    let ctx = egui::Context::default();
    let mut notices = Notices::default();
    notices.info(gettext!("Сохранено"));
    notices.info.as_mut().unwrap().1 -= Duration::from_secs(2);
    let first = notices.info.as_ref().unwrap().1;
    notices.error(gettext!("Ошибка"));
    notices.error(gettext!("Ошибка"));
    notices.info(gettext!("Сохранено"));
    let end = notices.info.as_ref().unwrap().1;
    assert_eq!(NOTICE_TIME, Duration::from_secs(3));
    assert_eq!(notices.opacity(&ctx, first), 1.);
    assert_eq!(notices.opacity(&ctx, end - FADE / 2), 0.5);
    assert_eq!(notices.opacity(&ctx, end), 0.);
    assert!(notices.info.is_none());
    assert_eq!(notices.errors, [gettext!("Ошибка")]);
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
            header(ui, 11, gettext!("Подтвердите устройство"), c);
            if !self.me.is_empty() {
                ui.colored_label(c.accent, &self.me);
            }
            ui.label(gettext!(
                "Выберите способ подтверждения, чтобы восстановить доступную историю чатов."
            ));
            ui.add_space(6.);
            if ui
                .add_sized(
                    [ui.available_width(), 42.],
                    Button::new(
                        RichText::new(gettext!("Использовать другое устройство"))
                            .color(c.button_text),
                    )
                    .fill(c.button)
                    .corner_radius(12),
                )
                .clicked()
            {
                self.offer_recovery = false;
                self.start_verification();
            }
            for (phrase, label) in [
                (false, gettext!("Ключ восстановления")),
                (true, gettext!("Парольная фраза")),
            ] {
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
                    Button::new(RichText::new(gettext!("Позже")).color(c.dim)).frame(false),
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
