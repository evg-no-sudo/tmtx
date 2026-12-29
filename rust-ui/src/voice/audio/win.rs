// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Media::Audio::*;

pub(super) fn ffmpeg() -> Result<PathBuf, &'static str> {
    std::env::current_exe()
        .map(|p| p.with_file_name("ffmpeg.exe"))
        .map_err(|_| MISSING)
}

// Pipe both directions concurrently and bound output and wall time. Neither
// filenames nor options are supplied by the sender. No cleartext scratch files.
fn run(path: &Path, args: &[&str], data: Vec<u8>, limit: usize) -> Result<Vec<u8>, &'static str> {
    let mut child = Command::new(path)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .env_remove("FFREPORT")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-threads",
            "1",
            "-protocol_whitelist",
            "pipe",
        ])
        .args(args)
        .arg("pipe:1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| MISSING)?;
    let mut input = child.stdin.take().ok_or(DECODE)?;
    let output = child.stdout.take().ok_or(DECODE)?;
    let write = std::thread::spawn(move || input.write_all(&data));
    let read = std::thread::spawn(move || {
        let mut result = Vec::new();
        output
            .take(limit as u64 + 1)
            .read_to_end(&mut result)
            .map(|_| result)
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if started.elapsed() < Duration::from_secs(90) => {
                std::thread::sleep(Duration::from_millis(25));
            }
            other => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(if other.is_err() { DECODE } else { TIMEOUT });
            }
        }
    };
    let written = write.join();
    let bytes = read.join().map_err(|_| DECODE)?.map_err(|_| DECODE)?;
    if bytes.len() > limit {
        return Err(TOO_LONG);
    }
    if !status?.success() || bytes.is_empty() || !matches!(written, Ok(Ok(()))) {
        return Err(DECODE);
    }
    Ok(bytes)
}
pub(super) fn encode_opus(pcm: Vec<u8>) -> Option<Vec<u8>> {
    run(
        &ffmpeg().ok()?,
        &[
            "-f",
            "s16le",
            "-ar",
            "24000",
            "-ac",
            "1",
            "-i",
            "pipe:0",
            "-c:a",
            "libopus",
            "-application",
            "voip",
            "-b:a",
            "32k",
            "-f",
            "ogg",
        ],
        pcm,
        24 * 1024 * 1024,
    )
    .ok()
}
pub(super) fn decode_with(path: &Path, bytes: Vec<u8>) -> Result<Vec<f32>, &'static str> {
    let format = crate::media::input::container(&bytes)
        .ok_or(UNSUPPORTED)?
        .to_str()
        .map_err(|_| UNSUPPORTED)?;
    let mut args = vec!["-f", format];
    if format == "mov" {
        args.extend(["-enable_drefs", "0", "-use_absolute_path", "0"]);
    }
    args.extend([
        "-i", "pipe:0", "-map", "0:a:0", "-vn", "-sn", "-dn", "-ac", "1", "-ar", "16000", "-f",
        "s16le",
    ]);
    let pcm = run(path, &args, bytes, MAX_SECONDS * SPEECH_RATE * 2)?;
    if pcm.len() % 2 != 0 {
        return Err(DECODE);
    }
    Ok(pcm
        .chunks_exact(2)
        .map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.)
        .collect())
}

