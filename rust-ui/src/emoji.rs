// SPDX-License-Identifier: GPL-3.0-or-later
//! Emoji sheets from Telegram Desktop. Matrix receives the original Unicode.
use crate::formatting::Display;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Sense, Ui, vec2};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
};
use unicode_segmentation::UnicodeSegmentation;

const PAGES: [&[u8]; 8] = [
    include_bytes!("../emoji/1.png"),
    include_bytes!("../emoji/2.png"),
    include_bytes!("../emoji/3.png"),
    include_bytes!("../emoji/4.png"),
    include_bytes!("../emoji/5.png"),
    include_bytes!("../emoji/6.png"),
    include_bytes!("../emoji/7.png"),
    include_bytes!("../emoji/8.png"),
];
static TABLE: LazyLock<Vec<&str>> =
    LazyLock::new(|| include_str!("../emoji/table.txt").lines().collect());
static INDEX: LazyLock<HashMap<String, usize>> = LazyLock::new(|| {
    TABLE
        .iter()
        .enumerate()
        .map(|(i, s)| (s.replace('\u{fe0f}', ""), i))
        .collect()
});
static GROUPS: LazyLock<Vec<Vec<usize>>> = LazyLock::new(|| {
    let mut groups = include_str!("../emoji/sections.txt")
        .lines()
        .map(|s| {
            s.split_ascii_whitespace()
                .map(|v| v.parse().unwrap())
                .collect()
        })
        .collect::<Vec<_>>();
    groups.push((0..TABLE.len()).collect());
    groups
});
fn index(s: &str) -> Option<usize> {
    if s.is_ascii() {
        return None;
    }
    if s.contains('\u{fe0f}') {
        INDEX.get(&s.replace('\u{fe0f}', "")).copied()
    } else {
        INDEX.get(s).copied()
    }
}

fn paint(ui: &Ui, clip: Rect, i: usize, rect: Rect) {
    if !clip.intersects(rect) || !ui.is_rect_visible(rect) {
        return;
    }
    let page = i / 512;
    let key = egui::Id::new(("emoji-sheet", page));
    // Decode each sheet off the render thread, including the category icons
    // requested together on the first opening of the picker.
    let pending = key.with("pending");
    let Some(tex) = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(key)) else {
        let start = ui.ctx().data_mut(|d| {
            if d.get_temp::<bool>(pending).is_some() {
                false
            } else {
                d.insert_temp(pending, true);
                true
            }
        });
        if start {
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let img =
                    eframe::icon_data::from_png_bytes(PAGES[page]).expect("embedded emoji atlas");
                let t = ctx.load_texture(
                    "emoji",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [img.width as usize, img.height as usize],
                        &img.rgba,
                    ),
                    Default::default(),
                );
                ctx.data_mut(|d| {
                    d.insert_temp(key, t);
                    d.remove::<bool>(pending);
                });
                ctx.request_repaint();
            });
        }
        ui.painter_at(clip).circle_filled(
            rect.center(),
            rect.width() * 0.32,
            Color32::from_gray(138).gamma_multiply(0.35),
        );
        return;
    };
    let pos = egui::pos2((i % 32) as f32 * 36., (i % 512 / 32) as f32 * 36.);
    let uv = Rect::from_min_size(pos, vec2(36., 36.)).shrink(0.5);
    let extent = tex.size_vec2();
    let uv = Rect::from_min_max(
        (uv.min.to_vec2() / extent).to_pos2(),
        (uv.max.to_vec2() / extent).to_pos2(),
    );
    ui.painter_at(clip)
        .image(tex.id(), rect, uv, Color32::WHITE);
}

