// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Body, Mark, Node};
use crate::appearance::{Colors, semibold};
use eframe::egui::{self, FontId, Stroke, TextFormat, Ui};
use std::ops::Range;

// Offsets are UTF-8 bytes, like LayoutJob sections. The emoji painter keeps its own
// character offsets for the galley cursor.
struct Span<'a> {
    range: Range<usize>,
    format: TextFormat,
    link: Option<&'a str>,
    spoiler: bool,
}
pub struct Display<'a> {
    pub text: String,
    spans: Vec<Span<'a>>,
    id: egui::Id,
    reveal: bool,
    colors: Colors,
}

impl<'a> Display<'a> {
    pub fn draft(
        id: egui::Id,
        text: &str,
        tags: &[crate::mentions::Tag],
        colors: Colors,
    ) -> Option<Self> {
        if tags.is_empty() {
            return None;
        }
        let mut d = Self {
            text: String::with_capacity(text.len()),
            spans: vec![],
            id,
            reveal: false,
            colors,
        };
        let normal = TextFormat::simple(FontId::proportional(16.), colors.ink);
        let mut mention = TextFormat::simple(FontId::proportional(16.), colors.accent);
        mention.background = colors.selected;
        let mut start = 0;
        for tag in tags {
            d.push(&text[start..tag.range.start], normal.clone(), None, false);
            d.push(&text[tag.range.clone()], mention.clone(), None, false);
            start = tag.range.end;
        }
        d.push(&text[start..], normal, None, false);
        Some(d)
    }

    pub fn new(ui: &Ui, body: &'a Body, suffix: &str, colors: Colors) -> Option<Self> {
        let nodes = body.rich.as_deref();
        if nodes.is_none() && !body.contains("://") {
            return None;
        }
        let id = ui.id().with(("spoiler", nodes));
        let mut d = Self {
            text: String::new(),
            spans: vec![],
            id,
            reveal: ui.data(|m| m.get_temp(id).unwrap_or(false)),
            colors,
        };
        let style = TextFormat::simple(FontId::proportional(16.), colors.ink);
        if let Some(nodes) = nodes {
            d.append(nodes, style, None, false);
        } else {
            d.auto_links(body, style, false);
        }
        // Room headers already show the forwarding and mention prefixes.
        let skip = body.len() - suffix.len();
        if skip > 0 {
            if !d.text.starts_with(&body[..skip]) {
                return None;
            }
            d.text.drain(..skip);
            d.spans.retain_mut(|s| {
                if s.range.end <= skip {
                    return false;
                }
                s.range = s.range.start.saturating_sub(skip)..s.range.end - skip;
                true
            });
        }
        Some(d)
    }

    fn append(
        &mut self,
        nodes: &'a [Node],
        style: TextFormat,
        href: Option<&'a str>,
        hidden: bool,
    ) {
        use Mark::*;
        for node in nodes {
            let mut fmt = style.clone();
            let mut url = href;
            let mut spoiler = hidden;
            let text = match node {
                Node::Text(s)
                    if href.is_none()
                        && s.contains("://")
                        && fmt.font_id.family != egui::FontFamily::Monospace =>
                {
                    self.auto_links(s, fmt, hidden);
                    continue;
                }
                Node::Text(s) => s.as_str(),
                Node::Mark(mark, inner) => {
                    match mark {
                        Bold => fmt.font_id = semibold(16.),
                        Italic => fmt.italics = true,
                        Strike => fmt.strikethrough = Stroke::new(1.25, fmt.color),
                        Underline => fmt.underline = Stroke::new(1., fmt.color),
                        Code | Pre => {
                            fmt.font_id = FontId::monospace(15.);
                            fmt.background = self.colors.wall;
                        }
                        Quote => {
                            fmt.italics = true;
                            fmt.color = self.colors.accent;
                            let mut bar = fmt.clone();
                            bar.background = self.colors.accent;
                            self.push(" ", bar, None, hidden);
                            self.push(" ", fmt.clone(), None, hidden);
                        }
                        Link(target) => {
                            fmt.color = self.colors.accent;
                            fmt.underline = Stroke::new(1., fmt.color);
                            url = Some(target.as_str());
                        }
                        Spoiler => {
                            spoiler = true;
                            fmt.background = self.colors.soft;
                        }
                    }
                    if *mark != Spoiler || self.reveal {
                        self.append(inner, fmt, url, spoiler);
                        continue;
                    }
                    fmt.color = self.colors.dim;
                    url = None;
                    "••••••"
                }
            };
            self.push(text, fmt, url, spoiler);
        }
    }

    fn auto_links(&mut self, s: &'a str, style: TextFormat, spoiler: bool) {
        let mut start = 0;
        for (i, _) in s.match_indices("http") {
            if i < start
                || (i > 0
                    && s[..i]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_alphanumeric))
            {
                continue;
            }
            let Some(url) = super::bare_url(&s[i..]) else {
                continue;
            };
            self.push(&s[start..i], style.clone(), None, spoiler);
            let mut fmt = style.clone();
            fmt.color = self.colors.accent;
            fmt.underline = Stroke::new(1., fmt.color);
            self.push(url, fmt, Some(url), spoiler);
            start = i + url.len();
        }
        self.push(&s[start..], style, None, spoiler);
    }

    fn push(&mut self, s: &str, format: TextFormat, link: Option<&'a str>, spoiler: bool) {
        let start = self.text.len();
        self.text.push_str(s);
        if !s.is_empty() {
            self.spans.push(Span {
                range: start..self.text.len(),
                format,
                link,
                spoiler,
            });
        }
    }

    pub fn append_text(&self, job: &mut egui::text::LayoutJob, range: Range<usize>) {
        let i = self.spans.partition_point(|s| s.range.end <= range.start);
        for span in &self.spans[i..] {
            if span.range.start >= range.end {
                break;
            }
            let r = span.range.start.max(range.start)..span.range.end.min(range.end);
            job.append(&self.text[r], 0., span.format.clone());
        }
    }
    pub fn interact(&self, ui: &Ui, response: &egui::Response, galley: &egui::Galley) {
        let Some(pos) = response.hover_pos() else {
            return;
        };
        let index = galley.cursor_from_pos(pos - response.rect.min).index;
        let byte = self
            .text
            .char_indices()
            .nth(index)
            .map_or(self.text.len(), |(i, _)| i);
        let Some(span) = self.spans.iter().find(|s| s.range.contains(&byte)) else {
            return;
        };
        if let Some(url) = span.link {
            response
                .clone()
                .on_hover_text(gettext!("Ctrl + щелчок · {0}", url));
            if ui.input(|i| i.modifiers.command) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                return;
            }
        }
        if span.spoiler {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            response.clone().on_hover_text(if self.reveal {
                gettext!("Скрыть спойлеры")
            } else {
                gettext!("Показать спойлеры")
            });
            if response.clicked() {
                ui.data_mut(|m| m.insert_temp(self.id, !self.reveal));
            }
        }
    }
}
