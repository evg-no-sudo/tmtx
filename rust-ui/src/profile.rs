// SPDX-License-Identifier: GPL-3.0-or-later
mod slots;
#[cfg(windows)]
use crate::windows::credentials as secrets;
use matrix_sdk::{authentication::matrix::MatrixSession, ruma::exports::serde_json};
pub use slots::Slot;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
#[cfg(unix)]
use std::time::{Duration, Instant};
use std::{
    fs::{self, File},
    io::Read,
    path::PathBuf,
};
#[cfg(unix)]
use std::{
    io::Write,
    process::{Command, Stdio},
};
use zeroize::Zeroizing;
fn profile_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    let dir = PathBuf::from(std::env::var_os("HOME")?).join(".local/share/tmtx");
    #[cfg(windows)]
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("TMTX");
    dir.is_absolute().then_some(dir)
}
fn directory() -> fs::DirBuilder {
    #[cfg(windows)]
    return fs::DirBuilder::new();
    #[cfg(unix)]
    {
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    }
}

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
    slot: Slot,
    _lock: File,
    disposable: bool,
    root: PathBuf,
}

#[cfg(unix)]
const UNAVAILABLE: &str =
    gettext_noop!("Связка ключей недоступна. Проверьте Secret Service и secret-tool.");
const NOT_FOUND: &str = gettext_noop!("Сохранённый сеанс не найден.");
const EXISTS: &str =
    gettext_noop!("Профиль уже существует. Выберите «Продолжить сохранённый сеанс».");
