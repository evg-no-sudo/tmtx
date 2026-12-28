// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Delivery {
    Waiting,
    Sent,
    Read,
}

impl Delivery {
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => gettext!("Ожидает отправки"),
            Self::Sent => gettext!("Доставлено на сервер"),
            Self::Read => gettext!("Прочитано"),
        }
    }

    pub fn paint(self, ui: &egui::Ui, right: egui::Pos2, color: egui::Color32) {
        let stroke = egui::Stroke::new(1.5, color);
        if self == Self::Waiting {
            let at = right - egui::vec2(8., 0.);
            ui.painter().circle_stroke(at, 6., stroke);
            ui.painter().line(
                vec![at - egui::vec2(0., 3.5), at, at + egui::vec2(2.5, 1.5)],
                stroke,
            );
        } else {
            let at = right - egui::vec2(13., 0.);
            let tick = |p| {
                ui.painter().line(
                    vec![p, p + egui::vec2(3., 3.), p + egui::vec2(11., -4.)],
                    stroke,
                )
            };
            tick(at);
            if self == Self::Read {
                tick(at - egui::vec2(5., 0.));
            }
        }
    }
}

// A receipt may arrive before its target, or point to a reaction which
// never becomes a bubble. Retain the last known point in the timeline.
pub(super) struct ReadPosition {
    event: String,
    previous: Option<String>,
}

impl ReadPosition {
    pub fn events(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.event).chain(&self.previous)
    }
}

impl Room {
    pub fn record_read(&mut self, user: String, event: String) {
        let previous = self.readers.get(&user).and_then(|position| {
            self.messages
                .iter()
                .rev()
                .find(|m| position.events().any(|id| *id == m.id))
                .map(|m| m.id.clone())
        });
        self.readers.insert(user, ReadPosition { event, previous });
    }

    pub fn latest_read(&self, me: &str) -> Option<usize> {
        let marks: BTreeSet<_> = self
            .readers
            .iter()
            .filter(|(who, _)| who.as_str() != me)
            .flat_map(|(_, position)| position.events())
            .collect();
        if marks.is_empty() {
            return None;
        }
        self.visible()
            .iter()
            .rposition(|msg| marks.contains(&msg.id))
    }

    pub fn delivery(&self, index: usize, latest_read: Option<usize>) -> Delivery {
        if index >= self.visible().len() {
            Delivery::Waiting
        } else if latest_read.is_some_and(|last| last >= index) {
            Delivery::Read
        } else {
            Delivery::Sent
        }
    }

    pub fn last_preview(&self) -> Option<&Message> {
        self.outbox.last().or_else(|| self.messages.last())
    }

    pub fn take_outgoing(&mut self, txn: &str) -> Option<Message> {
        let index = self.outbox.iter().position(|m| m.id == txn)?;
        self.failed.remove(txn);
        self.upload_progress.remove(txn);
        Some(self.outbox.remove(index))
    }

    pub fn pending_file(
        &self,
        ui: &mut egui::Ui,
        txn: &str,
        session: &Session,
        notice: &mut dialogs::Notices,
    ) {
        let Some(id) = &self.id else { return };
        if self.failed.contains(txn) {
            return;
        }
        ui.horizontal(|ui| {
            if let Some(percent) = self.upload_progress.get(txn) {
                ui.small(format!("{percent} %"));
            }
            if ui.small_button(gettext!("Отменить")).clicked()
                && !session.request(Command::ResolveSend(id.clone(), txn.to_owned(), true))
            {
                notice.error(gettext!("Очередь занята. Повторите попытку."));
            }
        });
    }

    pub fn send_error(
        &mut self,
        ui: &mut egui::Ui,
        session: &Session,
        c: appearance::Colors,
        notice: &mut dialogs::Notices,
    ) {
        let Some(id) = &self.id else { return };
        let Some(msg) = self.outbox.iter().find(|m| self.failed.contains(&m.id)) else {
            return;
        };
        let txn = msg.id.clone();
        let retry = ui
            .horizontal_wrapped(|ui| {
                let preview = msg
                    .body
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(32)
                    .collect::<String>();
                ui.colored_label(c.warning, gettext!("Не отправлено «{0}»", preview));
                if ui.button(gettext!("Повторить")).clicked() {
                    Some(true)
                } else if ui.button(gettext!("Убрать из очереди")).clicked() {
                    Some(false)
                } else {
                    None
                }
            })
            .inner;
        if let Some(retry) = retry {
            // A local write failure has no SDK handle to retry or cancel.
            if txn.starts_with("local:") {
                if !retry {
                    self.take_outgoing(&txn);
                } else if session.request(Command::Send(id.clone(), Box::new(msg.clone()))) {
                    self.failed.remove(&txn);
                } else {
                    notice.error(gettext!("Очередь занята. Повторите попытку."));
                }
            } else if !session.request(Command::ResolveSend(id.clone(), txn, !retry)) {
                notice.error(gettext!("Очередь занята. Повторите попытку."));
            }
        }
    }
}
