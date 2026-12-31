//! Native audio I/O for voice sessions (cpal → WASAPI).
//!
//! Streams live on a dedicated thread (cpal streams are not Send). The mic
//! path downmixes to mono, low-pass/resamples to 16 kHz PCM16 and hands
//! 32 ms chunks to the session; the speaker path plays 24 kHz PCM16 from the
//! model through a queue that can be cleared instantly for barge-in. Real RMS
//! levels of both directions are published for the island's visualiser.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use parking_lot::Mutex;
use serde::Serialize;
use tokio::sync::mpsc;

use super::conditioner::{
    self, start_gain_for, Conditioner, ConditionerConfig, FrameTelemetry, LearnedGains,
};
use crate::error::{AppError, AppResult};

pub const MIC_RATE: u32 = 16_000;
/// The input name the debug WAV feeder reports.
const TEST_INPUT_NAME: &str = "тестовые WAV-файлы";

/// Do not pile up stuck threads for a wedged endpoint, but allow selecting
/// another microphone/output while the old Windows call has not returned.
#[derive(Default)]
struct OpeningDevices(Mutex<HashSet<(String, String)>>);
impl OpeningDevices {
    fn acquire(&self, input: &str, output: &str) -> Option<OpeningGuard<'_>> {
        let key = (input.to_owned(), output.to_owned());
        self.0
            .lock()
            .insert(key.clone())
            .then(|| OpeningGuard { devices: self, key })
    }
}
struct OpeningGuard<'a> {
    devices: &'a OpeningDevices,
    key: (String, String),
}
impl Drop for OpeningGuard<'_> {
    fn drop(&mut self) {
        self.devices.0.lock().remove(&self.key);
    }
}
static OPENING: std::sync::LazyLock<OpeningDevices> =
    std::sync::LazyLock::new(OpeningDevices::default);
pub const SPEAKER_RATE: u32 = 24_000;
const CHUNK: usize = 512; // Silero window: 32 ms at 16 kHz
                          // About 1 s: a short stall of the session loop must not drop the start of
                          // «Джарвис…»; older audio is still discarded (never seconds of old commands).
const MIC_QUEUE: usize = 32;
const MAX_MIC_DELAY: std::time::Duration = std::time::Duration::from_millis(1000);
const RAW_MIC_FRAMES: usize = 480;
const RAW_MIC_QUEUE: usize = 96;
const MAX_RAW_MIC_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

struct RawMicBlock {
    samples: [f32; RAW_MIC_FRAMES],
    captured_at: std::time::Instant,
}

struct RawMicInput {
    samples: [f32; RAW_MIC_FRAMES],
    len: usize,
    tx: std::sync::mpsc::SyncSender<RawMicBlock>,
    dropped: Arc<AtomicU64>,
}

impl RawMicInput {
    fn push(&mut self, frames: &mut dyn Iterator<Item = f32>, channels: usize) {
        let mut sum = 0.0;
        let mut count = 0;
        for sample in frames {
            sum += sample;
            count += 1;
            if count != channels {
                continue;
            }
            self.samples[self.len] = sum / channels as f32;
            self.len += 1;
            sum = 0.0;
            count = 0;
            if self.len == RAW_MIC_FRAMES {
                let block = RawMicBlock {
                    samples: self.samples,
                    captured_at: std::time::Instant::now(),
                };
                if matches!(
                    self.tx.try_send(block),
                    Err(std::sync::mpsc::TrySendError::Full(_))
                ) {
                    self.dropped.fetch_add(1, Ordering::Relaxed);
                }
                self.len = 0;
            }
        }
    }
}

#[derive(Default)]
pub struct Levels {
    input: AtomicU32,
    output: AtomicU32,
}

impl Levels {
    fn set(slot: &AtomicU32, v: f32) {
        slot.store(v.to_bits(), Ordering::Relaxed);
    }
    pub fn input(&self) -> f32 {
        f32::from_bits(self.input.load(Ordering::Relaxed))
    }
    pub fn output(&self) -> f32 {
        f32::from_bits(self.output.load(Ordering::Relaxed))
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevices {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub default_input: Option<String>,
    pub default_output: Option<String>,
}

fn dev_name(d: &cpal::Device) -> String {
    d.description()
        .map(|x| x.name().to_string())
        .unwrap_or_else(|_| "?".into())
}

pub fn list_devices() -> AudioDevices {
    let host = cpal::default_host();
    let names = |it: Result<_, _>| -> Vec<String> {
        match it {
            Ok(devs) => {
                let devs: Vec<cpal::Device> = devs;
                devs.iter().map(dev_name).collect()
            }
            Err(_) => Vec::new(),
        }
    };
    AudioDevices {
        inputs: names(host.input_devices().map(|d| d.collect::<Vec<_>>())),
        outputs: names(host.output_devices().map(|d| d.collect::<Vec<_>>())),
        default_input: host.default_input_device().map(|d| dev_name(&d)),
        default_output: host.default_output_device().map(|d| dev_name(&d)),
    }
}

/// Streaming linear resampler with a short box low-pass for downsampling.
pub struct Resampler {
    ratio: f64, // input samples per output sample
    pos: f64,
    prev: f32,
    taps: Vec<f32>,
    tap_i: usize,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let ratio = from as f64 / to as f64;
        let n = if ratio > 1.0 {
            ratio.ceil() as usize
        } else {
            1
        };
        Resampler {
            ratio,
            pos: 0.0,
            prev: 0.0,
            taps: vec![0.0; n.max(1)],
            tap_i: 0,
        }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        for &raw in input {
            // Box filter (moving average) before decimation.
            self.taps[self.tap_i] = raw;
            self.tap_i = (self.tap_i + 1) % self.taps.len();
            let x = self.taps.iter().sum::<f32>() / self.taps.len() as f32;
            while self.pos <= 1.0 {
                out.push(self.prev + (x - self.prev) * self.pos as f32);
                self.pos += self.ratio;
            }
            self.pos -= 1.0;
            self.prev = x;
        }
    }
}

/// Map RMS to a perceptual 0..1 level for the visualiser.
fn perceptual(r: f32) -> f32 {
    if r <= 1e-5 {
        return 0.0;
    }
    let db = 20.0 * r.log10(); // -100..0
    ((db + 55.0) / 50.0).clamp(0.0, 1.0)
}

/// Non-blocking raw mono audio tap `(sample_rate, mono_samples)` used by
/// Settings' live level meter and guided mic test when a session is open.
pub type RawTapTx = std::sync::mpsc::SyncSender<(u32, Vec<f32>)>;

struct ConditionerControl {
    cfg: Mutex<ConditionerConfig>,
    override_gain: Mutex<Option<f32>>,
    gen: AtomicU64,
    has_tap: AtomicBool,
    raw_tap: Mutex<Option<RawTapTx>>,
}

impl ConditionerControl {
    fn new(cfg: ConditionerConfig) -> Self {
        ConditionerControl {
            cfg: Mutex::new(cfg),
            override_gain: Mutex::new(None),
            gen: AtomicU64::new(0),
            has_tap: AtomicBool::new(false),
            raw_tap: Mutex::new(None),
        }
    }

    fn set_config(&self, cfg: ConditionerConfig) {
        *self.cfg.lock() = cfg;
        self.gen.fetch_add(1, Ordering::Release);
    }

    fn set_gain_db(&self, gain_db: f32) {
        *self.override_gain.lock() = Some(gain_db);
        self.gen.fetch_add(1, Ordering::Release);
    }

    fn set_raw_tap(&self, tap: Option<RawTapTx>) {
        let on = tap.is_some();
        *self.raw_tap.lock() = tap;
        self.has_tap.store(on, Ordering::Release);
    }

