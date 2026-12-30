// SPDX-License-Identifier: GPL-3.0-or-later
mod engine;
use super::{Goal, Key};
use crate::{
    appearance::Colors,
    dialogs::{self, Notices},
};
use eframe::egui::{self, vec2};
use engine::Model;
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

struct Job {
    key: Key,
    model: Model,
    language: &'static str,
    progress: Arc<AtomicUsize>,
    worker: std::thread::JoinHandle<Result<String, &'static str>>,
}
struct Note {
    key: Key,
    text: String,
    open: bool,
}
#[derive(Default)]
pub(super) struct Transcript {
    model: Option<Model>,
    locale: Option<&'static str>,
    damaged: Option<Model>,
    language: Option<&'static str>,
    prompt: Option<(Key, Vec<u8>)>,
    job: Option<Job>,
    notes: VecDeque<Note>,
}

fn supported_languages(
    model: Model,
    ui: &'static str,
) -> impl Iterator<Item = (&'static str, &'static str)> + Clone {
    [
        ("ui", gettext!("Язык интерфейса")),
        ("auto", gettext!("Автоопределение")),
    ]
    .into_iter()
    .filter(move |(code, _)| *code != "ui" || resolve_language(model, "ui", ui) != "auto")
    .chain(
        crate::i18n::LANGUAGES
            .into_iter()
            .filter(move |(code, _)| model != Model::Tiny || matches!(*code, "en" | "ru")),
    )
    .chain((model == Model::Tiny).then_some(("uk", "Українська")))
}

fn resolve_language(model: Model, pref: &'static str, ui: &'static str) -> &'static str {
    let code = if pref == "ui" { ui } else { pref };
    if model == Model::Tiny && !matches!(code, "en" | "ru" | "uk") {
        "auto"
    } else {
        code
    }
}

impl Transcript {
    pub fn clear(&mut self, matches: impl Fn(&Key) -> bool) {
        self.notes.retain(|n| !matches(&n.key));
        self.prompt.take_if(|(k, _)| matches(k));
        self.job.take_if(|job| matches(&job.key));
    }

    fn model(&mut self) -> Model {
        let ui = crate::i18n::code();
        if self.locale != Some(ui) {
            self.locale = Some(ui);
            self.model = None;
            self.language = None;
            self.notes.clear();
        }
        *self.model.get_or_insert_with(Model::selected)
    }

