//! Utterance detection: Silero VAD (sherpa-onnx, neural) over 16 kHz audio.
//!
//! Silero decides what is speech — noise, music and clicks are not. A pause
//! shorter than `END_SILENCE_S` stays inside one utterance, so «Открой,
//! пожалуйста, … Яндекс» is one request, not two. While JARVIS is talking
//! through speakers, speech only counts if it is clearly louder than the
//! room (`echo_guard`), and segments that never passed that check are
//! dropped — JARVIS must not answer its own voice.

use std::collections::VecDeque;
use std::path::Path;

use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector};

use super::conditioner;
use super::models::native_path;
use crate::error::{AppError, AppResult};

const END_SILENCE_S: f32 = 0.75;
/// A short command («дальше», «пауза», «стоп») is done after this much
/// silence: the single Silero detector closes its segment early, and `Vad`
/// counts trailing silence up to `END_SILENCE_S` so the caller can act at once
/// on exact commands while longer phrases stay pause-tolerant.
const QUICK_SILENCE_S: f32 = 0.28;
const QUICK_SILENCE_SAMPLES: usize = (QUICK_SILENCE_S * 16_000.0) as usize;
const END_SILENCE_SAMPLES: usize = (END_SILENCE_S * 16_000.0) as usize;
/// Only phrases this short are checked early.
const QUICK_MAX: usize = 16_000 * 2;
// Short «Стоп», «Джар» and the first word before a pause must survive.
const MIN_SPEECH_S: f32 = 0.12;
const MAX_SPEECH_S: f32 = 20.0;
const MAX_SPEECH_SAMPLES: usize = (MAX_SPEECH_S * 16_000.0) as usize;
/// Extra loudness over the room needed while JARVIS speaks.
const ECHO_MARGIN_DB: f32 = 12.0;
/// Audio kept around each detected phrase: Silero's segment can start a
/// little late and clip a short word's onset — a lone «Джарвис» came out
/// unrecognised in the app while the same file read fine whole.
const PAD_BEFORE: usize = 16_000 * 35 / 100;
const PAD_AFTER: usize = 16_000 * 15 / 100;
/// Recent audio kept for the padding (longest phrase plus margin).
const HISTORY: usize = 16_000 * 25;

#[derive(Debug, PartialEq)]
pub enum VadEvent {
    /// Speech began (barge-in point).
    Started,
    /// Utterance finished: mono 16 kHz samples.
    Ended(Vec<f32>),
    /// Early local-only recognition while waiting for the wake name.
    Preview(Vec<f32>),
    /// The utterance so far, while awake: if its words stop changing, the
    /// user is done and the sound that keeps the detector open is just the
    /// room (music, a video, a fan).
    Progress(Vec<f32>),
    /// A short phrase followed by a short pause: maybe a whole command.
    Quick(Vec<f32>),
    /// A short pause after a phrase of any length: the audio `Ended` will
    /// bring unless the voice goes on (`Resumed`), so it can be recognised
    /// while the longer silence is still being waited out.
    Pause(Vec<f32>),
    Resumed,
}

/// Progress decodes start this long into an utterance and repeat this often.
const PROGRESS_FROM: usize = 16_000 * 3 / 2;
const PROGRESS_EVERY: usize = 16_000 * 7 / 10;

pub fn chunk_db(chunk: &[f32]) -> f32 {
    if chunk.is_empty() {
        return -120.0;
    }
    let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
    20.0 * rms.max(1e-6).log10()
}

/// Room noise floor: fast down, slow up, learned from non-speech chunks.
/// Clamped to `FLOOR_MIN_DB..=FLOOR_MAX_DB` so quiet mics are never held back
/// by an artificially high default, while digital zero (-120 dB) stays sane.
const FLOOR_MIN_DB: f32 = -90.0;
const FLOOR_MAX_DB: f32 = -20.0;
/// Where the user's louder speech chunks sit before anything is learned:
/// the AGC target, so a normal microphone gets the old -45 dB guard.
const SPEECH_REF_DB: f32 = super::conditioner::TARGET_RMS_DB;
/// Over JARVIS's voice, a chunk must be at most this far below the user's
/// usual speech level (relative replacement of the old absolute -45 dBFS).
const ECHO_BELOW_SPEECH_DB: f32 = 25.0;

