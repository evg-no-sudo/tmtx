// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(test)]
mod benchmark;
mod tiny;
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use tiny::ASSETS;

const FETCH: &str =
    gettext_noop!("Не удалось загрузить модель. Проверьте подключение и повторите попытку.");
const STORE: &str =
    gettext_noop!("Не удалось сохранить модель. Проверьте свободное место и права на папку.");
pub(super) const BAD: &str = gettext_noop!("Файл модели повреждён. Загрузите модель заново.");
const FAILED: &str = gettext_noop!("Не удалось распознать речь.");
const NO_SPEECH: &str = gettext_noop!("Не удалось разобрать речь.");
type Result<T> = std::result::Result<T, &'static str>;
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) const LANGUAGES: &[&str] = &["ru", "en"];
fn directory() -> Option<PathBuf> {
    #[cfg(windows)]
    return std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("TMTX/models"));
    #[cfg(unix)]
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|s| PathBuf::from(s).join(".local/share")))
        .map(|p| p.join("tmtx/models"))
}
fn model_dir() -> fs::DirBuilder {
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)]
    b.mode(0o700);
    b.recursive(true);
    b
}
pub(super) fn preference(key: &str) -> Option<String> {
    fs::read_to_string(directory()?.join(key)).ok()
}
pub(super) fn save(key: &str, value: &str) -> std::io::Result<()> {
    let d = directory().ok_or(std::io::ErrorKind::NotFound)?;
    model_dir().create(&d)?;
    let mut f = tempfile::NamedTempFile::new_in(&d)?;
    f.write_all(value.as_bytes())?;
    f.persist(d.join(key))?;
    Ok(())
}
pub(super) fn installed() -> bool {
    ASSETS.iter().all(Asset::installed)
}
async fn download(progress: &AtomicUsize) -> Result<()> {
    let total = ASSETS.iter().map(|a| a.size).sum::<u64>();
    let mut done = 0;
    for asset in ASSETS {
        if !asset.installed() || asset.load().is_err() {
            asset.download(progress, done, total).await?;
        }
        done += asset.size;
    }
    Ok(())
}

struct Asset {
    name: &'static str,
    size: u64,
    digest: &'static str,
}

impl Asset {
    fn file(&self) -> Option<PathBuf> {
        directory().map(|d| d.join(self.name))
    }
    fn installed(&self) -> bool {
        self.file().is_some_and(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.len() == self.size)
        })
    }
    fn url(&self) -> String {
        format!(
            "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/{}",
            self.name
        )
    }
    async fn download(&self, progress: &AtomicUsize, offset: u64, package: u64) -> Result<()> {
        let storage = STORE;
        let failure = FETCH;
        let path = self.file().ok_or(storage)?;
        let dir = path.parent().ok_or(storage)?;
        model_dir().create(dir).map_err(|_| storage)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| storage)?;
        let url = self.url();
        let client = matrix_sdk::reqwest::Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|_| failure)?;
        let mut response = client
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|_| failure)?;
        let mut total = 0;
        let mut digest = Sha256::new();
        while let Some(bytes) = response.chunk().await.map_err(|_| failure)? {
            total += bytes.len() as u64;
            if total > self.size {
                return Err(failure);
            }
            temp.write_all(&bytes).map_err(|_| storage)?;
            digest.update(&bytes);
            progress.store(
                ((total + offset) * 100 / package) as usize,
                Ordering::Relaxed,
            );
        }
        if total != self.size || hex(&digest.finalize()) != self.digest {
            return Err(BAD);
        }
        temp.persist(path).map_err(|_| storage)?;
        Ok(())
    }
    fn load(&self) -> Result<Vec<u8>> {
        let bad = BAD;
        let path = self.file().ok_or(bad)?;
        let file = fs::File::open(&path).map_err(|_| bad)?;
        let mut data = Vec::with_capacity(self.size as usize + 1);
        file.take(self.size + 1)
            .read_to_end(&mut data)
            .map_err(|_| bad)?;
        if data.len() as u64 != self.size || hex(&Sha256::digest(&data)) != self.digest {
            return Err(bad);
        }
        Ok(data)
    }
}
pub(super) fn run(
    bytes: Vec<u8>,
    language: &str,
    fetch: bool,
    progress: &AtomicUsize,
) -> Result<String> {
    let fail = FAILED;
    let pcm = crate::voice::audio::decode(bytes)?;
    if !pcm.iter().any(|a| a.abs() > 0.002) {
        return Err(NO_SPEECH);
    }
    if fetch {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| fail)?
            .block_on(download(progress))?;
    }
    progress.store(100, Ordering::Relaxed);
    tiny::recognize(&pcm, language)
}
#[test]
fn invalid_audio_fails_before_download() {
    let progress = AtomicUsize::new(0);
    assert!(run(vec![0; 64], "ru", true, &progress).is_err());
    assert_eq!(progress.load(Ordering::Relaxed), 0);
}

#[test]
fn tinyasr_assets() {
    for asset in ASSETS {
        assert_eq!(asset.digest.len(), 64);
        assert!(asset.url().ends_with(asset.name));
        assert!(
            asset
                .url()
                .starts_with("https://huggingface.co/TelegramMessenger/TinyASR/")
        );
    }
    assert_eq!(ASSETS.iter().map(|a| a.size).sum::<u64>(), 39_215_792);
}
#[test]
fn speech_selection_survives_restart() {
    // Each run sees only the temporary profile. Never modify process-wide env in a test.
    const STEP: &str = "TMTX_TEST_SPEECH_PREF_STEP";
    if let Ok(step) = std::env::var(STEP) {
        let dir = directory().unwrap();
        assert!(
            dir.parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("speech-test-profile")
                .is_file()
        );
        match step.as_str() {
            "write" => {
                save("selected", "small").unwrap();
                save("language", "en").unwrap();
                assert_eq!(super::Transcript::default().language(), "en");
                save("tinyasr-language", "uk").unwrap();
            }
            "switch" => {
                assert_eq!(super::Transcript::default().language(), "auto");
                save("tinyasr-language", "ru").unwrap();
            }
            "read" => {
                assert_eq!(super::Transcript::default().language(), "ru");
            }
            _ => panic!("unexpected step"),
        }
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("speech-test-profile"), b"").unwrap();
    for step in ["write", "switch", "read"] {
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("speech_selection_survives_restart")
            .env("XDG_DATA_HOME", dir.path())
            .env("LOCALAPPDATA", dir.path())
            .env(STEP, step)
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
    }
}
