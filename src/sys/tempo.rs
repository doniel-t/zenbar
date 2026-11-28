//! Tempo (BPM) and beat phase, estimated from the loopback audio that
//! `audio` captures for the visualizer. No player tells Windows a track's
//! tempo, so it's worked out from the sound itself:
//!
//! 1. every 10 ms, how sharply the bass (kicks) and highs (snares, hats) got
//!    louder: an onset strength;
//! 2. over the last 8 s of that, the beat spacing that repeats best
//!    (autocorrelation, also checking 2 and 3 beats ahead, mildly preferring
//!    ~130 BPM to settle double/half-tempo ambiguity);
//! 3. where those beats fall, which steers a smooth beat clock the UI reads.
//!
//! Steady drums (pop, electronic, hip-hop) lock within a few seconds; music
//! without a clear pulse publishes nothing, and the UI keeps its own timing.

use std::sync::Mutex;
use std::time::Instant;

const HOP_SECS: f32 = 0.01;
const HISTORY_SECS: f32 = 8.0;
/// Seconds of history needed before a first estimate.
const MIN_SECS: f32 = 4.0;
const MIN_BPM: f32 = 70.0;
const MAX_BPM: f32 = 180.0;
/// How often the tempo is re-estimated.
const ANALYZE_SECS: f32 = 0.25;
/// Periodicity below this (as a share of the onset signal's power) isn't a beat.
const MIN_CONFIDENCE: f32 = 0.12;

/// A running beat clock: `position` counts beats (whole numbers land on beats).
#[derive(Clone, Copy, Debug)]
pub struct Beat {
    pub bpm: f32,
    pos: f64,
    at: Instant,
}

impl Beat {
    pub fn position(&self, now: Instant) -> f64 {
        self.pos + now.saturating_duration_since(self.at).as_secs_f64() * self.bpm as f64 / 60.0
    }
}

static BEAT: Mutex<Option<Beat>> = Mutex::new(None);

/// The current beat clock, if the playing audio has a steady tempo.
pub fn beat() -> Option<Beat> {
    *super::lock(&BEAT)
}

pub(crate) struct Tracker {
    hop: usize,
    fps: f32,
    // the hop being accumulated
    count: usize,
    lo_energy: f32,
    hi_energy: f32,
    // filter state: one-pole low-passes for the kick band and the mid split
    lo: f32,
    mid: f32,
    lo_a: f32,
    mid_a: f32,
    prev_lo: f32,
    prev_hi: f32,
    // onset strength per hop (ring)
    onset: Vec<f32>,
    head: usize,
    filled: usize,
    since_analysis: usize,
    // tempo state
    bpm: Option<f32>,
    candidate: Option<(f32, u32)>,
    weak: u32,
    clock: Option<(f64, Instant)>,
    pub(crate) published: Option<Beat>,
}

impl Tracker {
    pub(crate) fn new(rate: f32) -> Self {
        let hop = (rate * HOP_SECS).round().max(1.0) as usize;
        let fps = rate / hop as f32;
        let pole = |fc: f32| 1.0 - (-2.0 * std::f32::consts::PI * fc / rate).exp();
        Self {
            hop,
            fps,
            count: 0,
            lo_energy: 0.0,
            hi_energy: 0.0,
            lo: 0.0,
            mid: 0.0,
            lo_a: pole(150.0),
            mid_a: pole(2000.0),
            prev_lo: 0.0,
            prev_hi: 0.0,
            onset: vec![0.0; (HISTORY_SECS * fps).round() as usize],
            head: 0,
            filled: 0,
            since_analysis: 0,
            bpm: None,
            candidate: None,
            weak: 0,
            clock: None,
            published: None,
        }
    }

    /// Feed one mono sample.
    pub(crate) fn push(&mut self, x: f32) {
        self.lo += self.lo_a * (x - self.lo);
        self.mid += self.mid_a * (x - self.mid);
        let hi = x - self.mid;
        self.lo_energy += self.lo * self.lo;
        self.hi_energy += hi * hi;
        self.count += 1;
        if self.count < self.hop {
            return;
        }
        // log-compressed band energies; onset = how much they rose
        let lo = (1.0 + 1000.0 * self.lo_energy / self.hop as f32).ln();
        let hi = (1.0 + 1000.0 * self.hi_energy / self.hop as f32).ln();
        let strength = (lo - self.prev_lo).max(0.0) + 0.5 * (hi - self.prev_hi).max(0.0);
        (self.prev_lo, self.prev_hi) = (lo, hi);
        (self.count, self.lo_energy, self.hi_energy) = (0, 0.0, 0.0);
        let len = self.onset.len();
        self.onset[self.head] = strength;
        self.head = (self.head + 1) % len;
        self.filled = (self.filled + 1).min(len);
        self.since_analysis += 1;
    }

    /// No audio heard since the last reset.
    pub(crate) fn is_empty(&self) -> bool {
        self.filled == 0 && self.count == 0
    }

