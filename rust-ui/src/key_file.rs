// SPDX-License-Identifier: GPL-3.0-or-later
//! Password-protected Megolm room key transfers. Only the Matrix SDK handles key material.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const LIMIT: u64 = 128 * 1024 * 1024;
const INVALID: &str =
    gettext_noop!("Нужен зашифрованный файл ключей Element (.txt или .bin), не более 128 МиБ.");
const WRITE: &str =
    gettext_noop!("Не удалось записать файл. Проверьте каталог и выберите новое имя.");
const HEADER: &str = "-----BEGIN MEGOLM SESSION DATA-----";
const FOOTER: &str = "-----END MEGOLM SESSION DATA-----";

pub enum Job {
    Import(PathBuf, Zeroizing<String>),
    Export(PathBuf, Zeroizing<String>),
}
#[derive(Debug, PartialEq)]
pub enum Done {
    Imported(usize, usize),
    Exported(usize),
}
pub type Outcome = Result<Done, &'static str>;

// Validate resource bounds before calling the SDK. It accepts a file path and reopens it,
// so make a private snapshot of the encrypted input rather than validating a mutable path.
fn private_dir() -> tempfile::Builder<'static, 'static> {
    #[cfg(windows)]
    return tempfile::Builder::new();
    #[cfg(unix)]
    {
        let mut builder = tempfile::Builder::new();
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
        builder
    }
}
fn snapshot(path: &Path) -> Result<(tempfile::TempDir, PathBuf), &'static str> {
    let file = OpenOptions::new()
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
        .open(path)
        .map_err(|_| gettext!("Не удалось открыть файл ключей."))?;
    let meta = file.metadata().map_err(|_| crate::i18n::gettext(INVALID))?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(crate::i18n::gettext(INVALID));
    }
    let mut data = Zeroizing::new(String::new());
    file.take(LIMIT + 1)
        .read_to_string(&mut data)
        .map_err(|_| crate::i18n::gettext(INVALID))?;
    if data.len() as u64 > LIMIT {
        return Err(crate::i18n::gettext(INVALID));
    }
    let mut lines = data.trim().lines();
    if lines.next() != Some(HEADER) || lines.next_back() != Some(FOOTER) {
        return Err(crate::i18n::gettext(INVALID));
    }
    // Version 1 has a 16-byte salt, a 16-byte IV and a big-endian iteration count.
    let mut prefix = String::new();
    for line in lines {
        if !line.is_ascii() || line.starts_with('-') {
            return Err(crate::i18n::gettext(INVALID));
        }
        prefix.extend(line.chars().take(52 - prefix.len()));
    }
    let bytes = STANDARD_NO_PAD
        .decode(prefix)
        .map_err(|_| crate::i18n::gettext(INVALID))?;
    if bytes.len() < 37 || bytes[0] != 1 {
        return Err(crate::i18n::gettext(INVALID));
    }
    let rounds = u32::from_be_bytes(bytes[33..37].try_into().unwrap());
    if !(1..=5_000_000).contains(&rounds) {
        return Err(gettext!("Неподдерживаемые параметры файла ключей."));
    }
    let dir = private_dir()
        .tempdir()
        .map_err(|_| crate::i18n::gettext(INVALID))?;
    let tmp = dir.path().join("keys");
    let mut out = OpenOptions::new();
    #[cfg(unix)]
    out.mode(0o600);
    out.write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| f.write_all(data.trim().as_bytes()))
        .map_err(|_| crate::i18n::gettext(INVALID))?;
    Ok((dir, tmp))
}

fn publish(tmp: NamedTempFile, path: &Path) -> Result<(), &'static str> {
    tmp.as_file()
        .sync_all()
        .map_err(|_| crate::i18n::gettext(WRITE))?;
    tmp.persist_noclobber(path)
        .map_err(|_| crate::i18n::gettext(WRITE))?;
    Ok(())
}

