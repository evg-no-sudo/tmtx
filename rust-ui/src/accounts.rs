// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use egui::{Align2, FontId, Ui, vec2};
use profile::Slot;

#[derive(Default)]
pub(super) struct Account {
    pub slot: Slot,
    pub open: bool,
    pub background: bool,
    pub has_others: bool,
    pub other_unread: u64,
    pub other_attention: bool,
    pub other_drafts: bool,
    pub other_temporary: bool,
    pub unread: u64,
    pub(super) widgets: egui::util::IdTypeMap,
}

// Only the foreground preview renders widgets and sends read receipts. Each
// preview owns its SDK worker, rooms, outbox, calls, media and account secrets.
pub(super) struct Accounts {
    pub active: Preview,
    others: Vec<Preview>,
}

enum Choice {
    Add,
    Switch(usize),
}

impl Accounts {
    pub fn new(mut active: Preview, demo: bool) -> Self {
        let mut others = Vec::new();
        if !demo {
            let mut slots = Slot::all().into_iter();
            if let Some(first) = slots.next() {
                active.account.slot = first;
                active.resume();
            }
            for slot in slots {
                let mut app = Self::empty(slot);
                app.account.background = true;
                app.resume();
                others.push(app);
            }
        }
        active.update_badge();
        let mut host = Self { active, others };
        host.summary();
        host
    }
    fn empty(slot: Slot) -> Preview {
        Preview {
            global: true,
            account: Account {
                slot,
                ..Default::default()
            },
            ..Default::default()
        }
    }
    fn all_mut(&mut self) -> impl Iterator<Item = &mut Preview> {
        std::iter::once(&mut self.active).chain(self.others.iter_mut())
    }
    pub fn stop(&mut self) -> bool {
        let mut done = true;
        for app in self.all_mut() {
            app.voice = None;
            if let Some(session) = &mut app.session {
                session.stop();
                if session.finished() {
                    app.session = None;
                } else {
                    done = false;
                }
            }
        }
        done
    }
    pub fn hide(&mut self) {
        for app in self.all_mut() {
            app.read_candidate = None;
            app.release_graphics();
            app.account.widgets.clear();
            app.account.open = false;
            app.settings = false;
            app.login_reveal = false;
            app.reveal = false;
            app.confirm_logout = false;
            app.recovery_open = false;
            app.key_dialog = None;
            app.recovery = Default::default();
        }
    }

    fn summary(&mut self) {
        let account = &mut self.active.account;
        account.has_others = !self.others.is_empty();
        account.other_unread = self
            .others
            .iter()
            .fold(0u64, |sum, p| sum.saturating_add(p.account.unread));
        account.other_attention = self.others.iter().any(Preview::needs_attention);
    }
    fn update_tray(&self) {
        let account = &self.active.account;
        desktop::unread(account.unread.saturating_add(account.other_unread));
    }
    pub fn hidden_events(&mut self) -> bool {
        let mut show = false;
        for app in self.all_mut() {
            show |= app.background_events();
        }
        self.summary();
        self.update_tray();
        show
    }
    pub fn show(&mut self, ctx: &egui::Context) {
        for app in &mut self.others {
            app.background_events();
        }
        if self.active.updater.prompt_pending() {
            self.active.account.other_drafts = self
                .others
                .iter()
                .any(|a| a.rooms.iter().any(|r| !r.draft.is_empty()));
            self.active.account.other_temporary = self
                .others
                .iter()
                .any(|a| a.temporary && a.session.is_some());
        }
        let logging_out = self.active.stopping;
        self.summary();
        self.active.show(ctx);
        self.update_tray();
        if logging_out
            && self.active.session.is_none()
            && !self.others.is_empty()
            && !self.active.account.slot.saved()
        {
            self.switch(ctx, 0);
            return;
        }
        if self.active.account.open {
            self.menu(ctx);
        }
    }

    fn switch(&mut self, ctx: &egui::Context, index: usize) {
        let current = &mut self.active;
        current.settings = false;
        current.account.open = false;
        current.read_candidate = None;
        current.media.stop_playback();
        current.password = Default::default();
        current.login_reveal = false;
        current.account.background = true;
        let next = &mut self.others[index];
        // Room IDs and widget IDs can coincide across two independent logins.
        ctx.memory_mut(|m| {
            m.stop_text_input();
            current.account.widgets = std::mem::take(&mut m.data);
            m.data = std::mem::take(&mut next.account.widgets);
        });
        // These preferences and the installer belong to the desktop window.
        next.config = current.config.take();
        next.appearance = current.appearance;
        next.updater = std::mem::take(&mut current.updater);
        next.geometry = current.geometry;
        next.account.background = false;
        std::mem::swap(current, next);
        if next.session.is_none()
            && next.rooms.is_empty()
            && !next.resume_pending
            && !next.account.slot.saved()
        {
            self.others.remove(index);
        }
        if !self.active.temporary && !self.active.me.is_empty() {
            self.active.account.slot.remember();
        }
        self.summary();
        ctx.request_repaint();
    }

