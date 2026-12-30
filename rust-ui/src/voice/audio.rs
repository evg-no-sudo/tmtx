// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

#[cfg(unix)]
use std::os::fd::AsRawFd;
#[cfg(windows)]
mod win;
#[cfg(all(test, windows))]
use win::decode_with;
#[cfg(windows)]
pub(super) use win::record;

const INPUT: &str = gettext_noop!("Не удалось записать звук. Проверьте микрофон и доступ к нему.");
const ENCODE: &str = gettext_noop!("Не удалось подготовить голосовое сообщение.");
const UNSUPPORTED: &str = gettext_noop!("Формат этой записи не поддерживается для расшифровки.");
const DECODE: &str =
    gettext_noop!("Не удалось прочитать аудиодорожку. Возможно, запись повреждена.");
const MISSING: &str = gettext_noop!("Не удалось запустить FFmpeg. Проверьте установку приложения.");
const TOO_LONG: &str =
    gettext_noop!("Запись длиннее 15 минут. Расшифровка доступна для более коротких сообщений.");
const TIMEOUT: &str =
    gettext_noop!("Подготовка аудио заняла слишком много времени. Повторите попытку.");
const SPEECH_RATE: usize = 16000;
const RATE: usize = 24000;
const SECOND: usize = RATE * 2;
const MAX_SECONDS: usize = 900;

// Pipe both directions concurrently. No unencrypted voice files in /tmp.
#[cfg(unix)]
fn convert(tool: &str, args: &[&str], data: Vec<u8>, limit: usize) -> Option<Vec<u8>> {
    let mut child = Command::new("/usr/bin/timeout")
        .args(["-k", "2", "90", tool])
        .args(args)
        .args(["-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut input = child.stdin.take()?;
    let writer = std::thread::spawn(move || input.write_all(&data));
    let mut bytes = vec![];
    let result = child
        .stdout
        .take()?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes);
    let status = child.wait().ok()?;
    writer.join().ok()?.ok()?;
    result.ok()?;
    (status.success() && !bytes.is_empty() && bytes.len() <= limit).then_some(bytes)
}

#[cfg(unix)]
pub(crate) fn decode(bytes: Vec<u8>) -> Result<Vec<f32>, &'static str> {
    #[cfg(test)]
    if let Ok(binary) = std::env::var("TMTX_TEST_FFMPEG") {
        return decode_with(&binary, bytes);
    }
    decode_with("/usr/bin/ffmpeg", bytes)
}

#[cfg(unix)]
fn decode_with(ffmpeg: &str, bytes: Vec<u8>) -> Result<Vec<f32>, &'static str> {
    use crate::media::input::{container, memory_file};
    let format = container(&bytes)
        .ok_or(UNSUPPORTED)?
        .to_str()
        .map_err(|_| UNSUPPORTED)?;
    let input = memory_file(&bytes).map_err(|_| DECODE)?;
    drop(bytes);

    // Force a known demuxer. No probing playlists, network access, external
    // MOV tracks, or filenames derived from the sender.
    let mut command = Command::new("/usr/bin/timeout");
    command.args([
        "-k",
        "2",
        "90",
        ffmpeg,
        "-nostdin",
        "-loglevel",
        "error",
        "-threads",
        "1",
        "-protocol_whitelist",
        "file",
        "-f",
        format,
    ]);
    if format == "mov" {
        command.args(["-enable_drefs", "0", "-use_absolute_path", "0"]);
    }
    let mut child = command
        .args([
            "-i",
            "/proc/self/fd/0",
            "-map",
            "0:a:0",
            "-vn",
            "-sn",
            "-dn",
            "-ac",
            "1",
            "-ar",
            &SPEECH_RATE.to_string(),
            "-f",
            "s16le",
            "pipe:1",
        ])
        .env_remove("FFREPORT")
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| MISSING)?;

    // Bound the actual decoded samples. Do not trust duration metadata.
    let limit = MAX_SECONDS * SPEECH_RATE * 2;
    let mut raw = Vec::new();
    let result = child
        .stdout
        .take()
        .unwrap()
        .take(limit as u64 + 1)
        .read_to_end(&mut raw);
    let status = child.wait().map_err(|_| DECODE)?;
    result.map_err(|_| DECODE)?;
    if raw.len() > limit {
        return Err(TOO_LONG);
    }
    match status.code() {
        Some(124) => return Err(TIMEOUT),
        Some(125..=127) => return Err(MISSING),
        Some(0) if !raw.is_empty() && raw.len() % 2 == 0 => {}
        _ => return Err(DECODE),
    }
    Ok(raw
        .chunks_exact(2)
        .map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.)
        .collect())
}

#[cfg(windows)]
pub(crate) fn decode(bytes: Vec<u8>) -> Result<Vec<f32>, &'static str> {
    win::decode_with(&win::ffmpeg()?, bytes)
}

fn peak(bytes: &[u8]) -> f32 {
    bytes
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
        .max()
        .unwrap_or(0) as f32
        / 32768.
}

