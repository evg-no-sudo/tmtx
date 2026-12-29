// SPDX-License-Identifier: GPL-3.0-or-later
use crate::network::{Command, Id, Session, Upload};
use eframe::egui;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::{
    io::{Cursor, Read},
    path::PathBuf,
    sync::mpsc,
};
const LIMIT: usize = 24 * 1024 * 1024;
const MAX_FILES: usize = 8;
const LARGE: &str = gettext_noop!("До 8 файлов и 24 МиБ за одну отправку.");
const INVALID: &str = gettext_noop!("Нужен обычный локальный файл без символических ссылок.");
const IMAGE: &str = gettext_noop!("Не удалось прочитать изображение. Максимум 24 млн пикселей.");
type Result<T> = std::result::Result<T, &'static str>;

struct Item {
    file: Upload,
    preview: Option<egui::ColorImage>,
    texture: Option<egui::TextureHandle>,
    path: Option<PathBuf>,
}

fn valid_size(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= 16384 && h <= 16384 && u64::from(w) * u64::from(h) <= 24_000_000
}

fn media_mime(name: &str, data: &[u8]) -> mime::Mime {
    let ext = name
        .rsplit_once('.')
        .map(|(_, s)| s.to_ascii_lowercase())
        .unwrap_or_default();
    let kind = match ext.as_str() {
        "wav" if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE") => "audio/wav",
        "mp3" if data.starts_with(b"ID3") || matches!(data,[0xff,b,..] if b&0xe0==0xe0) => {
            "audio/mpeg"
        }
        "ogg" | "opus" | "oga" if data.starts_with(b"OggS") => "audio/ogg",
        "flac" if data.starts_with(b"fLaC") => "audio/flac",
        "m4a" if data.get(4..8) == Some(b"ftyp") => "audio/mp4",
        "mp4" | "m4v" if data.get(4..8) == Some(b"ftyp") => "video/mp4",
        "webm" if data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) => "video/webm",
        "mov" if data.get(4..8) == Some(b"ftyp") => "video/quicktime",
        _ => return mime::APPLICATION_OCTET_STREAM,
    };
    kind.parse().expect("static media type")
}

fn item(name: String, bytes: Vec<u8>, path: Option<PathBuf>) -> Result<Item> {
    if bytes.len() > LIMIT {
        return Err(crate::i18n::gettext(LARGE));
    }
    let mut mime = media_mime(&name, &bytes);
    let mut dimensions = None;
    let mut preview = None;
    if let Ok(format @ (image::ImageFormat::Png | image::ImageFormat::Jpeg)) =
        image::guess_format(&bytes)
    {
        let size = image::ImageReader::with_format(Cursor::new(&bytes), format)
            .into_dimensions()
            .map_err(|_| crate::i18n::gettext(IMAGE))?;
        if !valid_size(size.0, size.1) {
            return Err(crate::i18n::gettext(IMAGE));
        }
        let img = image::load_from_memory_with_format(&bytes, format)
            .map_err(|_| crate::i18n::gettext(IMAGE))?;
        let img = img.thumbnail(300, 160).to_rgba8();
        preview = Some(egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        ));
        dimensions = Some(size);
        mime = if format == image::ImageFormat::Png {
            mime::IMAGE_PNG
        } else {
            mime::IMAGE_JPEG
        };
    }
    Ok(Item {
        file: Upload {
            name,
            data: bytes.into(),
            mime,
            dimensions,
            voice: None,
        },
        preview,
        texture: None,
        path,
    })
}

fn files(paths: Vec<PathBuf>) -> Result<Vec<Item>> {
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err(crate::i18n::gettext(LARGE));
    }
    let mut left = LIMIT;
    let mut items = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(crate::i18n::gettext(INVALID))?
            .to_string();
        if !path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            || path.to_string_lossy().chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            || !path
                .symlink_metadata()
                .map_err(|_| crate::i18n::gettext(INVALID))?
                .is_file()
        {
            return Err(crate::i18n::gettext(INVALID));
        }
        let f = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags({
                #[cfg(unix)]
                {
                    libc::O_NOFOLLOW | libc::O_NONBLOCK
                }
                #[cfg(windows)]
                {
                    0x00200000
                } // FILE_FLAG_OPEN_REPARSE_POINT
            })
            .open(&path)
            .map_err(|_| crate::i18n::gettext(INVALID))?;
        let meta = f.metadata().map_err(|_| crate::i18n::gettext(INVALID))?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(crate::i18n::gettext(INVALID));
        }
        if meta.len() > left as u64 {
            return Err(crate::i18n::gettext(LARGE));
        }
        let mut bytes = Vec::new();
        f.take(left as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| crate::i18n::gettext(INVALID))?;
        if bytes.len() as u64 != meta.len() {
            return Err(crate::i18n::gettext(INVALID));
        }
        left -= bytes.len();
        items.push(item(name, bytes, Some(path))?);
    }
    Ok(items)
}
pub enum Source {
    Clipboard(Option<String>),
    Dropped(Vec<PathBuf>),
    Media,
    File,
}