    fn add(&mut self, ctx: &egui::Context) {
        let Some(slot) = Slot::fresh() else {
            self.active
                .notice
                .error(gettext!("Не удалось создать профиль."));
            return;
        };
        let index = self.others.len();
        self.others.push(Self::empty(slot));
        self.switch(ctx, index);
    }

    fn menu(&mut self, ctx: &egui::Context) {
        let c = self.active.appearance.colors();
        let mut choice = None;
        let modal = dialogs::sheet(ctx, "accounts", c).show(ctx, |ui| {
            ui.set_width(376.);
            dialogs::header(ui, 2, gettext!("Учётные записи"), c);
            egui::ScrollArea::vertical()
                .max_height((ctx.screen_rect().height() - 225.).clamp(128., 330.))
                .show(ui, |ui| {
                    if self.active.account_row(ui, c, true) {
                        ui.close();
                    }
                    for (i, p) in self.others.iter_mut().enumerate() {
                        if p.account_row(ui, c, false) {
                            choice = Some(Choice::Switch(i));
                        }
                    }
                });
            if self.active.session.is_some() && !self.active.me.is_empty() {
                ui.separator();
                if settings::row(ui, 2, gettext!("Добавить учётную запись"), false, c)
                {
                    choice = Some(Choice::Add);
                }
            }
        });
        if modal.should_close() {
            self.active.account.open = false;
        }
        match choice {
            Some(Choice::Switch(i)) => self.switch(ctx, i),
            Some(Choice::Add) => self.add(ctx),
            None => {}
        }
    }
}

fn badge(attention: bool, unread: u64) -> String {
    match (attention, unread) {
        (true, _) => "!".into(),
        (_, 0) => String::new(),
        (_, 100..) => "99+".into(),
        _ => unread.to_string(),
    }
}

impl Preview {
    fn needs_attention(&self) -> bool {
        self.verification.is_some()
            || self.calls.ringing()
            || (self.session.is_none() && !self.status.is_empty())
    }
    pub(super) fn update_badge(&mut self) {
        self.account.unread = self
            .rooms
            .iter()
            .fold(0u64, |n, r| n.saturating_add(r.unread));
    }
    fn background_events(&mut self) -> bool {
        let mut show = false;
        let mut budget = EventBudget::new();
        while let Some(u) = self.session.as_ref().and_then(|s| s.events.try_recv().ok()) {
            show |= matches!(u, Update::End(_) | Update::Verification(_));
            self.apply(u);
            if budget.exhausted() {
                desktop::wake();
                break;
            }
        }
        self.request_visible_history();
        show || self.calls.ringing()
    }

    fn account_avatar(&mut self, ui: &Ui, at: egui::Pos2) {
        let uri = self
            .rooms
            .iter()
            .find_map(|r| r.members.get(&self.me)?.photo.as_ref());
        if self.me.is_empty() {
            appearance::icon(ui, 2, at, 24., self.appearance.colors().dim);
        } else if !self.avatars.paint(
            ui,
            at,
            crate::avatars::Source::user(&self.me, uri),
            self.session.as_ref(),
        ) {
            appearance::avatar(ui, at, &self.me, false);
        }
    }

