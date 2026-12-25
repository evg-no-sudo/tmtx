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
type Decoded = (Load, Vec<u8>, Option<image::RgbaImage>);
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
    copying: Option<mpsc::Receiver<bool>>,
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
fn texture(ctx: &egui::Context, pixels: &image::RgbaImage) -> egui::TextureHandle {
    let limit = ctx.input(|i| i.max_texture_side) as u32;
    let scaled;
    let longest = pixels.width().max(pixels.height());
    let pixels = if longest > limit {
        scaled = image::imageops::thumbnail(
            pixels,
            (pixels.width() * limit / longest).max(1),
            (pixels.height() * limit / longest).max(1),
        );
        &scaled
    } else {
        pixels
    };
    ctx.load_texture(
        "matrix-picture",
        egui::ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            pixels.as_raw(),
        ),
        Default::default(),
    )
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
            } else if ui.is_rect_visible(ui.available_rect_before_wrap())
                && media.size.is_some_and(|n| n <= 8 * 1024 * 1024)
                && !self.skipped.contains(&key)
                && chosen.is_none()
            {
                *chosen = Some((msg.id.clone(), Goal::Inline));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if media.image && ui.small_button("Открыть").clicked() {
                *chosen = Some((msg.id.clone(), Goal::View));
            }
            if ui.small_button("Сохранить").clicked() {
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
        std::thread::spawn(move || {
            let pixels = decode(&bytes);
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
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        let ok = self.clipboard.as_mut().is_some_and(|c| {
            c.set_image(arboard::ImageData {
                width: img.width() as usize,
                height: img.height() as usize,
                bytes: std::borrow::Cow::Borrowed(img.as_raw()),
            })
            .is_ok()
        });
        if !ok && std::env::var_os("WAYLAND_DISPLAY").is_some() {
            let (tx, rx) = mpsc::channel();
            self.copying = Some(rx);
            let pixels = img.clone();
            std::thread::spawn(move || {
                let _ = tx.send(wayland_copy(&pixels).is_ok());
            });
        } else {
            *notice = copy_status(ok).into();
        }
    }
    pub fn show(&mut self, ctx: &egui::Context, notice: &mut String) {
        if let Some(rx) = &self.copying {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50))
                }
                result => {
                    *notice = copy_status(result.unwrap_or(false)).into();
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
                    if let Some(pixels) = pixels {
                        let factor = (330. / pixels.width() as f32)
                            .min(260. / pixels.height() as f32)
                            .min(1.);
                        let thumb = image::imageops::thumbnail(
                            &pixels,
                            ((pixels.width() as f32 * factor) as u32).max(1),
                            ((pixels.height() as f32 * factor) as u32).max(1),
                        );
                        if self.loaded.len() >= 12 {
                            self.loaded.pop_first();
                        }
                        self.loaded.insert(
                            load.key.clone(),
                            Picture {
                                mini: texture(ctx, &thumb),
                            },
                        );
                        if load.goal == Goal::View {
                            self.viewer = Some(Viewer {
                                key: load.key,
                                texture: texture(ctx, &pixels),
                                pixels: Arc::new(pixels),
                                bytes,
                                name: load.name,
                                zoom: 1.,
                                full: false,
                            });
                        } else if load.goal == Goal::Copy {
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
