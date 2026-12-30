//! Local speech recognition, one of two engines on the CPU:
//!
//! - **TinyASR** (Telegram; Zapformer INT4, 38 MB in memory): the default. About
//!   twice as fast as GigaAM on whole requests and near instant on one-word
//!   commands. Vendored in `vendor/tinyasr`.
//! - **GigaAM v4** (Sber; NeMo RNN-T through sherpa-onnx): larger, steadier in a
//!   noisy room, and reads Russian and English mixed in one phrase.
//!
//! `cargo run --example asr_bench` compares them.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;
use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig};

use super::models::{self, find_file, native_path};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub text: String,
    pub ms: u64,
}

enum Engine {
    Tiny(Box<tinyasr::Models>),
    Giga(OfflineRecognizer),
}

pub struct Recognizer {
    pub dir: PathBuf,
    engine: Engine,
}

/// TinyASR wants a newer Silero than the detector in `vad.rs` uses.
const TINY_VAD: &[u8] = include_bytes!("../../vendor/tinyasr/models/silero_vad.onnx.gz");
/// Languages of the TinyASR model; it hears exactly one at a time.
pub const LANGUAGES: [&str; 3] = ["ru", "en", "uk"];
static LANGUAGE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Choose the language TinyASR listens in (unknown: Russian).
pub fn set_language(code: &str) {
    let i = LANGUAGES.iter().position(|l| *l == code).unwrap_or(0);
    LANGUAGE.store(i, std::sync::atomic::Ordering::Relaxed);
}

/// Pull toward the assistant's own name, which the model has rarely heard.
/// With 2.5 every synthetic «Джарвис» but one came out right, against five
/// missed without it.
const NAME_BOOST: f32 = 2.5;
/// Names of programs and words of the desk that the model takes for ordinary
/// ones («в Фигме» came out as «в фильме»). Forms as they are said.
const DESK: &[&str] = &[
    "Джарвис",
    "Фигма",
    "Фигме",
    "Фигму",
    "Дискорд",
    "Телеграм",
    "Телеграме",
    "Ютуб",
    "Хром",
    "Эксель",
    "Ворд",
    "Стим",
    "Спотифай",
    "лендинг",
    "монитор",
];
/// Silence (samples before, after) around an utterance. The detector cuts so
/// close to the first sound that single words came out empty; when the first
/// try has no words, more room is given once.
const PADDING: [(usize, usize); 2] = [(3_200, 0), (8_000, 8_000)];
/// Only a short clip is tried twice: a longer one without words is noise.
const RETRY_UP_TO: usize = 3 * 16_000;

fn threads() -> usize {
    std::thread::available_parallelism()
        .map_or(2, |n| n.get() / 2)
        .clamp(1, 4)
}

fn need(p: Option<PathBuf>, what: &str) -> AppResult<String> {
    let p = p.ok_or_else(|| {
        AppError::Storage(format!(
            "В папке модели распознавания нет файла {what} — скачайте модель заново"
        ))
    })?;
    native_path(&p)
}

fn load_tiny(file: &Path) -> AppResult<tinyasr::Models> {
    let mut vad = Vec::new();
    flate2::read::GzDecoder::new(TINY_VAD)
        .read_to_end(&mut vad)
        .map_err(|e| AppError::internal(e.to_string()))?;
    let asr = std::fs::read(file)
        .map_err(|e| AppError::Storage(format!("Модель распознавания не читается: {e}")))?;
    let mut m = tinyasr::Models::load(tinyasr::Files {
        asr: &asr,
        vad: &vad,
    })
    .map_err(|e| AppError::platform(format!("Не удалось загрузить TinyASR: {e}")))?;
    m.set_threads(threads());
    Ok(m)
}

fn load_giga(dir: &Path) -> AppResult<OfflineRecognizer> {
    let mut cfg = OfflineRecognizerConfig::default();
    cfg.model_config.transducer = OfflineTransducerModelConfig {
        encoder: Some(need(find_file(dir, "encoder", ".onnx"), "encoder")?),
        decoder: Some(need(find_file(dir, "decoder", ".onnx"), "decoder")?),
        joiner: Some(need(find_file(dir, "joiner", ".onnx"), "joiner")?),
    };
    cfg.model_config.tokens = Some(need(
        Some(dir.join("tokens.txt")).filter(|p| p.is_file()),
        "tokens.txt",
    )?);
    cfg.model_config.model_type = Some("nemo_transducer".into());
    // GigaAM's feature extractor uses 64 mel bins; the sherpa default of
    // 80 is for other NeMo transducers.
    cfg.feat_config.feature_dim = 64;
    let logical = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    cfg.model_config.num_threads = (logical / 2).clamp(2, 6) as i32;
    cfg.model_config.provider = Some("cpu".into());
    cfg.decoding_method = Some("greedy_search".into());
    OfflineRecognizer::create(&cfg)
        .ok_or_else(|| AppError::platform("Не удалось загрузить модель распознавания речи"))
}