    pub(super) fn account_button(
        &mut self,
        ui: &mut Ui,
        width: f32,
        height: f32,
        c: appearance::Colors,
    ) {
        let title = gettext!("Учётные записи");
        let (r, b) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
        b.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, self.voice.is_none(), title)
        });
        if b.hovered() || b.has_focus() {
            ui.painter()
                .rect_filled(r.shrink2(vec2(5., 1.)), 14, c.edge);
        }
        let at = r.center() - vec2(0., if self.appearance.compact { 0. } else { 8. });
        self.account_avatar(ui, at);
        if !self.appearance.compact {
            ui.painter().text(
                r.center() + vec2(0., 20.),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(10.5),
                c.dim,
            );
        }
        let label = badge(self.account.other_attention, self.account.other_unread);
        if !label.is_empty() {
            let pill = egui::Rect::from_center_size(
                at + vec2(11., -11.),
                vec2(if label.len() > 1 { 30. } else { 19. }, 19.),
            );
            ui.painter().rect_filled(pill.expand(1.5), 11, c.soft);
            ui.painter().rect_filled(pill, 10, c.button);
            ui.painter().text(
                pill.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.),
                c.button_text,
            );
        }
        let b = b.on_hover_text(format!("{title} · {}", self.me));
        if self.voice.is_none() && b.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.account.open = true;
        }
    }

    fn account_row(&mut self, ui: &mut Ui, c: appearance::Colors, active: bool) -> bool {
        let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), egui::Sense::click());
        if active || b.hovered() || b.has_focus() {
            ui.painter()
                .rect_filled(r, 13, if active { c.selected } else { c.soft });
        }
        self.account_avatar(ui, r.left_center() + vec2(29., 0.));
        let mxid = &self.me;
        let name = self
            .rooms
            .iter()
            .find_map(|r| {
                r.members
                    .get(mxid)
                    .map(|p| p.name.as_str())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| {
                if !mxid.is_empty() {
                    mxid.trim_start_matches('@')
                        .split(':')
                        .next()
                        .unwrap_or(mxid)
                } else if self.session.is_some() {
                    gettext!("Подключение…")
                } else {
                    gettext!("Вход в TMTX")
                }
            });
        let detail = if mxid.is_empty() {
            if self.status.is_empty() {
                self.server.as_str()
            } else {
                self.status.as_str()
            }
        } else {
            mxid.as_str()
        };
        b.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, detail)
        });
        let label = badge(self.needs_attention(), self.account.unread);
        let width = if label.is_empty() { 12. } else { 58. };
        let text = ui.painter().with_clip_rect(
            r.shrink2(vec2(0., 2.))
                .intersect(ui.clip_rect())
                .shrink2(vec2(width, 0.)),
        );
        text.text(
            r.left_center() + vec2(58., -10.),
            Align2::LEFT_CENTER,
            name,
            appearance::semibold(15.),
            if active { c.accent } else { c.ink },
        );
        text.text(
            r.left_center() + vec2(58., 11.),
            Align2::LEFT_CENTER,
            detail,
            FontId::proportional(12.),
            c.dim,
        );
        if !label.is_empty() {
            let pill =
                egui::Rect::from_center_size(r.right_center() - vec2(29., 0.), vec2(40., 22.));
            ui.painter().rect_filled(pill, 11, c.button);
            ui.painter().text(
                pill.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.),
                c.button_text,
            );
        }
        b.on_hover_text(detail)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn signed_in(mxid: &str) -> Preview {
        let mut p = Preview::demo();
        p.me = mxid.into();
        p.temporary = true;
        p.account.slot = Slot::fresh().unwrap();
        p.session = Some(Session::fixture().0);
        p.current = Some(0);
        p.rooms.truncate(1);
        p.synced = true;
        p.online = true;
        p
    }
    #[test]
    fn switch_keeps_drafts_widget_state_and_updates_on_the_correct_server() {
        let ctx = egui::Context::default();
        let mut a = signed_in("@alex:work.test");
        let mut b = signed_in("@alex:home.test");
        let id = a.rooms[0].id.clone().unwrap();
        assert_eq!(b.rooms[0].id.as_ref(), Some(&id));
        a.rooms[0].draft = "work draft".into();
        a.read_candidate = Some((id.clone(), "$event".into(), 0.));
        b.rooms[0].draft = "personal draft".into();
        b.account.background = true;
        let (send, events) = std::sync::mpsc::channel();
        a.session.as_mut().unwrap().events = events;
        let mut host = Accounts {
            active: a,
            others: vec![b],
        };
        let key = egui::Id::new("same composer");
        ctx.data_mut(|d| d.insert_temp(key, 17_u32));
        host.switch(&ctx, 0);
        assert!(host.others[0].read_candidate.is_none());
        assert_eq!(host.active.rooms[0].draft, "personal draft");
        assert!(ctx.data(|d| d.get_temp::<u32>(key)).is_none());
        send.send(Update::Flags(id, true, 4)).unwrap();
        host.hidden_events();
        assert_eq!(host.active.account.other_unread, 4);
        assert_eq!(host.active.rooms[0].unread, 0);
        host.switch(&ctx, 0);
        assert_eq!(ctx.data(|d| d.get_temp::<u32>(key)), Some(17));
        assert_eq!(host.active.rooms[0].draft, "work draft");
        assert_eq!(host.active.rooms[0].unread, 4);
        assert_eq!(host.active.me, "@alex:work.test");
        assert!(host.stop());
        assert!(host.all_mut().all(|p| p.session.is_none()));
    }
    #[test]
    fn cancelling_an_extra_login_does_not_replace_the_original_session() {
        let ctx = egui::Context::default();
        let a = signed_in("@alex:work.test");
        let first = a.account.slot;
        let mut host = Accounts {
            active: a,
            others: vec![],
        };
        host.add(&ctx);
        let new = host.active.account.slot;
        assert_ne!(first, new);
        assert!(host.active.me.is_empty() && host.active.rooms.is_empty());
        host.active.apply(Update::End("failed"));
        assert_eq!(host.active.account.slot, new);
        host.switch(&ctx, 0);
        assert_eq!(host.active.account.slot, first);
        assert!(host.active.session.is_some() && host.others.is_empty());
    }
}
