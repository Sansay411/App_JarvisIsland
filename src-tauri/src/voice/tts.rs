//! Speech synthesis for JARVIS.
//!
//! Two voices:
//! 1. online: Microsoft neural voices, streamed without a key
//!    (`edge:ru-RU-DmitryNeural`, `edge:ru-RU-SvetlanaNeural`), first sound in
//!    ~160–260 ms over a warm WebSocket pool;
//! 2. on this computer: Pokka Mini (`pokka-mini:*`), streamed as well, which
//!    also takes over when the network fails or is slow (`ONLINE_PATIENCE`). Supertonic 3 (`supertonic-3:*`)
//!    of earlier versions still speaks until Pokka is downloaded.
//!
//! Includes a 2-tier RAM (64 entries, up to 140 chars) + persistent disk LRU cache
//! in `%LOCALAPPDATA%\dev.jarvis.desktop\tts_cache` keyed by SHA-256 of
//! `(voice_id, rate_bits, text)` so repeated phrases, greetings, and UI status
//! readouts play in <10 ms across restarts.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::audio::Resampler;
use super::models;
use super::neural::NeuralVoice;
use super::pokka::{self, PokkaVoice};
use crate::error::{AppError, AppResult};
use parking_lot::Mutex;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// Maximum character length cached in the 2-tier audio cache.
pub const MAX_CACHE_CHARS: usize = 140;
/// Maximum entries retained in the hot RAM LRU tier.
pub const MAX_RAM_ENTRIES: usize = 64;
/// Maximum `.pcm` files retained in the persistent disk LRU tier.
pub const MAX_DISK_ENTRIES: usize = 256;

const DISK_MAGIC: &[u8; 8] = b"JPCM\x01\x00\x00\x00";

/// Persistent disk cache folder: `%LOCALAPPDATA%\dev.jarvis.desktop\tts_cache`.
pub fn tts_cache_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("dev.jarvis.desktop")
        .join("tts_cache")
}