    /// Nothing is playing: forget the song.
    pub(crate) fn reset(&mut self) {
        let rate = self.hop as f32 * self.fps;
        *self = Self::new(rate);
    }

    /// Re-estimate when due. `now` is when the newest sample was captured.
    pub(crate) fn update(&mut self, now: Instant) {
        if (self.since_analysis as f32) < ANALYZE_SECS * self.fps {
            return;
        }
        self.since_analysis = 0;
        if (self.filled as f32) < MIN_SECS * self.fps {
            return;
        }
        // history, oldest first
        let len = self.onset.len();
        let start = (self.head + len - self.filled) % len;
        let raw: Vec<f32> = (0..self.filled).map(|i| self.onset[(start + i) % len]).collect();
        let estimate = self.estimate(&raw);
        let old = self.bpm;
        let mut snap = false;

        match (estimate, self.bpm) {
            (None, _) => {
                self.weak += 1;
                self.candidate = None;
                // ~2 s without a pulse: stop claiming one
                if self.weak >= 8 {
                    self.bpm = None;
                    self.clock = None;
                }
            }
            (Some(est), None) => {
                self.weak = 0;
                // lock on once two estimates in a row agree
                match self.candidate {
                    Some((c, _)) if (est / c - 1.0).abs() < 0.04 => {
                        self.bpm = Some(est);
                        self.candidate = None;
                        snap = true;
                    }
                    _ => self.candidate = Some((est, 1)),
                }
            }
            (Some(est), Some(cur)) => {
                self.weak = 0;
                let ratio = est / cur;
                if (ratio - 1.0).abs() < 0.04 {
                    self.bpm = Some(cur + (est - cur) * 0.15);
                    self.candidate = None;
                } else {
                    // a new tempo has to hold for ~1 s before it replaces the
                    // old; double or half the old one (likely the same song,
                    // first read an octave off) for ~2 s, so it can't flicker
                    let octave = (ratio - 2.0).abs() < 0.08 || (ratio - 0.5).abs() < 0.02;
                    let needed = if octave { 8 } else { 4 };
                    match self.candidate {
                        Some((c, n)) if (est / c - 1.0).abs() < 0.04 => {
                            if n + 1 >= needed {
                                self.bpm = Some(est);
                                self.candidate = None;
                                snap = true;
                            } else {
                                self.candidate = Some((c, n + 1));
                            }
                        }
                        _ => self.candidate = Some((est, 1)),
                    }
                }
            }
        }

        let Some(bpm) = self.bpm else {
            self.published = None;
            return;
        };
        // where the beats fall: now is `frac` of a beat past the latest one
        let period = 60.0 * self.fps / bpm;
        let frac = self.phase(&raw, period) as f64;
        let pos = match self.clock {
            Some((pos, at)) if !snap => {
                let pos = pos + now.saturating_duration_since(at).as_secs_f64() * old.unwrap_or(bpm) as f64 / 60.0;
                let err = (frac - pos.fract() + 1.5).fract() - 0.5;
                pos + err * 0.25
            }
            Some((pos, at)) => {
                (pos + now.saturating_duration_since(at).as_secs_f64() * bpm as f64 / 60.0).floor() + frac
            }
            None => frac,
        };
        self.clock = Some((pos, now));
        self.published = Some(Beat { bpm, pos, at: now });
    }

    /// The tempo the onsets repeat at, if any repeats clearly.
    fn estimate(&self, raw: &[f32]) -> Option<f32> {
        let n = raw.len();
        // soften each onset over its neighbours, so beats that fall between
        // hops still line up at fractional lags
        let soft: Vec<f32> = (0..n)
            .map(|i| {
                let at = |j: isize| raw.get(j as usize).copied().unwrap_or(0.0);
                let i = i as isize;
                0.5 * at(i) + 0.25 * (at(i - 1) + at(i + 1))
            })
            .collect();
        let mean = soft.iter().sum::<f32>() / n as f32;
        let o: Vec<f32> = soft.iter().map(|v| v - mean).collect();
        let lag_min = (60.0 * self.fps / MAX_BPM).floor() as usize;
        let lag_max = (60.0 * self.fps / MIN_BPM).ceil() as usize;
        let ac = |l: usize| -> f32 {
            if l >= n {
                return 0.0;
            }
            o[..n - l].iter().zip(&o[l..]).map(|(a, b)| a * b).sum::<f32>() / (n - l) as f32
        };
        let power = ac(0);
        if power < 1e-6 {
            return None;
        }
        let acs: Vec<f32> = (0..=3 * lag_max + 6).map(ac).collect();
        // fractional lags read between whole ones
        let at = |l: f32| {
            let i = l.floor() as usize;
            let t = l - i as f32;
            acs[i] * (1.0 - t) + acs[i + 1] * t
        };
        let score = |l: f32| {
            let bpm = 60.0 * self.fps / l;
            let prior = (-0.5 * ((bpm / 130.0).log2() / 0.9).powi(2)).exp();
            prior * (at(l) + 0.5 * at(2.0 * l) + 0.25 * at(3.0 * l))
        };
        // search in tenths of a hop: at fast tempi a whole-hop lag misses the
        // 2- and 3-beat echoes by up to a hop and a half
        const STEP: f32 = 0.1;
        let steps = ((lag_max - lag_min) as f32 / STEP) as usize;
        let (best, _) = (0..=steps)
            .map(|k| lag_min as f32 + k as f32 * STEP)
            .map(|l| (l, score(l)))
            .fold((0.0, f32::MIN), |a, b| if b.1 > a.1 { b } else { a });
        // refine between neighbouring steps (parabola through the three scores)
        let (s0, s1, s2) = (score(best - STEP), score(best), score(best + STEP));
        let denom = s0 - 2.0 * s1 + s2;
        let lag = best + if denom < 0.0 { STEP * (0.5 * (s0 - s2) / denom).clamp(-0.5, 0.5) } else { 0.0 };
        // confidence: how much of the onset power repeats at that lag
        (at(lag) / power >= MIN_CONFIDENCE).then(|| 60.0 * self.fps / lag)
    }