// Keep the name column aligned with read receipts, including skin tones and ZWJ emoji.
// Matrix also accepts arbitrary text and multiple emoji as a single reaction key.
pub(super) fn reaction_detail(ui: &mut Ui, key: &str, ink: Color32) {
    if let Some(i) = index(key) {
        let (r, _) = ui.allocate_exact_size(vec2(26., 32.), Sense::hover());
        paint(
            ui,
            ui.clip_rect(),
            i,
            Rect::from_center_size(r.center(), vec2(21., 21.)),
        );
        return;
    }
    let symbol = Line::new(ui, key, 15., ink, 72., true);
    let size = symbol.galley.size();
    let (r, _) = ui.allocate_exact_size(vec2(size.x.max(26.), 32.), Sense::hover());
    let origin = r.center() - size / 2.;
    ui.painter().galley(origin, symbol.galley.clone(), ink);
    symbol.overlay(ui, origin, ui.clip_rect().intersect(r));
}

struct Line {
    galley: Arc<egui::Galley>,
    sprites: Vec<(usize, usize)>,
    size: f32,
}
impl Line {
    fn new(ui: &Ui, text: &str, size: f32, color: Color32, width: f32, truncate: bool) -> Self {
        Self::build(ui, text, size, color, width, truncate, None)
    }
    fn build(
        ui: &Ui,
        text: &str,
        size: f32,
        color: Color32,
        width: f32,
        truncate: bool,
        rich: Option<&Display<'_>>,
    ) -> Self {
        use egui::text::{LayoutJob, TextFormat};
        let font = FontId::proportional(size);
        let normal = TextFormat::simple(font.clone(), color);
        let append = |job: &mut LayoutJob, range: std::ops::Range<usize>| {
            if let Some(view) = rich {
                view.append_text(job, range);
            } else {
                job.append(&text[range], 0., normal.clone());
            }
        };
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        if truncate {
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
        }
        let mut sprites = Vec::new();
        let mut start = 0;
        let mut offset = 0;
        let cell = (size * 1.22).round();
        // Keep every original code point for text selection, cursor motion and copy.
        // Reserve one cell per grapheme even for a modifier or a family ZWJ sequence.
        for (byte, g) in text.grapheme_indices(true) {
            if let Some(i) = index(g) {
                if start < byte {
                    append(&mut job, start..byte);
                }
                sprites.push((offset, i));
                let ch = g.chars().next().unwrap();
                let advance = ui.fonts(|f| f.glyph_width(&font, ch));
                let factor = if advance > 0. {
                    (cell / advance).clamp(0.7, 2.)
                } else {
                    1.
                };
                let mut hidden =
                    TextFormat::simple(FontId::proportional(size * factor), Color32::TRANSPARENT);
                hidden.line_height = Some(cell + 2.);
                job.append(&g[..ch.len_utf8()], 0., hidden.clone());
                if g.len() > ch.len_utf8() {
                    hidden.font_id.size = 0.1;
                    job.append(&g[ch.len_utf8()..], 0., hidden);
                }
                start = byte + g.len();
            }
            offset += g.chars().count();
        }
        if start < text.len() || text.is_empty() {
            append(&mut job, start..text.len());
        }
        Self {
            galley: ui.painter().layout_job(job),
            sprites,
            size: cell,
        }
    }
    fn overlay(&self, ui: &Ui, origin: Pos2, clip: Rect) {
        if self.sprites.is_empty() {
            return;
        }
        let mut marks = self.sprites.iter().peekable();
        let mut start = 0;
        for row in &self.galley.rows {
            while let Some(&&(offset, i)) = marks.peek() {
                if offset >= start + row.glyphs.len() {
                    break;
                }
                marks.next();
                let glyph = &row.glyphs[offset - start];
                if glyph.chr == '…' {
                    continue;
                }
                let at = origin
                    + row.pos.to_vec2()
                    + vec2(glyph.pos.x + glyph.advance_width / 2., row.size.y / 2.);
                paint(
                    ui,
                    clip,
                    i,
                    Rect::from_center_size(at, egui::Vec2::splat(self.size)),
                );
            }
            start += row.glyphs.len() + usize::from(row.ends_with_newline);
        }
    }
}

struct Chip<'a> {
    symbol: Line,
    count: Arc<egui::Galley>,
    users: &'a std::collections::BTreeSet<&'a str>,
    own: bool,
    width: f32,
}

pub(super) struct ReactionRow<'a> {
    chips: Vec<Chip<'a>>,
    stamp_space: f32,
}