/// Deterministic SHA-256 cache key over `(voice_id, rate_bits, trimmed_text)`.
pub fn cache_key(voice_id: &str, rate_bits: u32, text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(voice_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(rate_bits.to_le_bytes());
    hasher.update(b"\0");
    hasher.update(text.trim().as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 2-tier (RAM LRU + persistent disk LRU) PCM16 24 kHz audio cache.
pub struct PcmCache {
    ram: Mutex<VecDeque<(String, Vec<i16>)>>,
    disk_dir: Option<PathBuf>,
    writes_since_prune: AtomicUsize,
}

impl Default for PcmCache {
    fn default() -> Self {
        Self::with_dir(Some(tts_cache_dir()))
    }
}

impl PcmCache {
    pub fn with_dir(disk_dir: Option<PathBuf>) -> Self {
        PcmCache {
            ram: Mutex::new(VecDeque::with_capacity(MAX_RAM_ENTRIES)),
            disk_dir,
            writes_since_prune: AtomicUsize::new(0),
        }
    }

    pub fn memory_only() -> Self {
        Self::with_dir(None)
    }

    #[inline]
    fn eligible(text: &str) -> bool {
        let t = text.trim();
        !t.is_empty() && t.chars().count() <= MAX_CACHE_CHARS
    }

    /// Look up cached 24 kHz mono PCM16 in RAM first, then persistent disk.
    pub fn get(&self, voice_id: &str, rate_bits: u32, text: &str) -> Option<Vec<i16>> {
        if !Self::eligible(text) {
            return None;
        }
        let key = cache_key(voice_id, rate_bits, text);

        // Tier 1: Hot RAM LRU.
        {
            let mut ram = self.ram.lock();
            if let Some(idx) = ram.iter().position(|(k, _)| k == &key) {
                let entry = ram.remove(idx).unwrap();
                let out = entry.1.clone();
                ram.push_back(entry);
                return Some(out);
            }
        }

        // Tier 2: Persistent Disk LRU.
        let dir = self.disk_dir.as_ref()?;
        let file_path = dir.join(format!("{key}.pcm"));
        let pcm = read_disk_pcm(&file_path)?;

        // Promote into RAM LRU.
        let mut ram = self.ram.lock();
        if !ram.iter().any(|(k, _)| k == &key) {
            if ram.len() >= MAX_RAM_ENTRIES {
                ram.pop_front();
            }
            ram.push_back((key, pcm.clone()));
        }
        Some(pcm)
    }

    /// Store 24 kHz mono PCM16 into both RAM LRU and persistent disk cache.
    pub fn put(&self, voice_id: &str, rate_bits: u32, text: &str, pcm: &[i16]) {
        if pcm.is_empty() || !Self::eligible(text) {
            return;
        }
        let key = cache_key(voice_id, rate_bits, text);

        {
            let mut ram = self.ram.lock();
            if let Some(idx) = ram.iter().position(|(k, _)| k == &key) {
                ram.remove(idx);
            } else if ram.len() >= MAX_RAM_ENTRIES {
                ram.pop_front();
            }
            ram.push_back((key.clone(), pcm.to_vec()));
        }

        if let Some(dir) = &self.disk_dir {
            if write_disk_pcm(dir, &key, pcm).is_ok() {
                let n = self.writes_since_prune.fetch_add(1, Ordering::Relaxed) + 1;
                if n == 1 || n % 16 == 0 {
                    prune_disk_lru(dir, MAX_DISK_ENTRIES);
                }
            }
        }
    }

    pub fn render_keyed(
        &self,
        voice_id: &str,
        rate_bits: u32,
        text: &str,
        synth: impl FnOnce() -> AppResult<Vec<i16>>,
    ) -> AppResult<Vec<i16>> {
        if !Self::eligible(text) {
            return synth();
        }
        if let Some(pcm) = self.get(voice_id, rate_bits, text) {
            return Ok(pcm);
        }
        let pcm = synth()?;
        self.put(voice_id, rate_bits, text, &pcm);
        Ok(pcm)
    }

    /// Backward-compatible helper using default voice/rate key.
    pub fn render(
        &self,
        text: &str,
        synth: impl FnOnce() -> AppResult<Vec<i16>>,
    ) -> AppResult<Vec<i16>> {
        self.render_keyed("default", 1.0f32.to_bits(), text, synth)
    }
}

fn read_disk_pcm(path: &Path) -> Option<Vec<i16>> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 12 || &bytes[0..8] != DISK_MAGIC {
        return None;
    }
    let count = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let payload = bytes.get(12..)?;
    if count == 0 || payload.len() != count * 2 {
        return None;
    }
    Some(
        payload
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect(),
    )
}

fn write_disk_pcm(dir: &Path, key: &str, pcm: &[i16]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut buf = Vec::with_capacity(12 + pcm.len() * 2);
    buf.extend_from_slice(DISK_MAGIC);
    buf.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    for &s in pcm {
        buf.extend_from_slice(&s.to_le_bytes());
    }
    let tmp = dir.join(format!("{key}.{}.tmp", std::process::id()));
    let dst = dir.join(format!("{key}.pcm"));
    std::fs::write(&tmp, &buf)?;
    if std::fs::rename(&tmp, &dst).is_err() {
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(&dst, &buf)?;
    }
    Ok(())
}

fn prune_disk_lru(dir: &Path, max_entries: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("pcm"))
        .filter_map(|p| {
            let mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?;
            Some((mtime, p))
        })
        .collect();
    if files.len() <= max_entries {
        return;
    }
    files.sort_by_key(|(mtime, _)| *mtime);
    let excess = files.len() - max_entries;
    for (_, old_path) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(old_path);
    }
}

pub struct CachedSpeaker {
    pub voice_id: String,
    pub rate_bits: u32,
    pub speaker: Speaker,
    pub cache: Arc<PcmCache>,
}

impl CachedSpeaker {
    pub fn synthesize(&self, text: &str) -> AppResult<Vec<i16>> {
        self.cache
            .render_keyed(&self.voice_id, self.rate_bits, text, || {
                self.speaker.synthesize(text, super::audio::SPEAKER_RATE)
            })
    }

    /// Like `synthesize`, but streaming voices hand over audio chunks as
    /// they are ready; `sink` returns `false` to stop.
    pub fn synthesize_stream(
        &self,
        text: &str,
        sink: &mut dyn FnMut(&[i16]) -> bool,
    ) -> AppResult<()> {
        if let Some(pcm) = self.cache.get(&self.voice_id, self.rate_bits, text) {
            sink(&pcm);
            return Ok(());
        }
        if matches!(self.speaker, Speaker::Neural(_)) {
            let pcm = self.synthesize(text)?;
            sink(&pcm);
            return Ok(());
        }
        let mut all = Vec::new();
        let mut complete = true;
        self.speaker.synthesize_stream(text, &mut |pcm| {
            all.extend_from_slice(pcm);
            complete = sink(pcm);
            complete
        })?;
        if complete && !all.is_empty() {
            self.cache.put(&self.voice_id, self.rate_bits, text, &all);
        }
        Ok(())
    }
}

/// The first sound of the online voice has to come within this, or the offline
/// voice speaks. On 2026-12-30 the service answered after 9 to 14 s or broke
/// the connection (its reference client got the same), and every reply began
/// with six seconds of silence.
const ONLINE_PATIENCE: Duration = Duration::from_millis(1200);
/// How often a voice that failed is tried again, unheard, in the background.
const PROBE_EVERY: Duration = Duration::from_secs(60);
/// The voice does not change in the middle of a talk: back online only after
/// a silence this long.
const SAME_TALK: Duration = Duration::from_secs(45);

