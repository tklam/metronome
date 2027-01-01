//! Choreography. The moves are the ones catalogued frame by frame for Snowball, the
//! cockatoo who dances to a beat (Keehn, Iversen, Schulz & Patel 2019, Current
//! Biology 29, R621, Table 1). Each is a function of musical time, so every move
//! lands on the beat at any tempo.

use crate::engine::{Accent, Config, LAYERS};
use crate::math::{smooth, v};
use crate::rig::Pose;
use std::f32::consts::{PI, TAU};

pub const MOVES: [(&str, &str); 13] = [
    ("groove", "Medley"),
    ("down", "Downward bob"),
    ("headbang", "Headbang"),
    ("side", "Side to side"),
    ("foot", "Foot-lift"),
    ("swing", "Foot-lift down swing"),
    ("roll", "Body roll"),
    ("circle", "Head circle"),
    ("low", "Semicircle low"),
    ("high", "Semicircle high"),
    ("vogue", "Vogue"),
    ("hop", "Hop"),
    ("wings", "Wing flaps"),
];
const MEDLEY: [&str; 10] = ["down", "side", "headbang", "foot", "roll", "low", "vogue", "wings", "swing", "circle"];

/// Where we are between two strikes of one note value.
#[derive(Clone, Copy, Debug)]
struct Clock {
    /// Strikes since the start, plus the fraction of the way to the next.
    count: f32,
    /// Seconds between these two strikes.
    period: f32,
    accent: f32,
}

impl Clock {
    fn phase(&self) -> f32 {
        self.count - self.count.floor()
    }
    /// 1 on the strike, 0 half-way between strikes.
    fn hit(&self, sharp: f32) -> f32 {
        ((1.0 + (TAU * self.phase()).cos()) / 2.0).powf(sharp)
    }
    /// +1 on even strikes, -1 on odd ones.
    fn side(&self) -> f32 {
        (PI * self.count).cos()
    }
}

/// `pos` is in ticks within `bar`.
fn clock(cfg: &Config, strikes: &[f64], bar: i64, pos: f64) -> Clock {
    let k = strikes.iter().rposition(|s| *s <= pos + 1e-6).unwrap_or(0);
    let here = strikes[k];
    let next = strikes.get(k + 1).copied().unwrap_or(cfg.bar_ticks());
    let phase = ((pos - here) / (next - here)).clamp(0.0, 0.9999);
    let gain = |p: f64| cfg.accents[if p >= cfg.bar_ticks() - 1e-6 { 0 } else { cfg.beat_at(p) }].gain() as f32;
    let accent = gain(here) + (gain(next) - gain(here)) * smooth(0.2, 0.8, phase as f32);
    // Long sessions must not eat into f32 precision; 240 keeps every pattern's cycle whole.
    let n = (bar * strikes.len() as i64 + k as i64).rem_euclid(240);
    Clock { count: n as f32 + phase as f32, period: ((next - here) * cfg.secs_per_tick()) as f32, accent }
}