    fn language(&mut self) -> &'static str {
        let model = self.model();
        *self.language.get_or_insert_with(|| {
            let pref = engine::preference(model.language_key()).or_else(|| {
                // Inherit an existing Russian speech choice even with a non-Russian UI.
                if model == Model::Tiny {
                    engine::preference("language").filter(|lang| lang == "ru")
                } else {
                    None
                }
            });
            supported_languages(model, crate::i18n::code())
                .find(|(code, _)| Some(*code) == pref.as_deref())
                .map_or("ui", |(code, _)| code)
        })
    }

    fn spoken_language(&mut self) -> &'static str {
        let pref = self.language();
        resolve_language(self.model.unwrap(), pref, crate::i18n::code())
    }

    pub fn settings(&mut self, ui: &mut egui::Ui, notice: &mut Notices) {
        let mut selected = self.model();
        ui.label(egui::RichText::new(gettext!("Распознавание речи")).strong());
        egui::ComboBox::from_id_salt("speech-model-choice")
            .width(ui.available_width())
            .selected_text(selected.label())
            .show_ui(ui, |ui| {
                for m in [Model::Tiny, Model::Base, Model::Small] {
                    if ui.selectable_label(selected == m, m.label()).clicked() {
                        if m.select().is_ok() {
                            if selected != m {
                                self.notes.clear();
                                self.language = None;
                            }
                            selected = m;
                            self.model = Some(m);
                        } else {
                            notice.error(gettext!("Не удалось сохранить выбор модели."));
                        }
                    }
                }
            });
        let model = selected;
        let current = self.language();
        let languages = supported_languages(model, crate::i18n::code());
        let current = if current == "ui" && self.spoken_language() == "auto" {
            "auto"
        } else {
            current
        };
        if model == Model::Tiny {
            ui.small(gettext!("TinyASR · Русский, английский, украинский"));
        }
        let label = languages
            .clone()
            .find(|(code, _)| *code == current)
            .unwrap()
            .1;
        ui.horizontal_wrapped(|ui| {
            ui.label(gettext!("Язык речи"));
            egui::ComboBox::from_id_salt("speech-language")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for (code, name) in languages {
                        if ui.selectable_label(current == code, name).clicked() {
                            if engine::save(model.language_key(), code).is_ok() {
                                if current != code {
                                    self.notes.clear();
                                }
                                // An unpinned model can change when Russian is selected.
                                // Resolve it now so the prompt and the next launch agree.
                                self.model = Some(Model::selected());
                                self.language = None;
                            } else {
                                notice.error(gettext!("Не удалось сохранить язык."));
                            }
                        }
                    }
                });
        });
        ui.small(gettext!("Модель загружается при первом использовании. Распознавание выполняется на этом компьютере."));
    }
    pub fn toggle(&mut self, key: &Key) -> bool {
        if let Some(note) = self.notes.iter_mut().find(|n| &n.key == key) {
            note.open = !note.open;
            return true;
        }
        self.job.is_some() || self.prompt.is_some()
    }
    pub fn receive(&mut self, key: Key, bytes: Vec<u8>) {
        let model = self.model();
        if self.damaged != Some(model) && model.installed() {
            self.start(key, bytes, false);
        } else {
            self.prompt = Some((key, bytes));
        }
    }

    fn start(&mut self, key: Key, bytes: Vec<u8>, download: bool) {
        let model = self.model();
        let progress = Arc::new(AtomicUsize::new(if download { 0 } else { 100 }));
        let meter = progress.clone();
        let language = self.spoken_language();
        let worker = std::thread::spawn(move || model.run(bytes, language, download, &meter));
        self.job = Some(Job {
            key,
            model,
            language,
            progress,
            worker,
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context, notice: &mut Notices, c: Colors) {
        if self.prompt.is_some() {
            let mut ok = false;
            let modal = dialogs::sheet(ctx, "speech-model", c).show(ctx, |ui| {
                ui.set_width(390.);
                dialogs::header(ui, 8, gettext!("Расшифровка голосовых"), c);
                self.settings(ui, notice);
                let model = self.model.unwrap();
                if self.damaged != Some(model) && model.installed() {
                    ok = dialogs::actions(ui, gettext!("Продолжить"), true, c);
                    return;
                }
                ui.label(gettext!(
                    "Загрузить модель с Hugging Face? Аудио и текст останутся на этом устройстве."
                ));
                ok = dialogs::actions(ui, gettext!("Загрузить"), true, c);
            });
            if ok {
                let (key, bytes) = self.prompt.take().unwrap();
                let m = self.model.unwrap();
                self.start(key, bytes, self.damaged == Some(m) || !m.installed());
            } else if modal.should_close() {
                self.prompt = None;
            }
        }
        let Some(job) = self.job.as_ref() else { return };
        if !job.worker.is_finished() {
            ctx.request_repaint_after(Duration::from_millis(120));
            return;
        }
        let job = self.job.take().unwrap();
        match job
            .worker
            .join()
            .unwrap_or(Err(gettext!("Не удалось распознать речь.")))
        {
            Ok(text) => {
                if self.damaged == Some(job.model) {
                    self.damaged = None;
                }
                if self.model() != job.model || self.spoken_language() != job.language {
                    return;
                }
                self.notes.push_back(Note {
                    key: job.key,
                    text,
                    open: true,
                });
                if self.notes.len() > 32 {
                    self.notes.pop_front();
                }
            }
            Err(error) => {
                if error == engine::BAD {
                    self.damaged = Some(job.model);
                }
                notice.error(crate::i18n::gettext(error))
            }
        }
        ctx.request_repaint();
    }

    pub fn icon(
        &self,
        ui: &egui::Ui,
        key: &Key,
        center: egui::Pos2,
        loading: bool,
        chosen: &mut Option<(String, Goal)>,
        c: Colors,
    ) {
        let open = self.notes.iter().any(|n| &n.key == key && n.open);
        let rect = egui::Rect::from_center_size(center, vec2(26., 26.));
        if loading || self.job.as_ref().is_some_and(|j| &j.key == key) {
            egui::Spinner::new()
                .color(c.accent)
                .paint_at(ui, rect.shrink(4.));
            return;
        }
        let enabled = self.job.is_none() || self.notes.iter().any(|n| &n.key == key);
        let label = if !enabled {
            gettext!("Идёт расшифровка другой записи")
        } else if open {
            gettext!("Скрыть расшифровку")
        } else {
            gettext!("Расшифровать голосовое сообщение")
        };
        let b = ui.interact(
            rect,
            ui.id().with(("transcript", key)),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        let color = if open || b.hovered() { c.accent } else { c.ink };
        let p = ui.painter();
        if open || b.hovered() {
            p.rect_filled(rect, 7, c.accent.gamma_multiply(0.16));
        }
        let stroke = egui::Stroke::new(1.6, color);
        for (x, h) in [(-9., 2.), (-6., 6.), (-3., 3.)] {
            p.line_segment([center + vec2(x, -h), center + vec2(x, h)], stroke);
        }
        p.line(
            vec![
                center + vec2(0., 6.),
                center + vec2(4.5, -6.),
                center + vec2(9., 6.),
            ],
            stroke,
        );
        p.line_segment([center + vec2(1.5, 2.), center + vec2(7.5, 2.)], stroke);
        if b.on_hover_cursor(if enabled {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::Wait
        })
        .on_hover_text(label)
        .clicked()
        {
            *chosen = Some((key.1.clone(), Goal::Transcribe));
        }
    }
    pub fn inline(&self, ui: &mut egui::Ui, key: &Key, c: Colors) {
        if let Some(job) = self.job.as_ref().filter(|j| &j.key == key) {
            let done = job.progress.load(Ordering::Relaxed);
            if done < 100 {
                ui.small(gettext!("Загрузка модели · {0} %", done));
            } else {
                ui.small(gettext!("Распознаём речь…"));
            }
        }
        if let Some(note) = self.notes.iter().find(|n| &n.key == key && n.open) {
            ui.separator();
            ui.add(egui::Label::new(&note.text).wrap().selectable(true));
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    c.dim,
                    egui::RichText::new(gettext!("Только для вас")).small(),
                );
                if ui.small_button(gettext!("Копировать")).clicked() {
                    ui.ctx().copy_text(note.text.clone());
                }
            });
        }
    }
}

