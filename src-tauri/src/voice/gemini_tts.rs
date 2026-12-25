//! Gemini voices (the user's own AI Studio key, shared with the Gemini chat
//! preset): `streamGenerateContent?alt=sse` with an AUDIO response returns
//! base64 PCM16 mono at 24 kHz — exactly the playback format — in chunks.
//! Measured 2026-11-30: a 3.4 s Russian phrase arrives in ≈1.6 s on
//! 3.8 Flash Lite TTS, ≈2.7 s to the first chunk on 3.8 Flash TTS.
//! Only the reply text leaves the PC; on any failure the local voice speaks.

use std::io::{BufRead, BufReader};
use std::time::{Duration, Instant};

use base64::Engine;
use parking_lot::Mutex;

use crate::ai::gemini;
use crate::error::{AppError, AppResult};

/// Voice ids in settings: `gemini:<VoiceName>`.
pub const PREFIX: &str = "gemini:";

/// Fast model first; the full one if an account doesn't have it.
pub const MODELS: &[&str] = &[
    "gemini-3.8-flash-lite-tts",
    "gemini-3.8-flash-tts",
    "gemini-2.5-flash-preview-tts",
];

/// Charon: Google's "informative" low male voice, the closest to JARVIS.
pub const DEFAULT_VOICE: &str = "Charon";

/// Prebuilt Gemini voices that read Russian well (name, how it sounds).
pub const VOICES: &[(&str, &str)] = &[
    ("Charon", "Харон, спокойный мужской"),
    ("Orus", "Орус, твёрдый мужской"),
    ("Iapetus", "Япет, ясный мужской"),
    ("Algenib", "Альгениб, низкий с хрипотцой"),
    ("Rasalgethi", "Расальгети, деловой мужской"),
    ("Fenrir", "Фенрир, живой мужской"),
    ("Puck", "Пак, бодрый мужской"),
    ("Kore", "Кора, уверенный женский"),
    ("Sulafat", "Сулафат, тёплый женский"),
    ("Aoede", "Аэда, лёгкий женский"),
    ("Despina", "Деспина, мягкий женский"),
    ("Zephyr", "Зефир, яркий женский"),
];

/// Until when Gemini is not asked (bad key, quota): each refused request
/// would cost a round trip before the local voice speaks.
static REFUSED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// Index into `MODELS` of the first model this key can use.
static MODEL_AT: Mutex<usize> = Mutex::new(0);

pub fn configured() -> bool {
    gemini::configured()
}

pub fn forget_refusal() {
    *REFUSED_UNTIL.lock() = None;
    *MODEL_AT.lock() = 0;
}

pub fn label(voice: &str) -> String {
    VOICES
        .iter()
        .find(|(id, _)| *id == voice)
        .map(|(_, n)| n.split(',').next().unwrap_or(n).to_string())
        .unwrap_or_else(|| voice.to_string())
}

pub struct GeminiVoice {
    pub voice: String,
    pub name: String,
    key: String,
    http: reqwest::blocking::Client,
}

/// PCM16 LE bytes of one SSE event's audio parts (`None`: not JSON).
fn event_pcm(data: &str) -> AppResult<Option<Vec<u8>>> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else {
        return Ok(None);
    };
    if let Some(err) = v.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("ошибка");
        return Err(AppError::platform(format!(
            "Голос Gemini: {}",
            msg.chars().take(160).collect::<String>()
        )));
    }
    let mut out = Vec::new();
    let parts = v
        .pointer("/candidates/0/content/parts")
        .and_then(|p| p.as_array());
    for p in parts.into_iter().flatten() {
        let Some(b64) = p.pointer("/inlineData/data").and_then(|d| d.as_str()) else {
            continue;
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| AppError::platform("Голос Gemini прислал повреждённый звук"))?;
        out.extend_from_slice(&bytes);
    }
    Ok(Some(out))
}