#[cfg(unix)]
const PICKER_ERROR: &str =
    gettext_noop!("Не удалось открыть окно выбора файлов. Перетащите файлы в чат.");
#[cfg(unix)]
const MEDIA_FILTER: &str =
    "*.png *.PNG *.jpg *.JPG *.jpeg *.JPEG *.mp4 *.MP4 *.m4v *.M4V *.webm *.WEBM *.mov *.MOV";

#[cfg(windows)]
fn pick(media: bool) -> Result<Contents> {
    match crate::windows::attachments(media) {
        Some(paths) => files(paths).map(Contents::Items),
        None => Ok(Contents::Cancelled),
    }
}
#[cfg(unix)]
fn pick(media: bool) -> Result<Contents> {
    let title = if media {
        gettext!("Фото или видео")
    } else {
        gettext!("Файл")
    };
    let mut picker = std::process::Command::new("/usr/bin/zenity");
    picker
        .args([
            "--file-selection",
            "--multiple",
            "--separator=//",
            "--title",
            title,
        ])
        .env("LANGUAGE", crate::i18n::code());
    if media {
        picker.arg(format!("--file-filter={title} | {MEDIA_FILTER}"));
    }
    let out = picker
        .output()
        .map_err(|_| crate::i18n::gettext(PICKER_ERROR))?;
    match out.status.code() {
        Some(0) => selected_files(&out.stdout),
        Some(1) => Ok(Contents::Cancelled),
        _ => Err(crate::i18n::gettext(PICKER_ERROR)),
    }
}

#[cfg(unix)]
fn selected_files(output: &[u8]) -> Result<Contents> {
    let s = std::str::from_utf8(output).map_err(|_| crate::i18n::gettext(INVALID))?;
    // Two slashes cannot occur inside a local filename. Leave spaces and
    // other filename characters intact for the same checks as a drop.
    let paths = s
        .strip_suffix('\n')
        .unwrap_or(s)
        .split("//")
        .map(PathBuf::from)
        .collect();
    files(paths).map(Contents::Items)
}

enum Contents {
    Cancelled,
    Text(String),
    Items(Vec<Item>),
}
// Some Wayland compositors expose neither data-control nor an X11 bridge.
// Only invoked on an explicit paste, off the UI thread.
fn wayland_read(mime: &str) -> Option<Vec<u8>> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("/usr/bin/timeout")
        .args([
            "-k",
            "1",
            "4",
            "/usr/bin/wl-paste",
            "--no-newline",
            "--type",
            mime,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut data = Vec::new();
    let result = child
        .stdout
        .take()?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut data);
    let status = child.wait().ok()?;
    (status.success() && result.is_ok() && !data.is_empty()).then_some(data)
}

fn uri_files(list: &str) -> Result<Contents> {
    let paths = list
        .lines()
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .map(|s| {
            let url = url::Url::parse(s).map_err(|_| crate::i18n::gettext(INVALID))?;
            if url.scheme() != "file" || url.query().is_some() || url.fragment().is_some() {
                return Err(crate::i18n::gettext(INVALID));
            }
            url.to_file_path()
                .map_err(|_| crate::i18n::gettext(INVALID))
        })
        .collect::<Result<Vec<_>>>()?;
    files(paths).map(Contents::Items)
}