pub async fn run(client: &matrix_sdk::Client, job: Job) -> Outcome {
    match job {
        Job::Import(path, phrase) => {
            let (_dir, tmp) = tokio::task::spawn_blocking(move || snapshot(&path))
                .await
                .map_err(|_| crate::i18n::gettext(INVALID))??;
            let r = client
                .encryption()
                .import_room_keys(tmp, &phrase)
                .await
                .map_err(|_| {
                    gettext!(
                        "Импорт не удался. Проверьте парольную фразу файла и целостность архива."
                    )
                })?;
            Ok(Done::Imported(r.imported_count, r.total_count))
        }
        Job::Export(path, phrase) => {
            if phrase.chars().count() < 12 || phrase.trim().is_empty() {
                return Err(gettext!("Для экспорта нужна фраза длиной от 12 символов."));
            }
            let (dir, tmp, path) = tokio::task::spawn_blocking(move || {
                let parent = path.parent().ok_or(crate::i18n::gettext(WRITE))?;
                if path.symlink_metadata().is_ok() {
                    return Err(gettext!("Файл уже существует. Выберите другое имя."));
                }
                let dir = private_dir()
                    .tempdir_in(parent)
                    .map_err(|_| crate::i18n::gettext(WRITE))?;
                let tmp =
                    NamedTempFile::new_in(dir.path()).map_err(|_| crate::i18n::gettext(WRITE))?;
                Ok((dir, tmp, path))
            })
            .await
            .map_err(|_| crate::i18n::gettext(WRITE))??;
            let mut count = 0;
            client
                .encryption()
                .export_room_keys(tmp.path().to_owned(), &phrase, |_| {
                    count += 1;
                    true
                })
                .await
                .map_err(|_| crate::i18n::gettext(WRITE))?;
            if count == 0 {
                return Err(gettext!(
                    "В этом сеансе пока нет ключей комнат для экспорта."
                ));
            }
            tokio::task::spawn_blocking(move || {
                let _dir = dir;
                if tmp
                    .as_file()
                    .metadata()
                    .map_err(|_| crate::i18n::gettext(WRITE))?
                    .len()
                    > LIMIT
                {
                    return Err(crate::i18n::gettext(INVALID));
                }
                publish(tmp, &path)
            })
            .await
            .map_err(|_| crate::i18n::gettext(WRITE))??;
            Ok(Done::Exported(count))
        }
    }
}

#[derive(Default)]
pub struct Dialog {
    export: bool,
    path: String,
    phrase: Zeroizing<String>,
    confirm: Zeroizing<String>,
    reveal: bool,
    reveal_confirm: bool,
    picker: Option<std::sync::mpsc::Receiver<Option<String>>>,
    error: Option<&'static str>,
}