impl GeminiVoice {
    pub fn new(voice: &str) -> AppResult<GeminiVoice> {
        let key = gemini::key().ok_or_else(|| {
            AppError::invalid("Для голоса Gemini нужен ключ AI Studio — Настройки → Голос")
        })?;
        if voice.is_empty() || !voice.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(AppError::invalid("Неверный голос Gemini"));
        }
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .map_err(|e| AppError::internal(e.to_string()))?;
        let v = GeminiVoice {
            voice: voice.to_string(),
            name: label(voice),
            key,
            http,
        };
        v.warm();
        Ok(v)
    }

    /// Open the TLS connection ahead of the first phrase (free: a model read).
    fn warm(&self) {
        let (http, key) = (self.http.clone(), self.key.clone());
        std::thread::spawn(move || {
            let _ = http
                .get(format!("{}/models/{}", gemini::NATIVE_BASE, MODELS[0]))
                .header("x-goog-api-key", key)
                .send();
        });
    }

    /// PCM16 mono at 24 kHz, handed to `sink` as it arrives; `sink` returns
    /// false to stop (the phrase was hushed).
    pub fn stream(&self, text: &str, sink: &mut dyn FnMut(&[i16]) -> bool) -> AppResult<()> {
        if REFUSED_UNTIL
            .lock()
            .is_some_and(|until| Instant::now() < until)
        {
            return Err(AppError::platform(
                "Gemini отказал недавно — говорю локальным голосом",
            ));
        }
        let body = serde_json::json!({
            "contents": [{ "parts": [{ "text": text }] }],
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": { "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": self.voice } } },
            },
        });
        let res = loop {
            let at = *MODEL_AT.lock();
            let model = MODELS[at.min(MODELS.len() - 1)];
            let res = self
                .http
                .post(format!(
                    "{}/models/{model}:streamGenerateContent?alt=sse",
                    gemini::NATIVE_BASE
                ))
                .header("x-goog-api-key", &self.key)
                .json(&body)
                .send()
                .map_err(|e| AppError::platform(format!("Голос Gemini недоступен: {e}")))?;
            // A model this key doesn't have: try the next one, once per run.
            if res.status().as_u16() == 404 && at + 1 < MODELS.len() {
                *MODEL_AT.lock() = at + 1;
                continue;
            }
            break res;
        };
        let status = res.status();
        if !status.is_success() {
            let pause = match status.as_u16() {
                400 | 401 | 403 => Some(Duration::from_secs(6 * 3600)),
                429 => Some(Duration::from_secs(120)),
                _ => None,
            };
            if let Some(p) = pause {
                *REFUSED_UNTIL.lock() = Some(Instant::now() + p);
            }
            tracing::warn!(status = status.as_u16(), "Gemini TTS refused");
            return Err(AppError::platform(match status.as_u16() {
                400 | 401 | 403 => "Ключ Gemini не подошёл".to_string(),
                429 => "Gemini: лимит запросов — говорю локальным голосом".to_string(),
                c => format!("Голос Gemini: ошибка {c}"),
            }));
        }
        let mut reader = BufReader::new(res);
        let mut line = String::new();
        let mut carry: Option<u8> = None;
        let mut samples: Vec<i16> = Vec::with_capacity(4800);
        loop {
            line.clear();
            let n = reader
                .read_line(&mut line)
                .map_err(|e| AppError::platform(format!("Голос Gemini: {e}")))?;
            if n == 0 {
                break;
            }
            // A runaway line can't grow memory without bound.
            if line.len() > 8 << 20 {
                return Err(AppError::platform("Голос Gemini: слишком большой фрагмент"));
            }
            let Some(data) = line.trim_end().strip_prefix("data:") else {
                continue;
            };
            let Some(bytes) = event_pcm(data.trim_start())? else {
                continue;
            };
            let mut bytes = bytes.as_slice();
            if bytes.is_empty() {
                continue;
            }
            if let Some(lo) = carry.take() {
                samples.push(i16::from_le_bytes([lo, bytes[0]]));
                bytes = &bytes[1..];
            }
            let pairs = bytes.chunks_exact(2);
            carry = pairs.remainder().first().copied();
            samples.extend(pairs.map(|b| i16::from_le_bytes([b[0], b[1]])));
            if !sink(&samples) {
                return Ok(());
            }
            samples.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_audio_parts_and_errors() {
        let pcm: Vec<u8> = vec![1, 0, 2, 0, 255, 127];
        let b64 = base64::engine::general_purpose::STANDARD.encode(&pcm);
        let ev = format!(
            r#"{{"candidates":[{{"content":{{"parts":[{{"inlineData":{{"mimeType":"audio/l16; rate=24000","data":"{b64}"}}}}]}}}}]}}"#
        );
        assert_eq!(event_pcm(&ev).unwrap().unwrap(), pcm);
        assert_eq!(
            event_pcm(r#"{"usageMetadata":{}}"#).unwrap().unwrap(),
            Vec::<u8>::new()
        );
        assert!(event_pcm("not json").unwrap().is_none());
        let err = event_pcm(r#"{"error":{"code":429,"message":"quota"}}"#)
            .unwrap_err()
            .to_string();
        assert!(err.contains("quota"));
    }

    #[test]
    fn voices_are_safe_ids_with_labels() {
        for (id, label) in VOICES {
            assert!(id.chars().all(|c| c.is_ascii_alphabetic()), "{id}");
            assert!(!label.is_empty());
        }
        assert!(VOICES.iter().any(|(id, _)| *id == DEFAULT_VOICE));
        assert_eq!(label("Charon"), "Харон");
    }

    /// Real request with the key from Credential Manager:
    /// `cargo test --lib gemini_tts_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn gemini_tts_live() {
        let v = GeminiVoice::new(DEFAULT_VOICE).expect("key");
        let t = Instant::now();
        let mut first = None;
        let mut total = 0usize;
        v.stream(
            "Добрый вечер, сэр. Все системы в норме.",
            &mut |pcm| {
                first.get_or_insert(t.elapsed());
                total += pcm.len();
                true
            },
        )
        .unwrap();
        println!(
            "first {:?}, {:.2} s of audio, total {:?}",
            first,
            total as f64 / 24000.0,
            t.elapsed()
        );
        assert!(total > 24000);
    }
}
