//! The probe's test signals and their analysis. Pure, so the tests prove the detectors on
//! synthetic loops (known delays, dropped samples, silences) before they judge a real device.

/// The click: a 1 ms Hann pulse, broadband enough to time to the sample, short enough not to
/// overlap the next.
pub const CLICK_LEN: usize = 48;

/// Glitch tone: 1 kHz at 48 kHz is exactly 48 samples a period, so `x[n] - x[n - 48]` cancels
/// the tone (and any steady distortion of it) and leaves only noise and discontinuities.
pub const TONE_PERIOD: usize = 48;

pub fn click() -> [f32; CLICK_LEN] {
    let mut c = [0.0f32; CLICK_LEN];
    for (i, v) in c.iter_mut().enumerate() {
        let w = 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / CLICK_LEN as f32).cos();
        *v = 0.5 * w;
    }
    c
}

/// Sample `n` of the glitch tone at `amp`.
pub fn tone(n: u64, amp: f32) -> f32 {
    let phase = (n % TONE_PERIOD as u64) as f32 / TONE_PERIOD as f32;
    amp * (std::f32::consts::TAU * phase).sin()
}

/// Finds clicks in a recording: matched filter with the click shape, then peaks above half the
/// strongest, at least `min_gap` apart. Returns each peak's start index (where the click begins)
/// and the recording's peak level. Polarity-blind (an amp model may invert).
pub fn find_clicks(rec: &[f32], min_gap: usize) -> (Vec<usize>, f32) {
    let c = click();
    let level = rec.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if rec.len() < CLICK_LEN || level < 1e-4 {
        return (Vec::new(), level);
    }
    let n = rec.len() - CLICK_LEN + 1;
    let mut corr = vec![0.0f32; n];
    for (i, out) in corr.iter_mut().enumerate() {
        let w = &rec[i..i + CLICK_LEN];
        *out = w.iter().zip(c.iter()).map(|(a, b)| a * b).sum::<f32>().abs();
    }
    let best = corr.iter().fold(0.0f32, |m, &v| m.max(v));
    let thr = best * 0.5;
    let mut peaks: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < n {
        if corr[i] >= thr {
            // Strongest point of this burst, within one gap.
            let end = (i + min_gap).min(n);
            let (k, _) = corr[i..end].iter().enumerate().fold((0, 0.0f32), |acc, (k, &v)| if v > acc.1 { (k, v) } else { acc });
            peaks.push(i + k);
            i += k + min_gap;
        } else {
            i += 1;
        }
    }
    (peaks, level)
}

/// One discontinuity the glitch detector saw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glitch {
    /// Capture frame where it started.
    pub frame: u64,
    /// Peak residual relative to the tone's amplitude (0.13 ≈ one sample slipped, 1.0+ = a gap).
    pub size: f32,
}

/// Streaming glitch detector for the looped tone: feed it every captured sample in order.
///
/// Waits for the tone to arrive and settle (the loop's own latency, then a second), then flags
/// every run where `|x[n] - x[n - 48]|` exceeds `threshold × amplitude` (default 6%: a single
/// slipped sample of a 1 kHz tone leaves 13%). Events closer than `merge` frames count as one.
pub struct GlitchDetector {
    hist: [f32; TONE_PERIOD],
    pos: usize,
    n: u64,
    /// Tone amplitude, measured once it's steady.
    amp: f32,
    peak_win: f32,
    settled_at: Option<u64>,
    threshold: f32,
    merge: u64,
    last_event: Option<u64>,
    pub events: Vec<Glitch>,
    /// Largest residual outside events, relative to the amplitude (the loop's own floor).
    pub floor: f32,
    /// Frames during which the tone was absent (below 25% of its level) after it had settled.
    pub silent_frames: u64,
}

impl GlitchDetector {
    pub fn new(rate: u32) -> Self {
        Self {
            hist: [0.0; TONE_PERIOD],
            pos: 0,
            n: 0,
            amp: 0.0,
            peak_win: 0.0,
            settled_at: None,
            threshold: 0.06,
            merge: rate as u64 / 10,
            last_event: None,
            events: Vec::new(),
            floor: 0.0,
            silent_frames: 0,
        }
    }

    /// Frames since the tone settled (what was really checked).
    pub fn checked_frames(&self) -> u64 {
        self.settled_at.map_or(0, |s| self.n.saturating_sub(s))
    }

    pub fn amplitude(&self) -> f32 {
        self.amp
    }