impl Dialog {
    pub fn new(export: bool) -> Self {
        let path = if export {
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|h| {
                    PathBuf::from(h)
                        .join(format!(
                            "TMTX-keys-{}.txt",
                            chrono::Local::now().format("%Y%m%d-%H%M%S")
                        ))
                        .display()
                        .to_string()
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        Self {
            path,
            export,
            ..Default::default()
        }
    }
    fn choose(&mut self, ctx: egui::Context) {
        let export = self.export;
        let (send, recv) = std::sync::mpsc::channel();
        self.picker = Some(recv);
        std::thread::spawn(move || {
            #[cfg(windows)]
            let result = crate::windows::choose(export, false)
                .and_then(|p| p.into_os_string().into_string().ok());
            #[cfg(unix)]
            let mut result = None;
            #[cfg(unix)]
            for (bin, args) in [
                (
                    "/usr/bin/kdialog",
                    vec![
                        if export {
                            "--getsavefilename"
                        } else {
                            "--getopenfilename"
                        },
                        ".",
                        "*",
                    ],
                ),
                (
                    "/usr/bin/zenity",
                    if export {
                        vec!["--file-selection", "--save", "--filename=TMTX-keys.txt"]
                    } else {
                        vec!["--file-selection"]
                    },
                ),
            ] {
                if let Ok(out) = std::process::Command::new(bin).args(args).output() {
                    if out.status.success() {
                        result = String::from_utf8(out.stdout)
                            .ok()
                            .map(|s| s.trim_end_matches('\n').to_owned());
                    }
                    break;
                }
            }
            let _ = send.send(result);
            ctx.request_repaint();
        });
    }
    fn valid(&self) -> bool {
        self.picker.is_none()
            && Path::new(&self.path).is_absolute()
            && !self.phrase.is_empty()
            && (!self.export
                || (!self.phrase.trim().is_empty()
                    && self.phrase.chars().count() >= 12
                    && self.phrase == self.confirm))
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        busy: &mut bool,
        c: appearance::Colors,
    ) -> bool {
        if let Some(rx) = &self.picker
            && let Ok(result) = rx.try_recv()
        {
            self.picker = None;
            if let Some(path) = result {
                self.path = path;
                self.error = None;
            } else {
                self.error = Some(gettext!(
                    "Файл не выбран. Можно указать полный путь вручную."
                ));
            }
        }
        if !self.export
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            self.path = path.display().to_string();
        }
        let mut close = false;
        let modal = dialogs::sheet(ctx,"key-file",c).show(ctx, |ui| {
            ui.set_width(430.);
            dialogs::header(ui,9,if self.export{gettext!("Экспорт ключей комнат")}else{gettext!("Импорт ключей комнат")},c);
            ui.label(if self.export{gettext!("Файл позволит читать историю всех доступных на этом устройстве комнат. Сохраните его в безопасном месте. Задайте отдельную фразу от 12 символов.")}else{gettext!("Выберите или перетащите файл ключей из Element или TMTX. Введите фразу, заданную при экспорте. Используйте только доверенные файлы своего аккаунта. При активной резервной копии SDK может добавить в неё ключи.")});
            ui.horizontal(|ui|{
                ui.add(egui::TextEdit::singleline(&mut self.path).desired_width(315.).margin(egui::Margin::symmetric(10,8)).hint_text(gettext!("Полный путь к файлу")));
                if ui.add_enabled(self.picker.is_none(),egui::Button::new(gettext!("Обзор…"))).clicked(){self.choose(ctx.clone());}
            });
            signin::input(ui,&mut self.phrase,gettext!("Парольная фраза файла"),9,Some(&mut self.reveal),c);
            if self.export{
                signin::input(ui,&mut self.confirm,gettext!("Повторите парольную фразу"),9,Some(&mut self.reveal_confirm),c);
                if !self.confirm.is_empty() && self.confirm!=self.phrase{ui.label(gettext!("Фразы не совпадают"));}
            }

            if let Some(text)=self.error{ui.label(text);}
            if dialogs::actions(ui,if self.export{gettext!("Экспортировать")}else{gettext!("Импортировать")},self.valid(),c){
                    let phrase=std::mem::take(&mut self.phrase);
                    let path=PathBuf::from(&self.path);
                    let job=if self.export{Job::Export(path,phrase)}else{Job::Import(path,phrase)};
                    *busy=session.request(Command::KeyFile(job));
                    close=*busy;
                    if !close{self.error=Some(gettext!("Очередь занята. Повторите ввод."));self.confirm=Default::default();self.reveal=false;self.reveal_confirm=false;}
                }

        });
        close || modal.should_close()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    #[test]
    fn file_snapshot_is_private_and_does_not_follow_links() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.bin");
        let text = matrix_sdk_crypto::encrypt_room_key_export(&[], "  пароль  ", 1000).unwrap();
        fs::write(&path, text.replace('\n', "\r\n")).unwrap();
        let (tmp, file) = snapshot(&path).unwrap();
        fs::write(&path, "other").unwrap();
        assert_eq!(
            tmp.path().metadata().unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert!(
            matrix_sdk_crypto::decrypt_room_key_export(
                fs::File::open(&file).unwrap(),
                "  пароль  "
            )
            .is_ok()
        );
        assert!(
            matrix_sdk_crypto::decrypt_room_key_export(fs::File::open(&file).unwrap(), "пароль")
                .is_err()
        );
        let link = dir.path().join("symlink");
        symlink(file, &link).unwrap();
        assert!(snapshot(&link).is_err());
        assert!(snapshot(dir.path()).is_err());
    }
    #[test]
    fn invalid_files_never_reach_the_importer() {
        let file = NamedTempFile::new().unwrap();
        let mut bytes = [0u8; 76];
        bytes[0] = 1;
        bytes[33..37].copy_from_slice(&u32::MAX.to_be_bytes());
        for body in [
            "not a key file".to_string(),
            format!("{HEADER}\n{}\n{FOOTER}", STANDARD_NO_PAD.encode(bytes)),
            format!("{HEADER}\n{}я\nabc\n{FOOTER}", "a".repeat(51)),
        ] {
            std::fs::write(file.path(), body).unwrap();
            assert!(snapshot(file.path()).is_err());
        }
        file.as_file().set_len(LIMIT + 1).unwrap();
        assert!(snapshot(file.path()).is_err());
    }
    #[test]
    fn publish_exclusive_private_export() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.txt");
        let temp = || NamedTempFile::new_in(dir.path()).unwrap();
        let mut f = temp();
        f.write_all(b"archive").unwrap();
        publish(f, &path).unwrap();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert!(publish(temp(), &path).is_err());
        let link = dir.path().join("link");
        symlink(&path, &link).unwrap();
        assert!(publish(temp(), &link).is_err());
        assert_eq!(fs::read(path).unwrap(), b"archive");
    }
}