fn wayland_clipboard(text: Option<String>) -> Result<Contents> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        if let Some(data) = wayland_read("text/uri-list") {
            return uri_files(
                std::str::from_utf8(&data).map_err(|_| crate::i18n::gettext(INVALID))?,
            );
        }
        if let Some(data) = wayland_read("image/png") {
            let image = item(gettext!("Снимок.png").into(), data, None)?;
            if image.file.mime != mime::IMAGE_PNG {
                return Err(crate::i18n::gettext(IMAGE));
            }
            return Ok(Contents::Items(vec![image]));
        }
        if text.is_none() {
            if let Some(data) = wayland_read("text/plain") {
                if data.len() > LIMIT {
                    return Err(crate::i18n::gettext(LARGE));
                }
                return String::from_utf8(data)
                    .map(Contents::Text)
                    .map_err(|_| crate::i18n::gettext(INVALID));
            }
        }
    }
    text.map(Contents::Text)
        .ok_or(gettext!("Буфер обмена недоступен."))
}

#[test]
fn uri_list_accepts_local_files_only() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("файл 1.txt");
    std::fs::write(&p, b"data").unwrap();
    assert!(
        uri_files(&format!(
            "# list\r\n{}\r\n",
            url::Url::from_file_path(p).unwrap()
        ))
        .is_ok()
    );
    assert!(uri_files("file://remote/tmp/file").is_err());
    assert!(uri_files("https://example.org").is_err());
}
fn clipboard(text: Option<String>) -> Result<Contents> {
    let mut cb = match arboard::Clipboard::new() {
        Ok(c) => c,
        Err(_) => return wayland_clipboard(text),
    };
    if let Ok(paths) = cb.get().file_list() {
        if !paths.is_empty() {
            return files(paths).map(Contents::Items);
        }
    }
    if let Ok(img) = cb.get_image() {
        use image::ImageEncoder;
        let (w, h) = (img.width as u32, img.height as u32);
        if !valid_size(w, h) {
            return Err(crate::i18n::gettext(IMAGE));
        }
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&img.bytes, w, h, image::ExtendedColorType::Rgba8)
            .map_err(|_| crate::i18n::gettext(IMAGE))?;
        return Ok(Contents::Items(vec![item(
            gettext!("Снимок.png").into(),
            png,
            None,
        )?]));
    }
    text.or_else(|| cb.get_text().ok())
        .map(Contents::Text)
        .ok_or(gettext!("В буфере нет текста, PNG или локальных файлов."))
}

#[derive(Default)]
pub struct Paste {
    reading: Option<(Id, mpsc::Receiver<Result<Contents>>)>,
    pending: Option<(Id, Vec<Item>)>,
    sending: bool,
}
impl Paste {
    pub fn confirming(&self) -> bool {
        self.pending.is_some()
    }
    pub fn queue_voice(&mut self, session: &Session, id: Id, clip: Upload) -> bool {
        if self.busy()
            || self.pending.is_some()
            || !session.request(Command::Upload(id.clone(), vec![clip.clone()]))
        {
            return false;
        }
        self.sending = true;
        self.pending = Some((
            id,
            vec![Item {
                file: clip,
                preview: None,
                texture: None,
                path: None,
            }],
        ));
        true
    }
    pub fn release_graphics(&mut self) {
        if let Some((_, items)) = &mut self.pending {
            for item in items {
                item.texture = None;
            }
        }
    }

