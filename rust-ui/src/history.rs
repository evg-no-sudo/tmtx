// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[derive(Default)]
pub(super) struct Download {
    running: bool,
    failed: bool,
    pages: usize,
    cursors: BTreeSet<String>,
}

impl Room {
    pub(super) fn start_download(&mut self) {
        if self.loading {
            return;
        }
        if self.archive.is_some() {
            self.close_history();
        }
        let d = self.download.get_or_insert_with(Default::default);
        if d.failed {
            d.cursors.clear();
            self.recent_cursors.clear();
        }
        d.failed = false;
        d.running = !self.at_start;
        self.paused = false;
        self.want_older = false;
    }

    pub(super) fn downloading(&self) -> bool {
        self.download.as_ref().is_some_and(|d| d.running)
    }

    pub(super) fn pause_download(&mut self, failed: bool) {
        if let Some(d) = &mut self.download {
            d.running = false;
            d.failed = failed;
            self.paused = true;
            self.want_older = false;
        }
    }

    pub(super) fn accept_cursor(&mut self, current: Option<&str>, next: Option<&str>) -> bool {
        let Some(d) = &mut self.download else {
            return true;
        };
        if let Some(token) = current {
            d.cursors.insert(token.into());
        }
        if next.is_some_and(|n| d.cursors.contains(n) || self.recent_cursors.iter().any(|t| t == n))
        {
            self.pause_download(true);
            return false;
        }
        d.pages += 1;
        d.running &= next.is_some();
        true
    }

    pub(super) fn progress(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.download else { return };
        if self.archive.is_some() {
            return;
        }
        let active = d.running;
        let status = if self.at_start {
            gettext!("Начало истории достигнуто")
        } else if d.failed {
            gettext!("Загрузка прервана")
        } else if active {
            gettext!("Загружаем историю")
        } else {
            gettext!("Пауза")
        };
        let label = gettext!(
            "{0} · {1} стр. · {2} сообщ.",
            status,
            d.pages,
            self.messages.len()
        );
        ui.horizontal_wrapped(|ui| {
            if active {
                ui.spinner();
                if ui
                    .button(gettext!("Пауза"))
                    .on_hover_text(gettext!("Остановить после текущей страницы"))
                    .clicked()
                {
                    self.pause_download(false)
                }
            } else if !self.at_start
                && ui
                    .add_enabled(!self.loading, egui::Button::new(gettext!("Продолжить")))
                    .clicked()
            {
                self.start_download()
            }
            if ui.button(gettext!("К началу")).clicked() {
                ui.memory_mut(|m| m.data.insert_temp("jump".into(), 0usize));
            }
            ui.weak(label);
        });
    }
}

// Paint over the timeline without reserving space or changing measured rows.
pub(super) fn jump_button(
    ui: &egui::Ui,
    bounds: egui::Rect,
    c: appearance::Colors,
    enabled: bool,
) -> bool {
    use egui::{Color32, Rect, Sense, Stroke, Vec2, vec2};
    let center = bounds.right_bottom() - vec2(25., 25.);
    let rect = Rect::from_center_size(center, Vec2::splat(44.));
    if !bounds.contains_rect(rect) {
        return false;
    }
    let label = gettext!("К последнему сообщению");
    let response = ui.interact(
        rect,
        egui::Id::new("chat-jump-to-latest"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let p = ui.painter();
    let hover = enabled && response.hovered();
    p.circle_filled(center + vec2(0., 2.), 22., Color32::from_black_alpha(32));
    p.circle_filled(center, 21., if hover { c.button } else { c.base });
    p.circle_stroke(center, 21., Stroke::new(1., c.edge));
    let stroke = Stroke::new(
        2.,
        if !enabled {
            c.dim
        } else if hover {
            c.button_text
        } else {
            c.accent
        },
    );
    p.line_segment([center - vec2(0., 8.), center + vec2(0., 7.)], stroke);
    p.line(
        vec![
            center - vec2(7., 0.),
            center + vec2(0., 7.),
            center + vec2(7., 0.),
        ],
        stroke,
    );
    enabled
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
}

// Heights include the day separator and the following space. Keep only the
// measured rows, estimating unseen ones instead of typesetting the transcript.
#[derive(Default)]
pub(super) struct Rows {
    heights: std::collections::HashMap<String, f32>,
    offsets: Vec<f32>,
    first: String,
    last: String,
    width: f32,
    anchor: Option<(String, f32)>,
}
impl Rows {
    const ESTIMATE: f32 = 56.;
    pub(super) fn prepare(
        &mut self,
        messages: &[Message],
        width: f32,
        jump: Option<usize>,
    ) -> Option<f32> {
        if messages.is_empty() {
            *self = Default::default();
            return None;
        }
        let first = &messages[0].id;
        let last = &messages[messages.len() - 1].id;
        let changed = self.offsets.len() != messages.len() + 1
            || &self.first != first
            || &self.last != last
            || self.width != width;
        let mut offset = None;
        if changed {
            if self.width != width {
                self.heights.clear();
            }
            self.width = width;
            self.first.clone_from(first);
            self.last.clone_from(last);
            self.offsets.clear();
            self.offsets.push(0.);
            let mut y = 0.;
            for m in messages {
                if let Some((id, inset)) = &self.anchor
                    && *id == m.id
                {
                    offset = Some((y + inset).max(0.));
                }
                y += self.heights.get(&m.id).copied().unwrap_or(Self::ESTIMATE);
                self.offsets.push(y);
            }
            if self.heights.len() > messages.len() * 2 {
                self.heights.clear();
            }
        }
        jump.and_then(|j| self.offsets.get(j).copied()).or(offset)
    }

    pub(super) fn first_visible(&self, top: f32) -> usize {
        self.offsets
            .partition_point(|&y| y <= top)
            .saturating_sub(1)
            .min(self.offsets.len().saturating_sub(2))
    }
    pub(super) fn y(&self, i: usize) -> f32 {
        self.offsets.get(i).copied().unwrap_or_default()
    }
    pub(super) fn measure(&mut self, m: &Message, i: usize, h: f32) -> f32 {
        let delta = h - (self.offsets[i + 1] - self.offsets[i]);
        if delta.abs() < 0.1 {
            return 0.;
        }
        self.heights.insert(m.id.clone(), h);
        delta
    }
    pub(super) fn finish(&mut self, messages: &[Message], start: usize, end: usize, delta: f32) {
        if delta != 0. {
            for y in &mut self.offsets[end + 1..] {
                *y += delta;
            }
        }
        for i in start..end {
            self.offsets[i + 1] = self.offsets[i]
                + self
                    .heights
                    .get(&messages[i].id)
                    .copied()
                    .unwrap_or(Self::ESTIMATE);
        }
    }
    pub(super) fn remember(&mut self, messages: &[Message], offset: f32) {
        let index = self.first_visible(offset);
        self.anchor = messages
            .get(index)
            .map(|m| (m.id.clone(), offset - self.y(index)));
    }
}
