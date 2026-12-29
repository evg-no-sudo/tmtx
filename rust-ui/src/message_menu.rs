// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use actions::Prompt;
use egui::{Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, vec2};

const CELL: f32 = 34.;
const WIDTH: f32 = CELL * 8.;
pub enum Choice {
    Reply,
    Select,
    CopyImage,
    Prompt(Prompt),
    React(&'static str),
    Read,
}

pub struct Menu<'a> {
    pub room: &'a Room,
    pub msg: &'a Message,
    pub index: usize,
    pub me: &'a str,
    pub live: bool,
    pub colors: appearance::Colors,
    pub usage: &'a profile::ReactionUsage,
    pub reactions: &'a BTreeMap<&'a str, BTreeSet<&'a str>>,
}

#[derive(Clone, Copy, Default)]
struct State {
    expanded: bool,
    details: Option<usize>,
}

impl Menu<'_> {
    pub fn show(&self, ui: &Ui, bubble: &Response, time: &Response) -> Option<Choice> {
        let id = ui.id().with((&self.room.id, &self.msg.id));
        let right =
            ui.rect_contains_pointer(bubble.rect) && ui.input(|i| i.pointer.secondary_clicked());
        let mut choice = None;
        for (popup, key, opening) in [
            (
                egui::Popup::context_menu(bubble).open_memory(right.then_some(true.into())),
                id.with("right"),
                right,
            ),
            (egui::Popup::menu(time), id.with("details"), time.clicked()),
        ] {
            popup
                .id(key)
                .width(WIDTH + 16.)
                .frame(menu_frame(ui, self.colors))
                .layout(Layout::top_down(Align::Min))
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_width(WIDTH);
                    ui.spacing_mut().item_spacing.y = 0.;
                    let mut state = if opening {
                        State::default()
                    } else {
                        ui.data(|d| d.get_temp::<State>(key)).unwrap_or_default()
                    };
                    if let Some(page) = state.details {
                        state.details = self.details(ui, page);
                    } else {
                        choice = self.actions(ui, &mut state);
                    }
                    ui.data_mut(|d| d.insert_temp(key, state));
                    if choice.is_some() {
                        ui.close();
                    }
                });
        }
        choice
    }

    fn actions(&self, ui: &mut Ui, state: &mut State) -> Option<Choice> {
        let c = self.colors;
        let m = self.msg;
        let room = self.room;
        let order = self.usage.order();
        let mut pick = None;
        for row in 0..if state.expanded { 2 } else { 1 } {
            let (strip, _) = ui.allocate_exact_size(vec2(WIDTH, 38.), Sense::hover());
            for col in 0..8 {
                let at = strip.left_center() + vec2((col as f32 + 0.5) * CELL, 0.);
                let more = !state.expanded && col == 7;
                let i = order[row * 8 + col];
                let (key, label) = REACTIONS[i];
                let label = crate::i18n::gettext(label);
                let own = self
                    .reactions
                    .get(key)
                    .is_some_and(|users| users.contains(self.me));
                let enabled = more || !room.reacting;
                let rect = Rect::from_center_size(at, vec2(33., 33.));
                let r = ui.interact(
                    rect,
                    ui.id().with(("emoji", row, col)),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let hover = r.hovered() || r.has_focus();
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        enabled,
                        if more {
                            gettext!("Все реакции")
                        } else {
                            label
                        },
                    )
                });
                if more {
                    ui.painter()
                        .circle_filled(at, 14., if hover { c.selected } else { c.soft });
                    draw(ui, at, Glyph::More, c.dim);
                    if r.clicked() {
                        state.expanded = true;
                    }
                    r.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(gettext!("Все реакции"));
                } else {
                    if hover || own {
                        ui.painter()
                            .circle_filled(at, 16., if own { c.selected } else { c.soft });
                    }
                    let size = if hover && enabled { 26. } else { 23. };
                    actions::reaction_icon(ui.ctx(), i)
                        .paint_at(ui, Rect::from_center_size(at, vec2(size, size)));
                    if own {
                        ui.painter().circle_filled(at + vec2(0., 14.), 2., c.accent);
                    }
                    if enabled && r.clicked() {
                        pick = Some(Choice::React(key));
                    }
                    r.on_hover_cursor(if enabled {
                        egui::CursorIcon::PointingHand
                    } else {
                        egui::CursorIcon::Wait
                    })
                    .on_hover_text(if own {
                        gettext!("Снять реакцию")
                    } else {
                        gettext!("Реакции передаются без шифрования")
                    });
                }
            }
        }
        divider(ui, c.edge);
        let row = |ui: &mut Ui, icon, text| item(ui, icon, text, c);
        if row(ui, Glyph::Reply, gettext!("Ответить")) {
            pick = Some(Choice::Reply);
        }
        if row(ui, Glyph::Copy, gettext!("Копировать текст")) {
            ui.ctx().copy_text(room.body(m).into());
            ui.close();
        }
        let single = || BTreeSet::from([m.id.clone()]);
        if self.live {
            if m.media
                .as_ref()
                .is_some_and(|m| m.kind == crate::network::MediaKind::Image)
                && row(ui, Glyph::Image, gettext!("Копировать изображение"))
            {
                pick = Some(Choice::CopyImage);
            }
            if m.sender == self.me
                && m.media.is_none()
                && row(ui, Glyph::Edit, gettext!("Изменить"))
            {
                pick = Some(Choice::Prompt(Prompt::Edit(
                    m.id.clone(),
                    room.formatted(m).editable(),
                )));
            }
            if row(ui, Glyph::Forward, gettext!("Переслать")) {
                pick = Some(Choice::Prompt(Prompt::Forward(single(), None, true)));
            }
            if room.rights.pin {
                let pinned = room.pins.contains(&m.id);
                if row(
                    ui,
                    Glyph::Pin,
                    if pinned {
                        gettext!("Открепить")
                    } else {
                        gettext!("Закрепить")
                    },
                ) {
                    pick = Some(Choice::Prompt(Prompt::Pin(m.id.clone(), !pinned)));
                }
            }
            if row(ui, Glyph::Select, gettext!("Выбрать")) {
                pick = Some(Choice::Select);
            }
            if room.archive.is_none()
                && room.id.is_some()
                && m.sender != self.me
                && self.index + 1 == room.messages.len()
                && row(ui, Glyph::Read, gettext!("Публично отметить прочитанным"))
            {
                pick = Some(Choice::Read);
            }
        }
        divider(ui, c.edge);
        if row(ui, Glyph::Info, gettext!("Прочтения и реакции")) {
            state.details = Some(0);
        }
        if self.live && room.can_delete(m, self.me) && row(ui, Glyph::Delete, gettext!("Удалить"))
        {
            pick = Some(Choice::Prompt(Prompt::Delete(single())));
        }
        pick
    }

    fn details(&self, ui: &mut Ui, mut page: usize) -> Option<usize> {
        let c = self.colors;
        if item(ui, Glyph::Back, gettext!("Назад"), c) {
            return None;
        }
        divider(ui, c.edge);
        let readers = self.room.read_by(self.index);
        let n = self.reactions.values().map(|u| u.len()).sum::<usize>();
        const PAGE: usize = 8;
        let pages = (readers.len() + n).div_ceil(PAGE).max(1);
        page = page.min(pages - 1);
        ui.add_space(5.);
        ui.label(
            RichText::new(gettext!(
                "Прочитали ({0})   ·   Реакции ({1})",
                readers.len(),
                n
            ))
            .font(appearance::semibold(14.)),
        );
        ui.add_space(5.);
        if readers.is_empty() && n == 0 {
            ui.label(gettext!("Нет публичных отметок и реакций"));
        }
        let people = readers.into_iter().map(|who| (None, who)).chain(
            self.reactions
                .iter()
                .flat_map(|(&k, users)| users.iter().map(move |&u| (Some(k), u))),
        );
        for (key, who) in people.skip(page * PAGE).take(PAGE) {
            ui.horizontal(|ui| {
                if let Some(key) = key {
                    emoji::reaction_detail(ui, key, c.ink);
                } else {
                    let (r, _) = ui.allocate_exact_size(vec2(26., 32.), Sense::hover());
                    draw(ui, r.center(), Glyph::Read, c.accent);
                }
                ui.add(egui::Label::new(self.room.display(who)).truncate())
                    .on_hover_text(who);
            });
        }
        if pages > 1 {
            divider(ui, c.edge);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(page > 0, egui::Button::new(gettext!("Раньше")))
                    .clicked()
                {
                    page -= 1;
                }
                ui.label(format!("{} / {pages}", page + 1));
                if ui
                    .add_enabled(page + 1 < pages, egui::Button::new(gettext!("Дальше")))
                    .clicked()
                {
                    page += 1;
                }
            });
        }
        Some(page)
    }
}