    pub fn busy(&self) -> bool {
        self.sending || self.reading.is_some()
    }
    pub fn complete(&mut self, room: &Id, n: usize, notice: &mut crate::dialogs::Notices) {
        let Some((id, items)) = &mut self.pending else {
            return;
        };
        if id != room || !self.sending {
            return;
        }
        self.sending = false;
        items.drain(..n.min(items.len()));
        if items.is_empty() {
            self.pending = None;
        } else {
            notice.error(gettext!(
                "В очередь добавлено вложений — {0}. Повторите попытку для оставшихся.",
                n
            ));
        }
    }
    pub fn start(&mut self, ctx: &egui::Context, id: Id, source: Source) {
        if self.reading.is_some() || self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.reading = Some((id, rx));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = match source {
                Source::Clipboard(text) => clipboard(text),
                Source::Dropped(paths) => files(paths).map(Contents::Items),
                Source::Media => pick(true),
                Source::File => pick(false),
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn input(
        &mut self,
        ui: &mut egui::Ui,
        id: &Id,
        field: egui::Id,
        notice: &mut crate::dialogs::Notices,
    ) {
        let focus = ui.memory(|m| m.has_focus(field));
        let mut paste = false;
        let mut text = None;
        let mut paths = None;
        ui.input_mut(|i| {
            if !i.raw.dropped_files.is_empty() {
                paths = Some(
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|f| f.path.clone())
                        .collect(),
                );
            }
            if !focus || self.sending {
                return;
            }
            i.events.retain(|e| {
                match e {
                    egui::Event::Paste(s) => {
                        if s.starts_with('/')
                            || s.starts_with("file:")
                            || s.starts_with("copy\n")
                            || s.starts_with("cut\n")
                        {
                            paste = true;
                            text = Some(s.clone());
                            return false;
                        }
                    }
                    egui::Event::Key {
                        key: egui::Key::Paste,
                        pressed: true,
                        ..
                    } => {
                        paste = true;
                        return false;
                    }
                    egui::Event::Key {
                        key: egui::Key::Insert,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.shift => {
                        paste = true;
                        return false;
                    }
                    _ => (),
                }
                true
            });
        });
        if let Some(paths) = paths {
            self.start(ui.ctx(), id.clone(), Source::Dropped(paths));
        } else if paste {
            self.start(ui.ctx(), id.clone(), Source::Clipboard(text));
        }
        if let Some((owner, rx)) = &self.reading {
            if owner != id {
                self.reading = None;
                return;
            }
            let res = match rx.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err(gettext!("Ошибка чтения буфера.")),
            };
            self.reading = None;
            match res {
                Ok(Contents::Text(text)) if focus => {
                    ui.input_mut(|i| i.events.push(egui::Event::Paste(text)))
                }
                Ok(Contents::Text(_) | Contents::Cancelled) => (),
                Ok(Contents::Items(items)) => self.pending = Some((id.clone(), items)),
                Err(msg) => notice.error(msg),
            }
        }
    }

    pub fn dialog(
        &mut self,
        ctx: &egui::Context,
        room: Option<&Id>,
        title: &str,
        session: &Session,
        can_queue: bool,
        notice: &mut crate::dialogs::Notices,
        c: crate::appearance::Colors,
    ) {
        let Some((id, items)) = &mut self.pending else {
            return;
        };
        if Some(&*id) != room && !self.sending {
            self.pending = None;
            return;
        }
        if self.sending {
            return;
        }
        let sheet = crate::dialogs::sheet(ctx, "upload", c);
        // Only a previously visible confirmation may accept Enter. Never let
        // the keystroke that closed a file picker also submit the files.
        let was_open = ctx.memory(|m| m.top_modal_layer()) == Some(sheet.area.layer());
        let modal = sheet.show(ctx, |ui| {
            ui.set_width(420.);
            crate::dialogs::header(ui, 14, gettext!("Отправить вложения?"), c);
            ui.add(egui::Label::new(gettext!("Чат «{0}»", title)).truncate())
                .on_hover_text(title);
            ui.add(egui::Label::new(id.as_str()).truncate())
                .on_hover_text(id.as_str());
            ui.label(gettext!("Текст черновика останется в поле ввода."));
            egui::ScrollArea::vertical()
                .max_height((ctx.screen_rect().height() - 295.).max(95.))
                .show(ui, |ui| {
                    for it in items.iter_mut() {
                        ui.separator();
                        if let Some(img) = it.preview.take() {
                            it.texture = Some(ctx.load_texture("preview", img, Default::default()))
                        }
                        if let Some(t) = &it.texture {
                            ui.image(t);
                        }
                        ui.strong(&it.file.name);
                        if let Some(path) = &it.path {
                            ui.add(egui::Label::new(path.display().to_string()).wrap());
                        }
                        ui.small(gettext!("{0} байт", it.file.data.len()));
                    }
                });
            crate::dialogs::actions(ui, gettext!("Отправить вложения"), can_queue, c)
        });
        if modal.should_close() {
            self.pending = None;
            return;
        }
        let enter = was_open && modal.is_top_modal && !modal.any_popup_open
            && ctx.input_mut(|input| {
                let plain = input.events.iter().any(|event| matches!(event,
                    egui::Event::Key { key: egui::Key::Enter, pressed: true, repeat: false, modifiers, .. } if modifiers.is_none()
                ));
                plain && input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
            });
        if can_queue && (modal.inner || enter) {
            self.sending = session.request(Command::Upload(
                id.clone(),
                items.iter().map(|it| it.file.clone()).collect(),
            ));
            if !self.sending {
                notice.error(gettext!("Очередь занята. Повторите попытку."));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_video_mime_requires_container_signature() {
        for (name, data, mime) in [
            ("a.WAV", &b"RIFF....WAVE"[..], "audio/wav"),
            ("b.webm", &[0x1a, 0x45, 0xdf, 0xa3], "video/webm"),
            ("c.mp4", b"....ftyp", "video/mp4"),
            ("d.ogg", b"OggS", "audio/ogg"),
            ("fake.mp4", b"plain", "application/octet-stream"),
        ] {
            assert_eq!(
                item(name.into(), data.to_vec(), None)
                    .unwrap()
                    .file
                    .mime
                    .as_ref(),
                mime
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn picker_keeps_spaces_pipes_and_non_ascii_names_in_multiple_files() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("отчёт | 1.txt");
        let second = dir.path().join("image.png");
        std::fs::write(&first, b"report").unwrap();
        std::fs::write(&second, include_bytes!("../icon.png")).unwrap();
        let output = format!("{}//{}\n", first.display(), second.display());
        let Contents::Items(items) = selected_files(output.as_bytes()).unwrap() else {
            panic!()
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].file.name, "отчёт | 1.txt");
        assert!(items[1].preview.is_some());
        assert!(selected_files(b"relative.txt\n").is_err());
    }
    #[test]
    fn files_are_snapshots_and_paths_are_not_upload_names() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("файл 1.txt");
        std::fs::write(&p, b"first").unwrap();
        let mut v = files(vec![p.clone()]).unwrap();
        std::fs::write(&p, b"other").unwrap();
        let f = v.pop().unwrap().file;
        assert_eq!(f.name, "файл 1.txt");
        assert_eq!(&**f.data, b"first");
        assert_eq!(f.mime, mime::APPLICATION_OCTET_STREAM);
    }
    #[test]
    fn rejects_special_paths_unsafe_names_and_overflow() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("file");
        let link = d.path().join("link");
        std::fs::write(&path, b"ok").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, &link).unwrap();
        let spoof = d.path().join("file\u{202e}gpj");
        std::fs::write(&spoof, b"ok").unwrap();
        for p in [
            d.path().into(),
            link,
            spoof,
            "/dev/null".into(),
            "relative".into(),
        ] {
            assert!(files(vec![p]).is_err());
        }
        assert!(files(vec![path.clone(); 9]).is_err());
        std::fs::File::create(&path)
            .unwrap()
            .set_len((LIMIT + 1) as u64)
            .unwrap();
        assert!(files(vec![path]).is_err());
    }
    #[test]
    fn detects_png_by_bytes_and_limits_dimensions() {
        let data = include_bytes!("../icon.png").to_vec();
        let pic = item("not-an-extension".into(), data.clone(), None).unwrap();
        assert_eq!(pic.file.mime, mime::IMAGE_PNG);
        assert!(pic.file.dimensions.is_some() && pic.preview.is_some());
        assert_eq!(*pic.file.data, data);
        assert!(!valid_size(6000, 6000));
        assert!(item("fake.png".into(), data[..12].to_vec(), None).is_err());
    }
    #[test]
    fn only_unsent_items_remain_on_partial_failure() {
        let mut p = Paste::default();
        let room = Id::try_from("!r:example.org").unwrap();
        p.pending = Some((
            room.clone(),
            vec![
                item("one".into(), vec![1], None).unwrap(),
                item("two".into(), vec![2], None).unwrap(),
            ],
        ));
        p.sending = true;
        let mut notices = crate::dialogs::Notices::default();
        p.complete(&room, 1, &mut notices);
        assert!(notices.has_error("В очередь добавлено вложений — 1"));
        assert_eq!(p.pending.as_ref().unwrap().1.len(), 1);
        assert_eq!(p.pending.as_ref().unwrap().1[0].file.name, "two");
        assert!(!p.sending);
    }
}

pub fn prepare(name: String, bytes: Vec<u8>) -> Option<Upload> {
    item(name, bytes, None).ok().map(|it| it.file)
}
pub fn safe_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    if name.is_empty()
        || name.starts_with('.')
        || name.len() > 180
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        "attachment.bin".into()
    } else {
        name.into()
    }
}
