// SPDX-License-Identifier: GPL-3.0-or-later
//! Optional offline comparison. Run one model per process. Vulkan requires the optional worker.
use super::{Model, NO_SPEECH};
use std::{fs, path::PathBuf, time::Instant};

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn errors(reference: &[String], hypothesis: &[String]) -> usize {
    let mut row: Vec<_> = (0..=reference.len()).collect();
    for token in hypothesis {
        let mut diagonal = row[0];
        row[0] += 1;
        for (i, word) in reference.iter().enumerate() {
            let above = row[i + 1];
            row[i + 1] = (diagonal + usize::from(token != word)).min(1 + above.min(row[i]));
            diagonal = above;
        }
    }
    row[reference.len()]
}

#[test]
fn word_error_counts() {
    let reference = words("Ёж, шёл домой.");
    assert_eq!(errors(&reference, &words("еж шел Домой")), 0);
    assert_eq!(errors(&reference, &words("еж шел быстро домой")), 1);
    assert_eq!(errors(&reference, &words("я шел")), 2);
    assert_eq!(errors(&reference, &[]), 3);
}

#[test]
#[ignore = "requires ru.tsv, 16 kHz mono s16le clips and locally installed models"]
fn compare_russian_voice() {
    let dir = PathBuf::from(std::env::var_os("TMTX_SPEECH_FIXTURES").unwrap());
    let name = std::env::var("TMTX_BENCH_MODEL").unwrap();
    let worker = std::env::current_exe()
        .unwrap()
        .with_file_name(format!("tmtx-speech-gpu{}", std::env::consts::EXE_SUFFIX));
    let model = Model::from_pref(Some(&name), Some("ru"), "ru");
    assert_eq!(model.name(), name);
    let backend = std::env::var("TMTX_BENCH_BACKEND").unwrap_or_else(|_| "cpu".into());
    match backend.as_str() {
        "cpu" => assert!(
            !worker.is_file(),
            "Run the CPU comparison without a GPU worker"
        ),
        "vulkan" => assert!(
            worker.is_file() && model != Model::Tiny,
            "Vulkan requires Whisper and its GPU worker"
        ),
        _ => panic!("expected cpu or vulkan"),
    }
    println!("Backend {backend}");
    let list = fs::read_to_string(dir.join("ru.tsv")).unwrap();
    let (mut count, mut samples, mut ms, mut edits, mut total) = (0, 0, 0, 0, 0);
    for line in list.lines() {
        let (file, reference) = line.split_once('\t').unwrap();
        let data = fs::read(dir.join(file).with_extension("pcm")).unwrap();
        let pcm: Vec<_> = data
            .chunks_exact(2)
            .map(|p| f32::from(i16::from_le_bytes([p[0], p[1]])) / 32768.)
            .collect();
        let start = Instant::now();
        let text = if backend == "vulkan" {
            let weights = model.assets()[0].load().unwrap();
            super::gpu::transcribe(&weights, &pcm, "ru").expect("Vulkan failed")
        } else {
            match model.recognize(&pcm, "ru") {
                Ok(text) => text,
                Err(NO_SPEECH) => String::new(),
                Err(e) => panic!("{e}"),
            }
        };
        let elapsed = start.elapsed().as_millis();
        let reference = words(reference);
        let diff = errors(&reference, &words(&text));
        println!("{file} {elapsed}ms {diff}/{} {text}", reference.len());
        count += 1;
        samples += pcm.len();
        ms += elapsed;
        edits += diff;
        total += reference.len();
    }
    assert!(total > 0);
    println!(
        "RESULT {name} n={count} samples={samples} ms={ms} edits={edits}/{total} WER={:.2}%",
        100. * edits as f64 / total as f64
    );
    #[cfg(target_os = "linux")]
    if backend == "cpu" {
        println!(
            "{}",
            fs::read_to_string("/proc/self/status")
                .unwrap()
                .lines()
                .find(|line| line.starts_with("VmHWM:"))
                .unwrap()
        );
    }
}

#[test]
#[ignore = "requires cached TinyASR, FFmpeg and a Russian Opus fixture"]
fn tinyasr_auto_russian() {
    let dir = PathBuf::from(std::env::var_os("TMTX_SPEECH_FIXTURES").unwrap());
    let list = fs::read_to_string(dir.join("ru.tsv")).unwrap();
    let (file, reference) = list.lines().next().unwrap().split_once('\t').unwrap();
    let bytes = fs::read(dir.join(file)).unwrap();
    let text = Model::Tiny
        .run(
            bytes,
            "auto",
            false,
            &std::sync::atomic::AtomicUsize::new(0),
        )
        .unwrap();
    let reference = words(reference);
    assert!(
        errors(&reference, &words(&text)) < reference.len() / 2,
        "{text}"
    );
}

#[test]
#[ignore = "requires network access, a clean temporary model directory and an Opus fixture"]
fn tinyasr_first_download_and_reuse() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = PathBuf::from(std::env::var_os("TMTX_SPEECH_FIXTURES").unwrap());
    let list = fs::read_to_string(dir.join("ru.tsv")).unwrap();
    let bytes = fs::read(dir.join(list.split_once('\t').unwrap().0)).unwrap();
    let progress = AtomicUsize::new(0);
    assert!(!Model::Tiny.installed());
    let text = Model::Tiny
        .run(bytes.clone(), "ru", true, &progress)
        .unwrap();
    assert!(Model::Tiny.installed());
    assert_eq!(progress.load(Ordering::Relaxed), 100);
    assert_eq!(
        text,
        Model::Tiny.run(bytes, "ru", false, &progress).unwrap()
    );
    let reference = list.lines().next().unwrap().split_once('\t').unwrap().1;
    let reference = words(reference);
    assert!(errors(&reference, &words(&text)) < reference.len());
}
