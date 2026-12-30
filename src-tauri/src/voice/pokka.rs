//! The offline voice: Pokka Mini, pure Rust, streamed at 24 kHz. The first
//! sound comes in well under 100 ms on a laptop CPU, where Supertonic needed
//! about two seconds for a sentence. Voice ids: `pokka-mini:ru` (male),
//! `pokka-mini:ru-f` (female). The engine is vendored in `vendor/pokka-core`.

use std::time::Instant;

use pokka_core::audio::{
    default_chunk_max_steps, short_chunk_silence_samples, SilenceStopMonitor, StreamSilenceTrimmer,
};
use pokka_core::frontend::PokkaFrontend;
use pokka_core::{GenParams, Runtime};

use super::models;
use super::tempo::Tempo;
use crate::error::{AppError, AppResult};

pub const ID: &str = "pokka-mini";
/// Voice preset → name in Settings, default first.
pub const SPEAKERS: &[(&str, &str)] = &[("ru", "Мужской"), ("ru-f", "Женский")];

pub const RATE: usize = 24_000;
/// One sentence at a time: the model was trained on single sentences.
const MAX_TOKENS: usize = 280;
/// 5 ms at the edges against clicks.
const FADE: usize = 120;
const SENTENCE_PAUSE: usize = RATE * 22 / 100;

pub struct PokkaVoice {
    runtime: Runtime,
    text: PokkaFrontend,
    speaker: String,
    rate: f32,
    pub name: String,
}

impl PokkaVoice {
    pub fn load(voice: &str, rate: f32) -> AppResult<PokkaVoice> {
        let asset = models::asset(ID).expect("catalog");
        if !asset.installed() {
            return Err(AppError::invalid(format!(
                "Голос «{}» не скачан — откройте Настройки → Голос",
                asset.label
            )));
        }
        let t = Instant::now();
        let speaker = voice.split_once(':').map_or("", |(_, s)| s);
        let (speaker, label) = SPEAKERS
            .iter()
            .find(|(id, _)| *id == speaker)
            .unwrap_or(&SPEAKERS[0]);
        let dir = asset.path();
        let broken = |e: String| AppError::platform(format!("Не удалось загрузить голос: {e}"));
        let runtime = Runtime::new(&dir, true, "cpu").map_err(broken)?;
        let text = PokkaFrontend::from_bundle_dir(&dir).map_err(broken)?;
        runtime.resolve_voice(speaker, None).map_err(broken)?;
        tracing::info!(
            ms = t.elapsed().as_millis() as u64,
            voice,
            "neural voice loaded"
        );
        Ok(PokkaVoice {
            runtime,
            text,
            speaker: speaker.to_string(),
            rate,
            name: format!("{} — {}", asset.label, label.to_lowercase()),
        })
    }

    /// Mono 24 kHz samples as they are made; `sink` returns `false` to stop.
    pub fn stream(&self, text: &str, sink: &mut dyn FnMut(&[f32]) -> bool) -> AppResult<()> {
        let cyrillic = text.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c));
        let lang = if cyrillic { "ru" } else { "en" };
        let failed = |e: String| AppError::platform(format!("Голос не смог озвучить текст: {e}"));
        let (_, latents) = self
            .runtime
            .resolve_voice(&self.speaker, None)
            .map_err(failed)?;
        let mut tempo = Tempo::new(self.rate);
        let mut live = true;
        let parts = self.text.split_text_for_tts(text, lang, None, MAX_TOKENS);
        for (i, (part, _)) in parts.iter().enumerate() {
            if !part.chars().any(char::is_alphanumeric) {
                continue;
            }
            let ids = self.text.encode(lang, part, None);
            let params = GenParams {
                max_steps: default_chunk_max_steps(ids.len()),
                ..GenParams::default()
            };
            // A short phrase sometimes misses its end and trails off in silence.
            let mut end = short_chunk_silence_samples(part, ids.len()).map(SilenceStopMonitor::new);
            let mut trim = StreamSilenceTrimmer::new(FADE);
            self.runtime
                .stream(&ids, latents, &params, |pcm| {
                    let (pcm, more) = end.as_mut().map_or((pcm, true), |m| m.filter(pcm));
                    if let Some(x) = trim.push(pcm) {
                        let x = tempo.push(&x);
                        live = x.is_empty() || sink(&x);
                    }
                    live && more
                })
                .map_err(failed)?;
            if !live {
                return Ok(());
            }
            let mut rest = trim.finish().unwrap_or_default();
            if i + 1 < parts.len() {
                rest.resize(rest.len() + SENTENCE_PAUSE, 0.0);
            }
            let rest = tempo.push(&rest);
            if !rest.is_empty() && !sink(&rest) {
                return Ok(());
            }
        }
        let rest = tempo.finish();
        if !rest.is_empty() {
            sink(&rest);
        }
        Ok(())
    }
}