#[derive(Debug, Clone, Copy)]
pub struct Floor {
    pub db: f32,
    seeded: bool,
    /// The user's speech level: tracks the louder chunks of accepted
    /// speech heard while JARVIS was silent (fast up, slow down).
    pub speech_db: f32,
}

impl Default for Floor {
    fn default() -> Self {
        Floor {
            db: -70.0,
            seeded: false,
            speech_db: SPEECH_REF_DB,
        }
    }
}

impl Floor {
    pub fn learn(&mut self, db: f32) {
        if !db.is_finite() {
            return;
        }
        let clamped = db.clamp(FLOOR_MIN_DB, FLOOR_MAX_DB);
        if !self.seeded {
            self.db = clamped;
            self.seeded = true;
            return;
        }
        let a = if clamped < self.db { 0.3 } else { 0.03 };
        self.db = (self.db + (clamped - self.db) * a).clamp(FLOOR_MIN_DB, FLOOR_MAX_DB);
    }

    /// Learn from a chunk of the user's own accepted speech.
    pub fn learn_speech(&mut self, db: f32) {
        if !db.is_finite() || db < self.db + ECHO_MARGIN_DB {
            return;
        }
        let a = if db > self.speech_db { 0.10 } else { 0.01 };
        self.speech_db = (self.speech_db + (db - self.speech_db) * a).clamp(-75.0, -5.0);
    }

    /// Whether a chunk is loud enough to be the user speaking over JARVIS's
    /// voice: clearly over the room and not far below the user's own speech
    /// level, both relative, so quiet microphones still work.
    pub fn passes_echo_guard(&self, db: f32) -> bool {
        db >= self.db + ECHO_MARGIN_DB && db >= self.speech_db - ECHO_BELOW_SPEECH_DB
    }
}

/// Lifts what the detector hears to one level, so a whisper right after normal
/// speech is noticed from its first word: the microphone's own gain needs time
/// to follow, and Silero passed over whole phrases meanwhile (measured with
/// `live_whisper_is_understood`). Only the detector hears this copy; loudness
/// checks and recognition use the untouched sound.
pub(super) struct Lift {
    /// Level of the last loud stretch, falling slowly.
    env_db: f32,
    gain: f32,
    pub on: bool,
}

const LIFT_TO_DB: f32 = -26.0;
const LIFT_MAX_DB: f32 = 24.0;
/// Per 32 ms chunk: half a second from normal speech to a whisper.
const LIFT_FALL_DB: f32 = 1.5;

impl Lift {
    pub fn new() -> Self {
        Lift {
            env_db: -120.0,
            gain: 1.0,
            on: true,
        }
    }

    pub fn apply(&mut self, chunk: &[f32]) -> Vec<f32> {
        self.env_db = chunk_db(chunk).max(self.env_db - LIFT_FALL_DB);
        let want = if self.on {
            conditioner::db_to_lin((LIFT_TO_DB - self.env_db).clamp(0.0, LIFT_MAX_DB))
        } else {
            1.0
        };
        let (from, n) = (self.gain, chunk.len().max(1) as f32);
        self.gain = want;
        chunk
            .iter()
            .enumerate()
            .map(|(i, x)| conditioner::soft_limit(x * (from + (want - from) * (i + 1) as f32 / n)))
            .collect()
    }
}

#[derive(Clone, Copy)]
struct VadFlags {
    quick_preview: bool,
    pause_preview: bool,
    echo_guard: bool,
    wake_preview: bool,
    endpoint_preview: bool,
}

struct VadState {
    quick_sent: bool,
    pause_sent: bool,
    /// Consecutive non-speech samples accumulated after an utterance was
    /// accepted; drives `VadEvent::Quick` (`QUICK_SILENCE_S`) and
    /// `VadEvent::Ended` (`END_SILENCE_S`) from a single Silero session.
    silence_samples: usize,
    /// Start sample of the first Silero segment in the active utterance.
    seg_start: Option<usize>,
    /// End sample (`start + len`) of the latest Silero segment in the active utterance.
    seg_end: usize,
    floor: Floor,
    /// Utterance is currently active (Silero hears speech or trailing silence
    /// has not yet reached `END_SILENCE_S`).
    in_speech: bool,
    /// The current segment was accepted as the user's (Started emitted).
    accepted: bool,
    utterance_start: usize,
    last_preview: usize,
    /// Recent VAD-stream (denoised) samples; `history[0]` is `history_base`.
    history: VecDeque<f32>,
    /// Parallel STT-stream (gently denoised mix in `auto`) samples, aligned
    /// sample-for-sample with `history`.
    stt_history: VecDeque<f32>,
    history_base: usize,
}

