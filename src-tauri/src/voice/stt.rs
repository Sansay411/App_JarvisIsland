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

fn tiny_text(m: &tinyasr::Models, pcm: &[f32]) -> AppResult<String> {
    let lang = LANGUAGES[LANGUAGE.load(std::sync::atomic::Ordering::Relaxed)];
    let name = if lang == "en" {
        "Jarvis"
    } else {
        "Джарвис"
    };
    for (before, after) in PADDING {
        let mut t = tinyasr::Transcription::new(m, lang, tinyasr::DEFAULT_BEAM)
            .map_err(AppError::platform)?;
        t.set_context_phrases(&[name], NAME_BOOST);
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
            Engine::Tiny(m) => tiny_text(m, pcm)?,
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
