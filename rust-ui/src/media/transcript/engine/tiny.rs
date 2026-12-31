// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Asset, BAD, FAILED, NO_SPEECH, Result};
use std::io::Read;
use tinyasr::{Files, Models, Transcription, Word};

const ASR: Asset = Asset {
    name: "en-ru-uk.tzf.gz",
    size: 33_400_935,
    digest: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
};
const VAD: Asset = Asset {
    name: "silero_vad.onnx.gz",
    size: 1_936_861,
    digest: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
};
const LID: Asset = Asset {
    name: "tinylid.bin.gz",
    size: 3_877_996,
    digest: "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876",
};
pub(super) const ASSETS: &[Asset] = &[ASR, VAD, LID];

fn unpack(asset: &Asset, size: usize) -> Result<Vec<u8>> {
    let compressed = asset.load()?;
    let mut raw = Vec::with_capacity(size + 1);
    flate2::read::GzDecoder::new(&compressed[..])
        .take(size as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| BAD)?;
    if raw.len() != size {
        return Err(BAD);
    }
    Ok(raw)
}

fn append(text: &mut String, words: impl Iterator<Item = Word>) {
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
}

pub(super) fn recognize(pcm: &[f32], language: &str) -> Result<String> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(4));
    let vad = unpack(&VAD, 2_204_103)?;
    let mut models = Models::load(Files {
        asr: &unpack(&ASR, 38_257_705)?,
        vad: &vad,
    })
    .map_err(|_| BAD)?;
    models.set_threads(threads);
    let detected;
    let lang = if language == "auto" {
        let mut lid =
            tinyasr::lid::Model::from_bytes(&unpack(&LID, 4_443_098)?).map_err(|_| BAD)?;
        lid.set_vad(&vad).map_err(|_| BAD)?;
        lid.set_threads(threads);
        detected = lid.detect(pcm, super::LANGUAGES).ok_or(NO_SPEECH)?.0;
        &detected
    } else {
        language
    };
    if !super::LANGUAGES.contains(&lang) {
        return Err(FAILED);
    }
    let mut session =
        Transcription::new(&models, lang, tinyasr::DEFAULT_BEAM).map_err(|_| FAILED)?;
    let mut text = String::new();
    for chunk in pcm.chunks(tinyasr::SAMPLE_RATE as usize) {
        session.push(chunk);
        append(&mut text, session.by_ref().flatten());
    }
    session.finish();
    append(&mut text, session.flatten());
    if text.trim().is_empty() {
        return Err(NO_SPEECH);
    }
    Ok(text)
}

#[test]
fn word_boundaries_in_transcript() {
    let mut text = String::new();
    for (s, join) in [
        ("Добрый", false),
        ("день", false),
        ("!", true),
        ("Как", false),
        ("дела?", false),
    ] {
        append(
            &mut text,
            std::iter::once(Word {
                text: s.to_owned(),
                join,
                start: 0.,
                end: 0.,
            }),
        );
    }
    assert_eq!(text, "Добрый день! Как дела?");
}
