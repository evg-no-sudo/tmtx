// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Control, Gallery, Goal, Key};
use crate::{
    appearance::{self, Colors},
    network::{Media, MediaKind},
};
use eframe::egui::{self, *};

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
fn button(ui: &Ui, rect: Rect, label: &str) -> Response {
    let r = ui
        .interact(rect, ui.id().with(label), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(label);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    r
}
fn play(p: &Painter, center: Pos2, r: f32, color: Color32, paused: bool) {
    if paused {
        p.add(Shape::convex_polygon(
            vec![
                center + vec2(-0.3, -0.46) * r,
                center + vec2(0.5, 0.) * r,
                center + vec2(-0.3, 0.46) * r,
            ],
            color,
            Stroke::NONE,
        ));
    } else {
        for x in [-0.19, 0.19] {
            p.rect_filled(
                Rect::from_center_size(center + vec2(x * r, 0.), vec2(0.2 * r, 0.8 * r)),
                1,
                color,
            );
        }
    }
}
fn speaker(p: &Painter, o: Pos2, color: Color32, muted: bool) {
    let pen = Stroke::new(1.7, color);
    p.add(Shape::line(
        [
            (-8., -3.),
            (-5., -3.),
            (-1., -7.),
            (-1., 7.),
            (-5., 3.),
            (-8., 3.),
            (-8., -3.),
        ]
        .map(|(x, y)| o + vec2(x, y))
        .to_vec(),
        pen,
    ));
    if muted {
        for sign in [-1., 1.] {
            p.line_segment([o + vec2(3., 3. * sign), o + vec2(9., -3. * sign)], pen);
        }
    } else {
        for radius in [5., 9.] {
            p.add(Shape::line(
                (0..=10)
                    .map(|i| o + Vec2::angled((i as f32 - 5.) * 0.16) * radius)
                    .collect(),
                pen,
            ));
        }
    }
}

impl Gallery {
    pub(in crate::media) fn playback_controls(
        &self,
        ui: &mut Ui,
        key: &Key,
        media: &Media,
        chosen: &mut Option<(String, Goal)>,
        c: Colors,
    ) {
        let player = self.player.as_ref().filter(|p| &p.key == key);
        let status = player.map(|p| p.status).unwrap_or_default();
        let loading = self
            .request
            .as_ref()
            .is_some_and(|l| &l.key == key && matches!(l.goal, Goal::Play(_)))
            || (player.is_some() && !status.ready);
        let video = media.kind == MediaKind::Video;
        let idle = !status.ready || status.paused || status.ended;
        let hint = if loading {
            gettext!("Загрузка…")
        } else if status.ended {
            gettext!("Повторить")
        } else if idle {
            gettext!("Воспроизвести")
        } else {
            gettext!("Пауза")
        };
        let toggle = |chosen: &mut Option<(String, Goal)>| {
            if let Some(p) = player {
                if status.ready {
                    let _ = p.tx.send(Control::Toggle);
                }
            } else if !loading {
                *chosen = Some((key.1.clone(), Goal::Play(video)));
            }
        };
        let w = ui.available_width();
        if video {
            let rect = ui.allocate_space(vec2(w, w * 9. / 16.)).1;
            let response = ui
                .interact(rect, ui.id().with(("video", key)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.clicked() {
                toggle(chosen);
            }
            let p = ui.painter();
            if let Some(t) = player.and_then(|p| p.texture.as_ref()) {
                egui::Image::new(t).corner_radius(10).paint_at(ui, rect);
            } else if let Some(pic) = self.loaded.get(key) {
                if ui.is_rect_visible(rect) {
                    pic.last_visible.set(ui.ctx().cumulative_frame_nr());
                }
                let size = pic.mini.size_vec2();
                let scale = (rect.width() / size.x).min(rect.height() / size.y);
                p.rect_filled(rect, 10, Color32::BLACK);
                egui::Image::new(&pic.mini)
                    .corner_radius(10)
                    .paint_at(ui, Rect::from_center_size(rect.center(), size * scale));
            } else {
                if ui.is_rect_visible(rect)
                    && media.poster.is_some()
                    && player.is_none()
                    && self.can_load_preview(ui.ctx(), key)
                    && chosen.is_none()
                {
                    *chosen = Some((key.1.clone(), Goal::Poster));
                }
                p.rect_filled(rect, 10, c.wall.lerp_to_gamma(Color32::BLACK, 0.36));
                for (i, r) in [0.26, 0.37, 0.48].into_iter().enumerate() {
                    p.circle_stroke(
                        rect.center(),
                        rect.height() * r,
                        Stroke::new(1., c.accent.gamma_multiply(0.22 - i as f32 * 0.06)),
                    );
                }
            }
            if idle && !loading {
                p.circle_filled(rect.center(), 23., Color32::from_black_alpha(165));
                play(p, rect.center(), 22., Color32::WHITE, true);
            }
        }

        let r = ui.allocate_space(vec2(w, 60.)).1;
        let center = pos2(r.left() + 21., r.center().y);
        let b = button(ui, Rect::from_center_size(center, Vec2::splat(42.)), hint);
        if b.clicked() {
            toggle(chosen);
        }
        let p = ui.painter();
        if loading {
            egui::Spinner::new()
                .color(c.accent)
                .paint_at(ui, Rect::from_center_size(center, Vec2::splat(31.)));
        } else {
            p.circle_filled(center, if b.hovered() { 21. } else { 20. }, c.button);
            play(p, center, 19., c.button_text, idle);
        }
        let save = pos2(r.right() - 13., r.top() + 14.);
        if crate::media::download_button(
            ui,
            Rect::from_center_size(save, Vec2::splat(26.)),
            c,
            false,
        ) {
            *chosen = Some((key.1.clone(), Goal::Save));
        }
        let left = r.left() + 53.;
        let voice = media.kind == MediaKind::Voice;
        let show_sound = player.is_some() && w >= if voice { 184. } else { 148. };
        let mut title_right = save.x - 16.;
        if voice {
            let waiting = self
                .request
                .as_ref()
                .is_some_and(|l| &l.key == key && l.goal == Goal::Transcribe);
            self.transcript
                .icon(ui, key, save - vec2(30., 0.), waiting, chosen, c);
            title_right -= 30.;
        }

        if let Some(player) = player.filter(|_| show_sound) {
            let volume = pos2(title_right - 14., save.y);
            title_right -= 30.;
            let mute = button(
                ui,
                Rect::from_center_size(volume, Vec2::splat(26.)),
                if status.muted {
                    gettext!("Включить звук")
                } else {
                    gettext!("Выключить звук")
                },
            );
            if mute.clicked() {
                let _ = player.tx.send(Control::Mute);
            }
            speaker(
                p,
                volume,
                if mute.hovered() || status.muted {
                    c.accent
                } else {
                    c.dim
                },
                status.muted,
            );
        }
        let title = Rect::from_min_max(pos2(left, r.top() + 2.), pos2(title_right, r.top() + 26.));
        if title.is_positive() {
            let mut job = egui::text::LayoutJob::simple_singleline(
                if media.kind == MediaKind::Voice {
                    media.kind.label().into()
                } else {
                    media.name.clone()
                },
                appearance::semibold(14.),
                c.ink,
            );
            job.wrap.max_width = title.width();
            job.wrap.max_rows = 1;
            let galley = ui.fonts(|f| f.layout_job(job));
            p.galley(
                title.left_center() - vec2(0., galley.size().y * 0.5),
                galley,
                c.ink,
            );
        }
        let duration = if status.duration > 0. {
            status.duration
        } else {
            media.duration.map_or(0., |v| v.as_secs_f64())
        };
        let fraction = if duration > 0. {
            (status.position / duration).clamp(0., 1.) as f32
        } else {
            0.
        };
        let start = pos2(left, r.top() + 33.);
        let end = pos2(r.right() - 4., start.y);
        if end.x <= start.x {
            return;
        }
        let track = Rect::from_two_pos(start, end).expand2(vec2(0., 10.));
        let mut hovered = false;
        let mut scrub = fraction;
        if let Some(player) = player.filter(|_| status.ready && duration > 0.) {
            let s = ui
                .interact(track, ui.id().with(("seek", key)), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::PointingHand);
            hovered = s.hovered() || s.dragged();
            if let Some(pos) = s.interact_pointer_pos().or_else(|| s.hover_pos()) {
                let fraction = f64::from(((pos.x - start.x) / track.width()).clamp(0., 1.));
                if s.dragged() {
                    scrub = fraction as f32;
                }
                if s.clicked() || s.drag_stopped() {
                    let _ = player.tx.send(Control::Seek(fraction));
                }
                s.on_hover_text(clock(fraction * duration));
            }
        }
        let knob = start.lerp(end, scrub);
        if voice && !media.waveform.is_empty() {
            let samples = &media.waveform;
            let bars = ((track.width() / 4.) as usize).clamp(1, samples.len());
            for i in 0..bars {
                let level = samples[i * samples.len() / bars..(i + 1) * samples.len() / bars]
                    .iter()
                    .copied()
                    .fold(0., f32::max);
                let pos = (i as f32 + 0.5) / bars as f32;
                let color = if pos < scrub {
                    c.accent
                } else {
                    c.dim.gamma_multiply(0.7)
                };
                p.rect_filled(
                    Rect::from_center_size(start.lerp(end, pos), vec2(2.5, 2. + 12. * level)),
                    2,
                    color,
                );
            }
        } else {
            p.line_segment([start, end], Stroke::new(3., c.dim.gamma_multiply(0.36)));
            p.line_segment([start, knob], Stroke::new(3., c.accent));
        }
        if player.is_some() {
            p.circle_filled(knob, if hovered { 5. } else { 3.5 }, c.accent);
        }
        let time = if loading {
            gettext!("Загрузка…").to_owned()
        } else if duration > 0. && w > 161. {
            format!("{} / {}", clock(status.position), clock(duration))
        } else if player.is_some() {
            clock(status.position)
        } else {
            media.kind.label().into()
        };
        let caption = track.left_center() + vec2(0., 16.);
        p.with_clip_rect(r).text(
            caption,
            Align2::LEFT_CENTER,
            time,
            FontId::proportional(12.),
            c.dim,
        );
        if let Some(bytes) = media.size.filter(|_| w > 224.) {
            let label = if bytes < 1048576 {
                gettext!("{0} КБ", bytes.div_ceil(1024))
            } else {
                gettext!("{0} МБ", format_args!("{:.1}", bytes as f64 / 1048576.))
            };
            p.text(
                pos2(r.right(), caption.y),
                Align2::RIGHT_CENTER,
                label,
                FontId::proportional(12.),
                c.dim,
            );
        }
    }
}