const SIZE: u32 = std::mem::size_of::<WAVEHDR>() as u32;
// Keep the headers and PCM storage stationary until WinMM returns ownership.
struct Input {
    handle: HWAVEIN,
    buffers: Box<[[u8; SECOND / 20]; 4]>,
    headers: Box<[WAVEHDR; 4]>,
}
impl Drop for Input {
    fn drop(&mut self) {
        // SAFETY: reset synchronously returns every pending input buffer.
        unsafe {
            waveInReset(self.handle);
            for i in 0..4 {
                waveInUnprepareHeader(self.handle, self.headers.as_mut_ptr().add(i), SIZE);
            }
            waveInClose(self.handle);
        }
    }
}
impl Input {
    fn queue(&mut self, i: usize) -> Result<(), &'static str> {
        // SAFETY: this header is either new or unprepared and no longer queued.
        unsafe {
            let h = self.headers.as_mut_ptr().add(i);
            *h = WAVEHDR {
                lpData: self.buffers[i].as_mut_ptr(),
                dwBufferLength: (SECOND / 20) as u32,
                ..Default::default()
            };
            if waveInPrepareHeader(self.handle, h, SIZE) != 0
                || waveInAddBuffer(self.handle, h, SIZE) != 0
            {
                return Err(crate::i18n::gettext(INPUT));
            }
        }
        Ok(())
    }
}
pub(in crate::voice) fn record(shared: &Shared) -> Result<Upload, &'static str> {
    let error = crate::i18n::gettext(INPUT);
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE as u32,
        nAvgBytesPerSec: SECOND as u32,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut handle = std::ptr::null_mut();
    // SAFETY: WAVE_MAPPER selects the default microphone. No callbacks.
    if unsafe { waveInOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, 0) } != 0 {
        return Err(error);
    }
    let mut input = Input {
        handle,
        buffers: Box::new([[0; SECOND / 20]; 4]),
        headers: Box::new([WAVEHDR::default(); 4]),
    };
    for i in 0..4 {
        input.queue(i)?;
    }
    if unsafe { waveInStart(handle) } != 0 {
        return Err(error);
    }
    let mut i = 0;
    let mut pcm = Vec::new();
    let mut last = Instant::now();
    while !shared.stop.load(Ordering::Relaxed) && pcm.len() < SECOND * MAX_SECONDS {
        // Unprepare returns WAVERR_STILLPLAYING while the driver owns this buffer.
        let h = unsafe { input.headers.as_mut_ptr().add(i) };
        match unsafe { waveInUnprepareHeader(handle, h, SIZE) } {
            0 => (),
            WAVERR_STILLPLAYING if last.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            _ => return Err(error),
        }
        let count = unsafe { (*h).dwBytesRecorded } as usize;
        if count == 0 || count > SECOND / 20 || count % 2 != 0 {
            return Err(error);
        }
        last = Instant::now();
        let data = &input.buffers[i][..count];
        pcm.extend_from_slice(data);
        {
            let mut meter = shared.meter.lock().unwrap();
            meter.seconds = pcm.len() as f32 / SECOND as f32;
            meter.levels.rotate_left(1);
            meter.levels[47] = peak(data).sqrt();
        }
        input.queue(i)?;
        i = (i + 1) % 4;
    }
    drop(input);
    shared.stop.store(true, Ordering::Relaxed);
    if shared.cancel.load(Ordering::Relaxed) {
        return Err(error);
    }
    pcm.truncate(MAX_SECONDS * SECOND);
    encode(pcm)
}
#[test]
fn opus_roundtrip() {
    let clip = encode(vec![0; SECOND]).unwrap();
    assert!(clip.data.starts_with(b"OggS"));
    assert!(
        decode((*clip.data).clone())
            .unwrap()
            .len()
            .abs_diff(SPEECH_RATE)
            < 512
    );
}

#[cfg(test)]
#[test]
#[ignore = "requires an explicitly provisioned test audio input"]
fn windows_input() {
    let shared = Shared {
        stop: false.into(),
        cancel: false.into(),
        meter: Mutex::new(Meter {
            seconds: 0.,
            levels: [0.; 48],
        }),
    };
    std::thread::scope(|s| {
        let t = s.spawn(|| record(&shared));
        std::thread::sleep(Duration::from_secs(2));
        shared.stop.store(true, Ordering::Relaxed);
        let clip = t.join().unwrap().unwrap();
        assert!(clip.voice.unwrap().0.as_millis() >= 500);
    });
}