impl VadState {
    fn new() -> Self {
        Self {
            quick_sent: false,
            pause_sent: false,
            silence_samples: 0,
            seg_start: None,
            seg_end: 0,
            floor: Floor::default(),
            in_speech: false,
            accepted: false,
            utterance_start: 0,
            last_preview: 0,
            history: VecDeque::with_capacity(HISTORY),
            stt_history: VecDeque::with_capacity(HISTORY),
            history_base: 0,
        }
    }

    fn is_active(&self) -> bool {
        self.in_speech && self.accepted
    }

    /// How long the voice has been going without a pause, in ms.
    fn voiced_ms(&self) -> u64 {
        if !self.in_speech || !self.accepted || self.silence_samples > 0 {
            return 0;
        }
        let seen = self.history_base + self.history.len();
        (seen.saturating_sub(self.utterance_start) / 16) as u64
    }

    fn reset(&mut self) {
        self.history.clear();
        self.stt_history.clear();
        self.history_base = 0;
        self.in_speech = false;
        self.accepted = false;
        self.quick_sent = false;
        self.pause_sent = false;
        self.silence_samples = 0;
        self.seg_start = None;
        self.seg_end = 0;
        self.utterance_start = 0;
        self.last_preview = 0;
    }

    fn close_utterance(&mut self, seen: usize, last_segment_start: &mut usize) -> VadEvent {
        let start = self.seg_start.unwrap_or(self.utterance_start);
        *last_segment_start = start.saturating_sub(PAD_BEFORE).max(self.history_base);
        let audio = self.phrase(seen);
        self.accepted = false;
        self.quick_sent = false;
        self.pause_sent = false;
        self.silence_samples = 0;
        self.seg_start = None;
        self.seg_end = 0;
        VadEvent::Ended(audio)
    }

