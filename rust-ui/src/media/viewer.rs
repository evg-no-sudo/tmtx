// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use egui::{Color32, FontId, Key as K, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};

const DIM: Color32 = Color32::from_rgb(181, 195, 208);
const WHITE: Color32 = Color32::WHITE;

fn tool(ui: &mut Ui, center: Pos2, label: &str, paths: &[&[(i8, i8)]]) -> bool {
    let r = Rect::from_center_size(center, Vec2::splat(38.));
    let b = ui
        .interact(r, ui.id().with(label), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let p = ui.painter();
    p.circle_filled(
        center,
        19.,
        if b.hovered() {
            Color32::from_rgba_unmultiplied(66, 77, 91, 235)
        } else {
            Color32::from_rgba_unmultiplied(28, 36, 45, 215)
        },
    );
    for path in paths {
        p.add(egui::Shape::line(
            path.iter()
                .map(|&(x, y)| center + vec2(x as f32, y as f32))
                .collect(),
            Stroke::new(1.8, WHITE),
        ));
    }
    b.clicked()
}

impl Viewer {
    fn transform(&mut self, area: Rect, anchor: Pos2, zoom: f32, drag: Vec2) -> Rect {
        let native = self.texture.size_vec2();
        let fit = (area.width() / native.x)
            .min(area.height() / native.y)
            .min(1.);
        let scale = zoom.clamp(0.1, 16.);
        let pivot = anchor - area.center();
        self.pan = pivot + (self.pan - pivot) * (scale / self.zoom) + drag;
        self.zoom = scale;
        let size = native * (fit * scale);
        let limit = ((size - area.size()) * 0.5).max(Vec2::ZERO);
        self.pan = self.pan.clamp(-limit, limit);
        Rect::from_center_size(area.center() + self.pan, size)
    }
}

impl Gallery {
    pub(super) fn lightbox(
        &mut self,
        ctx: &egui::Context,
        rooms: &[Room],
        session: Option<&Session>,
        notice: &mut String,
    ) {
        let Some(mut view) = self.viewer.take() else {
            return;
        };
        let messages = rooms
            .iter()
            .find(|r| r.id.as_ref() == Some(&view.key.0))
            .map(Room::visible)
            .unwrap_or_default();
        let mut current = None;
        let mut prev = None;
        let mut next = None;
        let mut total = 0;
        for m in messages
            .iter()
            .filter(|m| m.media.as_ref().is_some_and(|v| v.image))
        {
            total += 1;
            if m.id == view.key.1 {
                current = Some((total, m))
            } else if current.is_none() {
                prev = Some(m)
            } else if next.is_none() {
                next = Some(m)
            }
        }
        let mut close = false;
        let mut save = false;
        let mut navigate = None;
        let modal = egui::Modal::new("picture".into())
            .frame(Frame::NONE)
            .backdrop_color(Color32::from_rgba_unmultiplied(5, 9, 15, 243))
            .show(ctx, |ui| {
                let bounds = ctx.screen_rect();
                ui.set_min_size(bounds.size());
                let center = bounds.center();
                let top = bounds.top() + 32.;
                let bottom = bounds.bottom() - 31.;
                let area = bounds.shrink2(vec2(0., 64.));
                let hit = ui.interact(area, ui.id().with("image"), Sense::click_and_drag());
                let mut scale = view.zoom;
                let mut pivot = area.center();
                if hit.hovered() {
                    if view.zoom > 1. {
                        ctx.set_cursor_icon(if hit.dragged() {
                            egui::CursorIcon::Grabbing
                        } else {
                            egui::CursorIcon::Grab
                        });
                    }
                    let (wheel, pinch, pos) = ui.input(|i| {
                        (
                            i.smooth_scroll_delta.y,
                            i.zoom_delta(),
                            i.pointer.hover_pos(),
                        )
                    });
                    scale *= pinch * (wheel * 0.0035).exp();
                    pivot = pos.unwrap_or(pivot);
                }
                if hit.double_clicked() {
                    scale = if view.zoom > 1.01 { 1. } else { 2. };
                }
                let key = |k| ctx.input(|i| i.key_pressed(k));
                let ctrl = ctx.input(|i| i.modifiers.command);
                let x = bounds.right() - 32.;
                if tool(
                    ui,
                    pos2(x, top),
                    "Закрыть  Esc",
                    &[&[(-7, -7), (7, 7)], &[(7, -7), (-7, 7)]],
                ) {
                    close = true;
                }
                if tool(
                    ui,
                    pos2(x - 46., top),
                    if view.full {
                        "В окно  F11"
                    } else {
                        "На весь экран  F11"
                    },
                    &[
                        &[(-8, -3), (-8, -8), (-3, -8)],
                        &[(8, -3), (8, -8), (3, -8)],
                        &[(-8, 3), (-8, 8), (-3, 8)],
                        &[(8, 3), (8, 8), (3, 8)],
                    ],
                ) || key(K::F11)
                {
                    view.full = !view.full;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(view.full));
                }
                save = tool(
                    ui,
                    pos2(x - 92., top),
                    "Сохранить  Ctrl+S",
                    &[
                        &[(0, -9), (0, 3)],
                        &[(-5, -2), (0, 3), (5, -2)],
                        &[(-8, 3), (-8, 8), (8, 8), (8, 3)],
                    ],
                ) || ctrl && key(K::S);
                if tool(
                    ui,
                    pos2(x - 138., top),
                    "Копировать  Ctrl+C",
                    &[
                        &[(-4, -4), (8, -4), (8, 8), (-4, 8), (-4, -4)],
                        &[(-8, 4), (-8, -8), (4, -8)],
                    ],
                ) || ctrl && key(K::C)
                    || ctx.input(|i| i.events.contains(&egui::Event::Copy))
                {
                    self.copy(&view.pixels, notice);
                }
                let meta = Rect::from_min_max(
                    pos2(bounds.left() + 22., top - 21.),
                    pos2(x - 170., top + 22.),
                );
                let p = ui.painter_at(meta);
                let (sender, stamp) = current
                    .map(|(_, m)| {
                        let (day, time) = date_parts(&m.time);
                        (m.sender.as_str(), format!("{}  {}", date_label(day), time))
                    })
                    .unwrap_or(("Изображение", String::new()));
                p.text(
                    meta.min,
                    egui::Align2::LEFT_TOP,
                    sender,
                    appearance::semibold(15.),
                    WHITE,
                );
                p.text(
                    meta.left_bottom(),
                    egui::Align2::LEFT_BOTTOM,
                    format!("{}   {}", stamp.trim(), view.name),
                    FontId::proportional(12.),
                    DIM,
                );

                if tool(
                    ui,
                    pos2(center.x - 63., bottom),
                    "Уменьшить",
                    &[&[(-7, 0), (7, 0)]],
                ) || key(K::Minus)
                {
                    scale /= 1.25
                }
                if tool(
                    ui,
                    pos2(center.x + 63., bottom),
                    "Увеличить",
                    &[&[(-7, 0), (7, 0)], &[(0, -7), (0, 7)]],
                ) || key(K::Plus)
                    || key(K::Equals)
                {
                    scale *= 1.25
                }
                let reset = Rect::from_center_size(pos2(center.x, bottom), vec2(80., 38.));
                if ui
                    .interact(reset, ui.id().with("fit"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("По размеру  0")
                    .clicked()
                    || key(K::Num0)
                {
                    scale = 1.;
                }
                let image = view.transform(area, pivot, scale, hit.drag_delta());
                ui.painter_at(area).image(
                    view.texture.id(),
                    image,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    WHITE,
                );
                ui.painter().text(
                    reset.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{:.0}%", view.zoom * 100.),
                    FontId::proportional(14.),
                    WHITE,
                );
                if let Some((n, _)) = current {
                    ui.painter().text(
                        pos2(meta.left(), bottom),
                        egui::Align2::LEFT_CENTER,
                        format!("{n} из {total}"),
                        FontId::proportional(14.),
                        DIM,
                    );
                }
                if !self.busy() {
                    if let Some(m) = prev
                        && (tool(
                            ui,
                            pos2(bounds.left() + 32., center.y),
                            "Предыдущее фото",
                            &[&[(3, -8), (-5, 0), (3, 8)]],
                        ) || key(K::ArrowLeft))
                    {
                        navigate = Some(m)
                    }
                    if let Some(m) = next
                        && (tool(
                            ui,
                            pos2(x, center.y),
                            "Следующее фото",
                            &[&[(-3, -8), (5, 0), (-3, 8)]],
                        ) || key(K::ArrowRight))
                    {
                        navigate = Some(m)
                    }
                }
                if hit.clicked()
                    && hit
                        .interact_pointer_pos()
                        .is_some_and(|p| !image.contains(p))
                {
                    close = true;
                }
                if self.busy() {
                    ui.put(
                        Rect::from_center_size(center, Vec2::splat(36.)),
                        egui::Spinner::new().color(WHITE),
                    );
                } else if !notice.is_empty() {
                    let r = Rect::from_min_max(
                        pos2(center.x + 94., bottom - 15.),
                        pos2(x + 10., bottom + 15.),
                    );
                    ui.painter_at(r).text(
                        r.right_center(),
                        egui::Align2::RIGHT_CENTER,
                        notice.as_str(),
                        FontId::proportional(12.),
                        DIM,
                    );
                }
            });
        if close || save || modal.should_close() {
            if view.full {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            // A late download must not reopen a dismissed viewer.
            self.request.take_if(|l| l.goal == Goal::View);
            self.decode = None;
            if save {
                self.save = Some((view.key, save_path(&view.name), view.bytes));
            }
        } else {
            if let (Some(m), Some(s)) = (navigate, session) {
                self.begin(&view.key.0, m, Goal::View, s);
                if self.request.is_none() {
                    *notice = "Не удалось загрузить фото".into();
                }
            }
            self.viewer = Some(view);
        }
    }
}