#[test]
fn transcripts_are_bound_to_the_room_and_cleared_on_redaction() {
    let a: Key = ("!one:example.org".try_into().unwrap(), "$voice".into());
    let b: Key = ("!two:example.org".try_into().unwrap(), "$voice".into());
    let mut t = Transcript::default();
    t.notes.push_back(Note {
        key: a.clone(),
        text: "example".into(),
        open: true,
    });
    assert!(!t.toggle(&b));
    assert!(t.toggle(&a));
    assert!(!t.notes[0].open);
    assert!(t.toggle(&a));
    assert!(t.notes[0].open);
    t.clear(|key| key == &a);
    assert!(!t.toggle(&a));
    t.prompt = Some((a.clone(), vec![1, 2]));
    t.clear(|key| key == &a);
    assert!(t.prompt.is_none());
}

#[test]
fn language_selection_respects_the_installed_pack() {
    let codes = |model| {
        supported_languages(model, "ru")
            .map(|p| p.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(codes(Model::Tiny), ["ui", "auto", "ru", "en", "uk"]);
    assert!(!supported_languages(Model::Tiny, "de").any(|(code, _)| code == "ui" || code == "de"));
    assert_eq!(codes(Model::Base), codes(Model::Small));
    assert_ne!(Model::Base.language_key(), Model::Tiny.language_key());
    assert_eq!(resolve_language(Model::Tiny, "ui", "ru"), "ru");
    assert_eq!(resolve_language(Model::Tiny, "ui", "fr"), "auto");
    assert_eq!(resolve_language(Model::Tiny, "uk", "de"), "uk");
    assert_eq!(resolve_language(Model::Small, "ui", "de"), "de");
}