impl<'a> ReactionRow<'a> {
    const GAP: f32 = 5.;
    const HEIGHT: f32 = 26.;

    pub fn new(
        ui: &Ui,
        reactions: &'a std::collections::BTreeMap<&str, std::collections::BTreeSet<&'a str>>,
        me: &str,
        stamp: f32,
        c: crate::appearance::Colors,
    ) -> Self {
        let chips = reactions
            .iter()
            .map(|(key, users)| {
                let own = users.contains(me);
                let ink = if own { c.base } else { c.ink };
                // Matrix reaction keys can also be text. Keep the count readable even then.
                let symbol = Line::new(ui, key, 15., ink, 72., true);
                let count = ui.painter().layout_no_wrap(
                    users.len().to_string(),
                    crate::appearance::semibold(13.),
                    ink,
                );
                let width = (symbol.galley.size().x + count.size().x).ceil() + 21.;
                Chip {
                    symbol,
                    count,
                    users,
                    own,
                    width,
                }
            })
            .collect();
        Self {
            chips,
            stamp_space: stamp + 10.,
        }
    }

    pub fn width(&self) -> f32 {
        if self.chips.is_empty() {
            return 0.;
        }
        self.chips
            .iter()
            .map(|chip| chip.width + Self::GAP)
            .sum::<f32>()
            - Self::GAP
            + self.stamp_space
    }

    // Wrap whole chips, keeping the timestamp and delivery marks with the last one.
    pub fn show(
        self,
        ui: &mut Ui,
        fill: Color32,
        c: crate::appearance::Colors,
        room: &crate::Room,
    ) -> Option<Rect> {
        let width = ui.available_width();
        let len = self.chips.len();
        let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
        ui.allocate_ui_with_layout(vec2(width, Self::HEIGHT), layout, |ui| {
            ui.spacing_mut().item_spacing = vec2(Self::GAP, 4.);
            let mut band = None;
            for (i, chip) in self.chips.into_iter().enumerate() {
                let inline = i + 1 == len && chip.width + self.stamp_space <= width;
                let space = if inline { self.stamp_space } else { 0. };
                let (id, mut rect) = ui.allocate_space(vec2(chip.width + space, Self::HEIGHT));
                if inline {
                    band = Some(Rect::from_min_size(
                        egui::pos2(ui.max_rect().right() - self.stamp_space, rect.top()),
                        vec2(self.stamp_space, Self::HEIGHT),
                    ));
                    rect.set_width(chip.width);
                }
                let response = ui.interact(rect, id, Sense::hover());
                let bg = if chip.own {
                    c.accent
                } else {
                    fill.lerp_to_gamma(c.ink, 0.12)
                };
                let border = if chip.own {
                    c.accent
                } else {
                    fill.lerp_to_gamma(c.ink, 0.24)
                };
                ui.painter().rect(
                    rect,
                    13,
                    bg,
                    egui::Stroke::new(1., border),
                    egui::StrokeKind::Inside,
                );
                let origin = rect.left_center() + vec2(7., -chip.symbol.galley.size().y / 2.);
                ui.painter()
                    .galley(origin, chip.symbol.galley.clone(), c.ink);
                chip.symbol
                    .overlay(ui, origin, ui.clip_rect().intersect(rect));
                let at =
                    rect.right_center() - vec2(chip.count.size().x + 9., chip.count.size().y / 2.);
                ui.painter().galley(at, chip.count, c.ink);
                response.on_hover_ui(|ui| {
                    ui.label(
                        chip.users
                            .iter()
                            .map(|id| room.display(id))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                });
            }
            band
        })
        .inner
    }
}

pub fn body_width(ui: &Ui, text: &str, rich: Option<&Display<'_>>, limit: f32) -> f32 {
    let text = rich.map_or(text, |r| r.text.as_str());
    Line::build(ui, text, 16., Color32::WHITE, limit, false, rich)
        .galley
        .size()
        .x
        .ceil()
}

pub fn body(ui: &mut Ui, text: &str, rich: Option<&Display<'_>>, ink: Color32) -> Response {
    let Some(view) = rich else {
        return label(ui, text, 16., ink, Kind::Body);
    };
    let line = Line::build(ui, &view.text, 16., ink, ui.available_width(), false, rich);
    let response = ui.add(
        egui::Label::new(line.galley.clone())
            .selectable(true)
            .sense(Sense::click_and_drag()),
    );
    line.overlay(
        ui,
        response.rect.min,
        ui.clip_rect().intersect(response.rect),
    );
    view.interact(ui, &response, &line.galley);
    response
}

pub fn width(ui: &Ui, text: &str, size: f32, limit: f32) -> f32 {
    Line::new(ui, text, size, Color32::WHITE, limit, false)
        .galley
        .size()
        .x
        .ceil()
}
#[derive(PartialEq)]
pub enum Kind {
    Body,
    Preview,
    Link,
}
pub fn label(ui: &mut Ui, text: &str, size: f32, col: Color32, kind: Kind) -> Response {
    let line = Line::new(
        ui,
        text,
        size,
        col,
        ui.available_width(),
        kind == Kind::Preview,
    );
    let mut label = egui::Label::new(line.galley.clone()).selectable(kind == Kind::Body);
    if kind == Kind::Link {
        label = label.sense(Sense::click());
    }
    let mut response = ui.add(label);
    line.overlay(
        ui,
        response.rect.min,
        ui.clip_rect().intersect(response.rect),
    );
    if kind == Kind::Link {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    response
}

fn insert(draft: &mut String, state: &mut egui::text_edit::TextEditState, symbol: &str) {
    let n = draft.chars().count();
    let (a, b) = state
        .cursor
        .char_range()
        .map(|r| {
            let [a, b] = r.sorted_cursors();
            (a.index.min(n), b.index.min(n))
        })
        .unwrap_or((n, n));
    let byte = |idx| {
        draft
            .char_indices()
            .nth(idx)
            .map_or(draft.len(), |(i, _)| i)
    };
    draft.replace_range(byte(a)..byte(b), symbol);
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(a + symbol.chars().count()),
        )));
}