/// What is known about the online voice.
#[derive(Default)]
struct Online {
    /// It failed, and the offline voice speaks since.
    failed: bool,
    /// A background try has worked since then.
    recovered: bool,
    probed: Option<Instant>,
    spoke: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
enum Say {
    Online,
    Offline { probe: bool },
}

impl Online {
    const fn new() -> Self {
        Online {
            failed: false,
            recovered: false,
            probed: None,
            spoke: None,
        }
    }

    /// Who says the phrase asked for now.
    fn next(&mut self, now: Instant) -> Say {
        let since = |t: Option<Instant>| t.map(|t| now.saturating_duration_since(t));
        let new_talk = since(self.spoke).is_none_or(|d| d >= SAME_TALK);
        self.spoke = Some(now);
        if self.failed && self.recovered && new_talk {
            self.failed = false;
        }
        if !self.failed {
            return Say::Online;
        }
        let probe = !self.recovered && since(self.probed).is_none_or(|d| d >= PROBE_EVERY);
        if probe {
            self.probed = Some(now);
        }
        Say::Offline { probe }
    }

    fn fail(&mut self, now: Instant) {
        self.failed = true;
        self.recovered = false;
        self.probed = Some(now);
    }

    fn probe_done(&mut self, worked: bool) {
        if self.failed {
            self.recovered = worked;
        } else if !worked {
            self.failed = true;
            self.recovered = false;
        }
    }
}

static ONLINE: Mutex<Online> = Mutex::new(Online::new());

/// Runs the online voice beside the caller, so that waiting for it can stop
/// at any time. `Ok(false)`: no sound in time.
fn say_online(
    edge: &Arc<super::edge::EdgeVoice>,
    text: &str,
    patience: Duration,
    sink: &mut dyn FnMut(&[i16]) -> bool,
) -> AppResult<bool> {
    let (tx, rx) = std::sync::mpsc::channel::<AppResult<Vec<i16>>>();
    let (voice, text) = (edge.clone(), text.to_string());
    std::thread::Builder::new()
        .name("jarvis-online-voice".into())
        .spawn(move || {
            let res = voice.stream(&text, &mut |pcm| tx.send(Ok(pcm.to_vec())).is_ok());
            if let Err(e) = res {
                let _ = tx.send(Err(e));
            }
        })
        .map_err(|e| AppError::internal(e.to_string()))?;
    let deadline = Instant::now() + patience;
    let mut started = false;
    loop {
        let next = if started {
            rx.recv().ok()
        } else {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(m) => Some(m),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Ok(false),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => None,
            }
        };
        match next {
            Some(Ok(pcm)) => {
                started = true;
                if !sink(&pcm) {
                    return Ok(true);
                }
            }
            Some(Err(e)) => return Err(e),
            None => return Ok(true),
        }
    }
}

/// Tries the online voice without a sound and remembers whether it works.
/// `after` runs when it does not.
fn probe_online(edge: Arc<super::edge::EdgeVoice>, after: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name("jarvis-voice-probe".into())
        .spawn(move || {
            let mut heard = false;
            let res = say_online(&edge, "Проверка.", ONLINE_PATIENCE, &mut |_| {
                heard = true;
                true
            });
            let worked = heard && res.is_ok();
            tracing::info!(worked, "online voice tried in the background");
            ONLINE.lock().probe_done(worked);
            if !worked {
                after();
            }
        });
}

pub struct SpeechEngine {
    cache: Arc<PcmCache>,
    slot: Mutex<Option<(String, u32, Arc<CachedSpeaker>)>>,
}

impl Default for SpeechEngine {
    fn default() -> Self {
        SpeechEngine {
            cache: Arc::new(PcmCache::default()),
            slot: Mutex::new(None),
        }
    }
}

impl SpeechEngine {
    pub fn invalidate(&self) {
        *self.slot.lock() = None;
        // A change in Settings tries the online voice again at once.
        *ONLINE.lock() = Online::new();
    }

