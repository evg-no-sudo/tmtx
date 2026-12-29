// SPDX-License-Identifier: GPL-3.0-or-later
pub(crate) mod input;
mod player;
mod transcript;
mod viewer;
use super::*;
use network::{Job, MediaKind};
use std::{
    io::{Cursor, Write},
    path::Path,
    sync::{Arc, mpsc},
};
type Key = (Id, String);
#[derive(Clone, Copy, PartialEq)]
pub enum Goal {
    Inline,
    Poster,
    View,
    Save,
    Copy,
    Play(bool),
    Transcribe,
    Discard,
}

pub(super) fn file_row(
    ui: &mut egui::Ui,
    body: &str,
    rich: Option<&formatting::Display<'_>>,
    c: appearance::Colors,
) -> bool {
    ui.horizontal(|ui| {
        let rect = ui.allocate_space(egui::Vec2::splat(32.)).1;
        ui.painter()
            .circle_filled(rect.center(), 16., c.ink.gamma_multiply(0.10));
        let save = download_button(ui, rect, c, false);
        ui.vertical(|ui| emoji::body(ui, body, rich, c.ink));
        save
    })
    .inner
}

fn download_button(ui: &egui::Ui, rect: egui::Rect, c: appearance::Colors, overlay: bool) -> bool {
    use egui::{Color32, Shape, Stroke, vec2};
    let button = ui
        .interact(rect, ui.id().with("download"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(gettext!("Скачать файл"));
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, gettext!("Скачать файл"))
    });
    let p = ui.painter();
    let save = rect.center();
    let hover = button.hovered() || button.has_focus();
    let color = if overlay {
        p.circle_filled(
            save,
            16.,
            Color32::from_black_alpha(if hover { 190 } else { 135 }),
        );
        Color32::WHITE
    } else if hover {
        c.accent
    } else {
        c.ink
    };
    let stroke = Stroke::new(1.7, color);
    p.line_segment([save - vec2(0., 8.), save + vec2(0., 3.)], stroke);
    p.add(Shape::line(
        vec![
            save + vec2(-5., -2.),
            save + vec2(0., 3.),
            save + vec2(5., -2.),
        ],
        stroke,
    ));
    p.line_segment([save + vec2(-7., 7.), save + vec2(7., 7.)], stroke);
    button.clicked()
}

const THUMBNAILS: usize = 12;
const AUTO_BYTES: u64 = 8 * 1024 * 1024;

impl network::Media {
    // Layout must not depend on texture residency or untrusted pixel counts.
    pub(super) fn preview_slot(&self) -> Option<egui::Vec2> {
        if self.kind != MediaKind::Image || !self.size.is_some_and(|n| n <= AUTO_BYTES) {
            return None;
        }
        let (w, h) = self
            .dimensions
            .filter(|(w, h)| *w != 0 && *h != 0)
            .unwrap_or((300, 200));
        let size = egui::vec2(w as f32, h as f32);
        let scale = (330. / size.x).min(260. / size.y).min(1.);
        Some((size * scale).floor().max(egui::vec2(76., 48.)))
    }
}

struct Picture {
    last_visible: std::cell::Cell<u64>,
    mini: egui::TextureHandle,
}
struct Load {
    key: Key,
    goal: Goal,
    name: String,
}
struct Viewer {
    key: Key,
    texture: egui::TextureHandle,
    pixels: Arc<image::RgbaImage>,
    bytes: Vec<u8>,
    name: String,
    zoom: f32,
    pan: egui::Vec2,
    full: bool,
}
struct Prepared {
    mini: egui::ColorImage,
    full: Option<egui::ColorImage>,
    pixels: Option<image::RgbaImage>,
}
type Decoded = (Load, Vec<u8>, Option<Prepared>);
#[derive(Default)]
pub struct Gallery {
    transcript: transcript::Transcript,
    player: Option<player::Player>,
    loaded: BTreeMap<Key, Picture>,
    skipped: BTreeSet<Key>,
    request: Option<Load>,
    decode: Option<(Key, mpsc::Receiver<Decoded>)>,
    viewer: Option<Viewer>,
    save: Option<(Key, String, Vec<u8>)>,
    clipboard: Option<arboard::Clipboard>,
    exit_full: bool,
    copying: Option<mpsc::Receiver<(bool, Option<arboard::Clipboard>)>>,
    texture_limit: u32,
}

