// SPDX-License-Identifier: GPL-3.0-or-later
//! Keep Vulkan optional and isolate native driver crashes from the client.
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

const MAX_TEXT: u64 = 256 * 1024;
static RETRY_AFTER: Mutex<Option<Instant>> = Mutex::new(None);

fn worker(exe: &Path) -> PathBuf {
    #[cfg(unix)]
    if exe == Path::new("/usr/bin/tmtx") {
        return PathBuf::from("/usr/lib/tmtx/tmtx-speech-gpu");
    }
    exe.with_file_name(format!("tmtx-speech-gpu{}", std::env::consts::EXE_SUFFIX))
}

pub(super) fn transcribe(model: &[u8], pcm: &[f32], language: &str) -> Option<String> {
    if RETRY_AFTER.lock().ok()?.is_some_and(|t| t > Instant::now()) {
        return None;
    }
    let path = worker(&std::env::current_exe().ok()?);
    if !path.is_file() {
        return None;
    }
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    // Leave room for cold shader compilation, but bound a wedged driver.
    let timeout = Duration::from_secs(30 + pcm.len() as u64 / 32_000);
    let result = run(cmd.arg(language), model, pcm, timeout);
    if result.is_none()
        && let Ok(mut next) = RETRY_AFTER.lock()
    {
        *next = Some(Instant::now() + Duration::from_secs(300));
    }
    result
}

fn write_request(mut input: impl Write, model: &[u8], pcm: &[f32]) -> io::Result<()> {
    input.write_all(&(model.len() as u32).to_le_bytes())?;
    input.write_all(&(pcm.len() as u32).to_le_bytes())?;
    input.write_all(model)?;
    let mut block = [0u8; 16384];
    for samples in pcm.chunks(block.len() / 4) {
        for (dst, sample) in block.chunks_exact_mut(4).zip(samples) {
            dst.copy_from_slice(&sample.to_le_bytes());
        }
        input.write_all(&block[..samples.len() * 4])?;
    }
    Ok(())
}

fn run(cmd: &mut Command, model: &[u8], pcm: &[f32], timeout: Duration) -> Option<String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let input = child.stdin.take()?;
    let output = child.stdout.take()?;
    let started = Instant::now();
    // Both pipes can block. Keep the watchdog independent of the IO threads.
    thread::scope(|s| {
        let writer = s.spawn(move || write_request(input, model, pcm));
        let reader = s.spawn(move || {
            let mut text = String::new();
            output.take(MAX_TEXT + 1).read_to_string(&mut text)?;
            Ok::<_, io::Error>(text)
        });
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return None,
                Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(25)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        writer.join().ok()?.ok()?;
        let text = reader.join().ok()?.ok()?;
        (text.len() <= MAX_TEXT as usize && !text.trim().is_empty()).then_some(text)
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn unavailable_or_frozen_gpu_releases_the_audio_for_cpu() {
        assert_eq!(
            worker(Path::new("/usr/bin/tmtx")),
            Path::new("/usr/lib/tmtx/tmtx-speech-gpu")
        );
        let model = vec![0; 1 << 20];
        let run_mock = |cmd: &mut Command| run(cmd, &model, &[0.25], Duration::from_millis(500));
        assert_eq!(
            run_mock(Command::new("sh").args(["-c", "cat >/dev/null && printf 'Привет'"]))
                .as_deref(),
            Some("Привет")
        );
        assert!(run_mock(&mut Command::new("/bin/false")).is_none());
        assert!(run_mock(Command::new("/bin/sleep").arg("20")).is_none());
        assert!(
            run_mock(Command::new("sh").args(["-c", "cat >/dev/null; head -c 262145 /dev/zero"]))
                .is_none()
        );
    }
}