    fn sync(&self, cond: &mut Conditioner, seen_gen: &mut u64) {
        let g = self.gen.load(Ordering::Acquire);
        if g != *seen_gen {
            *seen_gen = g;
            let cfg = *self.cfg.lock();
            cond.set_config(cfg);
            if let Some(gain) = self.override_gain.lock().take() {
                cond.set_gain_db(gain);
            }
        }
    }

    fn push_tap(&self, rate: u32, mono: &[f32]) {
        if !self.has_tap.load(Ordering::Acquire) || mono.is_empty() {
            return;
        }
        let mut guard = self.raw_tap.lock();
        if let Some(tx) = guard.as_ref() {
            if let Err(std::sync::mpsc::TrySendError::Disconnected(_)) =
                tx.try_send((rate, mono.to_vec()))
            {
                *guard = None;
                self.has_tap.store(false, Ordering::Release);
            }
        }
    }
}

enum Cmd {
    Stop,
    SpeakerInvalidated(Arc<SpeakerState>),
}

struct Playback {
    queue: VecDeque<f32>,
    resampler: Resampler,
    rate: u32,
    ready: bool,
    generation: u64,
}

impl Playback {
    fn new() -> Self {
        Self {
            queue: VecDeque::with_capacity(SPEAKER_RATE as usize * 4),
            resampler: Resampler::new(SPEAKER_RATE, SPEAKER_RATE),
            rate: SPEAKER_RATE,
            ready: true,
            generation: 0,
        }
    }

    fn invalidate(&mut self, generation: u64) {
        if self.generation == generation {
            return;
        }
        self.generation = generation;
        if self.ready {
            self.queue.clear();
            self.rate = SPEAKER_RATE;
            self.resampler = Resampler::new(SPEAKER_RATE, SPEAKER_RATE);
            self.ready = false;
        }
    }

    fn resume(&mut self, rate: u32) {
        let mut resampler = Resampler::new(SPEAKER_RATE, rate);
        if rate != self.rate && !self.queue.is_empty() {
            let mut buffered = Vec::new();
            resampler.process(self.queue.make_contiguous(), &mut buffered);
            self.queue = buffered.into();
        }
        self.rate = rate;
        self.resampler = resampler;
        self.ready = true;
    }

    fn is_idle(&self, speaking: bool) -> bool {
        self.ready && !speaking && self.queue.is_empty()
    }

    fn enqueue(&mut self, pcm: &[i16], max_seconds: usize) {
        if pcm.is_empty() {
            return;
        }
        let input: Vec<f32> = pcm.iter().map(|s| *s as f32 / 32768.0).collect();
        let out = if self.rate == SPEAKER_RATE {
            input
        } else {
            let mut out =
                Vec::with_capacity(input.len() * self.rate as usize / SPEAKER_RATE as usize + 8);
            self.resampler.process(&input, &mut out);
            out
        };
        let cap = self.rate as usize * max_seconds;
        let offset = out.len().saturating_sub(cap);
        let excess = (self.queue.len() + out.len() - offset).saturating_sub(cap);
        self.queue.drain(..excess);
        self.queue.extend(out.into_iter().skip(offset));
    }
}

pub struct AudioIo {
    cmd: std::sync::mpsc::Sender<Cmd>,
    playback: Arc<Mutex<Playback>>,
    output_generation: Arc<AtomicU64>,
    pub in_rate: u32,
    pub start_gain_db: f32,
    pub levels: Arc<Levels>,
    pub input_device: String,
    pub output_device: String,
    /// Output goes to headphones: JARVIS cannot hear itself, so no echo
    /// gating — the user may interrupt at normal loudness.
    headphones: Arc<AtomicBool>,
    /// Held: the speaker plays silence and keeps the queue, so a reply can
    /// stop the instant the user starts talking and go on if it was only
    /// the room (barge-in).
    paused: Arc<AtomicBool>,
    /// Played quietly: the user has just begun to make a sound, and whether
    /// it is speech is not known yet.
    soft: Arc<AtomicBool>,
    cond_ctl: Arc<ConditionerControl>,
}

/// Resolve a configured input device name (or empty string for the OS default)
/// to the actual endpoint name Windows/macOS reports.
pub fn resolve_input_device_name(name: &str) -> Option<String> {
    let host = cpal::default_host();
    find_device(&host, name, true).map(|d| dev_name(&d))
}

/// Headphones and headsets by the endpoint name Windows shows.
pub fn is_headphones(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "наушник",
        "headphone",
        "headset",
        "гарнитур",
        "earphone",
        "airpods",
        "buds",
        "головной телефон",
        "hands-free",
    ]
    .iter()
    .any(|k| n.contains(k))
}

/// One 32 ms (512-sample) 16 kHz conditioned microphone chunk.
#[derive(Debug, Clone, PartialEq)]
pub struct MicChunk {
    /// Conditioned audio for VAD, wake preview and level decisions.
    pub vad: Vec<f32>,
    /// The gently denoised mix for recognition in `auto` noise mode
    /// (`None`: the same as `vad`).
    pub stt: Option<Vec<f32>>,
    /// Pre-gain (post high-pass) level of this stretch in dBFS.
    pub raw_db: f32,
    /// Gain applied, in dB (AGC or manual).
    pub gain_db: f32,
    /// Pre-gain room floor in dBFS.
    pub raw_floor_db: f32,
    /// The AGC has heard enough speech for its gain to be worth saving.
    pub learned: bool,
}

impl MicChunk {
    pub fn stt_samples(&self) -> &[f32] {
        self.stt.as_deref().unwrap_or(&self.vad)
    }