fn step(name: &str, c: Clock) -> Pose {
    let p = Pose::default();
    let (ph, s, h) = (c.phase(), c.side(), c.hit(1.4));
    let between = (PI * ph).sin();
    // The foot in the air between this strike and the next one; it lands on the next.
    let left = (c.count as i32) % 2 == 0;
    let feet = |up: f32| if left { (up, 0.0) } else { (0.0, up) };
    match name {
        "headbang" => {
            let throw = h - 0.35 * (1.0 - h);
            Pose {
                body: v(0.0, -0.045 * h, 0.03 * h),
                body_pitch: 0.16 * throw,
                chest_pitch: 0.16 * throw,
                neck_pitch: 0.66 * throw,
                head_pitch: 0.42 * throw,
                head_roll: 0.20 * (PI * c.count).sin(), // the figure of eight
                tail_pitch: -0.15 * throw,
                ..p
            }
        }
        "side" => {
            let (l, r) = feet(0.07 * between);
            let rebound = 0.10 * (TAU * ph).sin() * s.signum();
            Pose {
                body: v(-0.085 * s, -0.03 * h, 0.0),
                body_roll: -0.16 * s,
                chest_roll: -0.08 * s,
                neck_roll: -0.24 * s + rebound,
                head_roll: 0.20 * s,
                head_yaw: -0.18 * s,
                tail_yaw: 0.18 * s,
                foot_l: l,
                foot_r: r,
                ..p
            }
        }
        "foot" => {
            let (l, r) = feet(0.17 * between);
            Pose {
                body: v(-0.055 * (PI * c.count).sin(), -0.02 * h, 0.0),
                body_roll: -0.07 * (PI * c.count).sin(),
                neck_pitch: 0.14 * h,
                foot_l: l,
                foot_r: r,
                ..p
            }
        }
        "swing" => {
            let (l, r) = feet(0.16 * between);
            Pose {
                body: v(-0.05 * (PI * c.count).sin(), -0.05 * h, 0.0),
                body_pitch: 0.12 * h,
                neck_pitch: 0.60 * h,
                neck_roll: 0.36 * s,
                head_yaw: 0.35 * s,
                foot_l: l,
                foot_r: r,
                ..p
            }
        }
        "roll" => {
            // The wave starts in the head and reaches the body a fifth of a beat later.
            let w = |lag: f32| (TAU * (c.count / 2.0 - lag)).cos();
            Pose {
                body: v(0.0, -0.045 + 0.045 * w(0.38), 0.045 * w(0.30)),
                head_pitch: 0.34 * w(0.0),
                neck_pitch: 0.42 * w(0.10),
                chest_pitch: 0.20 * w(0.22),
                body_pitch: 0.17 * w(0.32),
                tail_pitch: 0.22 * w(0.45),
                ..p
            }
        }
        "circle" => {
            let (y, x) = (PI * c.count).sin_cos();
            Pose {
                body: v(0.03 * y, -0.03 * h, 0.0),
                neck_pitch: 0.16 + 0.34 * x,
                neck_roll: -0.40 * y,
                head_roll: 0.12 * y,
                ..p
            }
        }
        "low" => Pose {
            body: v(0.05 * s, -0.05 * (1.0 - s * s), 0.0),
            body_roll: 0.10 * s,
            neck_roll: 0.42 * s,
            neck_pitch: 0.62 * (1.0 - s * s),
            head_pitch: 0.18 * (1.0 - s * s) + 0.10 * h,
            head_yaw: 0.22 * s,
            ..p
        },
        "high" => Pose {
            body: v(0.05 * s, 0.05 * (1.0 - s * s), 0.0),
            body_roll: 0.10 * s,
            neck_roll: 0.44 * s,
            neck_up: 0.05 * (1.0 - s * s),
            neck_pitch: -0.22 * (1.0 - s * s) + 0.10 * h,
            head_yaw: 0.20 * s,
            ..p
        },
        "vogue" => {
            // One foot held up while the head passes from one side of it to the other.
            let t = (c.count / 8.0).fract() * 8.0;
            let up = |a: f32, b: f32| smooth(a, a + 0.6, t) * smooth(b, b - 0.6, t);
            let (l, r) = (up(0.0, 4.0), up(4.0, 8.0));
            Pose {
                body: v(-0.07 * (l - r), -0.03 * h, 0.0),
                body_roll: -0.10 * (l - r),
                neck_roll: 0.20 * s,
                neck_pitch: 0.16 + 0.12 * h,
                head_yaw: 0.60 * s + 0.25 * (l - r),
                head_roll: 0.16 * s,
                foot_l: 0.22 * l,
                foot_r: 0.22 * r,
                ..p
            }
        }
        "hop" => {
            let air = 4.0 * ph * (1.0 - ph);
            Pose {
                hop: 0.17 * air,
                body: v(0.0, -0.095 * c.hit(3.0), 0.0),
                body_pitch: 0.10 * h,
                neck_pitch: 0.22 * h,
                wing_open: 0.24 * air,
                tail_pitch: 0.18 * air,
                ..p
            }
        }
        "wings" => Pose {
            body: v(0.0, -0.05 * h, 0.0),
            body_pitch: 0.06 + 0.10 * h,
            neck_pitch: 0.20 * h,
            wing_open: 0.34 + 0.36 * (1.0 - h),
            wing_lift: 0.30 * (1.0 - h),
            tail_fan: 0.9,
            tail_pitch: 0.10 * h,
            ..p
        },
        _ => Pose {
            body: v(0.0, -0.075 * h, 0.015 * h),
            body_pitch: 0.08 * h,
            neck_pitch: 0.44 * h,
            head_pitch: 0.20 * h,
            tail_pitch: -0.10 * h,
            ..p
        },
    }
}