fn draft_editor(
    ui: &mut Ui,
    id: egui::Id,
    draft: &mut String,
    mentions: &crate::mentions::Draft,
    col: super::appearance::Colors,
) -> Response {
    let mut last = None;
    let mut layout = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
        let text = buf.as_str();
        let rich = Display::draft(id, text, mentions.tags_for(text), col);
        let line = Line::build(ui, text, 16., col.ink, width, false, rich.as_ref());
        let galley = line.galley.clone();
        last = Some(line);
        galley
    };
    let out = egui::TextEdit::multiline(draft)
        .id(id)
        .frame(false)
        .margin(egui::Margin::ZERO)
        .desired_rows(1)
        .desired_width(f32::INFINITY)
        .return_key(egui::KeyboardShortcut::new(
            egui::Modifiers::SHIFT,
            egui::Key::Enter,
        ))
        .hint_text(
            egui::RichText::new(gettext!("Сообщение"))
                .size(16.)
                .color(col.dim),
        )
        .layouter(&mut layout)
        .show(ui);
    if let Some(line) = &last {
        line.overlay(
            ui,
            out.galley_pos,
            out.text_clip_rect.intersect(ui.clip_rect()),
        );
    }
    out.response
}

pub struct Composer {
    pub field: Response,
    pub clip: Rect,
    pub action: Rect,
}

