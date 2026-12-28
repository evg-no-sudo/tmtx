// SPDX-License-Identifier: GPL-3.0-or-later
use matrix_sdk::{authentication::matrix::MatrixSession, ruma::exports::serde_json};
use std::time::{Duration, Instant};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::PathBuf,
    process::{Command, Stdio},
};
use zeroize::Zeroizing;

#[derive(Default, Clone, Copy, PartialEq)]
pub enum Mode {
    #[default]
    Temporary,
    Save,
    Resume,
}
pub struct Profile {
    pub db: PathBuf,
    pub key: Zeroizing<String>,
    pub saved: Option<(String, MatrixSession)>,
    _lock: File,
    disposable: bool,
    root: PathBuf,
}

const UNAVAILABLE: &str = "Связка ключей недоступна. Проверьте Secret Service и secret-tool.";
const NOT_FOUND: &str = "Сохранённый сеанс не найден.";
const EXISTS: &str = "Профиль уже существует. Выберите «Продолжить сохранённый сеанс».";
const DAMAGED: &str = "Не удалось открыть сохранённый профиль.";
fn secrets(
    action: &str,
    input: Option<&str>,
    mut cancelled: impl FnMut() -> bool,
) -> Result<Option<Zeroizing<String>>, &'static str> {
    let mut cmd = Command::new("/usr/bin/secret-tool");
    cmd.arg(action);
    // Keep the lookup attributes stable across display name changes.
    if action == "store" {
        cmd.arg("--label=TMTX");
    }
    let mut child = cmd
        .args(["application", "dev.tmtx.rustpreview", "profile", "default"])
        .env("LC_ALL", "C")
        .stderr(Stdio::piped())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| UNAVAILABLE)?;
    if let Some(text) = input {
        if child
            .stdin
            .take()
            .ok_or(UNAVAILABLE)?
            .write_all(text.as_bytes())
            .is_err()
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(UNAVAILABLE);
        }
    }
    drop(child.stdin.take());
    let start = Instant::now();
    while child.try_wait().map_err(|_| UNAVAILABLE)?.is_none() {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Открытие профиля отменено.");
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Связка ключей не ответила за минуту.");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().map_err(|_| UNAVAILABLE)?;
    if !out.status.success() {
        if action == "lookup" && out.status.code() == Some(1) && out.stderr.is_empty() {
            return Ok(None);
        }
        let error = String::from_utf8_lossy(&out.stderr);
        if error.contains("libqca-ossl") || error.contains("createDLGroup") {
            return Err(
                "KWallet не смог открыть защищённый канал. Проверьте плагин OpenSSL для QCA Qt 6.",
            );
        }
        return Err(UNAVAILABLE);
    }
    Ok(Some(Zeroizing::new(
        String::from_utf8(out.stdout).map_err(|_| DAMAGED)?,
    )))
}
fn random_key() -> Option<Zeroizing<String>> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    File::open("/dev/urandom")
        .ok()?
        .read_exact(bytes.as_mut())
        .ok()?;
    Some(Zeroizing::new(
        bytes.iter().map(|b| format!("{b:02x}")).collect(),
    ))
}
pub fn has_store() -> bool {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .is_some_and(|home| {
            home.is_absolute()
                && home
                    .join(".local/share/tmtx-rust-preview/store")
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_dir())
        })
}
impl Profile {
    pub fn open(mode: Mode, cancelled: impl FnMut() -> bool) -> Result<Self, &'static str> {
        let root = PathBuf::from(std::env::var_os("HOME").ok_or(DAMAGED)?)
            .join(".local/share/tmtx-rust-preview");
        if !root.is_absolute() {
            return Err(DAMAGED);
        }
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .map_err(|_| DAMAGED)?;
        let meta = root.symlink_metadata().map_err(|_| DAMAGED)?;
        if !meta.is_dir()
            || meta.mode() & 0o077 != 0
            || meta.uid() != fs::metadata("/proc/self").map_err(|_| DAMAGED)?.uid()
        {
            return Err(DAMAGED);
        }
        let lock = File::open(&root).map_err(|_| DAMAGED)?;
        lock.try_lock()
            .map_err(|_| "Профиль используется другим процессом TMTX.")?;
        let db = root.join("store");
        let (key, saved) = if mode == Mode::Resume {
            if !db.symlink_metadata().map_err(|_| NOT_FOUND)?.is_dir() {
                return Err(DAMAGED);
            }
            let raw = secrets("lookup", None, cancelled)?.ok_or(NOT_FOUND)?;
            let (key, url, session): (String, String, MatrixSession) =
                serde_json::from_str(&raw).map_err(|_| DAMAGED)?;
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(DAMAGED);
            }
            (Zeroizing::new(key), Some((url, session)))
        } else {
            if db.try_exists().map_err(|_| DAMAGED)?
                || secrets("lookup", None, cancelled)?.is_some()
            {
                return Err(EXISTS);
            }
            let key = random_key().ok_or(DAMAGED)?;
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&db)
                .map_err(|_| DAMAGED)?;
            (key, None)
        };
        Ok(Self {
            db,
            key,
            saved,
            _lock: lock,
            disposable: mode == Mode::Save,
            root,
        })
    }
    pub fn store(&mut self, url: &str, session: &MatrixSession) -> Option<()> {
        let text = Zeroizing::new(serde_json::to_string(&(&*self.key, url, session)).ok()?);
        secrets("store", Some(&text), || false).ok()??;
        self.disposable = false;
        (secrets("lookup", None, || false).ok()?? == text).then_some(())
    }
    pub fn clear(&self) -> Option<()> {
        secrets("clear", None, || false).ok()??;
        if self.db != self.root.join("store") {
            return None;
        }
        fs::remove_dir_all(&self.db).ok()
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        if self.disposable {
            let _ = fs::remove_dir_all(&self.db);
        }
    }
}

