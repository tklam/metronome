//! Study mode: a small software synthesiser that plays packed scores and applies
//! the focus modulation. No browser code, so it can be tested and timed natively.
//!
//! The modulation follows Woods et al. 2024 (Communications Biology 7:1376): the
//! loudness of the 200 Hz - 1 kHz band rises and falls 16 times a second, in step
//! with the beat. Tempos are nudged by a few percent so that a beat always holds a
//! whole number of pulses.

use std::f32::consts::TAU;

pub const RATE: f64 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub start: f64,
    pub length: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub family: u8,
    pub channel: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Score {
    /// In seconds, ordered by start.
    pub notes: Vec<Note>,
    /// (seconds, quarter notes elapsed, seconds per quarter) at each tempo change.
    pub tempo: Vec<(f64, f64, f64)>,
    pub secs: f64,
}

pub const FAMILIES: [&str; 6] = ["Felt piano", "Lute and guitar", "Strings", "Winds", "Organ", "Harpsichord"];

pub fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter(|c| *c != b'=') {
        let x = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | x as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

impl Score {
    /// The format written by tools/build_library.py.
    pub fn unpack(b: &[u8]) -> Option<Score> {
        let mut at = 0;
        let mut byte = || {
            at += 1;
            b.get(at - 1).copied()
        };
        fn var(byte: &mut impl FnMut() -> Option<u8>) -> Option<f64> {
            let (mut x, mut shift) = (0u64, 0);
            loop {
                let c = byte()?;
                x |= ((c & 127) as u64) << shift;
                shift += 7;
                if c < 128 {
                    return Some(x as f64);
                }
                if shift > 35 {
                    return None;
                }
            }
        }
        const STEP: f64 = 240.0;
        let mut tempo: Vec<(f64, f64, f64)> = vec![];
        let mut q = 0.0;
        for _ in 0..var(&mut byte)? as usize {
            q += var(&mut byte)? / STEP;
            let spq = var(&mut byte)? / 1e6;
            let spq = (spq * RATE).round().max(3.0) / RATE;
            let t = tempo.last().map_or(0.0, |l| l.0 + (q - l.1) * l.2);
            tempo.push((t, q, spq));
        }
        if tempo.is_empty() {
            return None;
        }
        let secs_at = |q: f64, hint: &mut usize| {
            while *hint + 1 < tempo.len() && tempo[*hint + 1].1 <= q {
                *hint += 1;
            }
            tempo[*hint].0 + (q - tempo[*hint].1) * tempo[*hint].2
        };
        let (mut notes, mut q, mut hint, mut secs) = (vec![], 0.0, 0, 0.0f64);
        for _ in 0..var(&mut byte)? as usize {
            q += var(&mut byte)? / STEP;
            let len = var(&mut byte)? / STEP;
            let (pitch, velocity, kind) = (byte()?, byte()?, byte()?);
            let start = secs_at(q, &mut hint);
            let end = secs_at(q + len, &mut hint.clone());
            secs = secs.max(end);
            notes.push(Note { start, length: end - start, pitch: pitch.min(120), velocity, family: kind >> 4, channel: kind & 15 });
        }
        Some(Score { notes, tempo, secs })
    }

    /// Quarter notes elapsed, for the bird.
    pub fn quarters(&self, t: f64) -> f64 {
        let s = self.tempo.iter().rev().find(|s| s.0 <= t).unwrap_or(&self.tempo[0]);
        (s.1 + (t - s.0) / s.2).max(0.0)
    }
    pub fn secs_per_quarter(&self, t: f64) -> f64 {
        self.tempo.iter().rev().find(|s| s.0 <= t).unwrap_or(&self.tempo[0]).2
    }
}

/// Families beyond the menu, used by the original metal tracks.
const DRUMS: u8 = 6;
const GUITAR: u8 = 7;
const MUTED: u8 = 8;
const BASS: u8 = 9;
/// Channels with a guitar amplifier: rhythm, and the two leads.
const AMPS: [u8; 3] = [0, 2, 3];

/// (pitch, ring in seconds, noise level, noise ring) for a General MIDI drum key.
fn drum(key: u8) -> (f32, f32, f32, f32) {
    match key {
        35 | 36 => (52.0, 0.11, 0.30, 0.006),
        37..=40 => (190.0, 0.07, 0.75, 0.085),
        41 => (78.0, 0.20, 0.12, 0.03),
        43 => (94.0, 0.18, 0.12, 0.03),
        45 => (114.0, 0.16, 0.12, 0.03),
        47 => (138.0, 0.15, 0.12, 0.03),
        48 | 50 => (166.0, 0.13, 0.12, 0.03),
        42 | 44 => (0.0, 0.0, 0.34, 0.022),
        46 => (0.0, 0.0, 0.34, 0.13),
        49 | 57 => (0.0, 0.0, 0.50, 0.42),
        52 => (0.0, 0.0, 0.50, 0.20),
        _ => (0.0, 0.0, 0.24, 0.10),
    }
}

const PARTIALS: usize = 10;
/// Control rate: envelopes and vibrato move once per block, with gains ramped between.
const BLOCK: usize = 32;

struct Voice {
    re: [f32; PARTIALS],
    im: [f32; PARTIALS],
    /// Radians per sample.
    step: [f32; PARTIALS],
    amp: [f32; PARTIALS],
    /// Per-block decay of each partial.
    decay: [f32; PARTIALS],
    used: usize,
    sustained: bool,
    attack: f32,
    release: f32,
    env: f32,
    gate: i64,
    age: i64,
    vibrato: f32,
    left: f32,
    right: f32,
    noise: u32,
    noise_amp: f32,
    noise_decay: f32,
    noise_last: f32,
    /// Cymbals keep only the top of the noise.
    hiss: bool,
    /// How far a struck skin starts above its pitch.
    drop: f32,
    /// Index into `AMPS` of the amplifier this voice feeds.
    amp_in: Option<usize>,
}

impl Voice {
    fn new(n: &Note, family: u8, rate: f32) -> Voice {
        let (skin, skin_ring, hit, hit_ring) = if family == DRUMS { drum(n.pitch) } else { (0.0, 0.0, 0.0, 1.0) };
        let f = if family == DRUMS { skin } else { 440.0 * 2f32.powf((n.pitch as f32 - 69.0) / 12.0) };
        let block = BLOCK as f32 / rate;
        let vel = (n.velocity as f32 / 127.0).clamp(0.25, 1.0);
        let mut v = Voice {
            re: [0.0; PARTIALS],
            im: [0.0; PARTIALS],
            step: [0.0; PARTIALS],
            amp: [0.0; PARTIALS],
            decay: [1.0; PARTIALS],
            used: 0,
            sustained: matches!(family, 2..=4 | GUITAR),
            attack: 1.0,
            release: 1.0,
            env: 0.0,
            gate: (n.length as f32 * rate) as i64,
            age: 0,
            vibrato: 0.0,
            left: 0.0,
            right: 0.0,
            noise: (0x9e37_79b9
                ^ (n.pitch as u32).wrapping_mul(0x85eb_ca6b)
                ^ n.channel as u32
                ^ (n.start.to_bits() as u32).wrapping_mul(0xc2b2_ae35))
                .max(1),
            noise_amp: hit * vel,
            noise_decay: (-1.0 / (rate * hit_ring)).exp(),
            noise_last: 0.0,
            hiss: family == DRUMS && skin == 0.0,
            drop: if family == DRUMS { 1.6 } else { 0.0 },
            amp_in: if matches!(family, GUITAR | MUTED) { AMPS.iter().position(|c| *c == n.channel) } else { None },
        };
        // (attack s, release s, level)
        let (attack, release, level) = match family {
            1 => (0.002, 0.12, 0.95),
            2 => (0.075, 0.16, 0.42),
            3 => (0.045, 0.09, 0.50),
            4 => (0.020, 0.08, 0.34),
            5 => (0.001, 0.07, 0.60),
            DRUMS => (0.001, 0.30, 1.9),
            GUITAR => (0.003, 0.07, 0.9),
            MUTED => (0.002, 0.04, 0.9),
            BASS => (0.003, 0.07, 0.72),
            _ => (0.004, 0.14, 1.0),
        };
        v.attack = block / attack;
        v.release = (-block / release * 2.5).exp();
        v.vibrato = match family {
            2 => 0.0035,
            3 => 0.0020,
            GUITAR if n.channel != AMPS[0] => 0.0060,
            _ => 0.0,
        };
        let organ = [1.0, 0.55, 0.30, 0.28, 0.06, 0.14, 0.03, 0.10, 0.0, 0.0];
        let wind = [1.0, 0.42, 0.26, 0.09, 0.05, 0.02, 0.0, 0.0, 0.0, 0.0];
        for k in 0..PARTIALS {
            if f == 0.0 || family == DRUMS && k > 1 || matches!(family, GUITAR | MUTED) && k > 5 {
                break;
            }
            let n = (k + 1) as f32;
            let stretch = if family == 0 { (1.0 + 0.00035 * n * n).sqrt() } else { 1.0 };
            let fk = f * n * stretch;
            if fk > (rate * 0.45).min(9000.0) {
                break;
            }
            let (a, ring) = match family {
                // Plucked a fifth of the way along the string.
                1 => ((n * std::f32::consts::PI / 5.0).sin().abs() * 1.5 / n.powf(1.35), 2.2 / (1.0 + 0.45 * k as f32)),
                2 => (1.0 / n.powf(1.35), 0.0),
                3 => (wind[k], 0.0),
                4 => (organ[k], 0.0),
                5 => (0.62 / n.powf(0.62), 1.8 / (1.0 + 0.22 * k as f32)),
                DRUMS => (1.0 / n.powf(2.2), 0.0),
                // The amplifier adds the upper harmonics.
                GUITAR => (1.0 / n.powf(1.1), 0.0),
                MUTED => (1.0 / n.powf(1.5), 0.0),
                BASS => (1.0 / n.powf(0.75), 1.6 / (1.0 + 0.5 * k as f32)),
                _ => (1.0 / n.powf(1.75 - 0.35 * vel), 3.6 / (1.0 + 0.60 * k as f32)),
            };
            if ring > 0.0 {
                // High strings die away sooner.
                let t60 = ring * (220.0 / f).powf(0.55).clamp(0.18, 2.2) * 2.0;
                v.decay[k] = (-6.9 * block / t60).exp();
            }
            if family == DRUMS {
                v.decay[k] = (-block / skin_ring).exp();
            } else if family == MUTED {
                v.decay[k] = (-block / (0.075 / (1.0 + 0.3 * k as f32))).exp();
            }
            v.step[k] = TAU * fk / rate;
            v.amp[k] = a;
            // Spread phases, so that attacks do not click.
            let p = n * n * 0.7;
            (v.im[k], v.re[k]) = p.sin_cos();
            v.used = k + 1;
        }
        // Low notes to the left, high to the right, a little, as at a keyboard.
        let pan = match family {
            BASS => 0.0,
            DRUMS if n.pitch <= 40 => 0.0,
            DRUMS => ((n.pitch as f32 * 2.4).sin() * 0.4).clamp(-0.4, 0.4),
            _ => ((n.pitch as f32 - 64.0) / 90.0 + (n.channel as f32 * 0.37).sin() * 0.18).clamp(-0.45, 0.45),
        };
        let g = level * (0.35 + 0.65 * vel);
        v.left = g * ((1.0 - pan) * 0.5).sqrt();
        v.right = g * ((1.0 + pan) * 0.5).sqrt();
        v
    }

    /// Returns false once silent. Guitars go to their amplifier's input, all else to the mix.
    fn render(&mut self, l: &mut [f32], r: &mut [f32], amps: &mut [[f32; BLOCK]; 3], rate: f32) -> bool {
        let n = l.len();
        let held = self.age < self.gate;
        let before = self.env;
        self.env = if held { (self.env + self.attack).min(1.0) } else { self.env * self.release };
        let t = self.age as f32 / rate;
        let bend = 1.0 + self.vibrato * (t * TAU * 5.3).sin() * (t * 1.6 - 0.3).clamp(0.0, 1.0)
            + self.drop * (-t / 0.018).exp();
        let (ramp, mut loudest) = (1.0 / n as f32, 0.0f32);
        let mut mono = [0.0f32; BLOCK];
        for k in 0..self.used {
            let (s, c) = (self.step[k] * bend).sin_cos();
            let a0 = self.amp[k] * before;
            self.amp[k] *= self.decay[k];
            let a1 = self.amp[k] * self.env;
            loudest = loudest.max(a1);
            let (mut re, mut im) = (self.re[k], self.im[k]);
            let slope = (a1 - a0) * ramp;
            let mut a = a0;
            for m in mono[..n].iter_mut() {
                (re, im) = (re * c - im * s, re * s + im * c);
                a += slope;
                *m += im * a;
            }
            // Hold the rotator on the unit circle.
            let fix = 1.5 - 0.5 * (re * re + im * im);
            (self.re[k], self.im[k]) = (re * fix, im * fix);
        }
        for i in 0..n {
            if self.noise_amp > 0.0004 {
                let mut x = self.noise;
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                self.noise = x;
                let white = x as i32 as f32 / i32::MAX as f32;
                mono[i] += if self.hiss { (white - self.noise_last) * 0.6 } else { white } * self.noise_amp;
                self.noise_last = white;
                self.noise_amp *= self.noise_decay;
            }
        }
        if let Some(a) = self.amp_in {
            amps[a].iter_mut().zip(&mono[..n]).for_each(|(o, m)| *o += m * (self.left + self.right));
        } else {
            for i in 0..n {
                l[i] += mono[i] * self.left;
                r[i] += mono[i] * self.right;
            }
        }
        self.age += n as i64;
        held && self.sustained || loudest > 0.0004 || self.noise_amp > 0.0004 || self.age < (0.1 * rate) as i64
    }
}

/// An overdriven guitar amplifier and its speaker. Each guitar has its own, so that two
/// leads in thirds stay clear while the notes of one power chord growl together.
#[derive(Default)]
struct Amp {
    rumble: f32,
    hum: f32,
    cone: [f32; 3],
    /// Delay that widens the rhythm guitar across the stereo field.
    late: Vec<f32>,
    at: usize,
}

impl Amp {
    /// `k_*` are one-pole coefficients: bass cut before the valves, speaker roll-off after.
    fn run(&mut self, x: f32, drive: f32, k_cut: f32, k_cone: f32, k_hum: f32) -> f32 {
        self.rumble += (x - self.rumble) * k_cut;
        // Keep some weight, and clip the two halves of the wave unequally.
        let y = (x - self.rumble * 0.85) * drive + 0.15;
        let mut y = y / (1.0 + y * y).sqrt() - 0.1483; // silence in, silence out
        for c in self.cone.iter_mut() {
            *c += (y - *c) * k_cone;
            y = *c;
        }
        self.hum += (y - self.hum) * k_hum;
        y - self.hum
    }
}

/// A modest room: four damped delay lines feeding each other.
struct Room {
    lines: [Vec<f32>; 4],
    at: [usize; 4],
    damp: [f32; 4],
}

impl Room {
    fn new(rate: f32) -> Room {
        let line = |ms: f32| vec![0.0; (ms * rate / 1000.0) as usize];
        Room { lines: [line(29.7), line(37.1), line(41.1), line(53.3)], at: [0; 4], damp: [0.0; 4] }
    }
    fn run(&mut self, l: &mut f32, r: &mut f32) {
        let mut o = [0.0; 4];
        for i in 0..4 {
            self.damp[i] += (self.lines[i][self.at[i]] - self.damp[i]) * 0.45;
            o[i] = self.damp[i];
        }
        let sum = (o[0] + o[1] + o[2] + o[3]) * 0.5;
        for i in 0..4 {
            let feed = if i % 2 == 0 { *l } else { *r };
            self.lines[i][self.at[i]] = feed * 0.5 + (o[i] - sum) * 0.80;
            self.at[i] = (self.at[i] + 1) % self.lines[i].len();
        }
        *l += (o[0] + o[2]) * 0.24;
        *r += (o[1] + o[3]) * 0.24;
    }
}

/// Splits off 200 Hz - 1 kHz with low-passes that sum back exactly to the input.
#[derive(Default, Clone, Copy)]
struct Band {
    low: [f32; 2],
    high: [f32; 2],
}
impl Band {
    fn split(&mut self, x: f32, k_low: f32, k_high: f32) -> f32 {
        self.low[0] += (x - self.low[0]) * k_low;
        self.low[1] += (self.low[0] - self.low[1]) * k_low;
        self.high[0] += (x - self.high[0]) * k_high;
        self.high[1] += (self.high[0] - self.high[1]) * k_high;
        self.high[1] - self.low[1]
    }
}

pub struct Player {
    pub score: Score,
    rate: f32,
    /// Samples rendered since the start of the piece.
    at: i64,
    next: usize,
    voices: Vec<Voice>,
    room: Room,
    amps: [Amp; 3],
    bands: [Band; 2],
    gain: f32,
    /// Whether any guitar needs the amplifiers.
    electric: bool,
}

/// Seconds of ring-out after the last note.
const TAIL: f64 = 2.0;

impl Player {
    pub fn new(score: Score, rate: f32) -> Player {
        // Even out loudness between a lute solo and an orchestra.
        let sounding: f64 = score.notes.iter().map(|n| n.length.min(1.5)).sum::<f64>() / score.secs.max(1.0);
        let gain = 0.30 / (sounding.max(1.0) as f32).sqrt();
        let electric = score.notes.iter().any(|n| matches!(n.family, GUITAR | MUTED));
        let mut amps: [Amp; 3] = Default::default();
        amps[0].late = vec![0.0; (rate * 0.013) as usize];
        Player { score, rate, at: 0, next: 0, voices: vec![], room: Room::new(rate), amps, bands: Default::default(), gain, electric }
    }
    pub fn position(&self) -> f64 {
        self.at as f64 / self.rate as f64
    }
    pub fn finished(&self) -> bool {
        self.position() > self.score.secs + TAIL
    }
    pub fn seek(&mut self, secs: f64) {
        self.at = (secs.clamp(0.0, self.score.secs) * self.rate as f64) as i64;
        self.next = self.score.notes.partition_point(|n| n.start < secs);
        self.voices.clear();
        for a in &mut self.amps {
            *a = Amp { late: vec![0.0; a.late.len()], ..Default::default() };
        }
    }

    fn amplify(&mut self, guitars: &[[f32; BLOCK]; 3], l: &mut [f32], r: &mut [f32]) {
        let pole = |hz: f32| 1.0 - (-TAU * hz / self.rate).exp();
        let (cut, cone, hum) = (pole(320.0), pole(9000.0), pole(70.0));
        for i in 0..l.len() {
            let x = self.amps[0].run(guitars[0][i], 16.0, cut, cone, hum) * 0.85;
            let a = &mut self.amps[0];
            let late = std::mem::replace(&mut a.late[a.at], x);
            a.at = (a.at + 1) % a.late.len();
            let (lead, twin) = (self.amps[1].run(guitars[1][i], 10.0, cut, cone, hum), self.amps[2].run(guitars[2][i], 10.0, cut, cone, hum));
            l[i] += x + lead * 0.80 + twin * 0.40;
            r[i] += late + lead * 0.65 + twin * 0.75;
        }
    }

    /// `depth` is how far the band dips between pulses, 0 to 1. `instrument` overrides the written one.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32], depth: f32, instrument: Option<u8>) {
        left.fill(0.0);
        right.fill(0.0);
        let rate = self.rate as f64;
        for (l, r) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)) {
            let end = (self.at + l.len() as i64) as f64 / rate;
            while let Some(n) = self.score.notes.get(self.next).filter(|n| n.start < end) {
                if self.voices.len() >= 48 {
                    self.voices.remove(0);
                }
                self.voices.push(Voice::new(n, instrument.unwrap_or(n.family), self.rate));
                self.next += 1;
            }
            let mut guitars = [[0.0f32; BLOCK]; 3];
            self.voices.retain_mut(|v| v.render(l, r, &mut guitars, self.rate));
            if self.electric {
                self.amplify(&guitars, l, r);
            }
            let (k_low, k_high) = (1.0 - (-TAU * 200.0 / self.rate).exp(), 1.0 - (-TAU * 1000.0 / self.rate).exp());
            for i in 0..l.len() {
                let (mut a, mut b) = (l[i] * self.gain, r[i] * self.gain);
                self.room.run(&mut a, &mut b);
                // Loudest exactly on the beat.
                let phase = ((self.at + i as i64) as f64 / rate * RATE).fract() as f32;
                let dip = depth * (0.5 - 0.5 * (phase * TAU).cos());
                a -= self.bands[0].split(a, k_low, k_high) * dip;
                b -= self.bands[1].split(b, k_low, k_high) * dip;
                // Gentle limiting, in case many loud notes coincide.
                l[i] = a / (1.0 + a * a * 0.3).sqrt();
                r[i] = b / (1.0 + b * b * 0.3).sqrt();
            }
            self.at += l.len() as i64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(family: u8) -> Score {
        let note = |start: f64, pitch| Note { start, length: 4.0, pitch, velocity: 90, family, channel: 0 };
        Score { notes: vec![note(0.0, 57), note(0.0, 64), note(0.0, 69)], tempo: vec![(0.0, 0.0, 0.5)], secs: 4.0 }
    }

    #[test]
    fn modulation_is_sixteen_hertz_and_scales_with_depth() {
        // Demodulate the envelope at each candidate rate.
        let strength = |depth: f32, hz: f32| {
            let mut p = Player::new(chord(4), 48000.0);
            let (mut l, mut r) = (vec![0.0; 96000], vec![0.0; 96000]);
            p.render(&mut l, &mut r, depth, None);
            let (mut c, mut s, mut all) = (0.0f32, 0.0f32, 0.0f32);
            for (i, x) in l.iter().enumerate().skip(48000) {
                let (e, t) = (x * x, i as f32 / 48000.0 * TAU * hz);
                c += e * t.cos();
                s += e * t.sin();
                all += e;
            }
            (c * c + s * s).sqrt() / all
        };
        assert!(strength(0.0, 16.0) < 0.02);
        assert!(strength(0.5, 16.0) > 0.12);
        assert!(strength(1.0, 16.0) > 1.4 * strength(0.5, 16.0));
        assert!(strength(0.5, 11.0) < 0.03);
    }

    #[test]
    fn every_family_sounds_then_falls_silent() {
        for f in 0..=BASS {
            let mut p = Player::new(chord(f), 44100.0);
            let (mut l, mut r) = (vec![0.0; 44100 * 7], vec![0.0; 44100 * 7]);
            p.render(&mut l, &mut r, 0.5, None);
            let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak(&l[..44100]) > 0.04 && peak(&l) < 1.5, "family {f} peak {}", peak(&l));
            assert!(peak(&l[44100 * 6..]) < 0.01, "family {f}");
            assert!(p.finished());
        }
    }

    #[test]
    fn tempo_is_nudged_to_whole_pulses() {
        // One tempo of 0.61 s, one note a quarter in.
        let b = [1, 0, 0xD0, 0x9D, 0x25, 1, 0xF0, 1, 0xF0, 1, 60, 80, 0];
        let s = Score::unpack(&b).unwrap();
        assert!((s.tempo[0].2 - 0.625).abs() < 1e-9);
        assert!((s.notes[0].start * RATE).fract() < 1e-9);
        assert!(Score::unpack(&b[..9]).is_none(), "truncated data is refused, not misread");
    }

    #[test]
    fn library_is_whole_and_playable() {
        let Ok(text) = std::fs::read_to_string("web/music.json") else { return };
        let all: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
        let (mut slowest, mut loudest) = (0.0f64, 0.0f32);
        for (i, x) in all.iter().enumerate() {
            let s = Score::unpack(&base64(x["notes"].as_str().unwrap()).unwrap()).expect("unpacks");
            assert!(s.notes.len() > 50 && s.secs > 30.0 && s.notes.windows(2).all(|w| w[0].start <= w[1].start + 1e-9));
            for k in ["title", "composer", "licence", "url"] {
                assert!(!x[k].as_str().unwrap().is_empty());
            }
            if i % 5 == 0 {
                let mut p = Player::new(s, 48000.0);
                let (mut l, mut r) = (vec![0.0; 48000 * 8], vec![0.0; 48000 * 8]);
                let t = std::time::Instant::now();
                p.render(&mut l, &mut r, 0.5, None);
                slowest = slowest.max(t.elapsed().as_secs_f64() / 8.0);
                let peak = l.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(peak > 0.01 && peak.is_finite(), "{}", x["title"]);
                loudest = loudest.max(peak);
            }
        }
        println!("{} pieces; heaviest uses {:.1}% of real time; loudest peak {loudest:.2}", all.len(), slowest * 100.0);
    }

    #[test]
    fn original_metal_tracks_have_guitar_bass_lead_and_drums() {
        let text = std::fs::read_to_string("web/music.json").unwrap();
        let all: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
        let tracks: Vec<_> = all.iter().filter(|x| x["composer"] == "Metronome Originals").collect();
        assert_eq!(tracks.len(), 100);
        let mut songs = std::collections::HashSet::new();
        for track in tracks {
            let score = Score::unpack(&base64(track["notes"].as_str().unwrap()).unwrap()).unwrap();
            let channels: std::collections::HashSet<_> = score.notes.iter().map(|n| n.channel).collect();
            let families: std::collections::HashSet<_> = score.notes.iter().map(|n| n.family).collect();
            let melody: std::collections::HashSet<_> = score.notes.iter()
                .filter(|n| n.channel == 2)
                .map(|n| n.pitch)
                .collect();
            for channel in [0, 1, 2, 9] {
                assert!(channels.contains(&channel), "{} missing channel {channel}", track["title"]);
            }
            assert!([DRUMS, GUITAR, BASS].iter().all(|f| families.contains(f)), "{}", track["title"]);
            assert!(melody.len() >= 7, "{}", track["title"]);
            // Tempos sit on the pulse grid, so nothing is nudged and the listed length is true.
            assert!((score.secs - track["secs"].as_f64().unwrap()).abs() < 1.0, "{}", track["title"]);
            songs.insert(track["notes"].as_str().unwrap());
        }
        assert_eq!(songs.len(), 100, "every song is different");
    }
}