pub fn composer(
    ui: &mut Ui,
    id: egui::Id,
    draft: &mut String,
    mentions: &crate::mentions::Draft,
    col: super::appearance::Colors,
    enabled: bool,
    live: bool,
) -> Composer {
    if enabled && ui.memory(|m| m.has_focus(id)) {
        // Clipboard providers may supply CRLF or bare CR. Keep blank lines,
        // indentation and trailing newlines intact for the Matrix body.
        ui.input_mut(|input| {
            for event in &mut input.events {
                if let egui::Event::Paste(text) = event
                    && text.contains('\r')
                {
                    *text = text.replace("\r\n", "\n").replace('\r', "\n");
                }
            }
        });
    }
    const ACTION: f32 = 48.;
    const GAP: f32 = 10.;
    let width = (ui.available_width() - ACTION - GAP).max(130.);
    let height = (ui.ctx().screen_rect().height() * 0.22).clamp(72., 120.);
    let frame = ui
        .allocate_ui_with_layout(
            vec2(width, ACTION),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                if !enabled {
                    ui.disable();
                }
                egui::Frame::new()
                    .fill(if ui.visuals().dark_mode {
                        col.soft
                    } else {
                        col.base
                    })
                    .shadow(egui::Shadow {
                        offset: [0, 2],
                        blur: 8,
                        spread: 0,
                        color: Color32::from_black_alpha(30),
                    })
                    .corner_radius(24)
                    .inner_margin(egui::Margin {
                        left: if live { 50 } else { 18 },
                        right: 50,
                        top: 13,
                        bottom: 13,
                    })
                    .show(ui, |ui| {
                        ui.set_min_height(22.);
                        egui::ScrollArea::vertical()
                            .id_salt(id.with("draft-scroll"))
                            .min_scrolled_height(height)
                            .max_height(height)
                            .auto_shrink([false, true])
                            .animated(false)
                            .show(ui, |ui| draft_editor(ui, id, draft, mentions, col))
                            .inner
                    })
            },
        )
        .inner;
    let out = frame.inner;
    let pill = frame.response.rect;
    if out.has_focus() {
        ui.painter().rect_stroke(
            pill,
            24,
            egui::Stroke::new(1., col.accent.gamma_multiply(0.35)),
            egui::StrokeKind::Inside,
        );
    }
    // Place all controls from the measured bottom edge, including the frame
    // in which wrapping, pasting or deleting text changes the draft height.
    let y = pill.bottom() - ACTION / 2.;
    let slot = |x| Rect::from_center_size(egui::pos2(x, y), vec2(40., 40.));
    let clip = slot(pill.left() + 26.);
    let r = slot(pill.right() - 26.);
    let action = Rect::from_center_size(
        egui::pos2(pill.right() + GAP + ACTION / 2., y),
        egui::Vec2::splat(ACTION),
    );
    if enabled
        && ui.input(|i| i.pointer.primary_clicked())
        && frame.response.contains_pointer()
        && !ui.rect_contains_pointer(r)
        && !(live && ui.rect_contains_pointer(clip))
    {
        out.request_focus();
    }
    let button = ui.interact(
        r,
        id.with("smile"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, gettext!("Эмодзи"))
    });
    let at = r.center();
    let ink = if button.hovered()
        || button.has_focus()
        || egui::Popup::is_id_open(ui.ctx(), id.with("emojis"))
    {
        col.accent
    } else {
        col.dim
    };
    let stroke = egui::Stroke::new(1.7, ink);
    ui.painter().circle_stroke(at, 10., stroke);
    for x in [-3.6, 3.6] {
        ui.painter().circle_filled(at + vec2(x, -2.), 1.3, ink);
    }
    ui.painter().line(
        vec![
            at + vec2(-4., 2.),
            at + vec2(-2., 4.),
            at + vec2(2., 4.),
            at + vec2(4., 2.),
        ],
        stroke,
    );
    let button = button
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(gettext!("Эмодзи"));
    if enabled {
        egui::Popup::menu(&button)
            .id(id.with("emojis"))
            .align(egui::RectAlign::TOP_END)
            .gap(12.)
            .width(336.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .layout(egui::Layout::top_down(egui::Align::Min))
            .show(|ui| {
                if let Some(i) = picker(ui, col) {
                    let mut state =
                        egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                    insert(draft, &mut state, TABLE[i]);
                    state.store(ui.ctx(), id);
                    out.request_focus();
                    ui.close();
                }
            });
    }
    Composer {
        field: out,
        clip,
        action,
    }
}

