// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Action, Status, rtc};
use crate::{Command, Id, Preview, appearance::Colors, dialogs, egui};
use egui::{RichText, vec2};

#[derive(Default)]
pub struct Panel {
    menu: Option<Id>,
    ring: Option<(matrix_sdk::ruma::OwnedEventId, tokio::time::Instant)>,
    incoming: Option<(String, bool)>,
    active: Option<Id>,
}

impl Panel {
    pub fn ringing(&self) -> bool {
        self.incoming.is_some()
            || self
                .ring
                .as_ref()
                .is_some_and(|(_, until)| *until > tokio::time::Instant::now())
    }
    pub fn button(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        id: &Id,
        ongoing: bool,
        c: Colors,
    ) {
        let response = ui
            .interact(rect, ui.id().with("call"), egui::Sense::click())
            .on_hover_text(if self.active.is_some() {
                gettext!("Управление звонком")
            } else if ongoing {
                gettext!("Присоединиться к звонку")
            } else {
                gettext!("Позвонить")
            });
        let active = ongoing || self.active.is_some();
        let painter = ui.painter();
        painter.circle_filled(
            rect.center(),
            17.,
            if response.hovered() || active {
                c.selected
            } else {
                c.soft
            },
        );
        let color = if active { c.accent } else { c.ink };
        let path = [
            (-8., -6.),
            (-5., -8.),
            (-2., -3.),
            (-4., -1.),
            (-2., 2.),
            (1., 4.),
            (3., 2.),
            (8., 5.),
            (6., 8.),
            (2., 8.),
            (-3., 5.),
            (-7., 0.),
            (-8., -3.),
        ];
        painter.add(egui::Shape::closed_line(
            path.iter()
                .map(|(x, y)| rect.center() + vec2(*x, *y))
                .collect(),
            egui::Stroke::new(1.6, color),
        ));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, gettext!("Звонок"))
        });
        if response.clicked() {
            self.menu = Some(self.active.as_ref().unwrap_or(id).clone());
        }
    }
}
impl Preview {
    pub fn call_status(&mut self, state: Status) {
        match state {
            Status::RoomCall(id, ongoing) => {
                if let Some(room) = self.by_id(&id) {
                    let ended = room.ongoing && !ongoing;
                    room.ongoing = ongoing;
                    if ended && self.calls.menu.as_ref() == Some(&id) && self.calls.ring.is_some() {
                        self.calls = Panel::default();
                    }
                }
            }
            Status::Ring(id, key, expires) => {
                if self.calls.active.is_none() && self.calls.incoming.is_none() {
                    self.calls = Panel {
                        menu: Some(id),
                        ring: Some((key, expires)),
                        ..Default::default()
                    };
                    crate::desktop::call_alert(self.account.background);
                }
            }
            Status::Incoming(id, key, video) => {
                self.calls.ring = None;
                self.calls.incoming = Some((key, video));
                self.calls.menu = Some(id);
                crate::desktop::call_alert(self.account.background);
            }
            Status::Active(id) => {
                self.calls = Panel {
                    active: Some(id),
                    ..Default::default()
                }
            }
            Status::Done(note) => {
                self.calls = Panel::default();
                self.notice.info(note);
            }
            Status::Failed(note) => {
                self.calls = Panel::default();
                self.notice.error(note);
            }
        }
    }