    /// The recognition stream as PCM16 (live voice engine).
    pub fn stt_pcm16(&self) -> Vec<i16> {
        self.stt_samples()
            .iter()
            .map(|&s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
            .collect()
    }
}

/// Cuts conditioned 16 kHz audio into 512-sample `MicChunk`s, keeping the
/// detection and recognition streams aligned sample for sample.
#[derive(Default)]
struct Chunker {
    vad: Vec<f32>,
    stt: Vec<f32>,
    raw_energy: f32,
    raw_samples: usize,
}

impl Chunker {
    /// `gated`: the echo gate closed for this stretch (silence instead).
    fn push(
        &mut self,
        cond: &Conditioner,
        tel: &FrameTelemetry,
        vad_16k: &[f32],
        stt_16k: &[f32],
        gated: bool,
        mut emit: impl FnMut(MicChunk),
    ) {
        let dual = cond.dual_stream();
        if dual && self.stt.len() != self.vad.len() {
            self.stt.clear();
            self.stt.extend_from_slice(&self.vad);
        } else if !dual {
            self.stt.clear();
        }
        if gated {
            self.vad.resize(self.vad.len() + vad_16k.len(), 0.0);
            if dual {
                self.stt.resize(self.stt.len() + vad_16k.len(), 0.0);
            }
        } else {
            self.vad.extend_from_slice(vad_16k);
            if dual {
                self.stt.extend_from_slice(stt_16k);
            }
        }
        let raw = conditioner::db_to_lin(tel.raw_db);
        self.raw_energy += raw * raw * vad_16k.len() as f32;
        self.raw_samples += vad_16k.len();
        while self.vad.len() >= CHUNK {
            let raw_db =
                conditioner::rms_to_db((self.raw_energy / self.raw_samples.max(1) as f32).sqrt());
            self.raw_energy = 0.0;
            self.raw_samples = 0;
            let stt = (dual && self.stt.len() >= CHUNK).then(|| self.stt.drain(..CHUNK).collect());
            emit(MicChunk {
                vad: self.vad.drain(..CHUNK).collect(),
                stt,
                raw_db,
                gain_db: tel.gain_db,
                raw_floor_db: tel.raw_floor_db,
                learned: cond.has_learned_gain(),
            });
        }
    }
}

pub struct MicStream {
    rx: mpsc::Receiver<CapturedChunk>,
    pub stale_chunks: u64,
}

struct CapturedChunk {
    chunk: MicChunk,
    captured_at: std::time::Instant,
}

impl MicStream {
    pub async fn recv(&mut self) -> Option<MicChunk> {
        while let Some(item) = self.rx.recv().await {
            if item.captured_at.elapsed() <= MAX_MIC_DELAY {
                return Some(item.chunk);
            }
            self.stale_chunks += 1;
        }
        None
    }
}

fn find_device(host: &cpal::Host, name: &str, input: bool) -> Option<cpal::Device> {
    if name.trim().is_empty() {
        return if input {
            host.default_input_device()
        } else {
            host.default_output_device()
        };
    }
    let devs = if input {
        host.input_devices().ok()?.collect::<Vec<_>>()
    } else {
        host.output_devices().ok()?.collect::<Vec<_>>()
    };
    devs.into_iter().find(|d| dev_name(d) == name).or_else(|| {
        if input {
            host.default_input_device()
        } else {
            host.default_output_device()
        }
    })
}

fn using_fallback(preferred: &str, active: &str) -> bool {
    !preferred.trim().is_empty() && preferred != active
}

fn preferred_output(host: &cpal::Host, name: &str) -> Option<cpal::Device> {
    if name.trim().is_empty() {
        return None;
    }
    host.output_devices()
        .ok()?
        .find(|device| dev_name(device) == name)
}

/// Open the microphone and capture for a moment, nothing else. Run in a
/// fresh process (`jarvis.exe --probe-mic NAME`) it tells a microphone that
/// is really broken from an audio stack wedged inside the running app: after
/// one IAudioClient::Initialize hangs, every later attempt in the same
/// process fails («Параметр задан неверно», 2026-11-18) while a new process
/// opens the device at once.
pub fn probe_input(name: &str) -> Result<String, String> {
    let host = cpal::default_host();
    let dev = find_device(&host, name, true).ok_or("Микрофон не найден")?;
    let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
    let heard = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let h = heard.clone();
    let err = |e| tracing::warn!("probe stream error: {e}");
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => dev.build_input_stream::<f32, _, _>(
            cfg.config(),
            move |d, _| {
                h.fetch_add(d.len(), Ordering::Relaxed);
            },
            err,
            None,
        ),
        SampleFormat::I16 => dev.build_input_stream::<i16, _, _>(
            cfg.config(),
            move |d, _| {
                h.fetch_add(d.len(), Ordering::Relaxed);
            },
            err,
            None,
        ),
        SampleFormat::U16 => dev.build_input_stream::<u16, _, _>(
            cfg.config(),
            move |d, _| {
                h.fetch_add(d.len(), Ordering::Relaxed);
            },
            err,
            None,
        ),
        other => return Err(format!("формат {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    std::thread::sleep(std::time::Duration::from_millis(400));
    drop(stream);
    match heard.load(Ordering::Relaxed) {
        0 => Err("микрофон открылся, но не прислал звук".into()),
        n => Ok(format!("{}: {n} samples", dev_name(&dev))),
    }
}

type OpenedStreams = (Option<cpal::Stream>, OpenedSpeaker, u32, f32, String);

struct OpenedSpeaker {
    _stream: cpal::Stream,
    name: String,
    rate: u32,
    state: Arc<SpeakerState>,
    rendered: Option<std::sync::mpsc::Receiver<()>>,
}

#[derive(Default)]
struct SpeakerState(AtomicU8);

impl SpeakerState {
    const PENDING: u8 = 0;
    const RENDERING: u8 = 1;
    const ACTIVE: u8 = 2;
    const INACTIVE: u8 = 3;

    fn is_active(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::ACTIVE
    }

    fn promote(&self, fallback: Option<&Self>) -> bool {
        let expected = if fallback.is_some() {
            Self::RENDERING
        } else {
            Self::PENDING
        };
        if self
            .0
            .compare_exchange(expected, Self::ACTIVE, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        if fallback.is_some_and(|old| !old.deactivate()) {
            self.deactivate();
            return false;
        }
        true
    }

    fn mark_rendering(&self) -> bool {
        self.0
            .compare_exchange(
                Self::PENDING,
                Self::RENDERING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    fn deactivate(&self) -> bool {
        self.0.swap(Self::INACTIVE, Ordering::AcqRel) == Self::ACTIVE
    }
}

/// How loud a reply stays while the user begins to speak.
const SOFT_GAIN: f32 = 0.18;

struct Speaker {
    playback: Arc<Mutex<Playback>>,
    generation: Arc<AtomicU64>,
    levels: Arc<Levels>,
    speaking: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    soft: Arc<AtomicBool>,
    headphones: Arc<AtomicBool>,
    cmd: std::sync::mpsc::Sender<Cmd>,
}

impl Speaker {
    fn open(&self, output: &cpal::Device) -> AppResult<OpenedSpeaker> {
        let opened = self.start(output, false)?;
        if self.activate(&opened, None) {
            Ok(opened)
        } else {
            Err(AppError::platform("Поток вывода звука недоступен"))
        }
    }

    fn start(&self, output: &cpal::Device, confirm_render: bool) -> AppResult<OpenedSpeaker> {
        let name = dev_name(output);
        let cfg = output
            .default_output_config()
            .map_err(|e| AppError::platform(format!("Вывод звука: {e}")))?;
        let conf = cfg.config();
        let channels = usize::from(conf.channels).max(1);
        let rate = conf.sample_rate;
        let state = Arc::new(SpeakerState::default());
        let fill_state = state.clone();
        let (mut first_render, rendered) = if confirm_render {
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            (Some(tx), Some(rx))
        } else {
            (None, None)
        };
        let (playback, levels, speaking, paused, soft) = (
            self.playback.clone(),
            self.levels.clone(),
            self.speaking.clone(),
            self.paused.clone(),
            self.soft.clone(),
        );
        // 40 ms from one loudness to the other: no click.
        let step = (1.0 - SOFT_GAIN) / (rate as f32 * 0.04);
        let mut gain = 1.0f32;
        let mut fill = move |buf: &mut dyn FnMut(usize, f32), frames: usize| {
            let Some(mut playback) = playback
                .try_lock()
                .filter(|p| fill_state.is_active() && p.ready)
            else {
                for i in 0..frames * channels {
                    buf(i, 0.0);
                }
                if frames != 0 {
                    if let Some(tx) = first_render.take() {
                        if fill_state.mark_rendering() {
                            let _ = tx.try_send(());
                        }
                    }
                }
                return;
            };
            let paused = paused.load(Ordering::Acquire);
            let want = if soft.load(Ordering::Acquire) {
                SOFT_GAIN
            } else {
                1.0
            };
            let mut sq = 0.0;
            for frame in 0..frames {
                let sample = if paused {
                    0.0
                } else {
                    gain += (want - gain).clamp(-step, step);
                    playback.queue.pop_front().unwrap_or(0.0) * gain
                };
                sq += sample * sample;
                for channel in 0..channels {
                    buf(frame * channels + channel, sample);
                }
            }
            let playing = !paused && !playback.queue.is_empty();
            let level = if frames > 0 {
                (sq / frames as f32).sqrt()
            } else {
                0.0
            };
            Levels::set(&levels.output, perceptual(level));
            speaking.store(playing || level > 0.001, Ordering::Relaxed);
        };
        let cmd = self.cmd.clone();
        let error_state = state.clone();
        let failed_generation = self.generation.clone();
        let on_error = move |error: cpal::Error| {
            if matches!(
                error.kind(),
                cpal::ErrorKind::StreamInvalidated | cpal::ErrorKind::DeviceNotAvailable
            ) {
                if error_state.deactivate() {
                    failed_generation.fetch_add(1, Ordering::AcqRel);
                    let _ = cmd.send(Cmd::SpeakerInvalidated(error_state.clone()));
                }
            } else {
                tracing::warn!("speaker stream error: {error}");
            }
        };
        let stream = match cfg.sample_format() {
            SampleFormat::F32 => output.build_output_stream::<f32, _, _>(
                conf,
                move |buf: &mut [f32], _| {
                    let frames = buf.len() / channels;
                    fill(&mut |i, s| buf[i] = s, frames);
                },
                on_error,
                None,
            ),
            SampleFormat::I16 => output.build_output_stream::<i16, _, _>(
                conf,
                move |buf: &mut [i16], _| {
                    let frames = buf.len() / channels;
                    fill(
                        &mut |i, s| buf[i] = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16,
                        frames,
                    );
                },
                on_error,
                None,
            ),
            other => {
                return Err(AppError::unsupported(format!(
                    "Формат вывода {other:?} не поддерживается"
                )))
            }
        }
        .map_err(|e| AppError::platform(format!("Не удалось открыть вывод звука: {e}")))?;
        stream
            .play()
            .map_err(|e| AppError::platform(format!("Вывод звука: {e}")))?;
        Ok(OpenedSpeaker {
            _stream: stream,
            name,
            rate,
            state,
            rendered,
        })
    }

    fn activate(&self, opened: &OpenedSpeaker, fallback: Option<&OpenedSpeaker>) -> bool {
        let mut playback = self.playback.lock();
        if fallback.is_some_and(|old| {
            !old.state.is_active() || !playback.is_idle(self.speaking.load(Ordering::Relaxed))
        }) {
            return false;
        }
        if !opened.state.promote(fallback.map(|old| old.state.as_ref())) {
            return false;
        }
        playback.invalidate(self.generation.load(Ordering::Acquire));
        if opened.state.is_active() {
            playback.resume(opened.rate);
            self.headphones
                .store(is_headphones(&opened.name), Ordering::Relaxed);
        }
        true
    }

    fn run(
        &self,
        host: &cpal::Host,
        preferred: &str,
        cmd: std::sync::mpsc::Receiver<Cmd>,
        stream: OpenedSpeaker,
    ) {
        use std::sync::mpsc::RecvTimeoutError;
        use std::time::Duration;

        let mut active = Some(stream);
        let mut retry = Duration::from_secs(2);
        loop {
            let event = if active
                .as_ref()
                .is_some_and(|s| !using_fallback(preferred, &s.name))
            {
                cmd.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                cmd.recv_timeout(retry)
            };
            match event {
                Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Cmd::SpeakerInvalidated(state)) => {
                    if active
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(&s.state, &state))
                    {
                        drop(active.take());
                        self.playback
                            .lock()
                            .invalidate(self.generation.load(Ordering::Acquire));
                        self.speaking.store(false, Ordering::Relaxed);
                        Levels::set(&self.levels.output, 0.0);
                        tracing::warn!("speaker stream invalidated; reopening output device");
                        retry = Duration::from_millis(500);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    retry = Duration::from_secs(2);
                    if let Some(fallback) = &active {
                        if !self
                            .playback
                            .lock()
                            .is_idle(self.speaking.load(Ordering::Relaxed))
                        {
                            continue;
                        }
                        let Some(output) = preferred_output(host, preferred) else {
                            continue;
                        };
                        if let Ok(mut opened) = self.start(&output, true) {
                            // WASAPI queues play(); a render callback confirms it actually started.
                            if opened
                                .rendered
                                .take()
                                .is_some_and(|rx| rx.recv_timeout(Duration::from_secs(2)).is_ok())
                                && self.activate(&opened, Some(fallback))
                            {
                                tracing::info!(output = %opened.name, "preferred speaker stream restored");
                                active = Some(opened);
                            }
                        }
                        continue;
                    }
                    active = preferred_output(host, preferred)
                        .and_then(|output| self.open(&output).ok());
                    if active.is_none() {
                        active = host
                            .default_output_device()
                            .and_then(|output| self.open(&output).ok());
                    }
                    if let Some(opened) = &active {
                        tracing::info!(output = %opened.name, "speaker stream reopened");
                    }
                }
            }
        }
    }
}

impl AudioIo {
    pub fn start(
        input_name: &str,
        output_name: &str,
        cond_cfg: ConditionerConfig,
        learned_gains: LearnedGains,
    ) -> AppResult<(Arc<AudioIo>, MicStream)> {
        let opening = OPENING.acquire(input_name, output_name).ok_or_else(|| AppError::Timeout(
            "Это аудиоустройство всё ещё не ответило на прошлую попытку подключения. Переподключите его или выберите другой микрофон в настройках голоса.".into(),
        ))?;
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Cmd>();
        let (mic_tx, mic_rx) = mpsc::channel::<CapturedChunk>(MIC_QUEUE);
        let (ready_tx, ready_rx) =
            std::sync::mpsc::channel::<AppResult<(u32, f32, String, String)>>();
        let playback = Arc::new(Mutex::new(Playback::new()));
        let output_generation = Arc::new(AtomicU64::new(0));
        let levels = Arc::new(Levels::default());
        let speaking = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let soft = Arc::new(AtomicBool::new(false));
        let headphones = Arc::new(AtomicBool::new(false));
        let cond_ctl = Arc::new(ConditionerControl::new(cond_cfg));

        // Debug builds only: JARVIS_VOICE_INPUT_WAV=a.wav;b.wav replaces the
        // microphone with 16 kHz WAV files played in real time (end-to-end
        // tests of the voice pipeline without a person speaking).
        let test_input: Option<Vec<std::path::PathBuf>> = if cfg!(debug_assertions) {
            std::env::var("JARVIS_VOICE_INPUT_WAV")
                .ok()
                .map(|v| v.split(';').map(std::path::PathBuf::from).collect())
        } else {
            None
        };
        if let Some(files) = test_input.clone() {
            spawn_test_feeder(
                files,
                mic_tx.clone(),
                levels.clone(),
                cond_cfg,
                start_gain_for(cond_cfg, &learned_gains, TEST_INPUT_NAME),
            );
        }
        let test_mode = test_input.is_some();
        // With test input, JARVIS_VOICE_OUTPUT=null also replaces the speaker:
        // queued audio is consumed in real time without any device, so the
        // pipeline can be tested when the machine's audio stack is unusable.
        let null_output =
            test_mode && std::env::var("JARVIS_VOICE_OUTPUT").is_ok_and(|v| v == "null");
        // What the audio thread is doing, to name the device if it hangs
        // (a wedged USB microphone blocks IAudioClient::Initialize).
        let stage = Arc::new(Mutex::new(String::from("Список аудиоустройств")));
        let stage_t = stage.clone();
        let (pb, lv, sp, pz, ctl_t) = (
            playback.clone(),
            levels.clone(),
            speaking.clone(),
            paused.clone(),
            cond_ctl.clone(),
        );
        let speaker = Speaker {
            playback: pb.clone(),
            generation: output_generation.clone(),
            levels: lv.clone(),
            speaking: sp.clone(),
            paused: pz.clone(),
            soft: soft.clone(),
            headphones: headphones.clone(),
            cmd: cmd_tx.clone(),
        };
        let (in_name, out_name) = (input_name.to_string(), output_name.to_string());
        std::thread::Builder::new()
            .name("voice-audio".into())
            .spawn(move || {
                if null_output {
                    drop(opening);
                    let start_gain = start_gain_for(cond_cfg, &learned_gains, TEST_INPUT_NAME);
                    if ready_tx
                        .send(Ok((
                            MIC_RATE,
                            start_gain,
                            TEST_INPUT_NAME.into(),
                            "без устройства (тест)".into(),
                        )))
                        .is_err()
                    {
                        return;
                    }
                    let frames = SPEAKER_RATE as usize / 50; // 20 ms
                    while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                        cmd_rx.recv_timeout(std::time::Duration::from_millis(20))
                    {
                        if pz.load(Ordering::Acquire) {
                            Levels::set(&lv.output, 0.0);
                            sp.store(false, Ordering::Relaxed);
                            continue;
                        }
                        let mut playback = pb.lock();
                        let q = &mut playback.queue;
                        let n = frames.min(q.len());
                        let sq: f32 = q.drain(..n).map(|s| s * s).sum();
                        let playing = !q.is_empty();
                        drop(playback);
                        let level = (sq / frames as f32).sqrt();
                        Levels::set(&lv.output, perceptual(level));
                        sp.store(playing || level > 0.001, Ordering::Relaxed);
                    }
                    return;
                }
                let host = cpal::default_host();
                let opened = std::time::Instant::now();
                let result = (|| -> AppResult<OpenedStreams> {
                    let input = find_device(&host, &in_name, true)
                        .ok_or_else(|| AppError::not_found("Микрофон не найден"))?;
                    let output = find_device(&host, &out_name, false)
                        .ok_or_else(|| AppError::not_found("Устройство вывода звука не найдено"))?;
                    let in_dev_name = dev_name(&input);
                    let out_dev_name = dev_name(&output);
                    *stage_t.lock() = format!("Микрофон «{in_dev_name}»");
                    let in_cfg = input
                        .default_input_config()
                        .map_err(|e| AppError::platform(format!("Микрофон: {e}")))?;
                    // ---- microphone ----
                    let in_conf: StreamConfig = in_cfg.config();
                    let in_ch = in_conf.channels as usize;
                    let in_rate = in_conf.sample_rate;
                    let start_gain = start_gain_for(cond_cfg, &learned_gains, &in_dev_name);
                    let lv_in = lv.clone();
                    let sp_in = sp.clone();
                    let ctl_in = ctl_t.clone();
                    let phones_in = speaker.headphones.clone();
                    let (raw_tx, raw_rx) =
                        std::sync::mpsc::sync_channel::<RawMicBlock>(RAW_MIC_QUEUE);
                    let dropped = Arc::new(AtomicU64::new(0));
                    let xruns = Arc::new(AtomicU64::new(0));
                    let mut raw = RawMicInput {
                        samples: [0.0; RAW_MIC_FRAMES],
                        len: 0,
                        tx: raw_tx,
                        dropped: dropped.clone(),
                    };
                    let mut on_input =
                        move |samples: &mut dyn Iterator<Item = f32>| raw.push(samples, in_ch);
                    if !test_mode {
                        let xruns = xruns.clone();
                        let mut seen_gen = ctl_in.gen.load(Ordering::Acquire);
                        std::thread::Builder::new()
                            .name("voice-mic-dsp".into())
                            .spawn(move || {
                                let mut cond = Conditioner::new(in_rate, cond_cfg, start_gain);
                                let mut vad_16k = Vec::with_capacity(2048);
                                let mut stt_16k = Vec::with_capacity(2048);
                                let mut chunker = Chunker::default();
                                let mut last_report = std::time::Instant::now();
                                while let Ok(block) = raw_rx.recv() {
                                    if mic_tx.is_closed() {
                                        break;
                                    }
                                    if last_report.elapsed() >= std::time::Duration::from_secs(10) {
                                        let dropped = dropped.swap(0, Ordering::Relaxed);
                                        let xruns = xruns.swap(0, Ordering::Relaxed);
                                        if dropped != 0 || xruns != 0 {
                                            tracing::warn!(
                                                dropped,
                                                xruns,
                                                "microphone capture interruptions"
                                            );
                                        }
                                        last_report = std::time::Instant::now();
                                    }
                                    if block.captured_at.elapsed() > MAX_RAW_MIC_DELAY {
                                        chunker = Chunker::default();
                                        continue;
                                    }
                                    ctl_in.push_tap(in_rate, &block.samples);
                                    ctl_in.sync(&mut cond, &mut seen_gen);

                                    let echo_active = !phones_in.load(Ordering::Relaxed)
                                        && sp_in.load(Ordering::Relaxed);
                                    vad_16k.clear();
                                    stt_16k.clear();
                                    let tel = cond.process(
                                        &block.samples,
                                        echo_active,
                                        &mut vad_16k,
                                        &mut stt_16k,
                                    );
                                    Levels::set(
                                        &lv_in.input,
                                        perceptual(conditioner::db_to_lin(tel.post_db)),
                                    );
                                    // Echo gate: while JARVIS speaks through speakers, quiet
                                    // pickup is replaced by silence so the detector does not
                                    // interrupt on our own voice; real barge-in is louder.
                                    // Compared after the gain (frozen while JARVIS speaks),
                                    // so a quiet microphone is judged like a normal one.
                                    let out_level =
                                        f32::from_bits(lv_in.output.load(Ordering::Relaxed));
                                    let gated = echo_active
                                        && perceptual(conditioner::db_to_lin(tel.dry_db))
                                            < out_level * 0.85;
                                    chunker.push(&cond, &tel, &vad_16k, &stt_16k, gated, |chunk| {
                                        let _ = mic_tx.try_send(CapturedChunk {
                                            chunk,
                                            captured_at: block.captured_at,
                                        });
                                    });
                                }
                            })
                            .map_err(|e| AppError::internal(format!("mic DSP thread: {e}")))?;
                    }
                    let err = move |e: cpal::Error| {
                        if e.kind() == cpal::ErrorKind::Xrun {
                            xruns.fetch_add(1, Ordering::Relaxed);
                        } else {
                            tracing::warn!("mic stream error: {e}");
                        }
                    };
                    *stage_t.lock() = format!("Микрофон «{in_dev_name}»");
                    // In test mode the WAV feeder replaces the microphone entirely.
                    let in_stream = if test_mode {
                        None
                    } else {
                        Some(
                            match in_cfg.sample_format() {
                                SampleFormat::F32 => input.build_input_stream::<f32, _, _>(
                                    in_conf,
                                    move |d, _| on_input(&mut d.iter().copied()),
                                    err,
                                    None,
                                ),
                                SampleFormat::I16 => input.build_input_stream::<i16, _, _>(
                                    in_conf,
                                    move |d, _| {
                                        on_input(&mut d.iter().map(|s| *s as f32 / 32768.0))
                                    },
                                    err,
                                    None,
                                ),
                                SampleFormat::U16 => input.build_input_stream::<u16, _, _>(
                                    in_conf,
                                    move |d, _| {
                                        on_input(
                                            &mut d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0),
                                        )
                                    },
                                    err,
                                    None,
                                ),
                                other => {
                                    return Err(AppError::unsupported(format!(
                                        "Формат микрофона {other:?} не поддерживается"
                                    )))
                                }
                            }
                            .map_err(|e| {
                                AppError::platform(format!("Не удалось открыть микрофон: {e}"))
                            })?,
                        )
                    };

                    // ---- speaker ----
                    *stage_t.lock() = format!("Вывод звука «{out_dev_name}»");
                    let out_stream = speaker.open(&output)?;
                    if let Some(s) = &in_stream {
                        s.play()
                            .map_err(|e| AppError::platform(format!("Микрофон: {e}")))?;
                    }
                    Ok((in_stream, out_stream, in_rate, start_gain, in_dev_name))
                })();
                // Devices answered (opened or failed): another attempt may start.
                drop(opening);
                match result {
                    Ok((in_stream, out_stream, in_rate, start_gain, in_dev)) => {
                        // Logged even when the caller already gave up waiting:
                        // shows how slow a device really was.
                        tracing::info!(
                            ms = opened.elapsed().as_millis() as u64,
                            in_rate,
                            start_gain_db = format_args!("{start_gain:.1}"),
                            gain_mode = cond_cfg.gain.label(),
                            noise = cond_cfg.noise.label(),
                            input = %in_dev,
                            output = %out_stream.name,
                            "audio devices opened"
                        );
                        if ready_tx
                            .send(Ok((in_rate, start_gain, in_dev, out_stream.name.clone())))
                            .is_ok()
                        {
                            speaker.run(&host, &out_name, cmd_rx, out_stream);
                        }
                        drop(in_stream);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| AppError::internal(format!("audio thread: {e}")))?;

        let (in_rate, start_gain_db, input_device, output_device) = ready_rx
            // The fifine USB microphone has taken 5–21 s to open (after
            // reconnecting, after idle); the island shows «Запускаю» meanwhile.
            .recv_timeout(std::time::Duration::from_secs(30))
            .map_err(|_| AppError::Timeout(format!("{} не отвечает — переподключите устройство или выберите другое в Настройках → Голос", stage.lock())))??;
        Ok((
            Arc::new(AudioIo {
                cmd: cmd_tx,
                playback,
                output_generation,
                in_rate,
                start_gain_db,
                levels,
                headphones,
                input_device,
                output_device,
                paused,
                soft,
                cond_ctl,
            }),
            MicStream {
                rx: mic_rx,
                stale_chunks: 0,
            },
        ))
    }

    /// Live-update microphone conditioning settings on the running stream.
    pub fn set_conditioner_config(&self, cfg: ConditionerConfig) {
        self.cond_ctl.set_config(cfg);
    }

    /// Override the conditioner's current AGC gain (e.g. after mic calibration).
    pub fn set_conditioner_gain(&self, gain_db: f32) {
        self.cond_ctl.set_gain_db(gain_db);
    }

    /// Attach or detach a non-blocking raw mono tap for Settings' live meter
    /// or guided microphone test.
    pub fn set_raw_tap(&self, tap: Option<RawTapTx>) {
        self.cond_ctl.set_raw_tap(tap);
    }

    /// Queue model audio (PCM16 mono at 24 kHz).
    pub fn play_pcm16(&self, pcm: &[i16]) {
        // Hard cap (~90 s) so a runaway stream can't grow memory unbounded.
        let mut playback = self.playback.lock();
        playback.invalidate(self.output_generation.load(Ordering::Acquire));
        playback.enqueue(pcm, 90);
    }

    pub fn headphones(&self) -> bool {
        self.headphones.load(Ordering::Relaxed)
    }

    /// A soft two-note cue (~150 ms) played the moment JARVIS hears its
    /// name, before the command is finished and recognised.
    /// Heard the name: a short rising cue.
    pub fn chime() -> Vec<i16> {
        Self::tones(&[(880.0, 60.0), (1318.5, 90.0)], 0.16)
    }

    /// Back to waiting for the name: the same cue, falling.
    pub fn chime_down() -> Vec<i16> {
        Self::tones(&[(1318.5, 60.0), (880.0, 90.0)], 0.12)
    }

    /// An action waits for «Разрешить» on the island: the same note twice.
    pub fn chime_confirm() -> Vec<i16> {
        Self::tones(&[(1046.5, 70.0), (0.0, 60.0), (1046.5, 70.0)], 0.13)
    }

    /// Something did not work: two low notes.
    pub fn chime_error() -> Vec<i16> {
        Self::tones(&[(392.0, 90.0), (311.1, 140.0)], 0.14)
    }

    /// Sine notes (Hz, ms) one after another at `gain` of full scale.
    fn tones(notes: &[(f32, f32)], gain: f32) -> Vec<i16> {
        let rate = SPEAKER_RATE as f32;
        let mut out = Vec::new();
        for &(freq, ms) in notes {
            let n = (rate * ms / 1000.0) as usize;
            for i in 0..n {
                let t = i as f32 / rate;
                // Raised-cosine envelope: no clicks at either end.
                let env = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos();
                out.push(
                    (gain * env * (2.0 * std::f32::consts::PI * freq * t).sin() * i16::MAX as f32)
                        as i16,
                );
            }
        }
        out
    }

    /// Barge-in: drop everything not yet played.
    pub fn clear_playback(&self) {
        self.playback.lock().queue.clear();
        self.paused.store(false, Ordering::Release);
        self.soft.store(false, Ordering::Release);
    }

    /// Play on quietly, or at full loudness again.
    pub fn set_soft(&self, on: bool) {
        self.soft.store(on, Ordering::Release);
    }

    /// Hold or release the speaker without dropping what is queued.
    pub fn set_paused(&self, on: bool) {
        self.paused.store(on, Ordering::Release);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn is_playing(&self) -> bool {
        !self.playback.lock().queue.is_empty()
    }

    pub fn stop(&self) {
        let _ = self.cmd.send(Cmd::Stop);
    }
}

/// See `JARVIS_VOICE_INPUT_WAV` in `AudioIo::start`. 2 s of silence, then
/// each file followed by `JARVIS_VOICE_INPUT_GAP_S` (default 25) seconds of
/// silence so the agent can answer, then silence until the session ends.
/// `JARVIS_VOICE_INPUT_ATTEN_DB` (e.g. 25) plays the files that much quieter,
/// like a weak microphone. The files go through the same conditioning.
fn spawn_test_feeder(
    files: Vec<std::path::PathBuf>,
    tx: mpsc::Sender<CapturedChunk>,
    levels: Arc<Levels>,
    cond_cfg: ConditionerConfig,
    start_gain: f32,
) {
    let chunks_per_second = MIC_RATE as usize / CHUNK;
    let gap: usize = std::env::var("JARVIS_VOICE_INPUT_GAP_S")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(25)
        * chunks_per_second;
    let atten: f32 = std::env::var("JARVIS_VOICE_INPUT_ATTEN_DB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    let scale = conditioner::db_to_lin(-atten.abs()) / 32768.0;
    tracing::warn!(
        ?files,
        atten_db = atten.abs(),
        "voice test input: microphone replaced by WAV files"
    );
    let _ = std::thread::Builder::new()
        .name("voice-test-input".into())
        .spawn(move || {
            let mut cond = Conditioner::new(MIC_RATE, cond_cfg, start_gain);
            let mut vad_16k = Vec::with_capacity(CHUNK * 2);
            let mut stt_16k = Vec::with_capacity(CHUNK * 2);
            let mut chunker = Chunker::default();
            let mut send = |raw_chunk: &[i16]| -> bool {
                let f: Vec<f32> = raw_chunk.iter().map(|s| *s as f32 * scale).collect();
                vad_16k.clear();
                stt_16k.clear();
                let tel = cond.process(&f, false, &mut vad_16k, &mut stt_16k);
                Levels::set(
                    &levels.input,
                    perceptual(conditioner::db_to_lin(tel.post_db)),
                );
                std::thread::sleep(std::time::Duration::from_secs_f64(
                    CHUNK as f64 / MIC_RATE as f64,
                ));
                let mut alive = true;
                chunker.push(&cond, &tel, &vad_16k, &stt_16k, false, |chunk| {
                    alive &= tx
                        .blocking_send(CapturedChunk {
                            chunk,
                            captured_at: std::time::Instant::now(),
                        })
                        .is_ok();
                });
                alive
            };
            let silence = vec![0i16; CHUNK];
            for _ in 0..chunks_per_second * 2 {
                if !send(&silence) {
                    return;
                }
            }
            for file in files {
                let Ok(bytes) = std::fs::read(&file) else {
                    continue;
                };
                let pcm: Vec<i16> = bytes
                    .get(44..)
                    .unwrap_or_default()
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect();
                for c in pcm.chunks(CHUNK) {
                    let mut c = c.to_vec();
                    c.resize(CHUNK, 0);
                    if !send(&c) {
                        return;
                    }
                }
                for _ in 0..gap {
                    if !send(&silence) {
                        return;
                    }
                }
            }
            while send(&silence) {}
        });
}

/// Lightweight input-only microphone stream for Settings' live level meter and
/// guided microphone test when no voice session is active (or when previewing
/// a different microphone). Never opens the speaker.
pub struct MicCapture {
    cmd: std::sync::mpsc::Sender<Cmd>,
    pub device_name: String,
    pub sample_rate: u32,
}

pub type MicReceiver = std::sync::mpsc::Receiver<(u32, Vec<f32>)>;

impl MicCapture {
    pub fn start(input_name: &str) -> AppResult<(MicCapture, MicReceiver)> {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Cmd>();
        let (data_tx, data_rx) = std::sync::mpsc::sync_channel::<(u32, Vec<f32>)>(64);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<AppResult<(String, u32)>>();
        let in_name = input_name.to_string();

        std::thread::Builder::new()
            .name("mic-capture".into())
            .spawn(move || {
                let host = cpal::default_host();
                let res = (|| -> AppResult<(cpal::Stream, String, u32)> {
                    let input = find_device(&host, &in_name, true)
                        .ok_or_else(|| AppError::not_found("Микрофон не найден"))?;
                    let name = dev_name(&input);
                    let in_cfg = input
                        .default_input_config()
                        .map_err(|e| AppError::platform(format!("Микрофон: {e}")))?;
                    let conf: StreamConfig = in_cfg.config();
                    let ch = (conf.channels as usize).max(1);
                    let rate = conf.sample_rate;
                    let mut mono = Vec::with_capacity(2048);
                    let mut on_in = move |it: &mut dyn Iterator<Item = f32>| {
                        mono.clear();
                        let mut acc = 0.0;
                        let mut n = 0;
                        for s in it {
                            acc += s;
                            n += 1;
                            if n == ch {
                                mono.push(acc / ch as f32);
                                acc = 0.0;
                                n = 0;
                            }
                        }
                        if !mono.is_empty() {
                            let _ = data_tx.try_send((rate, mono.clone()));
                        }
                    };
                    let err = |e| tracing::warn!("mic capture stream error: {e}");
                    let stream = match in_cfg.sample_format() {
                        SampleFormat::F32 => input.build_input_stream::<f32, _, _>(
                            conf,
                            move |d, _| on_in(&mut d.iter().copied()),
                            err,
                            None,
                        ),
                        SampleFormat::I16 => input.build_input_stream::<i16, _, _>(
                            conf,
                            move |d, _| on_in(&mut d.iter().map(|s| *s as f32 / 32768.0)),
                            err,
                            None,
                        ),
                        SampleFormat::U16 => input.build_input_stream::<u16, _, _>(
                            conf,
                            move |d, _| {
                                on_in(&mut d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0))
                            },
                            err,
                            None,
                        ),
                        other => {
                            return Err(AppError::unsupported(format!(
                                "Формат микрофона {other:?} не поддерживается"
                            )))
                        }
                    }
                    .map_err(|e| AppError::platform(format!("Не удалось открыть микрофон: {e}")))?;
                    stream
                        .play()
                        .map_err(|e| AppError::platform(format!("Микрофон: {e}")))?;
                    Ok((stream, name, rate))
                })();
                match res {
                    Ok((stream, name, rate)) => {
                        let _ = ready_tx.send(Ok((name, rate)));
                        let _ = cmd_rx.recv();
                        drop(stream);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| AppError::internal(format!("mic capture thread: {e}")))?;

        let (device_name, sample_rate) = ready_rx
            .recv_timeout(std::time::Duration::from_secs(12))
            .map_err(|_| {
                AppError::Timeout(
                    "Микрофон не отвечает — переподключите устройство или выберите другое".into(),
                )
            })??;
        Ok((
            MicCapture {
                cmd: cmd_tx,
                device_name,
                sample_rate,
            },
            data_rx,
        ))
    }

    pub fn stop(&self) {
        let _ = self.cmd.send(Cmd::Stop);
    }
}

impl Drop for MicCapture {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Stop);
    }
}

impl Drop for AudioIo {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Stop);
    }
}

/// Lightweight output-only WASAPI audio stream (`cpal`) for universal TTS
/// (`tts_speak`, `speak_aloud`, chat readouts, reminders, focus completion).
/// Never opens the microphone, so Windows never shows a mic indicator and PCs
/// without a microphone play crystal-clear 24 kHz neural speech in ~10 ms.
pub struct AudioOutput {
    cmd: std::sync::mpsc::Sender<Cmd>,
    playback: Arc<Mutex<Playback>>,
    output_generation: Arc<AtomicU64>,
    pub levels: Arc<Levels>,
    pub output_device: String,
    speaking: Arc<AtomicBool>,
}

impl AudioOutput {
    pub fn start(output_name: &str) -> AppResult<Arc<AudioOutput>> {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Cmd>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<AppResult<String>>();
        let playback = Arc::new(Mutex::new(Playback::new()));
        let output_generation = Arc::new(AtomicU64::new(0));
        let levels = Arc::new(Levels::default());
        let speaking = Arc::new(AtomicBool::new(false));

        let null_output = cfg!(debug_assertions)
            && std::env::var("JARVIS_VOICE_OUTPUT").is_ok_and(|v| v == "null");
        let (pb, lv, sp) = (playback.clone(), levels.clone(), speaking.clone());
        let speaker = Speaker {
            playback: pb.clone(),
            generation: output_generation.clone(),
            levels: lv.clone(),
            speaking: sp.clone(),
            paused: Arc::new(AtomicBool::new(false)),
            soft: Arc::new(AtomicBool::new(false)),
            headphones: Arc::new(AtomicBool::new(false)),
            cmd: cmd_tx.clone(),
        };
        let out_name = output_name.to_string();

        std::thread::Builder::new()
            .name("tts-audio-out".into())
            .spawn(move || {
                if null_output {
                    if ready_tx.send(Ok("без устройства (тест)".into())).is_err() {
                        return;
                    }
                    let frames = SPEAKER_RATE as usize / 50;
                    while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                        cmd_rx.recv_timeout(std::time::Duration::from_millis(20))
                    {
                        let mut playback = pb.lock();
                        let q = &mut playback.queue;
                        let n = frames.min(q.len());
                        let sq: f32 = q.drain(..n).map(|s| s * s).sum();
                        let playing = !q.is_empty();
                        drop(playback);
                        let level = (sq / frames as f32).sqrt();
                        Levels::set(&lv.output, perceptual(level));
                        sp.store(playing || level > 0.001, Ordering::Relaxed);
                    }
                    return;
                }

                let host = cpal::default_host();
                let res = find_device(&host, &out_name, false)
                    .ok_or_else(|| AppError::not_found("Устройство вывода звука не найдено"))
                    .and_then(|output| speaker.open(&output));

                match res {
                    Ok(stream) => {
                        if ready_tx.send(Ok(stream.name.clone())).is_ok() {
                            speaker.run(&host, &out_name, cmd_rx, stream);
                        }
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| AppError::internal(format!("tts audio thread: {e}")))?;

        let output_device = ready_rx
            .recv_timeout(std::time::Duration::from_secs(8))
            .map_err(|_| AppError::Timeout("Устройство вывода звука не отвечает".into()))??;

        Ok(Arc::new(AudioOutput {
            cmd: cmd_tx,
            playback,
            output_generation,
            levels,
            output_device,
            speaking,
        }))
    }

    pub fn play_pcm16(&self, pcm: &[i16]) {
        if pcm.is_empty() {
            return;
        }
        let mut playback = self.playback.lock();
        playback.invalidate(self.output_generation.load(Ordering::Acquire));
        playback.enqueue(pcm, 120);
        self.speaking.store(true, Ordering::Relaxed);
    }

    pub fn clear_playback(&self) {
        self.playback.lock().queue.clear();
        Levels::set(&self.levels.output, 0.0);
        self.speaking.store(false, Ordering::Relaxed);
    }

    pub fn is_playing(&self) -> bool {
        !self.playback.lock().queue.is_empty() || self.speaking.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        let _ = self.cmd.send(Cmd::Stop);
    }
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Stop);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_stalled_device_blocks_duplicate_attempts_but_not_switching_devices() {
        let devices = super::OpeningDevices::default();
        let first = devices.acquire("USB", "speakers").unwrap();
        assert!(devices.acquire("USB", "speakers").is_none());
        assert!(devices.acquire("USB", "speakers").is_none());
        let other = devices.acquire("built-in", "speakers").unwrap();
        drop(other);
        assert!(devices.acquire("USB", "speakers").is_none());
        drop(first);
        assert!(devices.acquire("USB", "speakers").is_some());
    }
    use super::*;

    #[test]
    fn raw_mic_downmixes_across_callbacks_and_drops_when_full() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let dropped = Arc::new(AtomicU64::new(0));
        let mut input = RawMicInput {
            samples: [0.0; RAW_MIC_FRAMES],
            len: 0,
            tx,
            dropped: dropped.clone(),
        };
        let mut half = [0.25, 0.75].into_iter().cycle().take(RAW_MIC_FRAMES);
        input.push(&mut half, 2);
        assert!(rx.try_recv().is_err());
        input.push(&mut std::iter::repeat_n(0.0, RAW_MIC_FRAMES * 3), 2);
        assert_eq!(dropped.load(Ordering::Relaxed), 1);
        let samples = rx.try_recv().unwrap().samples;
        assert!(samples[..RAW_MIC_FRAMES / 2].iter().all(|&s| s == 0.5));
        assert!(samples[RAW_MIC_FRAMES / 2..].iter().all(|&s| s == 0.0));
        assert!(rx.try_recv().is_err());
        input.push(&mut std::iter::repeat_n(0.25, RAW_MIC_FRAMES * 2), 2);
        assert_eq!(rx.try_recv().unwrap().samples, [0.25; RAW_MIC_FRAMES]);
    }

    #[test]
    fn output_recovery_drops_stale_audio_and_resamples_at_new_rate() {
        let mut playback = Playback::new();
        playback.enqueue(&[2048; 240], 1);
        playback.invalidate(1);
        assert!(playback.queue.is_empty());
        playback.enqueue(&[8192; 240], 1);
        playback.invalidate(1);
        playback.invalidate(2);
        assert!(!playback.ready);
        assert_eq!(playback.queue.len(), 240);
        playback.resume(48_000);
        assert!(playback.ready);
        assert!((playback.queue.len() as i64 - 480).abs() <= 2);
        assert_eq!(playback.queue.back(), Some(&0.25));
    }

    #[test]
    fn preferred_output_switch_waits_for_fallback_playback_to_finish() {
        assert!(using_fallback("Headphones", "Speakers"));
        assert!(!using_fallback("Headphones", "Headphones"));
        assert!(!using_fallback("", "Speakers"));

        let mut playback = Playback::new();
        playback.resume(48_000);
        playback.enqueue(&[8192; 240], 1);
        assert!(!playback.is_idle(false));
        playback.queue.clear();
        assert!(!playback.is_idle(true));
        assert!(playback.is_idle(false));
        playback.resume(44_100);
        playback.enqueue(&[8192; 240], 1);
        assert!((playback.queue.len() as i64 - 441).abs() <= 2);
        assert_eq!(playback.queue.back(), Some(&0.25));
    }

    #[test]
    fn failed_preferred_stream_cannot_be_promoted_over_working_fallback() {
        let fallback = SpeakerState::default();
        assert!(fallback.promote(None));
        let failed = SpeakerState::default();
        assert!(!failed.deactivate());
        assert!(!failed.promote(Some(&fallback)));
        assert!(fallback.is_active());

        let replacement = SpeakerState::default();
        assert!(!replacement.promote(Some(&fallback)));
        assert!(fallback.is_active());
        assert!(replacement.mark_rendering());
        assert!(replacement.promote(Some(&fallback)));
        assert!(!fallback.is_active());
        assert!(!fallback.deactivate());
        assert!(replacement.is_active());
    }

    #[tokio::test]
    async fn delayed_audio_is_discarded_instead_of_replayed_seconds_later() {
        let (tx, rx) = mpsc::channel(8);
        let mk = |v: f32| MicChunk {
            vad: vec![v; 512],
            stt: None,
            raw_db: -40.0,
            gain_db: 20.0,
            raw_floor_db: -60.0,
            learned: false,
        };
        tx.send(CapturedChunk {
            chunk: mk(0.1),
            captured_at: std::time::Instant::now() - std::time::Duration::from_secs(2),
        })
        .await
        .unwrap();
        tx.send(CapturedChunk {
            chunk: mk(0.2),
            captured_at: std::time::Instant::now(),
        })
        .await
        .unwrap();
        drop(tx);
        let mut mic = MicStream {
            rx,
            stale_chunks: 0,
        };
        assert_eq!(mic.recv().await.unwrap().vad, vec![0.2; 512]);
        assert_eq!(mic.stale_chunks, 1);
        assert!(mic.recv().await.is_none());
    }

    #[test]
    fn resampler_ratios() {
        let mut r = Resampler::new(48_000, 16_000);
        let input = vec![0.5f32; 4800];
        let mut out = Vec::new();
        r.process(&input, &mut out);
        assert!((out.len() as i64 - 1600).abs() <= 2, "{}", out.len());
        let mut up = Resampler::new(24_000, 48_000);
        let mut out2 = Vec::new();
        up.process(&vec![0.1f32; 2400], &mut out2);
        assert!((out2.len() as i64 - 4800).abs() <= 2, "{}", out2.len());
    }

    /// Live check (outside the sandbox): open every microphone with its
    /// default format and with each supported one, report what Windows says.
    #[test]
    #[ignore]
    fn live_open_mic() {
        let host = cpal::default_host();
        let def = host.default_input_device().map(|d| dev_name(&d));
        println!("default input: {def:?}");
        println!("probe: {:?}", probe_input(""));
        for dev in host.input_devices().unwrap() {
            let name = dev_name(&dev);
            match dev.default_input_config() {
                Ok(cfg) => {
                    let r = match cfg.sample_format() {
                        SampleFormat::I16 => dev.build_input_stream::<i16, _, _>(
                            cfg.config(),
                            |_d: &[i16], _| {},
                            |e| println!("  stream error: {e}"),
                            None,
                        ),
                        _ => dev.build_input_stream::<f32, _, _>(
                            cfg.config(),
                            |_d: &[f32], _| {},
                            |e| println!("  stream error: {e}"),
                            None,
                        ),
                    };
                    println!(
                        "{name}: default {cfg:?} -> {}",
                        r.as_ref()
                            .map(|_| "OK".to_string())
                            .unwrap_or_else(|e| e.to_string())
                    );
                }
                Err(e) => println!("{name}: default config error {e}"),
            }
            if let Ok(all) = dev.supported_input_configs() {
                for c in all {
                    println!("  supports {c:?}");
                }
            }
        }
    }

    #[test]
    fn perceptual_levels() {
        assert_eq!(perceptual(0.0), 0.0);
        assert!(perceptual(0.3) > 0.7);
        assert!(perceptual(0.003) < 0.2);
    }
}