// Only aggregate counts in atlas order, local to this profile. Temporary sessions
// never get a directory. Discarding the profile also discards its preferences.
#[derive(Clone, Copy, Default)]
pub struct ReactionUsage([u32; crate::REACTIONS.len()]);

impl ReactionUsage {
    pub fn load(dir: &std::path::Path) -> Self {
        File::open(dir.join("reaction-counts-v1"))
            .ok()
            .and_then(|f| serde_json::from_reader(f.take(256)).ok())
            .map(Self)
            .unwrap_or_default()
    }

    pub fn record(&mut self, key: &str, dir: Option<&std::path::Path>) {
        let Some(i) = crate::reaction_index(key) else {
            return;
        };
        self.0[i] = self.0[i].saturating_add(1);
        // A preferences write failure must not turn a successful send into an error.
        if let Some(dir) = dir
            && let Ok(mut f) = tempfile::NamedTempFile::new_in(dir)
            && serde_json::to_writer(&mut f, &self.0).is_ok()
        {
            let _ = f.persist(dir.join("reaction-counts-v1"));
        }
    }

    pub fn order(&self) -> [usize; crate::REACTIONS.len()] {
        let mut order = std::array::from_fn(|i| i);
        order.sort_by_key(|&i| std::cmp::Reverse(self.0[i]));
        order
    }
}

#[test]
fn reaction_frequency_is_local_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut usage = ReactionUsage::default();
    usage.record("🔥", None);
    assert_eq!(usage.order()[0], 2);
    assert_eq!(ReactionUsage::load(dir.path()).order()[0], 0);
    let mut saved = ReactionUsage::default();
    for key in ["👏", "🚀", "🚀", "unknown"] {
        saved.record(key, Some(dir.path()));
    }
    assert_eq!(
        &ReactionUsage::load(dir.path()).order()[..4],
        &[14, 6, 0, 1]
    );
}