    pub fn call_window(&mut self, ctx: &egui::Context, c: Colors) {
        if let Some((_, end)) = &self.calls.ring {
            let remain = end.saturating_duration_since(tokio::time::Instant::now());
            if remain.is_zero() {
                self.calls = Panel::default();
                return;
            }
            ctx.request_repaint_after(remain);
        }
        let Some(id) = self.calls.menu.clone() else {
            return;
        };
        let Some(room) = self.rooms.iter().find(|r| r.id.as_ref() == Some(&id)) else {
            self.calls = Panel::default();
            return;
        };
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let mut action = None;
        let active = self.calls.active.is_some();
        let title = if active {
            gettext!("Звонок")
        } else if self.calls.incoming.is_some() || self.calls.ring.is_some() {
            gettext!("Входящий звонок")
        } else if room.ongoing {
            gettext!("Идёт звонок")
        } else {
            gettext!("Позвонить")
        };
        let dialog = dialogs::sheet(ctx, "calls", c).show(ctx, |ui| {
            ui.set_width(362.);
            dialogs::header(ui, 2, title, c);
            ui.add(egui::Label::new(RichText::new(&room.title).strong().size(17.)).truncate());
            ui.spacing_mut().item_spacing.y = 9.;
            if active {
                ui.label(gettext!("Микрофон и камера доступны в окне браузера."));
                if ui.button(RichText::new(gettext!("Завершить звонок")).color(c.warning)).clicked() {
                    action = Some(Action::End);
                }
                return;
            }
            if let Some((key, video)) = &self.calls.incoming {
                let text = if *video { gettext!("Видеозвонок · Element Classic") } else { gettext!("Аудиозвонок · Element Classic") };
                ui.label(text);
                ui.small(gettext!("Ответ откроется в браузере. При прямом соединении собеседник может видеть ваш IP-адрес."));
                if dialogs::primary(ui, gettext!("Ответить голосом"), true, c) {
                    action = Some(Action::Answer(id.clone(), key.clone(), false));
                }
                if *video && ui.button(gettext!("Ответить с видео")).clicked() {
                    action = Some(Action::Answer(id.clone(), key.clone(), true));
                }
                if ui.button(RichText::new(gettext!("Отклонить")).color(c.warning)).clicked() {
                    action = Some(Action::Reject(id.clone(), key.clone()));
                }
                return;
            }
            ui.label(RichText::new("MatrixRTC").color(c.accent).strong());
            let rtc_action=|voice|Action::Rtc(id.clone(),rtc::Options{
                voice, dark:self.appearance.dark,answering:self.calls.ring.is_some(),
            });
            match rtc::endpoint() {
                Ok(url) => {
                    let host = url.origin().ascii_serialization();
                    ui.small(gettext!("Виджет {0} откроется в браузере и получит данные комнаты и участников звонка.", host));
                    let label = if room.direct { gettext!("Видео") } else if room.ongoing { gettext!("Присоединиться") } else { gettext!("Начать звонок") };
                    ui.horizontal(|ui| {
                        if room.direct && dialogs::primary(ui, gettext!("Аудио"), true, c) {
                            action = Some(rtc_action(true));
                        }
                        if dialogs::primary(ui, label, true, c) {
                            action = Some(rtc_action(false));
                        }
                    });
                }
                Err(message) => { ui.colored_label(c.warning, message); }
            }
            if let Some((key, _)) = &self.calls.ring {
                if ui.button(RichText::new(gettext!("Отклонить")).color(c.warning)).clicked(){
                    action = Some(Action::DeclineRtc(id.clone(), key.clone()));
                }
            } else if room.peer.is_some() && !room.ongoing {
                ui.separator();
                ui.label(RichText::new("Element Classic").strong());
                ui.small(gettext!("Прямое соединение WebRTC в браузере. Собеседник может видеть ваш IP-адрес."));
                ui.horizontal(|ui| {
                    if ui.button(gettext!("Аудиозвонок")).clicked() {
                        action = Some(Action::Classic(id.clone(), false));
                    }
                    if ui.button(gettext!("Видеозвонок")).clicked() {
                        action = Some(Action::Classic(id.clone(), true));
                    }
                });
            }
        });
        if dialog.should_close() && action.is_none() {
            if let Some((key, _)) = &self.calls.incoming {
                action = Some(Action::Reject(id, key.clone()));
            } else {
                self.calls.ring = None;
                self.calls.menu = None;
            }
        }
        if let Some(a) = action {
            if session.request(Command::Call(a)) {
                self.calls.ring = None;
                self.calls.menu = None;
            } else {
                self.notice
                    .error(gettext!("Очередь занята. Попробуйте ещё раз."));
            }
        }
    }
}