    pub fn get(&self, voice: &str, rate: f32) -> AppResult<Arc<CachedSpeaker>> {
        let effective = if voice.trim().is_empty() {
            default_voice()
        } else {
            voice.trim().to_string()
        };
        let rate_clamped = rate.clamp(0.5, 2.0);
        let rate_bits = rate_clamped.to_bits();

        let mut slot = self.slot.lock();
        if let Some((id, r, speaker)) = slot.as_ref() {
            if id == &effective && *r == rate_bits {
                return Ok(speaker.clone());
            }
        }
        let (actual_id, speaker) = match Speaker::new(&effective, rate_clamped as f64) {
            Ok(sp) => (effective.clone(), sp),
            Err(e) => {
                tracing::warn!(
                    "selected voice '{effective}' unavailable, falling back to local voice: {e}"
                );
                let fallback_id = local_voice();
                let sp = Speaker::new(&fallback_id, rate_clamped as f64)?;
                (fallback_id, sp)
            }
        };
        let cached = Arc::new(CachedSpeaker {
            voice_id: actual_id,
            rate_bits,
            speaker,
            cache: self.cache.clone(),
        });
        // Known before the first reply, not found out by it.
        if let Speaker::Edge(edge, ..) = &cached.speaker {
            let ready = cached.clone();
            probe_online(edge.clone(), move || {
                ready.speaker.offline();
            });
        }
        *slot = Some((effective, rate_bits, cached.clone()));
        Ok(cached)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsVoice {
    pub id: String,
    pub name: String,
    pub language: String,
}

/// Voices for Settings: the online ones, then the downloaded offline ones.
pub fn voices() -> AppResult<Vec<TtsVoice>> {
    let mut out: Vec<TtsVoice> = super::edge::VOICES
        .iter()
        .map(|(id, label, lang)| TtsVoice {
            id: format!("{}{id}", super::edge::PREFIX),
            name: label.to_string(),
            language: lang.to_string(),
        })
        .collect();
    if installed(pokka::ID) {
        out.extend(pokka::SPEAKERS.iter().map(|(id, name)| TtsVoice {
            id: format!("{}:{id}", pokka::ID),
            name: name.to_string(),
            language: "ru-RU".into(),
        }));
    }
    Ok(out)
}

/// The offline voice of earlier versions; ids are `supertonic-3:<speaker>`.
const OFFLINE: &str = "supertonic-3";

fn installed(id: &str) -> bool {
    models::asset(id).is_some_and(|a| a.installed())
}

/// True for voices whose synthesis sends the text to a network service.
/// Edge is keyless, but it is still cloud synthesis rather than offline speech.
pub fn is_cloud_voice(voice: &str) -> bool {
    voice.starts_with(super::edge::PREFIX)
}

/// The voice to use for an id saved by any version. Voices that are gone move
/// to the same side: cloud ones to the online voice, Piper, SAPI and Windows
/// ones to the offline voice, Supertonic ones to Pokka of the same sex.
pub fn current_voice(saved: &str) -> String {
    let id = saved.trim();
    let known = id.is_empty()
        || id == "local:auto"
        || id
            .strip_prefix("pokka-mini:")
            .is_some_and(|v| pokka::SPEAKERS.iter().any(|(k, _)| *k == v))
        || id
            .strip_prefix(super::edge::PREFIX)
            .is_some_and(|v| super::edge::VOICES.iter().any(|(k, ..)| *k == v));
    if known {
        id.to_string()
    } else if let Some(n) = id.strip_prefix("supertonic-3:") {
        // Speakers 0 to 4 are women.
        let woman = n.parse::<i32>().is_ok_and(|n| n < 5);
        format!("{}:{}", pokka::ID, pokka::SPEAKERS[usize::from(woman)].0)
    } else if ["edge:", "yandex:", "eleven:", "azure:", "gemini:"]
        .iter()
        .any(|p| id.starts_with(p))
    {
        default_voice()
    } else {
        "local:auto".into()
    }
}

/// Effective synthesis voice for a model mode. Compact offline mode must not
/// send assistant text to a cloud voice merely because that voice was selected
/// for online use.
pub fn voice_for_model(configured: &str, compact_offline: bool) -> String {
    let id = current_voice(configured);
    if id == "local:auto" || compact_offline && (id.is_empty() || is_cloud_voice(&id)) {
        local_voice()
    } else if id.is_empty() {
        default_voice()
    } else {
        id
    }
}

/// The voice when the user has not picked one.
pub fn default_voice() -> String {
    format!("{}{}", super::edge::PREFIX, super::edge::DEFAULT_VOICE)
}

/// The offline voice when no speaker is picked.
pub fn local_voice() -> String {
    format!("{}:{}", pokka::ID, pokka::SPEAKERS[0].0)
}

/// The voice that can speak for `voice` now: itself, or Supertonic of the same
/// sex while only that one is on the disk.
fn available(voice: &str, pokka: bool, supertonic: bool) -> Option<String> {
    if pokka {
        Some(voice.to_string())
    } else if supertonic {
        let woman = voice.ends_with(pokka::SPEAKERS[1].0);
        Some(format!("{OFFLINE}:{}", if woman { 0 } else { 6 }))
    } else {
        None
    }
}

/// One or two exist at a time, so their size does not matter.
#[allow(clippy::large_enum_variant)]
pub enum Speaker {
    /// Online voice; the offline one, loaded on first need, speaks when the
    /// network fails.
    Edge(
        Arc<super::edge::EdgeVoice>,
        std::sync::OnceLock<Option<Box<Speaker>>>,
        f64,
    ),
    Pokka(PokkaVoice),
    Neural(NeuralVoice),
}

impl Speaker {
    /// `voice`: an id from `voices()`; empty = `default_voice()`.
    pub fn new(voice: &str, rate: f64) -> AppResult<Speaker> {
        let voice = voice_for_model(voice, false);
        if let Some(id) = voice.strip_prefix(super::edge::PREFIX) {
            return Ok(Speaker::Edge(
                Arc::new(super::edge::EdgeVoice::new(id, rate)?),
                std::sync::OnceLock::new(),
                rate,
            ));
        }
        let voice =
            available(&voice, installed(pokka::ID), installed(OFFLINE)).ok_or_else(|| {
                AppError::unsupported("Офлайн-голос не скачан — откройте Настройки → Голос")
            })?;
        if voice.starts_with(pokka::ID) {
            return Ok(Speaker::Pokka(PokkaVoice::load(&voice, rate as f32)?));
        }
        Ok(Speaker::Neural(NeuralVoice::load(&voice, rate as f32)?))
    }

    pub fn name(&self) -> String {
        match self {
            Speaker::Edge(e, ..) => e.label.clone(),
            Speaker::Pokka(v) => v.name.clone(),
            Speaker::Neural(v) => v.name.clone(),
        }
    }

    /// The voice on this computer that stands in for an online one, of the
    /// same sex; loaded on first need.
    fn offline(&self) -> Option<&Speaker> {
        let Speaker::Edge(edge, fallback, speed) = self else {
            return None;
        };
        let woman = edge.voice.contains("Svetlana");
        let id = format!("{}:{}", pokka::ID, pokka::SPEAKERS[usize::from(woman)].0);
        fallback
            .get_or_init(|| Speaker::new(&id, *speed).ok().map(Box::new))
            .as_deref()
    }

    /// Synthesise `text` to PCM16 mono at `out_rate` (`SPEAKER_RATE` for playback).
    pub fn synthesize(&self, text: &str, out_rate: u32) -> AppResult<Vec<i16>> {
        let (rate, mono) = match self {
            Speaker::Edge(..) | Speaker::Pokka(_) => {
                let mut all = Vec::new();
                self.synthesize_stream(text, &mut |pcm| {
                    all.extend_from_slice(pcm);
                    true
                })?;
                if out_rate == 24_000 {
                    return Ok(all);
                }
                (24_000, all.iter().map(|s| *s as f32 / 32768.0).collect())
            }
            Speaker::Neural(v) => v.synthesize(&super::ru_speech::normalize(text))?,
        };
        let mono = trim_leading_silence(&mono, rate);
        let mut out = Vec::with_capacity(mono.len() * out_rate as usize / rate as usize + 8);
        Resampler::new(rate, out_rate).process(mono, &mut out);
        Ok(out
            .iter()
            .map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
            .collect())
    }

    /// Stream PCM16 mono at 24 kHz as frames arrive. If the network fails
    /// before any sound, the offline voice says the phrase instead.
    pub fn synthesize_stream(
        &self,
        text: &str,
        sink: &mut dyn FnMut(&[i16]) -> bool,
    ) -> AppResult<()> {
        let edge = match self {
            Speaker::Edge(edge, ..) => edge,
            Speaker::Pokka(v) => {
                let text = super::ru_speech::normalize_for_voice(text, "Multilingual");
                return v.stream(&text, &mut |x| {
                    let pcm: Vec<i16> = x
                        .iter()
                        .map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
                        .collect();
                    sink(&pcm)
                });
            }
            Speaker::Neural(_) => {
                sink(&self.synthesize(text, 24_000)?);
                return Ok(());
            }
        };
        let turn = ONLINE.lock().next(Instant::now());
        if let Say::Offline { probe } = turn {
            if probe {
                probe_online(edge.clone(), || ());
            }
            if let Some(local) = self.offline() {
                return local.synthesize_stream(text, sink);
            }
        }
        // With nobody to step in, a slow voice is better than none.
        let patience = if installed(pokka::ID) || installed(OFFLINE) {
            ONLINE_PATIENCE
        } else {
            Duration::from_secs(10)
        };
        let normalized = super::ru_speech::normalize_for_voice(text, &edge.voice);
        let mut started = false;
        let res = say_online(edge, &normalized, patience, &mut |pcm| {
            started = true;
            sink(pcm)
        })
        .and_then(|in_time| {
            if in_time {
                Ok(())
            } else {
                Err(AppError::Timeout("нет звука вовремя".into()))
            }
        });
        match res {
            Err(err) if !started => {
                ONLINE.lock().fail(Instant::now());
                tracing::warn!("online voice unavailable ({err}); the offline voice speaks");
                match self.offline() {
                    Some(local) => local.synthesize_stream(text, sink),
                    None => Err(err),
                }
            }
            // Broken off in the middle: the rest of the reply is offline.
            Err(err) => {
                ONLINE.lock().fail(Instant::now());
                Err(err)
            }
            Ok(()) => Ok(()),
        }
    }
}

/// A PCM16 mono RIFF/WAVE file.
pub fn wav_bytes(pcm: &[i16], rate: u32) -> Vec<u8> {
    let data_len = (pcm.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data_len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    w.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
    w
}

/// Parse a PCM16 RIFF/WAVE file into (sample rate, mono samples).
pub fn parse_wav(b: &[u8]) -> AppResult<(u32, Vec<f32>)> {
    let bad = || AppError::platform("Синтез речи вернул неожиданный формат звука");
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err(bad());
    }
    let (mut pos, mut fmt) = (12usize, None::<(u16, u16, u32, u16)>);
    while pos + 8 <= b.len() {
        let id = &b[pos..pos + 4];
        let len = u32::from_le_bytes([b[pos + 4], b[pos + 5], b[pos + 6], b[pos + 7]]) as usize;
        let body = &b[pos + 8..(pos + 8 + len).min(b.len())];
        match id {
            b"fmt " if body.len() >= 16 => {
                fmt = Some((
                    u16::from_le_bytes([body[0], body[1]]),
                    u16::from_le_bytes([body[2], body[3]]),
                    u32::from_le_bytes([body[4], body[5], body[6], body[7]]),
                    u16::from_le_bytes([body[14], body[15]]),
                ));
            }
            b"data" => {
                let (format, channels, rate, bits) = fmt.ok_or_else(bad)?;
                if format != 1 || bits != 16 || channels == 0 || rate == 0 {
                    return Err(bad());
                }
                let ch = channels as usize;
                let mono = body
                    .chunks_exact(2 * ch)
                    .map(|frame| {
                        frame
                            .chunks_exact(2)
                            .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0)
                            .sum::<f32>()
                            / ch as f32
                    })
                    .collect();
                return Ok((rate, mono));
            }
            _ => {}
        }
        pos += 8 + len + (len & 1);
    }
    Err(bad())
}

/// Drop leading silence (keeping 30 ms) so speech starts sooner.
fn trim_leading_silence(s: &[f32], rate: u32) -> &[f32] {
    let first = s.iter().position(|v| v.abs() > 0.004).unwrap_or(s.len());
    let keep = (rate as usize * 30) / 1000;
    &s[first.saturating_sub(keep)..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_online_voice_comes_back_only_between_talks() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut o = Online::new();
        assert_eq!(o.next(at(0)), Say::Online);
        o.fail(at(1));
        assert_eq!(o.next(at(2)), Say::Offline { probe: false });
        assert_eq!(o.next(at(62)), Say::Offline { probe: true });
        assert_eq!(
            o.next(at(63)),
            Say::Offline { probe: false },
            "one try at a time"
        );
        o.probe_done(true);
        // It works again, but the talk is going on: the same voice stays.
        assert_eq!(o.next(at(70)), Say::Offline { probe: false });
        assert_eq!(o.next(at(100)), Say::Offline { probe: false });
        assert_eq!(o.next(at(146)), Say::Online);
        // Found broken before anybody spoke.
        let mut o = Online::new();
        o.probe_done(false);
        assert_eq!(o.next(at(0)), Say::Offline { probe: true });
    }

    /// What a reply costs with the network as it is now.
    /// `cargo test --lib live_reply_starts -- --ignored --nocapture`
    #[test]
    #[ignore = "network, loads the offline voice"]
    fn live_reply_starts() {
        let engine = SpeechEngine {
            cache: Arc::new(PcmCache::memory_only()),
            slot: Mutex::new(None),
        };
        let sp = engine.get(&default_voice(), 1.1).unwrap();
        for i in 0..5 {
            let t = Instant::now();
            let mut first = None;
            sp.synthesize_stream(
                &format!("Готово, номер {i}, всё на месте."),
                &mut |_| {
                    first.get_or_insert(t.elapsed().as_millis());
                    true
                },
            )
            .unwrap();
            println!(
                "phrase {i}: first sound {first:?} ms, whole {} ms",
                t.elapsed().as_millis()
            );
        }
    }

    #[test]
    fn repeated_phrases_up_to_140_chars_use_2tier_cache_and_persist_to_disk() {
        let tmp = std::env::temp_dir().join(format!("jarvis-tts-cache-{}", uuid::Uuid::new_v4()));
        let cache = PcmCache::with_dir(Some(tmp.clone()));
        let calls = std::cell::Cell::new(0);

        for _ in 0..2 {
            assert_eq!(
                cache
                    .render_keyed(
                        "edge:ru-RU-DmitryNeural",
                        1.0f32.to_bits(),
                        "Слушаю вас, сэр.",
                        || {
                            calls.set(calls.get() + 1);
                            Ok(vec![120, -240, 360])
                        }
                    )
                    .unwrap(),
                vec![120, -240, 360]
            );
        }
        assert_eq!(calls.get(), 1);

        // Cold restart simulation: brand-new PcmCache pointing to same disk folder hits disk!
        let cold_cache = PcmCache::with_dir(Some(tmp.clone()));
        assert_eq!(
            cold_cache.get(
                "edge:ru-RU-DmitryNeural",
                1.0f32.to_bits(),
                "Слушаю вас, сэр."
            ),
            Some(vec![120, -240, 360])
        );
        // Different voice or rate misses cleanly.
        assert_eq!(
            cold_cache.get(
                "edge:ru-RU-SvetlanaNeural",
                1.0f32.to_bits(),
                "Слушаю вас, сэр."
            ),
            None
        );

        // Phrases <= 140 chars are cached; phrases > 140 chars bypass cache.
        for _ in 0..2 {
            cache
                .render(&"а".repeat(120), || {
                    calls.set(calls.get() + 1);
                    Ok(vec![42])
                })
                .unwrap();
        }
        assert_eq!(calls.get(), 2);

        for _ in 0..2 {
            cache
                .render(&"б".repeat(141), || {
                    calls.set(calls.get() + 1);
                    Ok(vec![1])
                })
                .unwrap();
        }
        assert_eq!(calls.get(), 4);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ram_lru_evicts_least_recently_used_past_64_entries() {
        let cache = PcmCache::memory_only();
        for i in 0..64 {
            cache.put(
                "edge:ru-RU-DmitryNeural",
                1.0f32.to_bits(),
                &format!("phrase-{i}"),
                &[i as i16],
            );
        }
        // Touch phrase-0 so phrase-1 becomes LRU.
        assert_eq!(
            cache.get("edge:ru-RU-DmitryNeural", 1.0f32.to_bits(), "phrase-0"),
            Some(vec![0])
        );
        cache.put(
            "edge:ru-RU-DmitryNeural",
            1.0f32.to_bits(),
            "phrase-64",
            &[64],
        );

        assert_eq!(
            cache.get("edge:ru-RU-DmitryNeural", 1.0f32.to_bits(), "phrase-0"),
            Some(vec![0])
        );
        assert_eq!(
            cache.get("edge:ru-RU-DmitryNeural", 1.0f32.to_bits(), "phrase-1"),
            None
        );
        assert_eq!(
            cache.get("edge:ru-RU-DmitryNeural", 1.0f32.to_bits(), "phrase-64"),
            Some(vec![64])
        );
    }

    #[test]
    fn compact_offline_never_resolves_assistant_speech_to_a_cloud_voice() {
        for cloud in [
            "edge:ru-RU-DmitryNeural",
            "yandex:alena",
            "gemini:Charon",
            "",
        ] {
            assert_eq!(voice_for_model(cloud, true), local_voice());
            assert!(is_cloud_voice(&voice_for_model(cloud, false)));
        }
        assert_eq!(voice_for_model("pokka-mini:ru-f", true), "pokka-mini:ru-f");
        assert!(!is_cloud_voice("pokka-mini:ru"));
    }

    #[test]
    fn the_old_offline_voice_speaks_until_the_new_one_is_there() {
        assert_eq!(
            available("pokka-mini:ru-f", true, true).unwrap(),
            "pokka-mini:ru-f"
        );
        assert_eq!(
            available("pokka-mini:ru-f", false, true).unwrap(),
            "supertonic-3:0"
        );
        assert_eq!(
            available("pokka-mini:ru", false, true).unwrap(),
            "supertonic-3:6"
        );
        assert_eq!(available("pokka-mini:ru", false, false), None);
        assert_eq!(current_voice("supertonic-3:6"), "pokka-mini:ru");
        assert_eq!(current_voice("supertonic-3:0"), "pokka-mini:ru-f");
    }

    #[test]
    fn voices_of_earlier_versions_move_to_the_same_side() {
        for gone in [
            "yandex:kirill",
            "eleven:rQOBu7YxCDxGiFdTm28w",
            "azure:ru-RU-DmitryNeural",
            "gemini:Charon",
            "edge:en-GB-RyanNeural",
        ] {
            assert_eq!(current_voice(gone), default_voice(), "{gone}");
        }
        for gone in [
            "piper-ruslan",
            "windows:",
            "sapi:0",
            "pokka-mini:zh",
            "HKEY_LOCAL_MACHINE\\x",
        ] {
            assert_eq!(current_voice(gone), "local:auto", "{gone}");
        }
        for kept in [
            "",
            "local:auto",
            "pokka-mini:ru",
            "pokka-mini:ru-f",
            "edge:ru-RU-SvetlanaNeural",
        ] {
            assert_eq!(current_voice(kept), kept);
        }
    }

    #[test]
    fn only_two_kinds_of_voices_are_offered() {
        let all = voices().unwrap();
        assert_eq!(all[0].id, default_voice());
        assert_eq!(all[1].id, "edge:ru-RU-SvetlanaNeural");
        assert!(all[2..].iter().all(|v| v.id.starts_with("pokka-mini:")));
        assert!(all.iter().all(|v| current_voice(&v.id) == v.id));
    }

    fn wav(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&channels.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        b.extend_from_slice(&(channels * 2).to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(&data);
        b
    }

    #[test]
    fn parses_mono_and_stereo() {
        let (rate, s) = parse_wav(&wav(22_050, 1, &[0, 16384, -16384])).unwrap();
        assert_eq!(rate, 22_050);
        assert_eq!(s, vec![0.0, 0.5, -0.5]);
        let (_, st) = parse_wav(&wav(16_000, 2, &[16384, 0, -16384, -16384])).unwrap();
        assert_eq!(st, vec![0.25, -0.5]);
        assert!(parse_wav(b"not a wav file").is_err());
    }

    #[test]
    fn wav_round_trip() {
        let (rate, s) = parse_wav(&wav_bytes(&[0, 16384, -16384], 24_000)).unwrap();
        assert_eq!((rate, s), (24_000, vec![0.0, 0.5, -0.5]));
    }

    #[test]
    fn trims_leading_silence() {
        let mut s = vec![0.0f32; 16_000];
        s.extend(std::iter::repeat_n(0.2, 100));
        assert_eq!(trim_leading_silence(&s, 16_000).len(), 480 + 100);
    }

    /// Both offline voices say the same phrases; the precise recogniser writes
    /// them down. Needs both voices and GigaAM on the disk:
    /// `cargo test --lib offline_voices_live -- --ignored --nocapture`.
    #[test]
    #[ignore = "loads three models"]
    fn offline_voices_live() {
        let ear =
            crate::voice::stt::Recognizer::load(&models::asset(models::PRECISE).unwrap().path())
                .unwrap();
        let words = |t: &str| -> Vec<String> {
            super::super::ru_speech::normalize(t)
                .to_lowercase()
                .replace('ё', "е")
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .collect()
        };
        for id in ["pokka-mini:ru", "pokka-mini:ru-f", "supertonic-3:6"] {
            let t = Instant::now();
            let voice = if id.starts_with(OFFLINE) {
                Speaker::Neural(NeuralVoice::load(id, 1.1).unwrap())
            } else {
                Speaker::new(id, 1.1).unwrap()
            };
            println!("{id}: loaded in {:?} as {}", t.elapsed(), voice.name());
            let (mut lost, mut total, mut first, mut whole, mut sound) = (0, 0, 0.0, 0.0, 0.0);
            let phrases = [
                "Готово.",
                "Открыл Telegram, все три скрина ушли в избранное.",
                "Слушай, встречу перенесли на 15:30, так что пообедать успеешь спокойно.",
                "Не вышло войти: сайт просит код из сообщения.",
                "Ты правда думал, что я забуду про твой день рождения?",
                "На улице минус 12 градусов, ветер слабый. Шапку всё-таки надень!",
                "Создал проект «Лендинг» и открыл его в VS Code.",
                "Громкость 30%.",
                "Замок на двери закрыт, свет на кухне выключен.",
            ];
            for p in phrases {
                let t = Instant::now();
                let (mut pcm, mut at) = (Vec::new(), None);
                voice
                    .synthesize_stream(p, &mut |x| {
                        at.get_or_insert_with(|| t.elapsed());
                        pcm.extend_from_slice(x);
                        true
                    })
                    .unwrap();
                first += at.unwrap().as_secs_f64() * 1000.0;
                whole += t.elapsed().as_secs_f64() * 1000.0;
                sound += pcm.len() as f64 / 24_000.0;
                let x: Vec<f32> = pcm.iter().map(|s| *s as f32 / 32768.0).collect();
                let mut y = vec![0.0; 1_600];
                Resampler::new(24_000, 16_000).process(&x, &mut y);
                y.extend([0.0; 4_800]);
                let heard = ear.transcribe(&y).unwrap().text;
                let (want, got) = (words(p), words(&heard));
                let miss = want.iter().filter(|w| !got.contains(w)).count();
                if miss > 0 {
                    println!("  {p} -> {heard}");
                }
                lost += miss;
                total += want.len();
            }
            let n = phrases.len() as f64;
            println!(
                "  first sound {:.0} ms, phrase {:.0} ms, {:.1} s of speech, words lost {lost}/{total}",
                first / n,
                whole / n,
                sound
            );
        }
    }
}