fn tiny_text(
    m: &tinyasr::Models,
    pcm: &[f32],
    vocabulary: &[&str],
    boost: f32,
) -> AppResult<String> {
    let lang = LANGUAGES[LANGUAGE.load(std::sync::atomic::Ordering::Relaxed)];
    for (before, after) in PADDING {
        let mut t = tinyasr::Transcription::new(m, lang, tinyasr::DEFAULT_BEAM)
            .map_err(AppError::platform)?;
        t.set_context_phrases(vocabulary, boost);
        t.push(&vec![0.0; before]);
        t.push(pcm);
        t.push(&vec![0.0; after]);
        t.finish();
        let mut text = String::new();
        for w in t.flatten() {
            if !text.is_empty() && !w.join {
                text.push(' ');
            }
            text.push_str(&w.text);
        }
        if !text.trim().is_empty() || pcm.len() > RETRY_UP_TO {
            return Ok(text);
        }
    }
    Ok(String::new())
}

impl Recognizer {
    /// `path`: a TinyASR `.tzf` file or the unpacked GigaAM folder.
    pub fn load(path: &Path) -> AppResult<Recognizer> {
        let t = Instant::now();
        let engine = if path.extension().is_some_and(|e| e == "tzf") {
            Engine::Tiny(Box::new(load_tiny(path)?))
        } else {
            Engine::Giga(load_giga(path)?)
        };
        tracing::info!(ms = t.elapsed().as_millis() as u64, model = %path.display(), "speech recogniser loaded");
        Ok(Recognizer {
            dir: path.to_path_buf(),
            engine,
        })
    }

    /// Load one of the catalogue's recognisers (or the other, see `stt_asset`).
    pub fn load_id(id: &str) -> AppResult<Recognizer> {
        Self::load(&models::stt_asset(id).path())
    }

    /// Transcribe mono 16 kHz audio.
    pub fn transcribe(&self, pcm: &[f32]) -> AppResult<Transcript> {
        let t = Instant::now();
        let text = match &self.engine {
            Engine::Tiny(m) => {
                let lang = LANGUAGES[LANGUAGE.load(std::sync::atomic::Ordering::Relaxed)];
                let words: &[&str] = if lang == "en" { &["Jarvis"] } else { DESK };
                tiny_text(m, pcm, words, NAME_BOOST)?
            }
            Engine::Giga(rec) => {
                let stream = rec.create_stream();
                stream.accept_waveform(16_000, pcm);
                rec.decode(&stream);
                stream.get_result().map(|r| r.text).unwrap_or_default()
            }
        };
        Ok(Transcript {
            text: text.trim().to_string(),
            ms: t.elapsed().as_millis() as u64,
        })
    }
}

/// Letters per second of sound (pauses left out) from which speech is hurried.
/// Measured on synthetic phrases: 16 to 22 at a normal pace, 22 to 31 when
/// sped up 1.4 times.
const HURRIED: f32 = 23.0;
/// How much a hurried phrase is slowed down for the second decode.
const SLOWED: f32 = 0.8;

/// Letters of `text` per second of voiced sound in `pcm` (16 kHz).
pub(super) fn letters_per_second(pcm: &[f32], text: &str) -> f32 {
    let frames: Vec<f32> = pcm
        .chunks(320)
        .map(|f| f.iter().map(|s| s * s).sum::<f32>() / f.len() as f32)
        .collect();
    let top = frames.iter().copied().fold(0.0, f32::max);
    // 30 dB below the loudest frame is a pause.
    let voiced = frames.iter().filter(|e| **e > top * 1e-3).count();
    if top <= 0.0 || voiced == 0 {
        return 0.0;
    }
    text.chars().filter(|c| c.is_alphanumeric()).count() as f32 / (voiced as f32 * 0.02)
}

