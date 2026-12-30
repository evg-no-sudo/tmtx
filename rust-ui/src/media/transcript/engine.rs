// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(test)]
mod benchmark;
mod gpu;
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
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Model {
    Base,
    Small,
    Tiny,
}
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
impl Model {
    pub fn selected() -> Self {
        Self::from_pref(
            preference("selected").as_deref(),
            preference("language").as_deref(),
            crate::i18n::code(),
        )
    }

    fn from_pref(key: Option<&str>, speech: Option<&str>, ui: &str) -> Self {
        let russian = match speech {
            None | Some("ui") => ui == "ru",
            Some(code) => code == "ru",
        };
        match key {
            Some("tinyasr") => Self::Tiny,
            Some("small") => Self::Small,
            None if russian => Self::Tiny,
            _ => Self::Base,
        }
    }
    pub fn language_key(self) -> &'static str {
        if self == Self::Tiny {
            "tinyasr-language"
        } else {
            "language"
        }
    }
    pub fn select(self) -> std::io::Result<()> {
        save("selected", self.name())
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Tiny => gettext!("TinyASR · 37,4 МиБ"),
            Self::Base => gettext!("Whisper Base · 142 МиБ"),
            Self::Small => gettext!("Whisper Small · 466 МиБ"),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Tiny => "tinyasr",
            Self::Small => "small",
        }
    }
    fn assets(self) -> &'static [Asset] {
        match self {
            Self::Base => &[Asset {
                name: "ggml-base.bin",
                size: 147951465,
                digest: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
            }],
            Self::Small => &[Asset {
                name: "ggml-small.bin",
                size: 487601967,
                digest: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
            }],
            Self::Tiny => tiny::ASSETS,
        }
    }
    pub fn installed(self) -> bool {
        self.assets().iter().all(|asset| asset.installed())
    }
    async fn download(self, progress: &AtomicUsize) -> Result<()> {
        let total = self.assets().iter().map(|a| a.size).sum::<u64>();
        let mut done = 0;
        for asset in self.assets() {
            if !asset.installed() || asset.load().is_err() {
                asset.download(progress, done, total).await?;
            }
            done += asset.size;
        }
        Ok(())
    }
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
        if self.name.ends_with(".gz") {
            format!(
                "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/{}",
                self.name
            )
        } else {
            format!(
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}",
                self.name
            )
        }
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
impl Model {
    pub fn run(
        self,
        bytes: Vec<u8>,
        language: &str,
        download: bool,
        progress: &AtomicUsize,
    ) -> Result<String> {
        let fail = FAILED;
        let pcm = crate::voice::audio::decode(bytes)?;
        if !pcm.iter().any(|a| a.abs() > 0.002) {
            return Err(NO_SPEECH);
        }
        if download {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| fail)?
                .block_on(self.download(progress))?;
        }
        progress.store(100, Ordering::Relaxed);
        self.recognize(&pcm, language)
    }

    fn recognize(self, pcm: &[f32], language: &str) -> Result<String> {
        match self {
            Self::Tiny => tiny::recognize(pcm, language),
            Self::Base | Self::Small => Self::transcribe(self.assets()[0].load()?, pcm, language),
        }
    }

    fn transcribe(model: Vec<u8>, pcm: &[f32], language: &str) -> Result<String> {
        if let Some(text) = gpu::transcribe(&model, pcm, language) {
            return Ok(text);
        }
        let fail = FAILED;
        whisper_rs::install_logging_hooks();
        let mut options = WhisperContextParameters::default();
        options.use_gpu(false);
        let context =
            WhisperContext::new_from_buffer_with_params(&model, options).map_err(|_| fail)?;
        drop(model);
        let mut state = context.create_state().map_err(|_| fail)?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some(language));
        params.set_suppress_nst(true);
        params.set_translate(false);
        params.set_n_threads(
            std::thread::available_parallelism().map_or(2, |n| n.get().min(4)) as i32,
        );
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_print_special(false);
        params.set_no_context(true);
        state.full(params, pcm).map_err(|_| fail)?;
        let mut text = String::new();
        for segment in state.as_iter() {
            let part = segment.to_str_lossy().map_err(|_| fail)?;
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(part.trim());
        }
        if text.trim().is_empty() {
            return Err(NO_SPEECH);
        }
        Ok(text)
    }
}

