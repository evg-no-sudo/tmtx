// SPDX-License-Identifier: GPL-3.0-or-later
//! Room-local completion. Only a deliberate selection may notify a user.
use super::*;
use egui::{
    Key, Modifiers, Rect, Response, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
    vec2,
};
use matrix_sdk::ruma::{OwnedUserId, UserId};
use std::ops::Range;

pub(crate) struct Tag {
    pub range: Range<usize>,
    pub user: OwnedUserId,
}

#[derive(Default)]
pub(super) struct Draft {
    // Byte offsets into the last known text. A plain paste never creates a tag.
    previous: String,
    tags: Vec<Tag>,
    menu: Option<Menu>,
    pub loaded: bool,
}

struct Menu {
    start: usize,
    query: String,
    ids: Vec<String>,
    selected: usize,
    dismissed: bool,
    dirty: bool,
    moved: bool,
    rect: Rect,
}

fn query(text: &str, state: &TextEditState) -> Option<(usize, usize)> {
    let cursors = state.cursor.char_range()?;
    if !cursors.is_empty() {
        return None;
    }
    let end = text
        .char_indices()
        .nth(cursors.primary.index)
        .map_or(text.len(), |(i, _)| i);
    let prefix = &text[..end];
    let start = prefix.rfind('@')?;
    if prefix[..start]
        .chars()
        .next_back()
        .is_some_and(|c| !c.is_whitespace() && !"([{«“‘".contains(c))
        || prefix[start + 1..].contains(char::is_whitespace)
        || end - start > 256
    {
        return None;
    }
    Some((start, end))
}