impl Recognizer {
    /// `transcribe`, and once more from a slowed-down copy when the speech is
    /// hurried so words run together: said twice as fast, the name was
    /// lost by GigaAM in 4 of 8 phrases as it is and in 1 of 8 slowed down.
    pub fn hear(&self, pcm: &[f32]) -> AppResult<Transcript> {
        let first = self.transcribe(pcm)?;
        if letters_per_second(pcm, &first.text) < HURRIED {
            return Ok(first);
        }
        let mut slow = super::tempo::Tempo::new(SLOWED);
        let mut copy = slow.push(pcm);
        copy.extend(slow.finish());
        let second = self.transcribe(&copy)?;
        let named = |t: &Transcript| super::wake::addressed(&t.text).is_some();
        let text = if second.text.is_empty() || (named(&first) && !named(&second)) {
            first.text
        } else {
            second.text
        };
        Ok(Transcript {
            text,
            ms: first.ms + second.ms,
        })
    }
}

/// Recognised text worth sending to the agent: has letters, is not a lone
/// filler sound.
pub fn is_meaningful(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .any(|w| !is_filler(w))
}

/// «Хм», «ммм», «эээ», «Hmm» — sounds, not words (repeats collapsed).
fn is_filler(word: &str) -> bool {
    let mut collapsed = String::new();
    for c in word.chars() {
        if !collapsed.ends_with(c) {
            collapsed.push(c);
        }
    }
    matches!(
        collapsed.as_str(),
        "а" | "э"
            | "м"
            | "эм"
            | "хм"
            | "мх"
            | "угу"
            | "ага"
            | "мгм"
            | "ох"
            | "ах"
            | "m"
            | "hm"
            | "h"
            | "uh"
            | "um"
            | "ah"
            | "eh"
            | "oh"
    )
}

#[cfg(test)]
mod tests {
    use super::is_meaningful;

    #[test]
    fn filters_fillers() {
        assert!(is_meaningful("Открой браузер."));
        assert!(is_meaningful("Стоп!"));
        assert!(!is_meaningful(" ... "));
        assert!(!is_meaningful("Мм."));
    }

    #[test]
    fn repeated_or_latin_fillers_are_not_commands_but_real_words_survive() {
        for text in ["Хм-хм.", "Мм, эм, хм.", "MM", "Hmm."] {
            assert!(!is_meaningful(text), "filler accepted as a command: {text}");
        }
        for text in ["Стоп!", "Нет.", "Мама", "А какая громкость?"] {
            assert!(is_meaningful(text), "real words discarded: {text}");
        }
    }
}

#[cfg(test)]
mod live {
    use super::*;
    use crate::voice::{conditioner, tts::Speaker};

    const SAID: &[&str] = &[
        "Джарвис, создай макет простого сайта в Фигме.",
        "Открой Фигму и сделай новый проект.",
        "Сделай лендинг для кофейни в Фигме.",
        "Открой Дискорд на втором мониторе.",
        "Джарвис, напиши Артёму в Телеграме, что я буду через час.",
        "Запусти Стим и включи музыку в Спотифай.",
        "Открой Ютуб и найди обзор видеокарты.",
        "Закрой Хром и открой Эксель.",
        "Перенеси окно Ворда на левый монитор.",
        "Сделай фон в Фотошопе прозрачным.",
        "Я вчера смотрел фильм, в фильме был смешной момент.",
        "Включи свет в спальне и открой папку загрузки.",
        "Посмотри, что не так в этом коде, и почини.",
        "Покажи последние сообщения в Ватсапе.",
    ];
    /// Everyday requests with none of the names from [`DESK`] but his own.
    const PLAIN: &[&str] = &[
        "Напомни мне завтра утром забрать посылку с почты.",
        "Какая погода будет в выходные, стоит ли брать зонт?",
        "Удали дубликаты фотографий из папки с отпуском.",
        "Переведи этот абзац на английский и сделай его короче.",
        "Почему компьютер так шумит, когда я ничего не делаю?",
        "Составь список покупок на неделю для семьи из четырёх человек.",
        "Сверни все окна, кроме того, где открыта таблица.",
        "Расскажи коротко, чем закончилась вчерашняя встреча.",
        "Поставь громкость потише и выключи уведомления до вечера.",
        "Найди письмо от бухгалтера про счёт за ноябрь.",
        "Объясни простыми словами, как работает ипотека.",
        "Перепиши этот текст так, чтобы он звучал дружелюбнее.",
    ];

    fn words(t: &str) -> Vec<String> {
        t.to_lowercase()
            .replace('ё', "е")
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    }

