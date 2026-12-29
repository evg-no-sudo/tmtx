// SPDX-License-Identifier: GPL-3.0-or-later
pub(crate) mod audio;
use crate::{
    Preview,
    appearance::Colors,
    network::{Id, Upload},
};
use eframe::egui::*;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

struct Meter {
    seconds: f32,
    levels: [f32; 48],
}
struct Shared {
    stop: AtomicBool,
    cancel: AtomicBool,
    meter: Mutex<Meter>,
}

pub(super) struct Draft {
    room: Id,
    held: Option<(Pos2, Instant)>,
    shared: Arc<Shared>,
    worker: Option<std::thread::JoinHandle<Result<Upload, &'static str>>>,
    clip: Option<Upload>,
    send: bool,
}
impl Drop for Draft {
    fn drop(&mut self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}
enum Action {
    None,
    Discard,
    Send,
    Listen,
}
fn control(ui: &Ui, at: Pos2, label: &str) -> Response {
    let r = ui.interact(
        Rect::from_center_size(at, Vec2::splat(35.)),
        ui.id().with(label),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    r.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(label)
}

impl Draft {
    pub fn microphone(ui: &mut Ui, r: Rect, room: &Id, c: Colors) -> Option<Self> {
        let b = ui.interact(r, ui.id().with(("record", room)), Sense::click_and_drag());
        let at = r.center();
        let p = ui.painter();
        super::composer_action(ui, r, &b, c);
        let pen = Stroke::new(1.7, c.button_text);
        p.rect_stroke(
            Rect::from_center_size(at - vec2(0., 3.), vec2(7., 11.)),
            4,
            pen,
            StrokeKind::Middle,
        );
        p.line(
            [
                (-7., -2.),
                (-6.5, 1.5),
                (-4., 4.),
                (0., 5.),
                (4., 4.),
                (6.5, 1.5),
                (7., -2.),
            ]
            .map(|(x, y)| at + vec2(x, y))
            .to_vec(),
            pen,
        );
        p.line_segment([at + vec2(0., 5.), at + vec2(0., 9.)], pen);
        let label = gettext!("Записать голосовое сообщение");
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
        let pressed = b.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
        let clicked = b.clicked();
        b.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(gettext!(
                "Нажмите для записи или удерживайте и отпустите для отправки"
            ));
        if !pressed && !clicked {
            return None;
        }
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            meter: Mutex::new(Meter {
                seconds: 0.,
                levels: [0.; 48],
            }),
        });
        let s = shared.clone();
        let worker = std::thread::spawn(move || audio::record(&s));
        ui.ctx().request_repaint();
        Some(Self {
            room: room.clone(),
            held: pressed.then(|| (at, Instant::now())),
            shared,
            worker: Some(worker),
            clip: None,
            send: false,
        })
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        c: Colors,
        playing: Option<f32>,
    ) -> Result<Action, &'static str> {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            return Ok(Action::Discard);
        }
        if self.worker.as_ref().is_some_and(|job| job.is_finished()) {
            self.clip = Some(
                self.worker
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or(Err(gettext!("Не удалось подготовить голосовое сообщение.")))?,
            );
            self.held = None;
        }
        let stopped = self.shared.stop.load(Ordering::Relaxed);
        if stopped {
            self.held = None;
        }
        if ui.input(|i| i.viewport().minimized == Some(true))
            || ui.ctx().memory(|m| m.top_modal_layer().is_some())
        {
            if self.held.is_some() {
                return Ok(Action::Discard);
            }
            self.shared.stop.store(true, Ordering::Relaxed);
        }
        if let Some((origin, start)) = self.held {
            let (pos, down, released, focus) = ui.input(|i| {
                (
                    i.pointer.interact_pos(),
                    i.pointer.primary_down(),
                    i.pointer.primary_released(),
                    i.focused,
                )
            });
            let drag = pos.unwrap_or(origin) - origin;
            if !focus || drag.x < -80. || (!down && !released) {
                return Ok(Action::Discard);
            }
            if drag.y < -58. || released {
                self.held = None;
                if drag.y >= -58. && start.elapsed() >= Duration::from_millis(450) {
                    self.send = true;
                    self.shared.stop.store(true, Ordering::Relaxed);
                }
            }
        }
        if self.clip.is_some() && self.send {
            return Ok(Action::Send);
        }
        if self.clip.is_none() {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
        let r = ui.allocate_space(vec2(ui.available_width(), 48.)).1;
        let p = ui.painter();
        p.rect_filled(r, 24, c.base);
        let r = r.shrink(4.);
        let left = r.left_center() + vec2(19., 0.);
        let trash = control(ui, left, gettext!("Удалить запись"));
        let red = c.warning;
        let pen = Stroke::new(1.7, red);
        if trash.hovered() {
            p.circle_filled(left, 17., red.gamma_multiply(0.13));
        }
        p.rect_stroke(
            Rect::from_center_size(left + vec2(0., 2.), vec2(11., 13.)),
            2,
            pen,
            StrokeKind::Middle,
        );
        for (y, x) in [(-7., 8.), (-10., 3.)] {
            p.line_segment([left - vec2(x, -y), left + vec2(x, y)], pen);
        }
        for x in [-2., 2.] {
            p.line_segment([left + vec2(x, -2.), left + vec2(x, 5.)], pen);
        }
        if trash.clicked() {
            return Ok(Action::Discard);
        }
        let right = r.right_center() - vec2(18., 0.);
        let stop = right - vec2(44., 0.);
        let preview = self.clip.is_some();
        let meter = self.shared.meter.lock().unwrap();
        let seconds = meter.seconds as u32;
        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
        if !stopped {
            p.circle_filled(left + vec2(30., 0.), 5., red);
        }
        p.text(
            left + vec2(42., 0.),
            Align2::LEFT_CENTER,
            time,
            crate::appearance::semibold(15.),
            c.ink,
        );
        let wave = Rect::from_min_max(
            pos2(left.x + 98., left.y - 14.),
            pos2(stop.x - 25., left.y + 14.),
        );
        if self.held.is_some() && wave.width() > 222. {
            p.text(
                wave.center(),
                Align2::CENTER_CENTER,
                gettext!("Влево — отменить, вверх — закрепить"),
                FontId::proportional(12.),
                c.dim,
            );
        } else if wave.width() > 2. {
            let levels = self
                .clip
                .as_ref()
                .and_then(|f| f.voice.as_ref())
                .map_or(&meter.levels[..], |(_, v)| v.as_slice());
            let n = ((wave.width() / 4.) as usize).clamp(1, levels.len());
            for i in 0..n {
                let fraction = (i as f32 + 0.5) / n as f32;
                let at = pos2(wave.left() + wave.width() * fraction, wave.center().y);
                let height = 3. + levels[i * levels.len() / n] * 24.;
                let color = if playing.is_some_and(|pos| pos > fraction) {
                    c.ink
                } else {
                    c.accent
                };
                p.rect_filled(Rect::from_center_size(at, vec2(2.5, height)), 2, color);
            }
        }
        drop(meter);
        if stopped && !preview {
            Spinner::new().paint_at(ui, Rect::from_center_size(stop, Vec2::splat(22.)));
        } else if self.held.is_none() {
            if preview {
                let play = control(
                    ui,
                    stop,
                    if playing.is_some() {
                        gettext!("Пауза")
                    } else {
                        gettext!("Прослушать запись")
                    },
                );
                p.circle_filled(stop, 16., c.selected);
                if playing.is_none() {
                    p.add(Shape::convex_polygon(
                        vec![
                            stop + vec2(-4., -7.),
                            stop + vec2(7., 0.),
                            stop + vec2(-4., 7.),
                        ],
                        c.accent,
                        Stroke::NONE,
                    ));
                } else {
                    for x in [-3., 3.] {
                        p.rect_filled(
                            Rect::from_center_size(stop + vec2(x, 0.), vec2(3., 13.)),
                            1,
                            c.accent,
                        );
                    }
                }
                if play.clicked() {
                    return Ok(Action::Listen);
                }
            } else {
                p.circle_stroke(stop, 15., Stroke::new(1.6, red));
                p.rect_filled(Rect::from_center_size(stop, Vec2::splat(12.)), 2, red);
                if control(ui, stop, gettext!("Остановить запись")).clicked() {
                    self.shared.stop.store(true, Ordering::Relaxed);
                }
            }
        }
        p.circle_filled(right, 17., c.button);
        if self.held.is_some() {
            p.line(
                [(-6., 1.), (0., -5.), (6., 1.)]
                    .map(|(x, y)| right + vec2(x, y))
                    .to_vec(),
                Stroke::new(2., c.button_text),
            );
        } else {
            super::send_arrow(p, right, c.button_text);
            if control(ui, right, gettext!("Отправить")).clicked() {
                self.send = true;
                self.shared.stop.store(true, Ordering::Relaxed);
                ui.ctx().request_repaint();
            }
        }
        Ok(Action::None)
    }
}

