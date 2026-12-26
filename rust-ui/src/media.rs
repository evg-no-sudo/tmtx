// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use network::Job;
use std::{
    io::{Cursor, Write},
    path::Path,
    sync::{Arc, mpsc},
};
type Key = (Id, String);
#[derive(Clone, Copy, PartialEq)]
pub enum Goal {
    Inline,
    View,
    Save,
    Copy,
}

struct Picture {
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

fn decode(data: &[u8]) -> Option<image::RgbaImage> {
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
        pixels: (goal != Goal::Inline).then_some(pixels),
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
    let home = std::env::var_os("HOME")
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
        "Изображение скопировано"
    } else {
        "Не удалось скопировать изображение"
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
    pub fn release_graphics(&mut self) {
        self.loaded.clear();
        self.skipped.clear();
        self.viewer = None;
        self.decode = None;
    }

    pub fn user_transfer(&self) -> bool {
        self.request
            .as_ref()
            .is_some_and(|load| load.goal != Goal::Inline)
    }
    pub fn busy(&self) -> bool {
        self.request.is_some() || self.decode.is_some()
    }
    pub fn clear(&mut self, room: &Id, event: Option<&str>) {
        let matches = |k: &Key| &k.0 == room && event.is_none_or(|e| e == k.1);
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
        if session.request(Command::Job(
            id.clone(),
            Job::Download(msg.id.clone(), *media.clone()),
        )) {
            self.request = Some(Load {
                key,
                goal,
                name: media.name.clone(),
            });
        }
    }
    pub fn thumbnail_width(&self, id: &Id, msg: &Message) -> Option<f32> {
        msg.media.as_ref().filter(|m| m.image)?;
        self.loaded
            .get(&(id.clone(), msg.id.clone()))
            .map(|p| p.mini.size_vec2().x)
    }
    pub fn inline(
        &self,
        ui: &mut egui::Ui,
        id: &Id,
        msg: &Message,
        chosen: &mut Option<(String, Goal)>,
    ) {
        let Some(media) = &msg.media else { return };
        let key = (id.clone(), msg.id.clone());
        if media.image {
            if let Some(pic) = self.loaded.get(&key) {
                if ui
                    .add(
                        egui::Image::new(&pic.mini)
                            .max_width(ui.available_width())
                            .corner_radius(8)
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::ZoomIn)
                    .clicked()
                {
                    *chosen = Some((msg.id.clone(), Goal::View));
                }
            } else if ui.is_rect_visible(egui::Rect::from_min_size(
                ui.cursor().min,
                egui::vec2(ui.available_width(), 260.),
            )) && media.size.is_some_and(|n| n <= 8 * 1024 * 1024)
                && !self.skipped.contains(&key)
                && chosen.is_none()
            {
                *chosen = Some((msg.id.clone(), Goal::Inline));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if media.image && ui.button("Открыть").clicked() {
                *chosen = Some((msg.id.clone(), Goal::View));
            }
            if ui.button("Сохранить").clicked() {
                *chosen = Some((msg.id.clone(), Goal::Save));
            }
        });
    }
    pub fn data(&mut self, id: Id, event: String, bytes: Vec<u8>) {
        let Some(load) = self.request.take_if(|l| l.key.0 == id && l.key.1 == event) else {
            return;
        };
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
    pub fn finished(&mut self, id: Id, event: String, ok: bool, notice: &mut String) {
        if !ok
            && self
                .request
                .as_ref()
                .is_some_and(|l| l.key.0 == id && l.key.1 == event)
        {
            self.request = None;
            self.skipped.insert((id, event));
            *notice = "Загрузка остановлена. Поддерживаются зашифрованные файлы до 24 МиБ.".into();
        }
    }
    fn copy(&mut self, img: &Arc<image::RgbaImage>, notice: &mut String) {
        if self.copying.is_some() {
            return;
        }
        let mut clipboard = self.clipboard.take();
        let pixels = img.clone();
        let (tx, rx) = mpsc::channel();
        self.copying = Some(rx);
        *notice = "Копирование…".into();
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
    pub fn show(&mut self, ctx: &egui::Context, notice: &mut String) {
        self.texture_limit = ctx.input(|i| i.max_texture_side) as u32;
        if let Some(rx) = &self.copying {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50))
                }
                result => {
                    let (ok, clipboard) = result.unwrap_or_default();
                    self.clipboard = clipboard;
                    *notice = copy_status(ok).into();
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
                        if self.loaded.len() >= 12 {
                            self.loaded.pop_first();
                        }
                        self.loaded.insert(
                            load.key.clone(),
                            Picture {
                                mini: ctx.load_texture("matrix-thumb", mini, Default::default()),
                            },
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
                                full: false,
                            });
                        } else if let Some(pixels) = pixels {
                            self.copy(&Arc::new(pixels), notice);
                        }
                    } else {
                        *notice = "Не удалось показать изображение.".into();
                    }
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Disconnected) => self.decode = None,
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(32)),
            }
        }
        if let Some(mut view) = self.viewer.take() {
            let mut close = false;
            let mut save = false;
            let modal = egui::Modal::new("picture".into()).show(ctx, |ui| {
                let size = ctx.screen_rect().size() - egui::vec2(50., 110.);
                ui.set_width(size.x);
                ui.set_height(size.y + 44.);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("−").clicked() {
                        view.zoom *= 0.8;
                    }
                    if ui.button("+").clicked() {
                        view.zoom *= 1.25;
                    }
                    if ui.button("По размеру").clicked() {
                        view.zoom = 1.;
                    }
                    if ui
                        .button(if view.full {
                            "В окно"
                        } else {
                            "На весь экран"
                        })
                        .clicked()
                    {
                        view.full = !view.full;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(view.full));
                    }
                    if ui.button("Копировать").clicked() {
                        self.copy(&view.pixels, notice);
                    }
                    save = ui.button("Сохранить").clicked();
                    close = ui.button("Закрыть").clicked();
                });
                view.zoom = (view.zoom * ctx.input(|i| i.zoom_delta())).clamp(0.1, 16.);
                let native = view.texture.size_vec2();
                let scale = (size.x / native.x).min(size.y / native.y).min(1.) * view.zoom;
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .max_height(size.y)
                    .min_scrolled_height(size.y)
                    .show(ui, |ui| {
                        let target = native * scale;
                        let (_, r) = ui.allocate_space(size.max(target));
                        let image = egui::Rect::from_center_size(r.center(), target);
                        ui.painter().image(
                            view.texture.id(),
                            image,
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                            egui::Color32::WHITE,
                        );
                    });
            });
            if save || close || modal.should_close() {
                if view.full {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
                if save {
                    self.save = Some((view.key, save_path(&view.name), view.bytes));
                }
            } else {
                self.viewer = Some(view);
            }
        }
        if let Some((_, path, data)) = &mut self.save {
            let mut close = false;
            let m = egui::Modal::new("save".into()).show(ctx, |ui| {
                ui.heading("Сохранить файл");
                ui.label("Полный путь · существующие файлы не заменяются");
                ui.add(egui::TextEdit::singleline(path).desired_width(410.));
                ui.horizontal(|ui| {
                    if ui.button("Сохранить как").clicked() {
                        close = save_to(Path::new(path), data).is_ok();
                        *notice = if close {
                            "Файл сохранён"
                        } else {
                            "Проверьте путь, права и наличие файла."
                        }
                        .into();
                    }
                    close |= ui.button("Отмена").clicked();
                });
                if notice.starts_with("Проверьте путь") {
                    ui.label(notice.as_str());
                }
            });
            if close || m.should_close() {
                self.save = None;
            }
        }
    }
}
#[test]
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
    let mut notice = String::new();
    let mut frames = 0;
    let start = std::time::Instant::now();
    while gallery.busy() {
        let _ = ctx.run(Default::default(), |ctx| {
            gallery.show(ctx, &mut notice);
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.label("Открытый чат");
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
        self.loaded.insert((id, event), Picture { mini });
    }
}