pub(super) fn decode(data: &[u8]) -> Option<image::RgbaImage> {
    let reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w > 16384 || h > 16384 || u64::from(w) * u64::from(h) > 24_000_000 {
        return None;
    }
    Some(image::load_from_memory(data).ok()?.into_rgba8())
}
fn prepare(pixels: image::RgbaImage, goal: Goal, limit: u32) -> Prepared {
    let scaled = |width: u32, height: u32| {
        let factor = (width as f64 / pixels.width() as f64)
            .min(height as f64 / pixels.height() as f64)
            .min(1.0);
        let convert = |p: &image::RgbaImage| {
            egui::ColorImage::from_rgba_unmultiplied(
                [p.width() as usize, p.height() as usize],
                p.as_raw(),
            )
        };
        if factor == 1.0 {
            return convert(&pixels);
        }
        let thumb = image::imageops::thumbnail(
            &pixels,
            ((pixels.width() as f64 * factor) as u32).max(1),
            ((pixels.height() as f64 * factor) as u32).max(1),
        );
        convert(&thumb)
    };
    let mini = scaled(330, 260);
    let full = (goal == Goal::View).then(|| scaled(limit, limit));
    Prepared {
        mini,
        full,
        pixels: (!matches!(goal, Goal::Inline | Goal::Poster)).then_some(pixels),
    }
}
fn save_to(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if !path.is_absolute() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?;
    tmp.write_all(data)?;
    tmp.persist_noclobber(path)?;
    Ok(())
}
fn save_path(name: &str) -> String {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let dir = ["Загрузки", "Downloads"]
        .into_iter()
        .map(|n| home.join(n))
        .find(|p| p.is_dir())
        .unwrap_or(home);
    dir.join(paste::safe_name(name)).display().to_string()
}

fn copy_status(ok: bool) -> &'static str {
    if ok {
        gettext!("Изображение скопировано")
    } else {
        gettext!("Не удалось скопировать изображение")
    }
}

