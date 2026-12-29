// SPDX-License-Identifier: GPL-3.0-or-later
use eframe::egui;
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    sync::{
        LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
};

// GNU gettext catalogs are embedded so switching languages neither
// changes the process locale nor requires system locale data.
use gettext::Catalog;

macro_rules! catalog {
    ($lang:literal) => {{
        static DATA: LazyLock<Catalog> = LazyLock::new(|| {
            Catalog::parse(&include_bytes!(concat!(env!("OUT_DIR"), "/", $lang, ".mo"))[..])
                .expect("msgfmt output")
        });
        &*DATA
    }};
}

pub fn gettext(key: &str) -> &str {
    let catalog = match code() {
        "en" => catalog!("en"),
        "de" => catalog!("de"),
        "es" => catalog!("es"),
        "fr" => catalog!("fr"),
        _ => return key,
    };
    catalog.gettext(key)
}

// Insert positional fields in a single pass. Matrix content may itself
// contain braces and must never be treated as a formatting template.
pub fn interpolate(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    use std::fmt::Write;
    let mut parts = template.split('{');
    let mut output = String::from(parts.next().unwrap());
    for part in parts {
        if let Some((number, rest)) = part.split_once('}')
            && let Ok(i) = number.parse::<usize>()
            && let Some(value) = args.get(i)
        {
            write!(output, "{value}{rest}").unwrap();
        } else {
            output.push('{');
            output.push_str(part);
        }
    }
    output
}

// Mark strings held in constant tables for translation at display time.
macro_rules! gettext_noop {
    ($key:literal) => {
        $key
    };
}

macro_rules! gettext {
    ($key:literal) => { crate::i18n::gettext($key) };
    ($key:literal, $($arg:expr),+ $(,)?) => {
        crate::i18n::interpolate(crate::i18n::gettext($key), &[$(&$arg),+])
    };
}

pub(crate) const LANGUAGES: [(&str, &str); 5] = [
    ("ru", "Русский"),
    ("en", "English"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("fr", "Français"),
];
const AUTO: usize = LANGUAGES.len();
static SYSTEM: LazyLock<usize> = LazyLock::new(|| {
    #[cfg(windows)]
    if let Some(locale) = crate::windows::locale() {
        return parse(&locale).unwrap_or(1);
    }
    detect(|name| env::var(name).ok())
});
#[cfg(not(test))]
static CHOICE: AtomicUsize = AtomicUsize::new(AUTO);
#[cfg(test)]
thread_local! { static CHOICE:AtomicUsize=const {AtomicUsize::new(0)}; }

fn choice() -> usize {
    #[cfg(test)]
    return CHOICE.with(|c| c.load(Ordering::Relaxed));
    #[cfg(not(test))]
    CHOICE.load(Ordering::Relaxed)
}
fn set(value: usize) {
    #[cfg(test)]
    CHOICE.with(|c| c.store(value, Ordering::Relaxed));
    #[cfg(not(test))]
    CHOICE.store(value, Ordering::Relaxed);
}
pub fn index() -> usize {
    match choice() {
        AUTO => *SYSTEM,
        i => i,
    }
}
pub fn code() -> &'static str {
    LANGUAGES[index()].0
}
fn parse(s: &str) -> Option<usize> {
    let tag = s.trim().split(['_', '-', '.', '@']).next()?;
    LANGUAGES
        .iter()
        .position(|(code, _)| code.eq_ignore_ascii_case(tag))
}
fn detect(get: impl Fn(&str) -> Option<String>) -> usize {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(&get)
        .find(|s| !s.trim().is_empty());
    let base = locale.as_deref().unwrap_or("");
    if matches!(base, "C" | "POSIX") {
        return 1;
    }
    get("LANGUAGE")
        .and_then(|list| list.split(':').find_map(parse))
        .or_else(|| parse(base))
        .unwrap_or(1)
}
fn load(path: &Path) -> usize {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| parse(&s))
        .unwrap_or(AUTO)
}
pub fn initialize() {
    set(crate::appearance::Appearance::path()
        .map(|p| load(&p.with_file_name("language")))
        .unwrap_or(AUTO));
}
fn save(path: &Path, value: usize) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    writeln!(file, "{}", LANGUAGES.get(value).map_or("auto", |l| l.0))?;
    file.persist(path)?;
    Ok(())
}
impl crate::Preview {
    pub fn language_picker(&mut self, ui: &mut egui::Ui, compact: bool) {
        let old = choice();
        let mut next = old;
        let auto = format!("{} · {}", gettext!("Системный"), LANGUAGES[*SYSTEM].1);
        let mut options = |ui: &mut egui::Ui| {
            ui.spacing_mut().interact_size.y = 30.;
            ui.selectable_value(&mut next, AUTO, &auto);
            for (i, (_, name)) in LANGUAGES.iter().enumerate() {
                ui.selectable_value(&mut next, i, *name);
            }
        };
        if compact {
            egui::ComboBox::from_id_salt("language")
                .selected_text(LANGUAGES[index()].1)
                .width(125.)
                .height(260.)
                .show_ui(ui, options)
                .response
                .on_hover_text(gettext!("Язык"));
        } else {
            options(ui);
        }
        if old != next {
            set(next);
            if self
                .config
                .as_ref()
                .is_none_or(|p| save(&p.with_file_name("language"), next).is_err())
            {
                self.notice.error(gettext!("Не удалось сохранить язык."));
            }
            crate::desktop::refresh_language();
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regional_locales_and_preference_order() {
        let resolve = |vars: &[(&str, &str)]| {
            detect(|key| {
                vars.iter()
                    .find(|(k, _)| *k == key)
                    .map(|p| p.1.to_string())
            })
        };
        assert_eq!(resolve(&[("LANG", "ru_RU.UTF-8")]), 0);
        assert_eq!(resolve(&[("LANG", "es-MX")]), 3);
        assert_eq!(
            resolve(&[("LANG", "en_US"), ("LC_MESSAGES", "de_AT@euro")]),
            2
        );
        assert_eq!(
            resolve(&[("LC_ALL", "fr_CA.UTF-8"), ("LC_MESSAGES", "ru")]),
            4
        );
        assert_eq!(resolve(&[("LANGUAGE", "ja:es_AR:ru"), ("LANG", "de")]), 3);
        assert_eq!(resolve(&[("LANG", "ja_JP")]), 1);
        assert_eq!(resolve(&[("LC_ALL", "C"), ("LANGUAGE", "ru")]), 1);
        assert_eq!(resolve(&[]), 1);
    }
    #[test]
    fn embedded_catalogs_and_local_preference() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("language");
        assert_eq!(load(&file), AUTO);
        for (i, label) in [
            "Войти",
            "Sign in",
            "Anmelden",
            "Iniciar sesión",
            "Se connecter",
        ]
        .iter()
        .enumerate()
        {
            save(&file, i).unwrap();
            set(load(&file));
            assert_eq!(gettext!("Войти"), *label);
            assert!(gettext!("Чат «{0}»", "{1}").contains("{1}"));
        }
        set(0);
        save(&file, AUTO).unwrap();
        assert_eq!(load(&file), AUTO);
        fs::write(&file, "invalid").unwrap();
        assert_eq!(load(&file), AUTO);
        assert_eq!(interpolate("{1} {0}", &[&"A", &"{0}"]), "{0} A");
    }
}
