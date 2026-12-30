//! Faster or slower speech at the same pitch (WSOLA), piece by piece as the
//! synthesiser hands sound over. For voices with no speed control of their own.

/// 24 kHz: 20 ms windows, half overlapped, matched within ±6 ms.
const WINDOW: usize = 480;
const HOP: usize = WINDOW / 2;
const SEEK: usize = 144;

pub struct Tempo {
    rate: f64,
    input: Vec<f32>,
    /// Where the next window ideally starts in `input`.
    at: f64,
    /// Second half of the last window, faded out, waiting for the next one.
    tail: Vec<f32>,
    /// What followed the last window in the input: the next one should look
    /// like it.
    next: Vec<f32>,
}

impl Tempo {
    pub fn new(rate: f32) -> Self {
        Tempo {
            rate: f64::from(rate.clamp(0.5, 2.0)),
            input: Vec::new(),
            at: 0.0,
            tail: Vec::new(),
            next: Vec::new(),
        }
    }

    pub fn push(&mut self, pcm: &[f32]) -> Vec<f32> {
        if (self.rate - 1.0).abs() < 0.01 {
            return pcm.to_vec();
        }
        self.input.extend_from_slice(pcm);
        let mut out = Vec::with_capacity((pcm.len() as f64 / self.rate) as usize + WINDOW);
        while self.at as usize + SEEK + WINDOW + HOP <= self.input.len() {
            self.step(&mut out);
        }
        // Keep what the next window may still look back at.
        let used = (self.at as usize).saturating_sub(SEEK);
        self.input.drain(..used);
        self.at -= used as f64;
        out
    }

    /// The rest, with nothing cut off.
    pub fn finish(mut self) -> Vec<f32> {
        if (self.rate - 1.0).abs() < 0.01 {
            return Vec::new();
        }
        let end = self.input.len();
        let mut out = Vec::new();
        self.input.resize(end + SEEK + WINDOW + HOP, 0.0);
        while (self.at as usize) < end {
            self.step(&mut out);
        }
        out.append(&mut self.tail);
        out
    }

    fn step(&mut self, out: &mut Vec<f32>) {
        let ideal = self.at as usize;
        let start = if self.next.is_empty() {
            ideal
        } else {
            let from = ideal.saturating_sub(SEEK);
            (from..=ideal + SEEK)
                .map(|s| (s, self.likeness(&self.input[s..s + HOP])))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(ideal, |(s, _)| s)
        };
        let window = &self.input[start..start + WINDOW];
        let ramp = |i: usize| 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / HOP as f32).cos();
        if self.tail.is_empty() {
            out.extend_from_slice(&window[..HOP]);
        } else {
            out.extend((0..HOP).map(|i| self.tail[i] + window[i] * ramp(i)));
        }
        self.tail = (0..HOP)
            .map(|i| window[HOP + i] * (1.0 - ramp(i)))
            .collect();
        self.next = self.input[start + HOP..start + WINDOW].to_vec();
        self.at += HOP as f64 * self.rate;
    }

    /// Normalised correlation with what came after the last window.
    fn likeness(&self, x: &[f32]) -> f32 {
        let (mut dot, mut power) = (0.0f32, 1e-6f32);
        for (a, b) in self.next.iter().zip(x).step_by(2) {
            dot += a * b;
            power += b * b;
        }
        dot / power.sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rate: f32, x: &[f32]) -> Vec<f32> {
        let mut t = Tempo::new(rate);
        let mut out = Vec::new();
        for piece in x.chunks(1_920) {
            out.extend(t.push(piece));
        }
        out.extend(t.finish());
        out
    }

    #[test]
    fn length_changes_and_pitch_does_not() {
        let tone: Vec<f32> = (0..48_000)
            .map(|i| (i as f32 * 180.0 * std::f32::consts::TAU / 24_000.0).sin() * 0.5)
            .collect();
        let crossings =
            |x: &[f32]| x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f32;
        for rate in [0.8f32, 1.1, 1.5] {
            let out = run(rate, &tone);
            let want = 48_000.0 / rate;
            assert!(
                (out.len() as f32 - want).abs() < 1_200.0,
                "{rate}: {}",
                out.len()
            );
            let hz = crossings(&out) * 24_000.0 / out.len() as f32;
            assert!((hz - 180.0).abs() < 6.0, "{rate}: {hz} Hz");
            assert!(out.iter().all(|s| s.abs() < 0.6));
        }
        assert_eq!(run(1.0, &tone), tone);
    }

    #[test]
    fn a_very_short_sound_survives() {
        let out = run(1.2, &[0.3; 200]);
        assert!(out.iter().any(|s| s.abs() > 0.2));
        assert!(run(1.2, &[]).is_empty());
    }
}