fn fold(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

impl Draft {
    pub fn clear(&mut self) {
        self.tags.clear();
        self.previous.clear();
        self.menu = None;
    }

    pub fn refresh(&mut self) {
        if let Some(menu) = self.menu.as_mut().filter(|m| !m.dismissed) {
            menu.dirty = true;
        }
    }

    // Keep selections across typing, emoji insertion, paste and Markdown shortcuts.
    // If an edit overlaps a label it becomes ordinary text.
    fn reconcile(&mut self, text: &str) {
        if self.tags.is_empty() || self.previous == text {
            return;
        }
        let old = &self.previous;
        let prefix = old
            .bytes()
            .zip(text.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = old.as_bytes()[prefix..]
            .iter()
            .rev()
            .zip(text.as_bytes()[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        self.tags.retain_mut(|tag| {
            if tag.range.start >= old.len() - suffix {
                tag.range = (text.len() - (old.len() - tag.range.start))
                    ..(text.len() - (old.len() - tag.range.end));
            } else if tag.range.end > prefix {
                return false;
            }
            !text[tag.range.end..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
                && !text[..tag.range.start].ends_with(|c: char| c.is_alphanumeric() || c == '@')
        });
        self.previous.clear();
        if !self.tags.is_empty() {
            self.previous.push_str(text);
        }
    }

    pub fn tags_for(&self, text: &str) -> &[Tag] {
        if self.previous == text {
            &self.tags
        } else {
            &[]
        }
    }

    pub fn message(&mut self, text: &str) -> (formatting::Body, Vec<String>) {
        self.reconcile(text);
        formatting::Body::with_mentions(text, &self.tags)
    }

    pub fn keys(&mut self, ui: &Ui, field: egui::Id) {
        let Some(m) = self
            .menu
            .as_mut()
            .filter(|m| !m.dismissed && !m.ids.is_empty())
        else {
            return;
        };
        if !ui.memory(|m| m.has_focus(field) || m.had_focus_last_frame(field))
            || ui.data(|d| {
                d.get_temp::<bool>(field.with("composing"))
                    .unwrap_or_default()
            })
        {
            return;
        }
        m.moved = false;
        ui.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::Escape) {
                m.dismissed = true;
            } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                m.moved = true;
                m.selected = (m.selected + 1) % m.ids.len();
            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                m.moved = true;
                m.selected = (m.selected + m.ids.len() - 1) % m.ids.len();
            }
        });
        if m.dismissed {
            ui.memory_mut(|mem| mem.request_focus(field));
        }
    }
}

impl Room {
    fn candidates(&self, query: &str, me: &str) -> Vec<String> {
        let query = fold(query);
        let mut recent = BTreeMap::new();
        for (i, msg) in self.messages.iter().rev().take(80).enumerate() {
            recent.entry(msg.sender.as_str()).or_insert(i);
        }
        let mut matches: Vec<_> = self
            .members
            .iter()
            .filter_map(|(id, member)| {
                if !member.joined || id == me {
                    return None;
                }
                let user = <&UserId>::try_from(id.as_str()).ok()?;
                let name = fold(&member.name);
                let login = fold(user.localpart());
                let rank =
                    if query.is_empty() || login.starts_with(&query) || name.starts_with(&query) {
                        0
                    } else if name.split_whitespace().any(|w| w.starts_with(&query)) {
                        1
                    } else if name.contains(&query) || fold(&id[1..]).contains(&query) {
                        2
                    } else {
                        return None;
                    };
                Some((
                    rank,
                    recent.get(id.as_str()).copied().unwrap_or(80),
                    name,
                    id,
                ))
            })
            .collect();
        matches.sort_unstable();
        matches
            .into_iter()
            .take(50)
            .map(|(_, _, _, id)| id.clone())
            .collect()
    }

    pub(super) fn mention_picker(
        &mut self,
        ui: &Ui,
        field: &Response,
        enter: bool,
        me: &str,
        avatars: &mut avatars::Cache,
        session: Option<&Session>,
        c: appearance::Colors,
    ) -> bool {
        self.mentions.reconcile(&self.draft);
        let inside = self.mentions.menu.as_ref().is_some_and(|m| {
            ui.input(|i| {
                (i.pointer.any_down() || i.pointer.any_released())
                    && i.pointer.interact_pos().is_some_and(|p| m.rect.contains(p))
            })
        });
        let mut state = TextEditState::load(ui.ctx(), field.id).unwrap_or_default();
        let Some((start, end)) = query(&self.draft, &state).filter(|(start, _)| {
            (field.has_focus() || inside)
                && !self.mentions.tags.iter().any(|t| t.range.contains(start))
        }) else {
            self.mentions.menu = None;
            return false;
        };
        let term = &self.draft[start + 1..end];
        let menu = &mut self.mentions.menu;
        if menu
            .as_ref()
            .is_none_or(|m| m.start != start || m.query != term)
        {
            if menu.is_none()
                && !self.mentions.loaded
                && let (Some(s), Some(id)) = (session, &self.id)
            {
                self.mentions.loaded = s.request(Command::MentionMembers(id.clone()));
            }
            *menu = Some(Menu {
                start,
                query: term.into(),
                ids: vec![],
                selected: 0,
                dismissed: false,
                dirty: true,
                moved: false,
                rect: Rect::NOTHING,
            });
        }
        let mut menu = menu.take().unwrap();
        if menu.dismissed {
            self.mentions.menu = Some(menu);
            return false;
        }
        if menu.dirty {
            menu.dirty = false;
            // A late member snapshot must not silently switch the highlighted person.
            let ids = self.candidates(term, me);
            menu.selected = menu
                .ids
                .get(menu.selected)
                .and_then(|current| ids.iter().position(|id| id == current))
                .unwrap_or(0);
            menu.ids = ids;
        }
        if menu.ids.is_empty() {
            self.mentions.menu = Some(menu);
            return false;
        }
        let mut pick = enter.then_some(menu.selected);
        let width = field.rect.width().clamp(210., 370.);
        let height = (field.rect.top() - 44.).clamp(52., 260.);
        let frame = Frame::popup(ui.style())
            .fill(c.base)
            .inner_margin(5)
            .corner_radius(16);
        let popup = egui::Popup::from_response(field)
            .id(field.id.with("mention-picker"))
            .open(true)
            .align(egui::RectAlign::TOP_START)
            .gap(16.)
            .width(width)
            .frame(frame)
            .layout(Layout::top_down(Align::Min))
            .show(|ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.;
                egui::ScrollArea::vertical()
                    .id_salt(&menu.query)
                    .max_height(height)
                    .show(ui, |ui| {
                        for (i, id) in menu.ids.iter().enumerate() {
                            let (rect, row) =
                                ui.allocate_exact_size(vec2(width, 52.), egui::Sense::click());
                            let active = menu.selected == i;
                            if active && menu.moved {
                                row.scroll_to_me(None);
                            }
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            if active || row.hovered() {
                                ui.painter().rect_filled(
                                    rect.shrink(1.),
                                    11,
                                    if row.hovered() { c.selected } else { c.soft },
                                );
                            }
                            let at = rect.left_center() + vec2(26., 0.);
                            let name = self.display(id);
                            if !avatars.paint(ui, at, self.sender_source(id), session) {
                                appearance::avatar(ui, at, name, false);
                            }
                            let mut text =
                                ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
                                    rect.min + vec2(54., 6.),
                                    rect.max - vec2(12., 2.),
                                )));
                            text.add(
                                egui::Label::new(
                                    RichText::new(name).strong().color(c.ink).size(14.),
                                )
                                .truncate()
                                .selectable(false)
                                .sense(egui::Sense::hover()),
                            );
                            text.add(
                                egui::Label::new(
                                    RichText::new(id)
                                        .color(if active { c.accent } else { c.dim })
                                        .size(12.),
                                )
                                .truncate()
                                .selectable(false)
                                .sense(egui::Sense::hover()),
                            );
                            if row
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                pick = Some(i);
                            }
                        }
                    });
            });
        if let Some(p) = popup {
            menu.rect = p.response.rect;
        }
        let Some(i) = pick else {
            self.mentions.menu = Some(menu);
            return false;
        };
        let id = &menu.ids[i];
        let Ok(user) = UserId::parse(id) else {
            return false;
        };
        let label = format!("@{}", self.display(id).trim_start_matches('@'));
        let cursor = self.draft[..start].chars().count() + label.chars().count() + 1;
        self.draft.replace_range(start..end, &format!("{label} "));
        self.mentions.reconcile(&self.draft);
        let at = self
            .mentions
            .tags
            .partition_point(|t| t.range.start < start);
        self.mentions.tags.insert(
            at,
            Tag {
                user,
                range: start..start + label.len(),
            },
        );
        self.mentions.previous.clone_from(&self.draft);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(cursor))));
        state.store(ui.ctx(), field.id);
        field.request_focus();
        ui.ctx().request_repaint();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tagged(text: &str) -> Draft {
        let tags = text
            .match_indices("@Иван")
            .map(|(start, label)| Tag {
                range: start..start + label.len(),
                user: UserId::parse("@ivan:example.org").unwrap(),
            })
            .collect();
        Draft {
            previous: text.into(),
            tags,
            ..Default::default()
        }
    }

    #[test]
    fn mention_edits_keep_only_untouched_labels() {
        let mut draft = tagged("Привет @Иван!");
        let (body, ids) = draft.message("👋 @Иван!");
        assert_eq!(&*body, "👋 @Иван!");
        assert_eq!(ids, ["@ivan:example.org"]);
        assert!(draft.message("👋 @Иваш!").1.is_empty());
        assert!(draft.message("👋 @Иван!").1.is_empty());
        assert!(tagged("@Иван").message("@Иванов").1.is_empty());
        assert!(tagged("@Иван").message("").1.is_empty());
    }

    #[test]
    fn mention_notifications_require_a_selection_and_ignore_literal_code() {
        for text in ["`@Иван`", "> @Иван", "[@Иван](https://example.org)"] {
            assert!(tagged(text).message(text).1.is_empty());
        }
        let text = "**@Иван** и @Иван";
        assert_eq!(tagged(text).message(text).1, ["@ivan:example.org"]);
        assert!(
            Draft::default()
                .message("[@Иван](https://matrix.to/#/@ivan:example.org)")
                .1
                .is_empty()
        );
        assert_eq!(
            &*formatting::Body::draft("[@Иван](https://example.org/)"),
            "@Иван (https://example.org/)"
        );
    }
}