    fn step(
        &mut self,
        detected: bool,
        closed_segments: &[(usize, usize)],
        vad_chunk: &[f32],
        stt_chunk: &[f32],
        flags: VadFlags,
        last_segment_start: &mut usize,
    ) -> Vec<VadEvent> {
        let stt_src = if stt_chunk.len() == vad_chunk.len() {
            stt_chunk
        } else {
            vad_chunk
        };
        let db = chunk_db(vad_chunk);
        self.history.extend(vad_chunk.iter().copied());
        self.stt_history.extend(stt_src.iter().copied());
        while self.history.len() > HISTORY {
            self.history.pop_front();
            self.stt_history.pop_front();
            self.history_base += 1;
        }
        let mut events = Vec::new();
        let seen = self.history_base + self.history.len();

        if self.accepted {
            let mut seg_closed = false;
            for &(start, len) in closed_segments {
                seg_closed = true;
                self.seg_start.get_or_insert(start);
                self.seg_end = start.saturating_add(len);
            }
            if detected {
                self.silence_samples = 0;
            } else if seg_closed {
                // `det` is configured with `min_silence_duration = QUICK_SILENCE_S`,
                // so when it closes a segment that much trailing silence has already
                // elapsed.
                self.silence_samples = self.silence_samples.max(QUICK_SILENCE_SAMPLES);
            } else {
                self.silence_samples = self.silence_samples.saturating_add(vad_chunk.len());
            }

            let speech_len = self
                .seg_end
                .saturating_sub(self.seg_start.unwrap_or(self.utterance_start));
            let hit_max_speech = seg_closed
                && (speech_len >= MAX_SPEECH_SAMPLES
                    || seen.saturating_sub(self.utterance_start) >= MAX_SPEECH_SAMPLES);

            if hit_max_speech || (!detected && self.silence_samples >= END_SILENCE_SAMPLES) {
                events.push(self.close_utterance(seen, last_segment_start));
            } else if !detected
                && self.silence_samples >= QUICK_SILENCE_SAMPLES
                && flags.quick_preview
                && !self.quick_sent
                && !flags.echo_guard
                && speech_len <= QUICK_MAX
                && seen.saturating_sub(self.utterance_start) <= QUICK_MAX + QUICK_SILENCE_SAMPLES
            {
                self.quick_sent = true;
                events.push(VadEvent::Quick(self.utterance_so_far(&self.stt_history)));
            }
            if self.accepted
                && !detected
                && self.silence_samples >= QUICK_SILENCE_SAMPLES
                && flags.pause_preview
                && !flags.echo_guard
                && !self.pause_sent
            {
                self.pause_sent = true;
                events.push(VadEvent::Pause(self.phrase(seen)));
            }
            if detected && std::mem::take(&mut self.pause_sent) {
                events.push(VadEvent::Resumed);
            }
        }

        if detected {
            if !self.accepted && (!flags.echo_guard || self.floor.passes_echo_guard(db)) {
                self.accepted = true;
                self.quick_sent = false;
                self.silence_samples = 0;
                self.seg_start = None;
                self.seg_end = 0;
                self.utterance_start = seen.saturating_sub((MIN_SPEECH_S * 16_000.) as usize);
                self.last_preview = self.utterance_start;
                events.push(VadEvent::Started);
            }
            // Decode only a short prefix while waiting for the name. This
            // opens the listening UI before the user finishes the command;
            // actions still wait for the normal, pause-tolerant final VAD.
            let length = seen.saturating_sub(self.utterance_start);
            if self.accepted
                && flags.wake_preview
                && !flags.echo_guard
                && (8_000..=40_000).contains(&length)
                && seen.saturating_sub(self.last_preview) >= 5_120
            {
                let from = self
                    .utterance_start
                    .saturating_sub(PAD_BEFORE)
                    .max(self.history_base);
                events.push(VadEvent::Preview(
                    self.history
                        .range(from - self.history_base..)
                        .copied()
                        .collect(),
                ));
                self.last_preview = seen;
            }
            if self.accepted
                && flags.endpoint_preview
                && !flags.echo_guard
                && length >= PROGRESS_FROM
                && seen.saturating_sub(self.last_preview) >= PROGRESS_EVERY
            {
                events.push(VadEvent::Progress(self.utterance_so_far(&self.stt_history)));
                self.last_preview = seen;
            }
            if self.accepted && !flags.echo_guard {
                self.floor.learn_speech(db);
            }
        } else if !self.accepted {
            self.floor.learn(db);
        }

        self.in_speech = detected || self.accepted;
        events
    }

    /// The phrase with some audio before and after it, from `buf`.
    fn padded_range(&self, buf: &VecDeque<f32>, start: usize, end: usize) -> Vec<f32> {
        let seen = self.history_base + buf.len();
        let from = start.saturating_sub(PAD_BEFORE).max(self.history_base);
        let to = end.saturating_add(PAD_AFTER).min(seen);
        if from >= to {
            return Vec::new();
        }
        buf.range(from - self.history_base..to - self.history_base)
            .copied()
            .collect()
    }

    /// What `Ended` hands over if the phrase is over at `seen`.
    fn phrase(&self, seen: usize) -> Vec<f32> {
        let start = self.seg_start.unwrap_or(self.utterance_start);
        let end = if self.seg_end > start {
            self.seg_end
        } else {
            seen.saturating_sub(self.silence_samples).max(start)
        };
        self.padded_range(&self.stt_history, start, end)
    }

    fn utterance_so_far(&self, buf: &VecDeque<f32>) -> Vec<f32> {
        let from = self
            .utterance_start
            .saturating_sub(PAD_BEFORE)
            .max(self.history_base);
        buf.range(from - self.history_base..).copied().collect()
    }
}

pub struct Vad {
    det: VoiceActivityDetector,
    /// Send `Quick` for short phrases.
    pub quick_preview: bool,
    /// Send `Pause` and `Resumed`.
    pub pause_preview: bool,
    /// JARVIS is speaking: apply the echo guard.
    pub echo_guard: bool,
    pub wake_preview: bool,
    /// Awake: send `Progress` while an utterance runs.
    pub endpoint_preview: bool,
    /// Absolute sample index where the last `Ended` audio begins (padding
    /// included) — subtitles of transcribed files.
    pub last_segment_start: usize,
    state: VadState,
    lift: Lift,
    #[cfg(test)]
    no_lift: bool,
}