impl Preview {
    pub(super) fn voice_bar(&mut self, ui: &mut Ui, c: Colors) -> bool {
        let Some(draft) = self.voice.as_mut() else {
            return false;
        };
        let action = draft.show(ui, c, self.media.preview_position());
        match action {
            Ok(Action::None) => return true,
            Ok(Action::Discard) => (),
            Ok(Action::Listen) => {
                self.media
                    .preview(&draft.room, &draft.clip.as_ref().unwrap().data);
                return true;
            }
            Ok(Action::Send) => {
                if let Some(s) = self.session.as_ref() {
                    if !self.paste.queue_voice(
                        s,
                        draft.room.clone(),
                        draft.clip.as_ref().unwrap().clone(),
                    ) {
                        self.notice.error(gettext!("Очередь отправки занята"));
                        draft.send = false;
                        return true;
                    }
                }
            }
            Err(error) => self.notice.error(error),
        }
        self.voice = None;
        self.media.stop_preview();
        ui.ctx().request_repaint();
        true
    }
    pub(super) fn check_voice(&mut self) {
        if let Some(draft) = &self.voice
            && (self.stopping
                || self.session.is_none()
                || self
                    .current
                    .and_then(|i| self.rooms.get(i))
                    .and_then(|r| r.id.as_ref())
                    != Some(&draft.room))
        {
            self.voice = None;
            self.media.stop_preview();
        }
    }
}