fn menu_frame(ui: &Ui, c: appearance::Colors) -> Frame {
    Frame::popup(ui.style())
        .fill(c.base)
        .corner_radius(16)
        .inner_margin(7)
        .stroke(Stroke::new(1., c.edge))
}

pub fn attachments(
    ui: &mut Ui,
    rect: Rect,
    draft: egui::Id,
    enabled: bool,
    c: appearance::Colors,
) -> Option<paste::Source> {
    use paste::Source;
    let id = draft.with("attachments");
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    let button = ui.interact(
        rect,
        draft.with("paperclip"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let label = gettext!("Прикрепить");
    button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let ink = if enabled && (open || button.hovered() || button.has_focus()) {
        c.accent
    } else {
        c.dim
    };
    // Trace the three bends as a single tilted wire, independent of icon fonts.
    let at = rect.center();
    let mut wire = vec![at + vec2(9., -0.5)];
    use std::f32::consts::{FRAC_PI_4, PI};
    for (x, y, radius, start) in [
        (-3., 3., 6., FRAC_PI_4),
        (3., -3., 4., PI + FRAC_PI_4),
        (-3., 3., 2., FRAC_PI_4),
    ] {
        for step in 0..=14 {
            let angle = start + PI * step as f32 / 14.;
            wire.push(at + vec2(x, y) + egui::Vec2::angled(angle) * radius);
        }
    }
    wire.push(at + vec2(2.5, -5.3));
    ui.painter().line(wire, Stroke::new(1.75, ink));
    if !enabled {
        return None;
    }
    let mut button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
    if !open && !button.clicked() {
        button = button.on_hover_text(label);
    }
    let mut selected = None;
    egui::Popup::menu(&button)
        .id(id)
        .align(egui::RectAlign::TOP_START)
        .gap(12.)
        .width(WIDTH + 16.)
        .frame(menu_frame(ui, c))
        .layout(Layout::top_down(Align::Min))
        .show(|ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing.y = 0.;
            if item(ui, Glyph::Image, gettext!("Фото или видео"), c) {
                selected = Some(Source::Media);
            }
            if item(ui, Glyph::Document, gettext!("Файл"), c) {
                selected = Some(Source::File);
            }
            divider(ui, c.edge);
            if item(
                ui,
                Glyph::Clipboard,
                gettext!("Вставить из буфера обмена"),
                c,
            ) {
                selected = Some(Source::Clipboard(None));
            }
            if selected.is_some() {
                ui.close();
            }
        });
    selected
}

fn divider(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 9.), Sense::hover());
    ui.painter()
        .hline(r.shrink(5.).x_range(), r.center().y, Stroke::new(1., color));
}

