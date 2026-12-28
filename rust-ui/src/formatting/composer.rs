// SPDX-License-Identifier: GPL-3.0-or-later
use eframe::egui::{
    self, Id, Key, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};

struct Command(&'static str, &'static str, Key, bool, &'static str);
const COMMANDS: &[Command] = &[
    Command(gettext_noop!("Жирный"), "Ctrl+B", Key::B, false, "**"),
    Command(gettext_noop!("Курсив"), "Ctrl+I", Key::I, false, "__"),
    Command(gettext_noop!("Подчёркнутый"), "Ctrl+U", Key::U, false, "++"),
    Command(
        gettext_noop!("Зачёркнутый"),
        "Ctrl+Shift+S",
        Key::S,
        true,
        "~~",
    ),
    Command(
        gettext_noop!("Моноширинный"),
        "Ctrl+Shift+M",
        Key::M,
        true,
        "`",
    ),
    Command(
        gettext_noop!("Блок кода"),
        "Ctrl+Shift+D",
        Key::D,
        true,
        "```",
    ),
    Command(gettext_noop!("Спойлер"), "Ctrl+Shift+P", Key::P, true, "||"),
    Command(gettext_noop!("Цитата"), "Ctrl+Shift+Q", Key::Q, true, "> "),
    Command(gettext_noop!("Ссылка"), "Ctrl+K", Key::K, false, "["),
];

pub fn menu(ui: &mut Ui, id: Id, text: &mut String) {
    ui.menu_button(gettext!("Форматирование"), |ui| {
        for Command(name, keys, _, _, marker) in COMMANDS {
            if ui
                .add(egui::Button::new(crate::i18n::gettext(name)).shortcut_text(*keys))
                .clicked()
            {
                wrap(ui, id, text, marker);
                ui.close();
            }
        }
    });
}

pub fn shortcuts(ui: &Ui, id: Id, text: &mut String) {
    if !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    for Command(_, _, key, shift, marker) in COMMANDS {
        let modifiers = egui::Modifiers {
            shift: *shift,
            ..egui::Modifiers::COMMAND
        };
        if ui.input_mut(|i| i.consume_key(modifiers, *key)) {
            wrap(ui, id, text, marker);
            break;
        }
    }
}

fn wrap(ui: &Ui, id: Id, text: &mut String, marker: &str) {
    let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
    let n = text.chars().count();
    let (a, b) = state
        .cursor
        .char_range()
        .map(|r| {
            let [a, b] = r.sorted_cursors();
            (a.index.min(n), b.index.min(n))
        })
        .unwrap_or((n, n));
    let bytes = |i| text.char_indices().nth(i).map_or(text.len(), |(i, _)| i);
    let (start, end) = (bytes(a), bytes(b));
    let selected = &text[start..end];
    let (mut left, mut right) = match marker {
        "```" => ("```\n", "\n```"),
        "[" => ("[", "](https://)"),
        "> " => ("> ", ""),
        _ => (marker, marker),
    };
    let (from, to) = if marker == "> " {
        let insert = text[..start].rfind('\n').map_or(0, |i| i + 1);
        let lines = &text[insert..end];
        let remove =
            lines.starts_with("> ") && lines.split('\n').all(|line| line.starts_with("> "));
        let result = if remove {
            lines[2..].replace("\n> ", "\n")
        } else {
            format!("> {}", lines.replace('\n', "\n> "))
        };
        let pos = text[..insert].chars().count();
        let count = result.chars().count();
        text.replace_range(insert..end, &result);
        (if a == b { pos + count } else { pos }, pos + count)
    } else if marker != "[" && text[..start].ends_with(left) && text[end..].starts_with(right) {
        text.replace_range(end..end + right.len(), "");
        text.replace_range(start - left.len()..start, "");
        (a - left.len(), b - left.len())
    } else {
        if marker == "`" && selected.contains('\n') {
            left = "```\n";
            right = "\n```";
        }
        text.insert_str(end, right);
        text.insert_str(start, left);
        if marker == "[" && a != b {
            (b + 3, b + right.len())
        } else {
            (a + left.len(), b + left.len())
        }
    };
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(from),
        CCursor::new(to),
    )));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
}