/// The dancing pose at a place in the music. Only note values that are *seen* move the bird:
/// the beat drives the move, longer notes sway the body, shorter ones flick tail and wings.
pub fn dance(cfg: &Config, bar: i64, pos: f64) -> Pose {
    let bar_ticks = cfg.bar_ticks();
    let length = |i: usize| if LAYERS[i].ticks > 0.0 { LAYERS[i].ticks } else { bar_ticks / cfg.poly as f64 };
    let seen: Vec<usize> = (0..LAYERS.len()).filter(|&i| cfg.layers[i].see).collect();
    // The beat is whatever is nearest in length to what the tempo counts.
    let Some(&main) = seen.iter().min_by(|a, b| {
        let d = |i: usize| (length(i) / cfg.tempo_note).ln().abs();
        d(**a).total_cmp(&d(**b))
    }) else {
        return Pose::default();
    };
    let read = |i: usize| clock(cfg, &cfg.strikes(i), bar, pos);
    let mut c = read(main);
    // No bird nods five times a second: at speed it takes every second or fourth strike.
    while c.period < 0.27 {
        c = Clock { count: c.count / 2.0, period: c.period * 2.0, ..c };
    }
    let reach = (c.period / 0.42).clamp(0.55, 1.0);

    let mut pose = if cfg.dance == "groove" {
        let n = (c.count / 8.0) as usize;
        let t = c.count - n as f32 * 8.0;
        let (now, next) = (MEDLEY[n % MEDLEY.len()], MEDLEY[(n + 1) % MEDLEY.len()]);
        step(now, c).mix(step(next, c), smooth(7.0, 8.0, t))
    } else {
        step(&cfg.dance, c)
    };
    pose = pose.scaled(reach * (0.25 + 0.75 * c.accent.max(0.5) * smooth(0.0, 0.3, c.accent)));
    let strong = smooth(Accent::Normal.gain() as f32, Accent::Strong.gain() as f32, c.accent);
    if strong > 0.0 {
        let h = c.hit(3.0) * strong;
        pose = pose.add(Pose { wing_open: 0.16 * h, beak: 0.7 * h, tail_fan: 0.5 * h, fluff: 0.5 * h, ..Pose::default() });
    }
    for &i in seen.iter().filter(|&&i| i != main) {
        let k = read(i);
        let small = (k.period / 0.30).clamp(0.15, 1.0);
        pose = pose.add(if length(i) > length(main) {
            Pose { body: v(0.03 * k.side(), -0.012 * k.hit(2.0), 0.0), body_yaw: 0.13 * k.side(), ..Pose::default() }
        } else {
            let h = k.hit(2.0) * small;
            Pose { tail_pitch: 0.11 * h, wing_lift: 0.045 * h, head_pitch: 0.05 * h, ..Pose::default() }
        });
    }
    pose.scaled(cfg.energy as f32)
}

fn hash(n: f32) -> f32 {
    ((n * 127.1).sin() * 43758.547).rem_euclid(1.0)
}

/// What a parrotlet does anyway: breathe, blink, and look about in quick, held glances.
pub fn idle(t: f32) -> Pose {
    let glance = |seed: f32| {
        let u = t / 1.7;
        let (n, f) = (u.floor(), u.fract());
        let at = |n: f32| hash(n + seed) * 2.0 - 1.0;
        at(n - 1.0) + (at(n) - at(n - 1.0)) * smooth(0.0, 0.09, f)
    };
    let breath = (t * 2.6).sin();
    Pose {
        body: v(0.0, 0.004 * breath, 0.0),
        head_yaw: 0.55 * glance(3.0),
        head_roll: 0.24 * glance(17.0),
        head_pitch: 0.13 * glance(31.0),
        tail_pitch: 0.022 * (t * 2.6 + 0.8).sin(),
        fluff: 0.12 + 0.06 * breath,
        ..Pose::default()
    }
}

pub fn blink(t: f32) -> f32 {
    let u = t / 3.1;
    let at = 0.1 + 0.7 * hash(u.floor());
    let d = (u.fract() - at) * 3.1;
    smooth(0.0, 0.06, d) * smooth(0.20, 0.11, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bob_is_lowest_exactly_on_the_beat() {
        let cfg = Config { dance: "down".into(), ..Config::default() };
        let y = |pos: f64| dance(&cfg, 3, pos).body.1;
        for beat in 0..4 {
            let at = beat as f64 * cfg.unit_ticks();
            assert!(y(at) < y(at + 200.0) && y(at) < y(at + 640.0));
        }
    }

    #[test]
    fn nothing_jumps_within_or_between_bars() {
        for (name, _) in MOVES {
            let mut cfg = Config { dance: name.into(), ..Config::default() };
            cfg.layers[10].see = true;
            let mut last: Option<Pose> = None;
            for i in 0..(16 * 3360 / 8) {
                let t = i as f64 * 8.0;
                let p = dance(&cfg, (t / 3360.0) as i64, t % 3360.0);
                if let Some(q) = last {
                    let jump = (p.body - q.body).len() + (p.neck_pitch - q.neck_pitch).abs() + (p.foot_l - q.foot_l).abs() + (p.neck_roll - q.neck_roll).abs();
                    assert!(jump < 0.07, "{name} jumps {jump} at tick {t}");
                }
                last = Some(p);
            }
        }
    }
}
