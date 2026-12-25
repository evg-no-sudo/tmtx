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

fn secrets(action: &str, input: Option<&str>) -> Option<Zeroizing<String>> {
    let mut cmd = Command::new("/usr/bin/secret-tool");
    cmd.arg(action);
    if action == "store" {
        cmd.arg("--label=TMTX Rust Preview");
    }
    let mut child = cmd
        .args(["application", "dev.tmtx.rustpreview", "profile", "default"])
        .stderr(Stdio::null())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    if let Some(text) = input {
        child.stdin.take()?.write_all(text.as_bytes()).ok()?;
    }
    drop(child.stdin.take());
    let start = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(Zeroizing::new(String::from_utf8(out.stdout).ok()?))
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
impl Profile {
    pub fn open(mode: Mode) -> Option<Self> {
        let root = PathBuf::from(std::env::var_os("HOME")?).join(".local/share/tmtx-rust-preview");
        if !root.is_absolute() {
            return None;
        }
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .ok()?;
        let meta = root.symlink_metadata().ok()?;
        if !meta.is_dir()
            || meta.mode() & 0o077 != 0
            || meta.uid() != fs::metadata("/proc/self").ok()?.uid()
        {
            return None;
        }
        let lock = File::open(&root).ok()?;
        lock.try_lock().ok()?;
        let db = root.join("store");
        let (key, saved) = if mode == Mode::Resume {
            if !db.symlink_metadata().ok()?.is_dir() {
                return None;
            }
            let raw = secrets("lookup", None)?;
            let (key, url, session): (String, String, MatrixSession) =
                serde_json::from_str(&raw).ok()?;
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            (Zeroizing::new(key), Some((url, session)))
        } else {
            if db.try_exists().ok()? || secrets("lookup", None).is_some() {
                return None;
            }
            let key = random_key()?;
            fs::DirBuilder::new().mode(0o700).create(&db).ok()?;
            (key, None)
        };
        Some(Self {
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
        secrets("store", Some(&text))?;
        self.disposable = false;
        (secrets("lookup", None)? == text).then_some(())
    }
    pub fn clear(&self) -> Option<()> {
        secrets("clear", None)?;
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