#[derive(Clone, Copy, PartialEq)]
enum Glyph {
    Reply,
    Copy,
    Edit,
    Forward,
    Select,
    Delete,
    Pin,
    Image,
    Document,
    Clipboard,
    Info,
    Read,
    More,
    Back,
    Next,
}

fn item(ui: &mut Ui, icon: Glyph, label: &str, c: appearance::Colors) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(WIDTH, 34.), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label));
    let danger = icon == Glyph::Delete;
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(
            rect,
            8.,
            if danger {
                c.warning.gamma_multiply(0.13)
            } else {
                c.selected
            },
        );
    }
    draw(
        ui,
        rect.left_center() + vec2(20., 0.),
        icon,
        if danger { c.warning } else { c.dim },
    );
    ui.painter().text(
        rect.left_center() + vec2(41., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(if label.chars().count() > 26 { 13. } else { 14. }),
        if danger { c.warning } else { c.ink },
    );
    if icon == Glyph::Info {
        draw(ui, rect.right_center() - vec2(16., 0.), Glyph::Next, c.dim);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn draw(ui: &Ui, center: Pos2, icon: Glyph, color: Color32) {
    let p = ui.painter();
    let stroke = Stroke::new(1.55, color);
    let at = |x, y| center + vec2(x, y);
    let line = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            pts.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let frame = |x, y, w, h| {
        p.rect_stroke(
            Rect::from_min_size(at(x, y), vec2(w, h)),
            2.,
            stroke,
            egui::StrokeKind::Middle,
        );
    };
    match icon {
        Glyph::More => line(&[(-5., -2.), (0., 3.), (5., -2.)]),
        Glyph::Back => line(&[(2., -5.), (-3., 0.), (2., 5.)]),
        Glyph::Next => line(&[(-2., -5.), (3., 0.), (-2., 5.)]),
        Glyph::Copy => {
            frame(-3., -4., 10., 12.);
            line(&[(-6., 4.), (-7., 3.), (-7., -7.), (3., -7.)]);
        }
        Glyph::Reply | Glyph::Forward => {
            let d = if icon == Glyph::Reply { 1. } else { -1. };
            line(&[
                (-8. * d, -1.),
                (-1. * d, -7.),
                (-1. * d, -3.),
                (3. * d, -2.),
                (6. * d, 1.),
                (8. * d, 7.),
                (4. * d, 4.),
                (-1. * d, 3.),
                (-1. * d, 6.),
                (-8. * d, -1.),
            ]);
        }
        Glyph::Image => {
            frame(-8., -7., 16., 14.);
            line(&[(-7., 5.), (-2., 0.), (1., 3.), (4., 0.), (8., 4.)]);
            p.circle_filled(at(3., -3.), 1.4, color);
        }
        Glyph::Document => {
            line(&[
                (-6., -8.),
                (1., -8.),
                (6., -3.),
                (6., 8.),
                (-6., 8.),
                (-6., -8.),
            ]);
            line(&[(1., -8.), (1., -3.), (6., -3.)]);
            line(&[(-3., 1.), (3., 1.)]);
            line(&[(-3., 4.), (1., 4.)]);
        }
        Glyph::Clipboard => {
            line(&[
                (-3., -6.),
                (-7., -6.),
                (-7., 8.),
                (7., 8.),
                (7., -6.),
                (3., -6.),
            ]);
            frame(-3., -8., 6., 4.);
            line(&[(-3., 0.), (3., 0.)]);
            line(&[(-3., 4.), (2., 4.)]);
        }
        Glyph::Edit => {
            line(&[
                (-7., 7.),
                (-6., 3.),
                (4., -7.),
                (7., -4.),
                (-3., 6.),
                (-7., 7.),
            ]);
            line(&[(2., -5.), (5., -2.)]);
        }
        Glyph::Pin => {
            line(&[
                (-7., -1.),
                (-3., -2.),
                (2., -7.),
                (7., -2.),
                (2., 3.),
                (1., 7.),
                (-7., -1.),
            ]);
            line(&[(-3., 3.), (-8., 8.)]);
        }
        Glyph::Select => {
            p.circle_stroke(center, 8., stroke);
            line(&[(-4., 0.), (-1., 3.), (4., -3.)]);
        }
        Glyph::Delete => {
            line(&[(-6., -3.), (-5., 7.), (5., 7.), (6., -3.)]);
            line(&[(-8., -5.), (8., -5.)]);
            line(&[(-3., -5.), (-2., -8.), (2., -8.), (3., -5.)]);
            line(&[(-2., -1.), (-2., 4.)]);
            line(&[(2., -1.), (2., 4.)]);
        }
        Glyph::Read => {
            line(&[(-9., 0.), (-5., 4.), (2., -4.)]);
            line(&[(-2., 1.), (1., 4.), (9., -4.)]);
        }
        Glyph::Info => {
            p.circle_stroke(center, 8., stroke);
            p.circle_filled(at(0., -3.), 1.1, color);
            line(&[(0., 0.), (0., 5.)]);
        }
    }
}