pub(super) fn silero_detector(model: &Path, silence: f32) -> AppResult<VoiceActivityDetector> {
    let silero = SileroVadModelConfig {
        model: Some(native_path(model)?),
        threshold: 0.5,
        min_silence_duration: silence,
        min_speech_duration: MIN_SPEECH_S,
        window_size: 512,
        max_speech_duration: MAX_SPEECH_S,
    };
    let cfg = VadModelConfig {
        silero_vad: silero,
        ten_vad: Default::default(),
        sample_rate: 16_000,
        num_threads: 1,
        provider: Some("cpu".into()),
        debug: false,
    };
    VoiceActivityDetector::create(&cfg, MAX_SPEECH_S + 10.0)
        .ok_or_else(|| AppError::platform("Не удалось загрузить детектор речи"))
}

impl Vad {
    pub fn new(model: &Path) -> AppResult<Vad> {
        Ok(Vad {
            det: silero_detector(model, QUICK_SILENCE_S)?,
            quick_preview: false,
            pause_preview: false,
            echo_guard: false,
            wake_preview: false,
            endpoint_preview: false,
            last_segment_start: 0,
            state: VadState::new(),
            lift: Lift::new(),
            #[cfg(test)]
            no_lift: false,
        })
    }

    #[cfg(test)]
    pub fn without_lift(&mut self) {
        self.no_lift = true;
    }

    pub fn floor_db(&self) -> f32 {
        self.state.floor.db
    }

    /// The user's learned speech level on the detection stream.
    pub fn speech_db(&self) -> f32 {
        self.state.floor.speech_db
    }

    pub fn is_active(&self) -> bool {
        self.state.is_active()
    }

    /// See `VadState::voiced_ms`. The detector itself lets go of a sound
    /// `QUICK_SILENCE_S` after it ended, so a cough counts for about 0.4 s.
    pub fn voiced_ms(&self) -> u64 {
        self.state.voiced_ms()
    }

    pub fn push(&mut self, chunk: &[f32]) -> Vec<VadEvent> {
        self.push_pair(chunk, chunk)
    }

    /// Feed aligned VAD (denoised) and STT (gently denoised) 16 kHz chunks.
    /// Detection decisions and `Preview` use `vad_chunk`; `Ended`, `Progress`
    /// and `Quick` return audio sliced from the parallel `stt_chunk` history.
    pub fn push_pair(&mut self, vad_chunk: &[f32], stt_chunk: &[f32]) -> Vec<VadEvent> {
        // Over JARVIS's own voice only what is loud by itself counts.
        self.lift.on = !self.echo_guard;
        #[cfg(test)]
        {
            self.lift.on &= !self.no_lift;
        }
        let heard = self.lift.apply(vad_chunk);
        self.det.accept_waveform(&heard);
        let mut closed_segments = Vec::new();
        while let Some(seg) = self.det.front() {
            closed_segments.push((seg.start().max(0) as usize, seg.samples().len()));
            self.det.pop();
        }
        let detected = self.det.detected();
        let flags = VadFlags {
            quick_preview: self.quick_preview,
            pause_preview: self.pause_preview,
            echo_guard: self.echo_guard,
            wake_preview: self.wake_preview,
            endpoint_preview: self.endpoint_preview,
        };
        self.state.step(
            detected,
            &closed_segments,
            vad_chunk,
            stt_chunk,
            flags,
            &mut self.last_segment_start,
        )
    }