    pub fn push(&mut self, x: f32) {
        let prev = self.hist[self.pos];
        self.hist[self.pos] = x;
        self.pos = (self.pos + 1) % TONE_PERIOD;
        self.n += 1;
        self.peak_win = self.peak_win.max(x.abs());
        match self.settled_at {
            None => {
                // Settle: a full second (48 000 frames) of steady peaks above -40 dBFS.
                if self.n.is_multiple_of(4800) {
                    let p = self.peak_win;
                    self.peak_win = 0.0;
                    if p > 0.01 && (self.amp - p).abs() < 0.05 * p {
                        if self.n >= 9600 {
                            self.settled_at = Some(self.n);
                        }
                    } else {
                        self.amp = p;
                    }
                }
            }
            Some(_) => {
                if self.n.is_multiple_of(4800) {
                    self.peak_win = 0.0;
                }
                let r = (x - prev).abs() / self.amp.max(1e-6);
                if r > self.threshold {
                    let new = self.last_event.is_none_or(|l| self.n - l > self.merge);
                    if new {
                        self.events.push(Glitch { frame: self.n, size: r });
                    } else if let Some(g) = self.events.last_mut() {
                        g.size = g.size.max(r);
                    }
                    self.last_event = Some(self.n);
                } else if self.last_event.is_none_or(|l| self.n - l > self.merge) {
                    self.floor = self.floor.max(r);
                }
            }
        }
    }

    /// Feeds a block, and counts blocks where the tone was absent (a dropout that plays silence
    /// shows here as well as in the events).
    pub fn push_block(&mut self, mono: &[f32]) {
        for &x in mono {
            self.push(x);
        }
        if self.settled_at.is_some() {
            let pk = mono.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            if mono.len() >= TONE_PERIOD && pk < 0.25 * self.amp {
                self.silent_frames += mono.len() as u64;
            }
        }
    }
}

/// Median and range of a list of values (`None` if empty).
pub fn stats(v: &[f64]) -> Option<(f64, f64, f64)> {
    if v.is_empty() {
        return None;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let med = if s.len() % 2 == 1 { s[s.len() / 2] } else { 0.5 * (s[s.len() / 2 - 1] + s[s.len() / 2]) };
    Some((med, s[0], s[s.len() - 1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_are_found_at_their_exact_delay_through_noise_and_inversion() {
        let delay = 2345;
        let spacing = 12_000;
        let mut rec = vec![0.0f32; 60_000];
        let c = click();
        for k in 0..4 {
            let at = delay + k * spacing;
            for (i, v) in c.iter().enumerate() {
                rec[at + i] = -0.7 * v; // inverted and quieter, like an amp might
            }
        }
        let mut seed = 1u32;
        for v in rec.iter_mut() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *v += ((seed >> 9) as f32 / (1 << 23) as f32 - 0.5) * 0.01;
        }
        let (peaks, _) = find_clicks(&rec, spacing / 2);
        assert_eq!(peaks, vec![delay, delay + spacing, delay + 2 * spacing, delay + 3 * spacing]);
    }

    fn looped_tone(frames: u64, delay: u64) -> Vec<f32> {
        (0..frames).map(|n| if n < delay { 0.0 } else { tone(n - delay, 0.25) * 0.8 }).collect()
    }

    #[test]
    fn a_clean_loop_shows_no_glitch_and_a_low_floor() {
        let rec = looped_tone(10 * 48_000, 2_000);
        let mut d = GlitchDetector::new(48_000);
        d.push_block(&rec);
        assert!(d.checked_frames() > 7 * 48_000, "settled late: {}", d.checked_frames());
        assert!(d.events.is_empty(), "{:?}", d.events);
        assert!(d.floor < 0.001, "floor {}", d.floor);
        assert!((d.amplitude() - 0.2).abs() < 0.005);
    }

    #[test]
    fn one_dropped_sample_one_repeated_sample_and_a_gap_are_three_events() {
        let mut rec = looped_tone(10 * 48_000, 2_000);
        rec.remove(4 * 48_000); // a sample slipped
        let dup = rec[6 * 48_000];
        rec.insert(6 * 48_000, dup); // a sample repeated
        for v in &mut rec[8 * 48_000..8 * 48_000 + 96] {
            *v = 0.0; // 2 ms of silence
        }
        let mut d = GlitchDetector::new(48_000);
        for chunk in rec.chunks(192) {
            d.push_block(chunk);
        }
        let at: Vec<u64> = d.events.iter().map(|g| g.frame / 48_000).collect();
        assert_eq!(at, vec![4, 6, 8], "{:?}", d.events);
        assert!(d.events[2].size > 0.9, "a gap is a full-size event");
    }

    #[test]
    fn stats_give_median_and_range() {
        assert_eq!(stats(&[3.0, 1.0, 2.0]), Some((2.0, 1.0, 3.0)));
        assert_eq!(stats(&[4.0, 1.0, 2.0, 3.0]), Some((2.5, 1.0, 4.0)));
        assert_eq!(stats(&[]), None);
    }
}
