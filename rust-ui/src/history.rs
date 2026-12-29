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

// Only count live arrivals while browsing older messages. Matrix notification
// counts also depend on push rules and can be zero in muted rooms.
#[derive(Default)]
pub(super) struct JumpUnread {
    pub(super) tracking: bool,
    pub(super) messages: BTreeSet<String>,
    // Wait for decryption to distinguish messages from reactions and edits.
    pub(super) pending: BTreeSet<String>,
}

impl JumpUnread {
    pub(super) fn set_tracking(&mut self, away: bool) {
        if self.tracking && !away {
            self.messages.clear();
            self.pending.clear();
        }
        self.tracking = away;
    }

    pub(super) fn resolve(&mut self, event: &str, incoming: bool) {
        if self.pending.remove(event) && incoming {
            self.messages.insert(event.to_owned());
        }
    }

    pub(super) fn forget(&mut self, event: &str) {
        self.messages.remove(event);
        self.pending.remove(event);
    }
}

// Paint over the timeline without reserving space or changing measured rows.
pub(super) fn jump_button(
    ui: &egui::Ui,
    bounds: egui::Rect,
    c: appearance::Colors,
    enabled: bool,
    unread: usize,
) -> bool {
    use egui::{Color32, Rect, Sense, Stroke, Vec2, vec2};
    let center = bounds.right_bottom() - vec2(25., 25.);
    let mut rect = Rect::from_center_size(center, Vec2::splat(44.));
    let badge_center = center - vec2(0., 22.);
    if unread > 0 {
        rect.min.y = badge_center.y - 11.;
    }
    if !bounds.contains_rect(rect) {
        return false;
    }
    let label = gettext!("К последнему сообщению");
    let hint = if unread > 0 {
        format!("{label} · {unread}")
    } else {
        label.to_owned()
    };
    let response = ui.interact(
        rect,
        egui::Id::new("chat-jump-to-latest"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &hint));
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
    if unread > 0 {
        let text = if unread > 99 {
            "99+".into()
        } else {
            unread.to_string()
        };
        let galley = p.layout_no_wrap(text, egui::FontId::proportional(12.), c.base);
        let size = vec2((galley.size().x + 12.).max(20.), 20.);
        let badge = Rect::from_center_size(badge_center, size);
        p.rect_filled(badge.expand(2.), 12., c.base);
        p.rect_filled(badge, 10., c.accent);
        p.galley(badge_center - galley.size() * 0.5, galley, c.base);
    }
    enabled
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint)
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
    fn height(&self, m: &Message) -> f32 {
        self.heights.get(&m.id).copied().unwrap_or_else(|| {
            m.media
                .as_ref()
                .and_then(|file| file.preview_slot())
                .map_or(Self::ESTIMATE, |size| size.y + 42.)
        })
    }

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
                y += self.height(m);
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
            self.offsets[i + 1] = self.offsets[i] + self.height(&messages[i]);
        }
    }
    pub(super) fn remember(&mut self, messages: &[Message], offset: f32) {
        let index = self.first_visible(offset);
        self.anchor = messages
            .get(index)
            .map(|m| (m.id.clone(), offset - self.y(index)));
    }
}