fn wayland_copy(pixels: &image::RgbaImage) -> std::io::Result<()> {
    use image::ImageEncoder;
    use std::process::{Command, Stdio};
    let mut child = Command::new("/usr/bin/timeout")
        .args(["-k", "1", "8", "/usr/bin/wl-copy", "--type", "image/png"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let result = image::codecs::png::PngEncoder::new(child.stdin.take().unwrap()).write_image(
        pixels.as_raw(),
        pixels.width(),
        pixels.height(),
        image::ExtendedColorType::Rgba8,
    );
    if child.wait()?.success() && result.is_ok() {
        Ok(())
    } else {
        Err(std::io::Error::other("clipboard"))
    }
}

impl Gallery {
    pub fn speech_settings(&mut self, ui: &mut egui::Ui, notice: &mut dialogs::Notices) {
        self.transcript.settings(ui, notice);
    }
    pub fn stop_playback(&mut self) {
        self.player = None;
        if let Some(load) = &mut self.request
            && matches!(load.goal, Goal::Play(_))
        {
            load.goal = Goal::Discard;
        }
    }
    pub fn release_graphics(&mut self) {
        self.stop_playback();
        self.loaded.clear();
        self.skipped.clear();
        self.viewer = None;
        self.decode = None;
    }

    pub fn user_transfer(&self) -> bool {
        self.request
            .as_ref()
            .is_some_and(|load| !matches!(load.goal, Goal::Inline | Goal::Poster))
    }
    pub fn viewing(&self) -> bool {
        self.viewer.is_some()
    }
    pub fn busy(&self) -> bool {
        self.request.is_some() || self.decode.is_some()
    }
    pub fn clear(&mut self, room: &Id, event: Option<&str>) {
        let matches = |k: &Key| &k.0 == room && event.is_none_or(|e| e == k.1);
        if self.player.as_ref().is_some_and(|p| matches(&p.key)) {
            self.player = None;
        }
        self.transcript.clear(matches);
        self.loaded.retain(|k, _| !matches(k));
        self.skipped.retain(|k| !matches(k));
        if self.request.as_ref().is_some_and(|l| matches(&l.key)) {
            self.request = None
        }
        if self.decode.as_ref().is_some_and(|(k, _)| matches(k)) {
            self.decode = None
        }
        if self.viewer.as_ref().is_some_and(|v| matches(&v.key))
            && self.viewer.take().is_some_and(|v| v.full)
        {
            self.exit_full = true
        }
        if self.save.as_ref().is_some_and(|(k, _, _)| matches(k)) {
            self.save = None;
        }
    }
    pub fn begin(&mut self, id: &Id, msg: &Message, goal: Goal, session: &Session) {
        let Some(media) = &msg.media else { return };
        if self.busy() {
            return;
        }
        let key = (id.clone(), msg.id.clone());
        if goal == Goal::Transcribe && self.transcript.toggle(&key) {
            return;
        }
        let mut file = *media.clone();
        if goal == Goal::Poster {
            let Some(source) = file.poster.take() else {
                return;
            };
            file.source = *source;
            file.size = None;
        }
        if session.request(Command::Job(
            id.clone(),
            Job::Download(msg.id.clone(), file),
        )) {
            if matches!(goal, Goal::Play(_)) {
                self.player = None;
            }
            self.request = Some(Load {
                key,
                goal,
                name: media.name.clone(),
            });
        }
    }
    pub fn thumbnail_width(&self, id: &Id, msg: &Message) -> Option<f32> {
        let media = msg.media.as_ref().filter(|m| m.kind == MediaKind::Image)?;
        media.preview_slot().map(|size| size.x).or_else(|| {
            self.loaded
                .get(&(id.clone(), msg.id.clone()))
                .map(|p| p.mini.size_vec2().x)
        })
    }

    fn cache_mini(&mut self, ctx: &egui::Context, key: Key, mini: egui::TextureHandle) {
        if self.loaded.len() >= THUMBNAILS
            && !self.loaded.contains_key(&key)
            && let Some(old) = self
                .loaded
                .iter()
                .min_by_key(|(_, p)| p.last_visible.get())
                .map(|(key, _)| key.clone())
        {
            self.loaded.remove(&old);
        }
        self.skipped.remove(&key);
        self.loaded.insert(
            key,
            Picture {
                mini,
                last_visible: ctx.cumulative_frame_nr().into(),
            },
        );
    }

    fn can_load_preview(&self, ctx: &egui::Context, key: &Key) -> bool {
        // If every slot is on screen, don't continuously evict and download the same files.
        let frame = ctx.cumulative_frame_nr();
        !self.busy()
            && !self.skipped.contains(key)
            && (self.loaded.len() < THUMBNAILS
                || self
                    .loaded
                    .values()
                    .any(|p| p.last_visible.get().saturating_add(1) < frame))
    }

    pub fn inline(
        &self,
        ui: &mut egui::Ui,
        id: &Id,
        msg: &Message,
        chosen: &mut Option<(String, Goal)>,
        colors: appearance::Colors,
    ) {
        let Some(media) = &msg.media else { return };
        let key = (id.clone(), msg.id.clone());
        if media.kind.audio_or_video() {
            {
                self.playback_controls(ui, &key, media, chosen, colors);
                if media.kind == MediaKind::Voice {
                    self.transcript.inline(ui, &key, colors);
                }
            }
            return;
        }
        if media.kind != MediaKind::Image {
            return;
        }
        let pic = self.loaded.get(&key);
        if let Some(size) = media
            .preview_slot()
            .or_else(|| pic.map(|p| p.mini.size_vec2()))
        {
            let size = size * (ui.available_width() / size.x).clamp(0.01, 1.);
            let (r, image) = ui.allocate_exact_size(size, egui::Sense::click());
            let image = image.on_hover_cursor(egui::CursorIcon::ZoomIn);
            if ui.is_rect_visible(r) {
                if let Some(pic) = pic {
                    pic.last_visible.set(ui.ctx().cumulative_frame_nr());
                    let actual = pic.mini.size_vec2();
                    let fit = (r.width() / actual.x).min(r.height() / actual.y).min(1.);
                    egui::Image::new(&pic.mini)
                        .corner_radius(8)
                        .paint_at(ui, egui::Rect::from_center_size(r.center(), actual * fit));
                } else {
                    ui.painter().rect_filled(r, 8, colors.soft);
                    appearance::icon(ui, 10, r.center(), 22., colors.dim);
                    if chosen.is_none() && self.can_load_preview(ui.ctx(), &key) {
                        *chosen = Some((msg.id.clone(), Goal::Inline));
                    }
                }
            }
            let overlay = r.width() >= 72. && r.height() >= 44.;
            let save = if overlay {
                egui::Rect::from_center_size(
                    r.right_top() + egui::vec2(-21., 21.),
                    egui::Vec2::splat(32.),
                )
            } else {
                ui.allocate_space(egui::Vec2::splat(32.)).1
            };
            if download_button(ui, save, colors, overlay) {
                *chosen = Some((msg.id.clone(), Goal::Save));
            } else if image.clicked() {
                *chosen = Some((msg.id.clone(), Goal::View));
            }
            return;
        }
        // Large or unknown byte counts still require explicit user action.
        ui.horizontal(|ui| {
            let (r, view) = ui.allocate_exact_size(egui::Vec2::splat(32.), egui::Sense::click());
            let view = view
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(gettext!("Просмотреть изображение"));
            view.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    gettext!("Просмотреть изображение"),
                )
            });
            appearance::icon(
                ui,
                10,
                r.center(),
                22.,
                if view.hovered() {
                    colors.accent
                } else {
                    colors.ink
                },
            );
            if view.clicked() {
                *chosen = Some((msg.id.clone(), Goal::View));
            }
            let r = ui.allocate_space(egui::Vec2::splat(32.)).1;
            if download_button(ui, r, colors, false) {
                *chosen = Some((msg.id.clone(), Goal::Save));
            }
        });
    }
    pub fn data(&mut self, id: Id, event: String, bytes: Vec<u8>) {
        let Some(load) = self.request.take_if(|l| l.key.0 == id && l.key.1 == event) else {
            return;
        };
        if load.goal == Goal::Transcribe {
            self.transcript.receive(load.key, bytes);
            return;
        }
        if load.goal == Goal::Discard {
            return;
        }
        if let Goal::Play(video) = load.goal {
            self.player = Some(player::Player::start(load.key, bytes, video));
            return;
        }
        if load.goal == Goal::Save {
            self.save = Some((load.key, save_path(&load.name), bytes));
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.decode = Some((load.key.clone(), rx));
        let limit = self.texture_limit.clamp(1, 3072);
        std::thread::spawn(move || {
            let pixels = decode(&bytes).map(|p| prepare(p, load.goal, limit));
            let bytes = if load.goal == Goal::View {
                bytes
            } else {
                Vec::new()
            };
            let _ = tx.send((load, bytes, pixels));
        });
    }
    pub fn finished(
        &mut self,
        id: Id,
        event: String,
        ok: bool,
        notice: &mut crate::dialogs::Notices,
    ) {
        if !ok
            && self
                .request
                .as_ref()
                .is_some_and(|l| l.key.0 == id && l.key.1 == event)
        {
            let silent = self
                .request
                .take()
                .is_some_and(|r| matches!(r.goal, Goal::Poster | Goal::Discard));
            self.skipped.insert((id, event));
            if silent {
                return;
            }
            notice.error(gettext!(
                "Загрузка остановлена. Поддерживаются зашифрованные файлы до 24 МиБ."
            ));
        }
    }
    fn copy(&mut self, img: &Arc<image::RgbaImage>, notice: &mut crate::dialogs::Notices) {
        if self.copying.is_some() {
            return;
        }
        let mut clipboard = self.clipboard.take();
        let pixels = img.clone();
        let (tx, rx) = mpsc::channel();
        self.copying = Some(rx);
        notice.info(gettext!("Копирование…"));
        std::thread::spawn(move || {
            if clipboard.is_none() {
                clipboard = arboard::Clipboard::new().ok();
            }
            let ok = clipboard.as_mut().is_some_and(|c| {
                c.set_image(arboard::ImageData {
                    width: pixels.width() as usize,
                    height: pixels.height() as usize,
                    bytes: std::borrow::Cow::Borrowed(pixels.as_raw()),
                })
                .is_ok()
            }) || (std::env::var_os("WAYLAND_DISPLAY").is_some()
                && wayland_copy(&pixels).is_ok());
            let _ = tx.send((ok, clipboard));
        });
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        notice: &mut crate::dialogs::Notices,
        rooms: &[Room],
        session: Option<&Session>,
        c: appearance::Colors,
    ) {
        self.transcript.poll(ctx, notice, c);
        self.texture_limit = ctx.input(|i| i.max_texture_side) as u32;
        if let Some(rx) = &self.copying {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50))
                }
                result => {
                    let (ok, clipboard) = result.unwrap_or_default();
                    self.clipboard = clipboard;
                    if ok {
                        notice.info(copy_status(ok));
                    } else {
                        notice.error(copy_status(ok));
                    }
                    self.copying = None;
                }
            }
        }
        if std::mem::take(&mut self.exit_full) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        if let Some((_, rx)) = &self.decode {
            match rx.try_recv() {
                Ok((load, bytes, pixels)) => {
                    self.decode = None;
                    self.skipped.insert(load.key.clone());
                    if let Some(Prepared {
                        mini,
                        full,
                        mut pixels,
                    }) = pixels
                    {
                        self.cache_mini(
                            ctx,
                            load.key.clone(),
                            ctx.load_texture("matrix-thumb", mini, Default::default()),
                        );
                        if let Some(full) = full {
                            let Some(pixels) = pixels.take() else { return };
                            self.viewer = Some(Viewer {
                                key: load.key,
                                texture: ctx.load_texture(
                                    "matrix-picture",
                                    full,
                                    Default::default(),
                                ),
                                pixels: Arc::new(pixels),
                                bytes,
                                name: load.name,
                                zoom: 1.,
                                pan: egui::Vec2::ZERO,
                                full: self.viewer.as_ref().is_some_and(|v| v.full),
                            });
                        } else if let Some(pixels) = pixels {
                            self.copy(&Arc::new(pixels), notice);
                        }
                    } else if load.goal != Goal::Poster {
                        notice.error(gettext!("Не удалось показать изображение."));
                    }
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Disconnected) => self.decode = None,
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(32)),
            }
        }
        self.lightbox(ctx, rooms, session, notice);
        if let Some((_, path, data)) = &mut self.save {
            let mut close = false;
            let m = dialogs::sheet(ctx, "save", c).show(ctx, |ui| {
                ui.set_width(420.);
                dialogs::header(ui, 13, gettext!("Сохранить файл"), c);
                ui.label(gettext!("Полный путь · существующие файлы не заменяются"));
                signin::input(ui, path, gettext!("Полный путь"), 3, None, c);
                if dialogs::actions(ui, gettext!("Сохранить как"), !path.is_empty(), c)
                {
                    close = save_to(Path::new(path), data).is_ok();
                    if close {
                        notice.info(gettext!("Файл сохранён"));
                    } else {
                        notice.error(gettext!("Проверьте путь, права и наличие файла."));
                    }
                }
            });
            if close || m.should_close() {
                self.save = None;
            }
        }
    }
}
#[test]
#[cfg(unix)]
fn save_never_overwrites_or_follows_link() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("test");
    save_to(&target, b"one").unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    for p in [target.clone(), link] {
        assert!(save_to(&p, b"two").is_err());
    }
    assert_eq!(std::fs::read(target).unwrap(), b"one");
}