fn encode(pcm: Vec<u8>) -> Result<Upload, &'static str> {
    if pcm.len() < SECOND / 2 {
        return Err(gettext!("Слишком короткая запись."));
    }
    let duration = Duration::from_secs_f64(pcm.len() as f64 / SECOND as f64);
    let step = (pcm.len() / 2).div_ceil(100) * 2;
    let waveform = pcm.chunks(step).map(|part| peak(part).sqrt()).collect();
    #[cfg(windows)]
    let data = win::encode_opus(pcm);
    #[cfg(unix)]
    let data = convert(
        "/usr/bin/opusenc",
        &[
            "--quiet",
            "--raw",
            "--raw-rate",
            "24000",
            "--raw-chan",
            "1",
            "--raw-bits",
            "16",
            "--speech",
            "--bitrate",
            "32",
        ],
        pcm,
        24 * 1024 * 1024,
    );
    let data = data
        .filter(|data| data.starts_with(b"OggS"))
        .ok_or_else(|| crate::i18n::gettext(ENCODE))?;
    Ok(Upload {
        name: "voice.ogg".into(),
        data: Arc::new(data),
        mime: "audio/ogg".parse().unwrap(),
        dimensions: None,
        voice: Some((duration, waveform)),
    })
}

#[cfg(unix)]
pub(super) fn record(shared: &Shared) -> Result<Upload, &'static str> {
    let err = crate::i18n::gettext(INPUT);
    let mut child = Command::new("/usr/bin/parec")
        .args([
            "--raw",
            "--format=s16le",
            "--rate=24000",
            "--channels=1",
            "--latency-msec=50",
            "--client-name=TMTX",
            "--stream-name=TMTX",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| err)?;
    let result = capture(child.stdout.take().unwrap(), shared);
    let _ = child.kill();
    let _ = child.wait();
    let pcm = result?;
    shared.stop.store(true, Ordering::Relaxed);
    if shared.cancel.load(Ordering::Relaxed) {
        return Err(err);
    }
    encode(pcm)
}

#[cfg(unix)]
fn capture(
    mut output: std::process::ChildStdout,
    shared: &Shared,
) -> Result<Vec<u8>, &'static str> {
    let mut pcm = Vec::new();
    let mut buf = [0; SECOND / 20];
    let mut fd = libc::pollfd {
        fd: output.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let mut last = Instant::now();
    let err = crate::i18n::gettext(INPUT);
    while !shared.stop.load(Ordering::Relaxed) && pcm.len() < SECOND * MAX_SECONDS {
        // Poll so cancelling works even when the audio server stops producing data.
        let ready = unsafe { libc::poll(&mut fd, 1, 50) };
        if ready == 0 && last.elapsed() < Duration::from_secs(5) {
            continue;
        }
        if ready <= 0 {
            return Err(err);
        }
        let n = output.read(&mut buf).map_err(|_| err)?;
        if n == 0 {
            return Err(err);
        }
        last = Instant::now();
        pcm.extend_from_slice(&buf[..n]);
        let mut meter = shared.meter.lock().unwrap();
        meter.seconds = pcm.len() as f32 / SECOND as f32;
        meter.levels.rotate_left(1);
        meter.levels[47] = peak(&buf[..n]).sqrt();
    }
    pcm.truncate((pcm.len() & !1).min(MAX_SECONDS * SECOND));
    Ok(pcm)
}

#[test]
fn waveform_peaks_include_negative_samples() {
    assert_eq!(peak(&i16::MIN.to_le_bytes()), 1.);
    assert_eq!(peak(&[0; 16]), 0.);
    assert!(encode(vec![0; 100]).is_err());
}

#[test]
fn unknown_formats_and_missing_decoder_are_not_duration_errors() {
    assert_eq!(
        decode(b"#EXTM3U\nhttps://example.org/a".to_vec()),
        Err(UNSUPPORTED)
    );
    assert_eq!(
        decode_with("/nonexistent/ffmpeg".as_ref(), b"OggS".to_vec()),
        Err(MISSING)
    );
}

#[test]
fn voice_containers_and_duration_limit() {
    #[cfg(windows)]
    let binary = win::ffmpeg().unwrap();
    #[cfg(unix)]
    let binary = std::env::var("TMTX_TEST_FFMPEG").unwrap_or_else(|_| "/usr/bin/ffmpeg".into());
    if !std::path::Path::new(&binary).is_file() {
        eprintln!("Skipping codec integration test because FFmpeg is unavailable");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let generate = |ext: &str, seconds: &str| {
        let path = dir.path().join(format!("sample-{seconds}.{ext}"));
        let status = Command::new(&binary)
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=16000",
                "-t",
                seconds,
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success(), "{ext}");
        std::fs::read(path).unwrap()
    };
    for ext in ["m4a", "webm", "ogg", "mp3", "aac", "flac", "wav"] {
        let samples = decode_with(&binary, generate(ext, "1")).unwrap();
        assert!(samples.len().abs_diff(SPEECH_RATE) < 2048, "{ext}");
        assert!(samples.iter().any(|v| v.abs() > 0.05), "{ext}");
    }
    assert_eq!(decode_with(&binary, b"OggSbroken".to_vec()), Err(DECODE));
    assert!(matches!(
        decode_with(&binary, generate("flac", "901")),
        Err(TOO_LONG)
    ));
}

#[cfg(all(windows, test))]
pub(crate) fn test_clip() -> Upload {
    encode(vec![0; SECOND]).unwrap()
}