#[test]
fn invalid_audio_fails_before_download() {
    let progress = AtomicUsize::new(0);
    assert!(Model::Base.run(vec![0; 64], "ru", true, &progress).is_err());
    assert_eq!(progress.load(Ordering::Relaxed), 0);
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "requires an offline Base model and Russian speech fixture"]
fn windows_offline_speech() {
    let dir = PathBuf::from(std::env::var_os("TMTX_MATRIX_FIXTURES").unwrap());
    let bytes = fs::read(dir.join("sample.ogg")).unwrap();
    let text = Model::Base
        .run(bytes, "ru", false, &AtomicUsize::new(0))
        .unwrap();
    assert!(text.chars().filter(|c| ('а'..='я').contains(c)).count() > 6);
}

#[test]
#[ignore = "requires an offline Base model and a 16 kHz mono Russian float32 fixture"]
fn automatic_speech_backend() {
    let dir = PathBuf::from(std::env::var_os("TMTX_SPEECH_FIXTURES").unwrap());
    let data = fs::read(dir.join("ggml-base.bin")).unwrap();
    assert_eq!(hex(&Sha256::digest(&data)), Model::Base.assets()[0].digest);
    let pcm: Vec<_> = fs::read(dir.join("speech.f32"))
        .unwrap()
        .chunks_exact(4)
        .map(|s| f32::from_le_bytes(s.try_into().unwrap()))
        .collect();
    let expected = std::env::var("TMTX_EXPECT_BACKEND").unwrap();
    let text = match expected.as_str() {
        "vulkan" => gpu::transcribe(&data, &pcm, "ru").expect("Vulkan failed"),
        "cpu" => {
            assert!(gpu::transcribe(&data, &pcm, "ru").is_none());
            Model::transcribe(data, &pcm, "ru").unwrap()
        }
        _ => panic!("expected cpu or vulkan"),
    };
    assert!(text.chars().filter(|c| ('а'..='я').contains(c)).count() > 6);
}

#[test]
fn speech_assets_and_saved_choices() {
    for model in [Model::Tiny, Model::Base, Model::Small] {
        assert_eq!(Model::from_pref(Some(model.name()), None, "ru"), model);
        for asset in model.assets() {
            assert_eq!(asset.digest.len(), 64);
            assert!(asset.url().ends_with(asset.name));
            assert!(asset.url().starts_with("https://huggingface.co/"));
        }
    }
    assert_eq!(
        Model::Tiny.assets().iter().map(|a| a.size).sum::<u64>(),
        39_215_792
    );
    assert_eq!(Model::Base.assets()[0].name, "ggml-base.bin");
    assert_eq!(Model::Small.assets()[0].name, "ggml-small.bin");
}

#[test]
fn only_russian_speech_defaults_to_tinyasr() {
    assert_eq!(Model::from_pref(None, None, "ru"), Model::Tiny);
    assert_eq!(Model::from_pref(None, Some("ui"), "ru"), Model::Tiny);
    assert_eq!(Model::from_pref(None, Some("ru"), "en"), Model::Tiny);
    assert_eq!(Model::from_pref(None, Some("fr"), "ru"), Model::Base);
    assert_eq!(Model::from_pref(None, Some("auto"), "ru"), Model::Base);
    assert_eq!(Model::from_pref(None, None, "en"), Model::Base);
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
                assert_eq!(Model::selected(), Model::Tiny);
                Model::Base.select().unwrap();
                assert_eq!(Model::selected(), Model::Base);
                Model::Tiny.select().unwrap();
                save(Model::Tiny.language_key(), "uk").unwrap();
            }
            "switch" => {
                assert_eq!(Model::selected(), Model::Tiny);
                Model::Small.select().unwrap();
                save(Model::Small.language_key(), "fr").unwrap();
            }
            "read" => {
                assert_eq!(Model::selected(), Model::Small);
                assert_eq!(
                    preference(Model::Tiny.language_key()).as_deref(),
                    Some("uk")
                );
                assert_eq!(
                    preference(Model::Small.language_key()).as_deref(),
                    Some("fr")
                );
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