#[test]
fn unrelated_events_do_not_cancel_save() {
    let mut gallery = Gallery::default();
    let id = Preview::demo().rooms[0].id.clone().unwrap();
    gallery.save = Some(((id.clone(), "$a".into()), String::new(), vec![1]));
    gallery.clear(&id, Some("$b"));
    assert!(gallery.save.is_some());
    gallery.clear(&id, Some("$a"));
    assert!(gallery.save.is_none());
}

#[test]
fn inline_keeps_only_small_texture() {
    let p = prepare(image::RgbaImage::new(1920, 1080), Goal::Inline, 2048);
    assert_eq!(p.mini.size, [330, 185]);
    assert!(p.pixels.is_none() && p.full.is_none());
    let p = prepare(image::RgbaImage::new(1024, 512), Goal::View, 512);
    assert_eq!(p.full.unwrap().size, [512, 256]);
    assert_eq!(p.pixels.unwrap().dimensions(), (1024, 512));
}

#[test]
fn large_inline_decode_leaves_ui_free() {
    use image::ImageEncoder;
    let mut bytes = Vec::new();
    let raw = vec![200; 3840 * 2160 * 4];
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(&raw, 3840, 2160, image::ExtendedColorType::Rgba8)
        .unwrap();
    drop(raw);
    let id = Id::try_from("!media:example.org").unwrap();
    let key = (id.clone(), "$large".to_owned());
    let mut gallery = Gallery::default();
    gallery.request = Some(Load {
        key: key.clone(),
        goal: Goal::Inline,
        name: "test.png".into(),
    });
    assert!(!gallery.user_transfer());
    gallery.data(id, key.1.clone(), bytes);
    assert!(gallery.busy());
    let ctx = egui::Context::default();
    let mut notice = crate::dialogs::Notices::default();
    let mut frames = 0;
    let start = std::time::Instant::now();
    while gallery.busy() {
        let _ = ctx.run(Default::default(), |ctx| {
            gallery.show(
                ctx,
                &mut notice,
                &[],
                None,
                appearance::Appearance::default().colors(),
            );
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.label(gettext!("Открытый чат"));
            });
        });
        frames += 1;
        assert!(start.elapsed().as_secs() < 60);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(gallery.loaded.contains_key(&key));
    assert!(gallery.viewer.is_none() && notice.is_empty());
    println!(
        "4K inline preview: {frames} frames in {:?}",
        start.elapsed()
    );
}