fn picker(ui: &mut Ui, c: super::appearance::Colors) -> Option<usize> {
    let id = egui::Id::new("emoji-group");
    let mut group = ui.data(|d| d.get_temp::<usize>(id).unwrap_or(0));
    ui.set_width(320.);
    ui.spacing_mut().item_spacing = vec2(0., 0.);
    let mut pick = None;
    let names = [
        gettext!("Смайлы и люди"),
        gettext!("Природа"),
        gettext!("Еда"),
        gettext!("Спорт"),
        gettext!("Путешествия"),
        gettext!("Предметы"),
        gettext!("Символы"),
        gettext!("Все варианты"),
    ];
    let (tabs, _) = ui.allocate_exact_size(vec2(320., 42.), Sense::hover());
    for (g, label) in names.iter().enumerate() {
        let r = Rect::from_min_size(tabs.min + vec2(g as f32 * 40., 0.), vec2(40., 40.));
        let b = ui.interact(r, id.with(g), Sense::click());
        if b.clicked() {
            group = g;
            ui.data_mut(|d| d.insert_temp(id, g));
        }
        if group == g || b.hovered() {
            ui.painter().rect_filled(r.shrink(2.), 10., c.selected);
        }
        if g == 7 {
            super::appearance::icon(ui, 5, r.center(), 22., c.accent);
        } else {
            paint(ui, tabs, GROUPS[g][0], r.shrink(8.));
        }
        b.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(*label);
    }
    ui.separator();
    let items = &GROUPS[group];
    egui::ScrollArea::vertical()
        .id_salt(("emoji", group))
        .max_height(240.)
        .show_rows(ui, 40., items.len().div_ceil(8), |ui, range| {
            for row in range {
                let (strip, _) = ui.allocate_exact_size(vec2(320., 40.), Sense::hover());
                for (col, &i) in items[row * 8..].iter().take(8).enumerate() {
                    let r =
                        Rect::from_min_size(strip.min + vec2(col as f32 * 40., 0.), vec2(40., 40.));
                    let b = ui
                        .interact(r, id.with(("cell", i)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if b.hovered() {
                        ui.painter().rect_filled(r.shrink(1.), 9., c.soft);
                    }
                    paint(ui, strip, i, r.shrink(if b.hovered() { 4. } else { 6. }));
                    if b.clicked() {
                        pick = Some(i);
                    }
                }
            }
        });
    pick
}

#[test]
fn atlas_and_graphemes() {
    assert_eq!(TABLE.len(), 3736);
    assert_eq!(GROUPS.len(), 8);
    assert_eq!(index("🤣"), Some(8));
    assert_eq!(index("✌🏻"), Some(239));
    assert_eq!(index("✌️"), index("✌"));
    for s in ["🤣", "❤️", "👍🏽", "🇷🇺", "👨‍👩‍👧‍👦"] {
        assert!(index(s).is_some(), "{s}");
    }
    assert!(GROUPS.iter().flatten().all(|i| *i < TABLE.len()));
    let mut draft = "АБВ".to_string();
    let mut state = egui::text_edit::TextEditState::default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(2),
            egui::text::CCursor::new(1),
        )));
    insert(&mut draft, &mut state, "✌🏻");
    insert(&mut draft, &mut state, "🤣");
    assert_eq!(draft, "А✌🏻🤣В");
}

// On Wayland a text-input "done" may clear an already empty preedit in
// the same frame as Return. Only an actual composition owns that key.
pub fn send_on_enter(ui: &Ui, field: &Response) -> bool {
    use egui::{Event, ImeEvent};
    let id = field.id.with("composing");
    if !field.has_focus() {
        ui.data_mut(|d| d.remove::<bool>(id));
        return false;
    }
    let mut composing = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let mut consumed = composing;
    let mut enter = false;
    ui.input(|input| {
        for event in &input.events {
            match event {
                Event::Ime(ImeEvent::Preedit(text)) => {
                    composing = !text.is_empty();
                    consumed |= composing;
                }
                Event::Ime(ImeEvent::Commit(text)) => {
                    consumed |= !text.is_empty();
                    composing = false;
                }
                Event::Ime(ImeEvent::Disabled) => composing = false,
                Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none() => enter = true,
                _ => {}
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, composing));
    enter && !consumed
}