    fn lost(said: &str, heard: &str) -> usize {
        let (a, b) = (words(said), words(heard));
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.iter().enumerate() {
            let mut diag = row[0];
            row[0] = i + 1;
            for (j, y) in b.iter().enumerate() {
                let next = (diag + usize::from(x != y))
                    .min(row[j] + 1)
                    .min(row[j + 1] + 1);
                diag = std::mem::replace(&mut row[j + 1], next);
            }
        }
        row[b.len()]
    }

    /// Requests with the names of programs, said by the offline voices, clean
    /// and in a noisy room: words lost and the time of a decode.
    /// `cargo test --lib live_desk_words -- --ignored --nocapture`
    #[test]
    #[ignore = "loads the voices and both recognisers"]
    fn live_desk_words() {
        let mut clips: Vec<(&str, Vec<f32>)> = Vec::new();
        for voice in [crate::voice::tts::local_voice().as_str(), "pokka-mini:ru-f"] {
            let v = match Speaker::new(voice, 1.15) {
                Ok(v) => v,
                Err(e) => {
                    println!("{voice}: {e}");
                    continue;
                }
            };
            for said in SAID.iter().chain(PLAIN) {
                let pcm = v.synthesize(said, 16_000).unwrap();
                clips.push((said, pcm.iter().map(|s| f32::from(*s) / 32768.0).collect()));
            }
        }
        let noisy = |pcm: &[f32]| -> Vec<f32> {
            let level = (pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len() as f32).sqrt();
            let (mut seed, mut low) = (7u32, 0.0f32);
            pcm.iter()
                .map(|s| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let white = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                    low = low * 0.9 + white * 0.1;
                    s + low * level * 1.7
                })
                .collect()
        };
        let tiny = load_tiny(&models::asset("tinyasr").unwrap().path()).unwrap();
        let giga = load_giga(&models::asset("gigaam-v4").unwrap().path()).unwrap();
        let engine = std::sync::Arc::new(crate::voice::local::SttEngine::default());
        engine.warm_exact(Some(models::asset("gigaam-v4").unwrap().path()));
        let started = Instant::now();
        while !engine.exact_ready() && started.elapsed().as_secs() < 30 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        println!("exact one loaded in {} ms", started.elapsed().as_millis());
        for noise in [false, true] {
            type Decode<'a> = Box<dyn Fn(&[f32]) -> String + 'a>;
            let runs: Vec<(String, Decode)> = vec![
                (
                    "tiny, name only".into(),
                    Box::new(|p| tiny_text(&tiny, p, &["Джарвис"], 2.5).unwrap()),
                ),
                (
                    "tiny, desk 2.5".into(),
                    Box::new(|p| tiny_text(&tiny, p, DESK, 2.5).unwrap()),
                ),
                (
                    "as the app".into(),
                    Box::new(|p| {
                        let (tiny, giga) = ("tinyasr", "gigaam-v4");
                        let path = |id| models::asset(id).unwrap().path();
                        engine
                            .hear_request(
                                &path(tiny),
                                Some(path(giga)),
                                p,
                                false,
                                &Default::default(),
                            )
                            .unwrap()
                            .text
                    }),
                ),
                (
                    "gigaam".into(),
                    Box::new(|p| {
                        let s = giga.create_stream();
                        s.accept_waveform(16_000, p);
                        giga.decode(&s);
                        s.get_result().map(|r| r.text).unwrap_or_default()
                    }),
                ),
            ];
            for (name, decode) in &runs {
                for (set, list) in [("names", SAID), ("plain", PLAIN)] {
                    let (mut bad, mut all) = (0, 0);
                    let (mut ms, mut wrong) = (Vec::new(), Vec::new());
                    for (said, pcm) in clips.iter().filter(|(said, _)| list.contains(said)) {
                        let pcm = conditioner::peak_normalize(&if noise {
                            noisy(pcm)
                        } else {
                            pcm.clone()
                        });
                        let t = Instant::now();
                        let heard = decode(&pcm);
                        ms.push(t.elapsed().as_millis() as u64);
                        let n = lost(said, &heard);
                        (bad, all) = (bad + n, all + words(said).len());
                        if n > 0 {
                            wrong.push(heard);
                        }
                    }
                    ms.sort_unstable();
                    println!(
                        "noise {noise} | {set} | {name:16} | lost {bad}/{all} | median {} ms, worst {} | {wrong:?}",
                        ms[ms.len() / 2],
                        ms[ms.len() - 1]
                    );
                }
            }
        }
    }
}