    /// Beats so far into the current beat (0..1) at the newest hop: the comb
    /// offset that lines up with the most recent onsets.
    fn phase(&self, raw: &[f32], period: f32) -> f32 {
        let n = raw.len();
        let reach = (4.0 * self.fps) as usize;
        let mut best = (0.0, f32::MIN);
        let steps = period.ceil() as usize;
        for offset in 0..steps {
            let mut sum = 0.0;
            let mut weight = 1.0;
            let mut k = 0.0;
            loop {
                let back = offset as f32 + k * period;
                if back as usize >= reach.min(n) {
                    break;
                }
                // spread each tooth over its neighbours for sub-hop jitter
                let i = n - 1 - back.round() as usize;
                let near = |j: isize| raw.get(j as usize).copied().unwrap_or(0.0);
                sum += weight * (near(i as isize) + 0.5 * (near(i as isize - 1) + near(i as isize + 1)));
                weight *= 0.9;
                k += 1.0;
            }
            if sum > best.1 {
                best = (offset as f32, sum);
            }
        }
        best.0 / period
    }
}

/// Publish the tracker's clock for the UI.
pub(crate) fn publish(beat: Option<Beat>) {
    *super::lock(&BEAT) = beat;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A kick drum (decaying 60 Hz thump) at `bpm`, with hats off-beat and a
    /// little noise; returns the tracker after `secs`.
    fn run(bpm: f32, secs: f32) -> (Tracker, Instant, f64) {
        let rate = 48000.0;
        let mut t = Tracker::new(rate);
        let start = Instant::now();
        let period = 60.0 / bpm;
        let mut seed = 1u32;
        let total = (secs * rate) as usize;
        for s in 0..total {
            let time = s as f32 / rate;
            let since = time % period;
            let kick = (2.0 * std::f32::consts::PI * 60.0 * since).sin() * (-since * 18.0).exp();
            let off = (time + period / 2.0) % period;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 9) as f32 / (1u32 << 23) as f32 - 0.5;
            let hat = noise * (-off * 60.0).exp() * 0.3;
            t.push(0.6 * kick + hat + 0.01 * noise);
            if s % 720 == 0 {
                t.update(start + Duration::from_secs_f32(time));
            }
        }
        let end = start + Duration::from_secs_f32(secs);
        // the true beat count at the end
        (t, end, (secs / period) as f64)
    }

    #[test]
    fn locks_onto_steady_beats() {
        for bpm in [92.0, 120.0, 128.0, 140.0, 174.0] {
            let (t, end, truth) = run(bpm, 12.0);
            let beat = t.published.expect("a tempo");
            eprintln!(
                "{bpm}: got {:.2}, phase err {:.3}",
                beat.bpm,
                ((beat.position(end) - truth).fract() + 1.5).fract() - 0.5
            );
            assert!((beat.bpm - bpm).abs() < 1.5, "{bpm} BPM read as {}", beat.bpm);
            let err = ((beat.position(end) - truth).fract() + 1.5).fract() - 0.5;
            assert!(err.abs() < 0.08, "{bpm} BPM: off the beat by {err:.3}");
        }
    }

    #[test]
    fn noise_has_no_tempo() {
        let mut t = Tracker::new(48000.0);
        let start = Instant::now();
        let mut seed = 7u32;
        for s in 0..48000 * 10 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            t.push(((seed >> 9) as f32 / (1u32 << 23) as f32 - 0.5) * 0.3);
            if s % 720 == 0 {
                t.update(start + Duration::from_secs_f32(s as f32 / 48000.0));
            }
        }
        assert!(t.published.is_none(), "noise read as {:?}", t.published);
    }
}
