//! Pitch detection for the tuner: the McLeod method (normalised square difference).

pub const NAMES: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];

/// Fundamental frequency and clarity (0 to 1), or None for silence and noise.
pub fn pitch(x: &[f32], rate: f32) -> Option<(f32, f32)> {
    let mean = x.iter().sum::<f32>() / x.len() as f32;
    let x: Vec<f32> = x.iter().map(|v| v - mean).collect();
    if (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt() < 0.002 {
        return None;
    }
    let max_lag = ((rate / 26.0) as usize).min(x.len() / 2);
    let window = x.len() - max_lag;
    let mut nsdf = Vec::with_capacity(max_lag);
    for lag in 0..max_lag {
        let (mut ac, mut m) = (0.0, 1e-12);
        for (a, b) in x[..window].iter().zip(&x[lag..lag + window]) {
            ac += a * b;
            m += a * a + b * b;
        }
        nsdf.push(2.0 * ac / m);
    }
    // The highest point of each positive hump after the first dip.
    let mut lag = nsdf.iter().position(|v| *v < 0.0)?;
    let mut peaks: Vec<usize> = vec![];
    while lag < max_lag - 1 {
        if nsdf[lag] <= 0.0 {
            lag += 1;
            continue;
        }
        let end = (lag..max_lag).find(|&i| nsdf[i] <= 0.0).unwrap_or(max_lag);
        let top = (lag..end).max_by(|a, b| nsdf[*a].total_cmp(&nsdf[*b]))?;
        if top > 0 && top < max_lag - 1 {
            peaks.push(top);
        }
        lag = end;
    }
    let best = peaks.iter().map(|&p| nsdf[p]).fold(0.0, f32::max);
    if best < 0.85 {
        return None;
    }
    // The first peak nearly as good as the best avoids octave errors.
    let p = *peaks.iter().find(|&&p| nsdf[p] >= best * 0.93)?;
    let (a, b, c) = (nsdf[p - 1], nsdf[p], nsdf[p + 1]);
    let shift = if (a - 2.0 * b + c).abs() > 1e-9 { 0.5 * (a - c) / (a - 2.0 * b + c) } else { 0.0 };
    Some((rate / (p as f32 + shift), b))
}

/// Nearest note as a MIDI number, and the distance from it in cents.
pub fn nearest(hz: f64, a4: f64) -> (i32, f64) {
    let n = 69.0 + 12.0 * (hz / a4).log2();
    (n.round() as i32, (n - n.round()) * 100.0)
}

pub fn name(note: i32) -> String {
    format!("{}{}", NAMES[note.rem_euclid(12) as usize], note.div_euclid(12) - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_pitches_within_a_cent_or_two() {
        for rate in [44100.0f32, 48000.0] {
            for hz in [32.7f32, 41.2, 82.41, 110.0, 196.0, 261.63, 440.0, 445.0, 659.26, 1318.5, 2093.0] {
                // A string-like tone whose second harmonic is stronger than its first.
                let x: Vec<f32> = (0..4096)
                    .map(|i| {
                        let t = i as f32 / rate * std::f32::consts::TAU * hz;
                        0.1 * (0.6 * t.sin() + 1.0 * (2.0 * t).sin() + 0.5 * (3.0 * t).sin())
                    })
                    .collect();
                let (got, _) = pitch(&x, rate).expect("heard");
                let cents = 1200.0 * (got / hz).log2();
                assert!(cents.abs() < 3.0, "{hz} Hz read as {got} ({cents} cents)");
            }
        }
    }

    #[test]
    fn ignores_silence_and_noise() {
        assert!(pitch(&[0.0; 4096], 48000.0).is_none());
        let mut s = 1u32;
        let noise: Vec<f32> = (0..4096)
            .map(|_| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                (s >> 16) as f32 / 65536.0 - 0.5
            })
            .collect();
        assert!(pitch(&noise, 48000.0).is_none());
    }

    #[test]
    fn names_notes() {
        assert_eq!(name(nearest(440.0, 440.0).0), "A4");
        assert_eq!(name(nearest(261.63, 440.0).0), "C4");
        let (n, c) = nearest(440.0, 442.0);
        assert!(n == 69 && (c + 7.85).abs() < 0.1);
    }
}