    /// Forget a half-heard utterance.
    pub fn reset(&mut self) {
        self.det.reset();
        self.state.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whisper_after_speech_reaches_the_detector_at_a_working_level() {
        let tone = |db: f32| -> Vec<f32> {
            let a = conditioner::db_to_lin(db) * std::f32::consts::SQRT_2;
            (0..512).map(|i| a * (i as f32 * 0.3).sin()).collect()
        };
        let mut l = Lift::new();
        for _ in 0..30 {
            assert!((chunk_db(&l.apply(&tone(-20.0))) + 20.0).abs() < 4.0);
        }
        // A breath of a pause, then 25 dB quieter.
        for _ in 0..20 {
            l.apply(&tone(-70.0));
        }
        let first = chunk_db(&l.apply(&tone(-45.0)));
        assert!(first > -30.0, "{first}");
        // Shouting into the lifted ear is not blown up.
        l.apply(&tone(-10.0));
        assert!(chunk_db(&l.apply(&tone(-10.0))) < -8.0);
        l.on = false;
        l.apply(&tone(-45.0));
        assert!((chunk_db(&l.apply(&tone(-45.0))) + 45.0).abs() < 0.5);
    }

    #[test]
    fn floor_tracks_room_and_guards_echo() {
        let mut f = Floor::default();
        for _ in 0..40 {
            f.learn(-60.0);
        }
        assert!((f.db + 60.0).abs() < 1.0);
        assert!(!f.passes_echo_guard(-52.0));
        assert!(f.passes_echo_guard(-30.0));
        // A normal microphone in a silent room keeps the old -45 dB guard.
        let mut silent = Floor::default();
        for _ in 0..100 {
            silent.learn(-110.0);
        }
        assert!(silent.db >= FLOOR_MIN_DB);
        assert!(!silent.passes_echo_guard(-50.0));
        assert!(silent.passes_echo_guard(-44.0));
    }

    #[test]
    fn echo_guard_follows_a_quiet_users_own_level() {
        // A quiet microphone (manual gain, or AGC not converged yet): room at
        // -78 dB, the user's words around -48 dB.
        let mut f = Floor::default();
        for _ in 0..40 {
            f.learn(-78.0);
        }
        assert!(
            !f.passes_echo_guard(-55.0),
            "before any speech the guard is the normal one"
        );
        for i in 0..200 {
            // Syllables: louder vowels, weaker consonants.
            f.learn_speech(if i % 3 == 0 { -46.0 } else { -56.0 });
        }
        assert!(
            (f.speech_db + 47.0).abs() < 4.0,
            "speech level {}",
            f.speech_db
        );
        assert!(f.passes_echo_guard(-55.0), "the quiet user can interrupt");
        assert!(!f.passes_echo_guard(-74.0), "faint pickup still does not");
        // Room noise never counts as the user's speech.
        let before = f.speech_db;
        f.learn_speech(-70.0);
        assert_eq!(f.speech_db, before);
    }

    #[test]
    fn db_of_known_levels() {
        assert!((chunk_db(&vec![0.1; 1600]) + 20.0).abs() < 0.01);
        assert_eq!(chunk_db(&[]), -120.0);
    }

    fn test_flags(quick_preview: bool, echo_guard: bool) -> VadFlags {
        VadFlags {
            pause_preview: false,
            quick_preview,
            echo_guard,
            wake_preview: false,
            endpoint_preview: false,
        }
    }

    #[test]
    fn a_pause_hands_over_what_the_end_will_unless_the_voice_goes_on() {
        let (mut st, mut last) = (VadState::new(), 0);
        let flags = VadFlags {
            pause_preview: true,
            ..test_flags(false, false)
        };
        let (speech, quiet) = (vec![0.15f32; 512], vec![0.0f32; 512]);
        let mut run = |on: bool, n: usize| -> Vec<VadEvent> {
            let pcm = if on { &speech } else { &quiet };
            (0..n)
                .flat_map(|_| st.step(on, &[], pcm, pcm, flags, &mut last))
                .collect()
        };
        run(true, 100);
        assert!(matches!(run(false, 12).as_slice(), [VadEvent::Pause(_)]));
        assert_eq!(run(true, 40), vec![VadEvent::Resumed]);
        let paused = run(false, 12);
        let ended = run(false, 14);
        let ([VadEvent::Pause(early)], [VadEvent::Ended(whole)]) = (&paused[..], &ended[..]) else {
            panic!("{} {}", paused.len(), ended.len());
        };
        // The same words: only trailing silence may differ.
        assert!(whole.len().abs_diff(early.len()) <= PAD_AFTER);
        assert_eq!(early[..], whole[..early.len()]);
    }

    #[test]
    fn silence_counter_emits_quick_once_then_ended() {
        let mut st = VadState::new();
        let mut last_start = 0;
        let flags = test_flags(true, false);
        let speech = vec![0.15f32; 512];
        let quiet = vec![0.0f32; 512];

        // 20 chunks (~0.64 s) of speech -> Started on first chunk.
        let mut started = 0;
        for _ in 0..20 {
            for ev in st.step(true, &[], &speech, &speech, flags, &mut last_start) {
                if matches!(ev, VadEvent::Started) {
                    started += 1;
                }
            }
        }
        assert_eq!(started, 1);
        assert!(st.is_active());
        // Long enough to stop a reply; the first quiet chunk ends the count.
        assert!((600..=900).contains(&st.voiced_ms()), "{}", st.voiced_ms());

        // 8 silent chunks (4096 samples < QUICK_SILENCE_SAMPLES = 4480): no Quick yet.
        for _ in 0..8 {
            let evs = st.step(false, &[], &quiet, &quiet, flags, &mut last_start);
            assert!(evs.is_empty(), "unexpected early event: {evs:?}");
            assert_eq!(st.voiced_ms(), 0);
            assert!(st.is_active(), "must stay active during trailing silence");
        }

        // 9th silent chunk (4608 samples >= 4480): Quick fires once.
        let evs = st.step(false, &[], &quiet, &quiet, flags, &mut last_start);
        assert_eq!(evs.len(), 1);
        assert!(matches!(evs[0], VadEvent::Quick(_)));
        assert!(st.is_active());

        // Chunks 10..23 (up to 11776 < 12000): no second Quick, no Ended yet.
        for _ in 9..23 {
            let evs = st.step(false, &[], &quiet, &quiet, flags, &mut last_start);
            assert!(evs.is_empty(), "unexpected mid-silence event: {evs:?}");
            assert!(st.is_active());
        }

        // 24th silent chunk (12288 >= 12000 = END_SILENCE_SAMPLES): Ended fires.
        let evs = st.step(false, &[], &quiet, &quiet, flags, &mut last_start);
        assert_eq!(evs.len(), 1);
        assert!(matches!(evs[0], VadEvent::Ended(_)));
        assert!(!st.is_active());
        assert_eq!(st.silence_samples, 0);
    }

    #[test]
    fn silero_closed_segment_triggers_quick_then_ended_after_remaining_silence() {
        let mut st = VadState::new();
        let mut last_start = 0;
        let flags = test_flags(true, false);
        let speech = vec![0.15f32; 512];
        let quiet = vec![0.0f32; 512];

        // 10 chunks silence, 20 chunks speech (start=5120, len=10240).
        for _ in 0..10 {
            assert!(st
                .step(false, &[], &quiet, &quiet, flags, &mut last_start)
                .is_empty());
        }
        for _ in 0..20 {
            st.step(true, &[], &speech, &speech, flags, &mut last_start);
        }

        // Silero (configured with QUICK_SILENCE_S) closes the segment after 0.28 s.
        let evs = st.step(
            false,
            &[(5120, 10240)],
            &quiet,
            &quiet,
            flags,
            &mut last_start,
        );
        assert_eq!(evs.len(), 1);
        assert!(matches!(evs[0], VadEvent::Quick(_)));
        assert_eq!(st.silence_samples, QUICK_SILENCE_SAMPLES);
        assert!(st.is_active());

        // 14 more silent chunks: 4480 + 14*512 = 11648 < 12000.
        for _ in 0..14 {
            assert!(st
                .step(false, &[], &quiet, &quiet, flags, &mut last_start)
                .is_empty());
            assert!(st.is_active());
        }

        // 15th silent chunk: 4480 + 15*512 = 12160 >= 12000 -> Ended with padded start.
        let evs = st.step(false, &[], &quiet, &quiet, flags, &mut last_start);
        assert_eq!(evs.len(), 1);
        assert!(matches!(evs[0], VadEvent::Ended(_)));
        assert_eq!(last_start, 5120usize.saturating_sub(PAD_BEFORE));
        assert!(!st.is_active());
    }

    #[test]
    fn silence_counter_resets_on_resumed_speech_and_merges_utterance() {
        let mut st = VadState::new();
        let mut last_start = 0;
        let flags = test_flags(true, false);
        let speech = vec![0.15f32; 512];
        let quiet = vec![0.0f32; 512];

        // First word.
        for _ in 0..15 {
            st.step(true, &[], &speech, &speech, flags, &mut last_start);
        }
        // Silero closes after 0.28 s pause -> Quick emitted, silence starts at 0.28 s.
        let evs = st.step(false, &[(0, 7680)], &quiet, &quiet, flags, &mut last_start);
        assert!(matches!(evs.as_slice(), [VadEvent::Quick(_)]));
        // 5 more silent chunks (~0.44 s total pause < 0.75 s).
        for _ in 0..5 {
            assert!(st
                .step(false, &[], &quiet, &quiet, flags, &mut last_start)
                .is_empty());
        }
        assert!(st.silence_samples > QUICK_SILENCE_SAMPLES);

        // Speech resumes: counter resets, no second Started emitted.
        let evs = st.step(true, &[], &speech, &speech, flags, &mut last_start);
        assert!(
            evs.is_empty(),
            "resumed speech must not emit Started again: {evs:?}"
        );
        assert_eq!(st.silence_samples, 0);

        for _ in 0..10 {
            st.step(true, &[], &speech, &speech, flags, &mut last_start);
        }
        // Second word closes: Quick already sent for this utterance, must not fire again.
        let evs = st.step(
            false,
            &[(10752, 5632)],
            &quiet,
            &quiet,
            flags,
            &mut last_start,
        );
        assert!(
            evs.is_empty(),
            "Quick must only emit once per utterance: {evs:?}"
        );

        // 15 more silent chunks -> single Ended covering start=0..end=16384.
        let mut ended = None;
        for _ in 0..15 {
            for ev in st.step(false, &[], &quiet, &quiet, flags, &mut last_start) {
                if let VadEvent::Ended(pcm) = ev {
                    ended = Some(pcm);
                }
            }
        }
        let pcm = ended.expect("single merged Ended event");
        assert_eq!(last_start, 0);
        assert!(
            pcm.len() >= 16384,
            "merged utterance should span both segments, got {}",
            pcm.len()
        );
    }

    #[test]
    fn quick_suppressed_when_disabled_or_echo_guard_or_too_long() {
        let speech = vec![0.3f32; 512];
        let quiet = vec![0.0f32; 512];

        // 1. quick_preview = false -> no Quick, Ended still fires.
        let mut st = VadState::new();
        let mut last_start = 0;
        let flags = test_flags(false, false);
        for _ in 0..15 {
            st.step(true, &[], &speech, &speech, flags, &mut last_start);
        }
        let evs = st.step(false, &[(0, 7680)], &quiet, &quiet, flags, &mut last_start);
        assert!(evs.is_empty());

        // 2. echo_guard = true -> speech loud enough to accept, but Quick stays silent.
        let mut st = VadState::new();
        let flags = test_flags(true, true);
        for _ in 0..15 {
            st.step(true, &[], &speech, &speech, flags, &mut last_start);
        }
        assert!(st.accepted);
        let evs = st.step(false, &[(0, 7680)], &quiet, &quiet, flags, &mut last_start);
        assert!(
            evs.is_empty(),
            "Quick must not fire under echo_guard: {evs:?}"
        );

        // 3. Utterance longer than QUICK_MAX + QUICK_SILENCE_S -> no Quick.
        let mut st = VadState::new();
        let flags = test_flags(true, false);
        for _ in 0..80 {
            st.step(true, &[], &speech, &speech, flags, &mut last_start);
        }
        let evs = st.step(false, &[(0, 40960)], &quiet, &quiet, flags, &mut last_start);
        assert!(
            evs.is_empty(),
            "long utterance must not fire Quick: {evs:?}"
        );
    }

    #[test]
    fn reset_clears_silence_counter_and_state() {
        let mut st = VadState::new();
        let mut last_start = 0;
        let flags = test_flags(true, false);
        let speech = vec![0.15f32; 512];
        let quiet = vec![0.0f32; 512];

        for _ in 0..10 {
            st.step(true, &[], &speech, &speech, flags, &mut last_start);
        }
        st.step(false, &[(0, 5120)], &quiet, &quiet, flags, &mut last_start);
        assert!(st.silence_samples > 0);
        assert!(st.is_active());

        st.reset();
        assert_eq!(st.silence_samples, 0);
        assert!(!st.is_active());
        assert!(!st.accepted);
        assert!(!st.quick_sent);
        assert!(st.seg_start.is_none());
        assert!(st.history.is_empty());
        assert!(st.stt_history.is_empty());
    }
}