const DAMAGED: &str = gettext_noop!("Не удалось открыть сохранённый профиль.");
#[cfg(unix)]
fn secrets(
    slot: Slot,
    action: &str,
    input: Option<&str>,
    mut cancelled: impl FnMut() -> bool,
) -> Result<Option<Zeroizing<String>>, &'static str> {
    let mut cmd = Command::new("/usr/bin/secret-tool");
    cmd.arg(action);
    if action == "store" {
        cmd.arg("--label=TMTX");
    }
    let mut child = cmd
        .args(["application", "dev.tmtx", "profile", &slot.name()])
        .env("LC_ALL", "C")
        .stderr(Stdio::piped())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| crate::i18n::gettext(UNAVAILABLE))?;
    if let Some(text) = input {
        if child
            .stdin
            .take()
            .ok_or(crate::i18n::gettext(UNAVAILABLE))?
            .write_all(text.as_bytes())
            .is_err()
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(crate::i18n::gettext(UNAVAILABLE));
        }
    }
    drop(child.stdin.take());
    let start = Instant::now();
    while child
        .try_wait()
        .map_err(|_| crate::i18n::gettext(UNAVAILABLE))?
        .is_none()
    {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(gettext!("Открытие профиля отменено."));
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(gettext!("Связка ключей не ответила за минуту."));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child
        .wait_with_output()
        .map_err(|_| crate::i18n::gettext(UNAVAILABLE))?;
    if !out.status.success() {
        if action == "lookup" && out.status.code() == Some(1) && out.stderr.is_empty() {
            return Ok(None);
        }
        let error = String::from_utf8_lossy(&out.stderr);
        if error.contains("libqca-ossl") || error.contains("createDLGroup") {
            return Err(gettext!(
                "KWallet не смог открыть защищённый канал. Проверьте плагин OpenSSL для QCA."
            ));
        }
        return Err(crate::i18n::gettext(UNAVAILABLE));
    }
    Ok(Some(Zeroizing::new(
        String::from_utf8(out.stdout).map_err(|_| crate::i18n::gettext(DAMAGED))?,
    )))
}
fn random_key() -> Option<Zeroizing<String>> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    getrandom::fill(bytes.as_mut()).ok()?;
    Some(Zeroizing::new(
        bytes.iter().map(|b| format!("{b:02x}")).collect(),
    ))
}
impl Profile {
    pub fn open(
        slot: Slot,
        mode: Mode,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, &'static str> {
        let root = profile_dir().ok_or(crate::i18n::gettext(DAMAGED))?;
        Self::open_at(slot, slot.root(root), mode, cancelled)
    }
    fn open_at(
        slot: Slot,
        root: PathBuf,
        mode: Mode,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, &'static str> {
        directory()
            .recursive(true)
            .create(&root)
            .map_err(|_| crate::i18n::gettext(DAMAGED))?;
        let meta = root
            .symlink_metadata()
            .map_err(|_| crate::i18n::gettext(DAMAGED))?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
                return Err(crate::i18n::gettext(DAMAGED));
            }
        }
        #[cfg(unix)]
        if !meta.is_dir()
            || meta.mode() & 0o077 != 0
            || meta.uid()
                != fs::metadata("/proc/self")
                    .map_err(|_| crate::i18n::gettext(DAMAGED))?
                    .uid()
        {
            return Err(crate::i18n::gettext(DAMAGED));
        }
        #[cfg(windows)]
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("profile.lock"))
            .map_err(|_| crate::i18n::gettext(DAMAGED))?;
        #[cfg(unix)]
        let lock = File::open(&root).map_err(|_| crate::i18n::gettext(DAMAGED))?;
        lock.try_lock()
            .map_err(|_| gettext!("Профиль используется другим процессом TMTX."))?;
        let db = root.join("store");
        let (key, saved) = if mode == Mode::Resume {
            if !db
                .symlink_metadata()
                .map_err(|_| crate::i18n::gettext(NOT_FOUND))?
                .is_dir()
            {
                return Err(crate::i18n::gettext(DAMAGED));
            }
            let raw =
                secrets(slot, "lookup", None, cancelled)?.ok_or(crate::i18n::gettext(NOT_FOUND))?;
            let (key, url, session): (String, String, MatrixSession) =
                serde_json::from_str(&raw).map_err(|_| crate::i18n::gettext(DAMAGED))?;
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(crate::i18n::gettext(DAMAGED));
            }
            (Zeroizing::new(key), Some((url, session)))
        } else {
            if db.try_exists().map_err(|_| crate::i18n::gettext(DAMAGED))?
                || secrets(slot, "lookup", None, cancelled)?.is_some()
            {
                return Err(crate::i18n::gettext(EXISTS));
            }
            let key = random_key().ok_or(crate::i18n::gettext(DAMAGED))?;
            directory()
                .create(&db)
                .map_err(|_| crate::i18n::gettext(DAMAGED))?;
            (key, None)
        };
        Ok(Self {
            db,
            key,
            saved,
            slot,
            _lock: lock,
            disposable: mode == Mode::Save,
            root,
        })
    }
    pub fn store(&mut self, url: &str, session: &MatrixSession) -> Option<()> {
        let text = Zeroizing::new(serde_json::to_string(&(&*self.key, url, session)).ok()?);
        secrets(self.slot, "store", Some(&text), || false).ok()??;
        self.disposable = false;
        (secrets(self.slot, "lookup", None, || false).ok()?? == text).then_some(())
    }
    pub fn clear(&self) -> Option<()> {
        secrets(self.slot, "clear", None, || false).ok()??;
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

#[cfg(all(test, windows))]
#[test]
fn windows_saved_session_roundtrip() {
    use axum::{Router, routing::post};
    use matrix_sdk::{Client, ruma::api::MatrixVersion};

    // The test executable uses a separate Credential Manager target. Never open
    // the user's store, and keep the mock login endpoint on loopback.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Проверка TMTX");
    let open = |mode| Profile::open_at(Slot::default(), root.clone(), mode, || false);
    let mut profile = open(Mode::Save).unwrap();
    assert!(open(Mode::Resume).is_err());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let second = Slot::fresh().unwrap();
    let open_second = |mode| Profile::open_at(second, second.root(root.clone()), mode, || false);
    let profile = runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let routes = Router::new()
        .route(
            "/_matrix/client/v3/login",
            post(|| async {
                r#"{"user_id":"@tester:localhost","device_id":"TEST1","access_token":"local-only"}"#
            }),
        )
        .route("/_matrix/client/v3/logout", post(|| async { "{}" }));
        let server = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let builder = |p: &Profile| {
            Client::builder()
                .homeserver_url(&url)
                .server_versions([MatrixVersion::V1_11])
                .sqlite_store(&p.db, Some(&p.key))
        };
        let client = builder(&profile).build().await.unwrap();
        client
            .matrix_auth()
            .login_username("tester", "dummy")
            .send()
            .await
            .unwrap();
        let key = client.encryption().ed25519_key().await.unwrap();
        profile
            .store(&url, &client.matrix_auth().session().unwrap())
            .unwrap();
        let mut extra = open_second(Mode::Save).unwrap();
        assert_ne!(*profile.key, *extra.key);
        let other_url = "https://other.invalid";
        extra
            .store(other_url, &client.matrix_auth().session().unwrap())
            .unwrap();
        drop(extra);
        drop(client);
        drop(profile);
        assert!(open(Mode::Save).is_err());
        let mut profile = open(Mode::Resume).unwrap();
        let (saved_url, session) = profile.saved.take().unwrap();
        assert_eq!(saved_url, url);
        let client = builder(&profile).build().await.unwrap();
        client
            .matrix_auth()
            .restore_session(session, Default::default())
            .await
            .unwrap();
        assert_eq!(client.device_id().unwrap().as_str(), "TEST1");
        assert_eq!(client.encryption().ed25519_key().await.unwrap(), key);
        client.matrix_auth().logout().await.unwrap();
        drop(client);
        server.abort();
        profile
    });
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    profile.clear().unwrap();
    assert!(!profile.db.exists());
    let extra = open_second(Mode::Resume).unwrap();
    assert_eq!(extra.saved.as_ref().unwrap().0, "https://other.invalid");
    extra.clear().unwrap();
    assert!(
        secrets(Slot::default(), "lookup", None, || false)
            .unwrap()
            .is_none()
    );
}