#[cfg(test)]
impl Gallery {
    pub(super) fn test_thumbnail(&mut self, ctx: &egui::Context, id: Id, event: String) {
        let mini = ctx.load_texture(
            "portrait",
            egui::ColorImage::filled([181, 260], egui::Color32::BLUE),
            Default::default(),
        );
        self.cache_mini(ctx, (id, event), mini);
    }
    pub(super) fn test_viewer(&mut self, ctx: &egui::Context, id: Id, event: String) {
        self.viewer = Some(Viewer {
            key: (id, event),
            texture: ctx.load_texture(
                "fixture",
                egui::ColorImage::filled([800, 600], egui::Color32::BLUE),
                Default::default(),
            ),
            pixels: Arc::new(image::RgbaImage::new(800, 600)),
            bytes: vec![0, 1, 2],
            name: "test.png".into(),
            zoom: 1.,
            pan: egui::Vec2::ZERO,
            full: false,
        });
    }
}

#[test]
fn photo_download_does_not_open_preview() {
    use egui::{Event, Modifiers, PointerButton, vec2};
    let mut app = Preview::demo();
    let room = &mut app.rooms[0];
    let id = room.id.as_ref().unwrap();
    let msg = &mut room.messages[0];
    msg.media = Some(Box::new(network::Media {
        dimensions: None,
        waveform: Vec::new(),
        poster: None,
        name: "test.png".into(),
        kind: MediaKind::Image,
        duration: None,
        size: None,
        source: matrix_sdk::ruma::events::room::MediaSource::Plain("mxc://example.org/demo".into()),
    }));
    let ctx = egui::Context::default();
    app.media.test_thumbnail(&ctx, id.clone(), msg.id.clone());
    let frame = |events| {
        let mut chosen = None;
        let mut origin = egui::Pos2::ZERO;
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    origin = ui.cursor().min;
                    app.media
                        .inline(ui, id, msg, &mut chosen, app.appearance.colors());
                });
            },
        );
        (origin, chosen.map(|(_, g)| g))
    };
    let (origin, _) = frame(vec![]);
    for (offset, goal) in [(vec2(160., 21.), Goal::Save), (vec2(90., 120.), Goal::View)] {
        let pos = origin + offset;
        frame(vec![Event::PointerMoved(pos)]);
        let press = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![press(true)]);
        assert!(frame(vec![press(false)]).1 == Some(goal));
    }
}

#[test]
fn thumbnail_eviction_preserves_recently_visible_pictures_and_allows_reload() {
    let mut gallery = Gallery::default();
    let ctx = egui::Context::default();
    let room = Preview::demo().rooms[0].id.clone().unwrap();
    let key = |n: usize| (room.clone(), format!("$thumb{n:02}"));
    for i in 0..THUMBNAILS {
        gallery.test_thumbnail(&ctx, room.clone(), key(i).1);
    }
    assert!(!gallery.can_load_preview(&ctx, &key(THUMBNAILS)));
    for _ in 0..3 {
        let _ = ctx.run(Default::default(), |_| {});
    }
    gallery.loaded[&key(0)]
        .last_visible
        .set(ctx.cumulative_frame_nr());
    gallery.test_thumbnail(&ctx, room.clone(), key(THUMBNAILS).1);
    assert_eq!(gallery.loaded.len(), THUMBNAILS);
    assert!(gallery.loaded.contains_key(&key(0)));
    assert!(!gallery.loaded.contains_key(&key(1)));
    assert!(gallery.can_load_preview(&ctx, &key(1)));
}
