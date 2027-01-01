//! Pure timing logic: settings, the note grid of a bar, and the scheduler.
//! Nothing here touches the browser, so it is tested natively with `cargo test`.

use serde::{Deserialize, Serialize};

/// Ticks in a whole note. Divisible by every note value offered.
pub const WHOLE: f64 = 3360.0;
const EPS: f64 = 1e-6;

pub struct LayerDef {
    pub name: &'static str,
    /// Length in ticks; 0 means "split the bar evenly" (polyrhythm).
    pub ticks: f64,
    /// Straight subdivisions follow the swing setting, tuplets do not.
    pub swings: bool,
}

const fn layer(name: &'static str, ticks: f64, swings: bool) -> LayerDef {
    LayerDef { name, ticks, swings }
}

/// Ordered from longest to shortest, so the first match at any instant is the strongest.
pub const LAYERS: [LayerDef; 11] = [
    layer("Whole", WHOLE, false),
    layer("Half", WHOLE / 2.0, false),
    layer("Dotted quarter", WHOLE * 3.0 / 8.0, false),
    layer("Quarter", WHOLE / 4.0, false),
    layer("Quarter triplet", WHOLE / 6.0, false),
    layer("Eighth", WHOLE / 8.0, true),
    layer("Eighth triplet", WHOLE / 12.0, false),
    layer("Sixteenth", WHOLE / 16.0, true),
    layer("Sixteenth triplet", WHOLE / 24.0, false),
    layer("Thirty-second", WHOLE / 32.0, true),
    layer("Polyrhythm", 0.0, false),
];
pub const POLY: usize = 10;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Accent {
    Strong,
    Normal,
    Soft,
    Rest,
}

impl Accent {
    pub fn next(self) -> Self {
        match self {
            Accent::Strong => Accent::Normal,
            Accent::Normal => Accent::Soft,
            Accent::Soft => Accent::Rest,
            Accent::Rest => Accent::Strong,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Accent::Strong => "strong",
            Accent::Normal => "normal",
            Accent::Soft => "soft",
            Accent::Rest => "rest",
        }
    }
    pub fn gain(self) -> f64 {
        match self {
            Accent::Strong => 1.0,
            Accent::Normal => 0.65,
            Accent::Soft => 0.3,
            Accent::Rest => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub hear: bool,
    pub see: bool,
    pub volume: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub bpm: f64,
    /// Note value the BPM counts, in ticks.
    pub tempo_note: f64,
    pub beats: usize,
    pub unit: usize,
    pub accents: Vec<Accent>,
    pub layers: Vec<Layer>,
    pub poly: usize,
    /// Where the off-beat lands inside its pair, in percent: 50 straight, 67 triplet feel.
    pub swing: f64,
    pub volume: f64,
    pub sound: String,
    pub count_in: u32,
    pub ramp_on: bool,
    pub ramp_step: f64,
    pub ramp_bars: u32,
    pub ramp_target: f64,
    pub gap_on: bool,
    pub gap_play: u32,
    pub gap_mute: u32,
    pub stop_minutes: f64,
    pub dance: String,
    pub energy: f64,
    pub flash: bool,
    pub offset_ms: f64,
}

impl Default for Config {
    fn default() -> Self {
        let mut layers = vec![Layer { hear: false, see: false, volume: 0.8 }; LAYERS.len()];
        layers[1].see = true;
        layers[3] = Layer { hear: true, see: true, volume: 1.0 };
        layers[5] = Layer { hear: true, see: true, volume: 0.5 };
        Config {
            bpm: 104.0,
            tempo_note: WHOLE / 4.0,
            beats: 4,
            unit: 4,
            accents: default_accents(4),
            layers,
            poly: 3,
            swing: 50.0,
            volume: 0.8,
            sound: "wood".into(),
            count_in: 0,
            ramp_on: false,
            ramp_step: 2.0,
            ramp_bars: 4,
            ramp_target: 140.0,
            gap_on: false,
            gap_play: 3,
            gap_mute: 1,
            stop_minutes: 0.0,
            dance: "groove".into(),
            energy: 1.0,
            flash: false,
            offset_ms: 0.0,
        }
    }
}

pub fn default_accents(beats: usize) -> Vec<Accent> {
    (0..beats).map(|i| if i == 0 { Accent::Strong } else { Accent::Normal }).collect()
}

pub const MIN_BPM: f64 = 20.0;
pub const MAX_BPM: f64 = 400.0;

impl Config {
    /// Bring anything loaded from storage or typed by hand back into range.
    pub fn sanitize(&mut self) {
        fn fix(v: &mut f64, lo: f64, hi: f64, default: f64) {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { default };
        }
        fix(&mut self.bpm, MIN_BPM, MAX_BPM, 104.0);
        fix(&mut self.ramp_target, MIN_BPM, MAX_BPM, 140.0);
        fix(&mut self.ramp_step, 0.5, 50.0, 2.0);
        fix(&mut self.swing, 50.0, 75.0, 50.0);
        fix(&mut self.volume, 0.0, 1.0, 0.8);
        fix(&mut self.stop_minutes, 0.0, 600.0, 0.0);
        fix(&mut self.energy, 0.0, 1.5, 1.0);
        fix(&mut self.offset_ms, -300.0, 500.0, 0.0);
        if ![2, 4, 8, 16].contains(&self.unit) {
            self.unit = 4;
        }
        if !self.tempo_note.is_finite() || self.tempo_note < WHOLE / 16.0 || self.tempo_note > WHOLE {
            self.tempo_note = self.unit_ticks();
        }
        self.beats = self.beats.clamp(1, 16);
        self.accents.resize(self.beats, Accent::Normal);
        self.poly = self.poly.clamp(2, 16);
        self.ramp_bars = self.ramp_bars.clamp(1, 64);
        self.gap_play = self.gap_play.clamp(1, 64);
        self.gap_mute = self.gap_mute.clamp(1, 64);
        self.count_in = self.count_in.min(4);
        self.layers.resize(LAYERS.len(), Layer { hear: false, see: false, volume: 0.8 });
        for l in &mut self.layers {
            fix(&mut l.volume, 0.0, 1.0, 0.8);
        }
    }

    pub fn unit_ticks(&self) -> f64 {
        WHOLE / self.unit as f64
    }
    pub fn bar_ticks(&self) -> f64 {
        self.unit_ticks() * self.beats as f64
    }
    pub fn secs_per_tick(&self) -> f64 {
        60.0 / (self.bpm * self.tempo_note)
    }
    pub fn unit_layer(&self) -> usize {
        LAYERS.iter().position(|l| l.ticks == self.unit_ticks()).unwrap_or(3)
    }

    /// Change the meter's bottom number. Whatever was heard and seen on the old
    /// beat note moves to the new one, and the tempo counts the new beat.
    pub fn set_unit(&mut self, unit: usize) {
        if unit == self.unit {
            return;
        }
        let (old, was) = (self.unit_layer(), self.layers[self.unit_layer()]);
        self.unit = unit;
        let new = self.unit_layer();
        self.layers[old] = Layer { hear: false, see: false, ..was };
        self.layers[new] = Layer { hear: was.hear, see: was.see, volume: was.volume };
        self.tempo_note = self.unit_ticks();
    }

    /// Positions in the bar (ticks) where a layer strikes, swing included.
    pub fn strikes(&self, layer: usize) -> Vec<f64> {
        let bar = self.bar_ticks();
        let def = &LAYERS[layer];
        let step = if def.ticks > 0.0 { def.ticks } else { bar / self.poly as f64 };
        let n = ((bar - EPS) / step).floor() as usize + 1;
        (0..n)
            .map(|i| {
                let p = i as f64 * step;
                if def.swings { self.swung(p) } else { p }
            })
            .collect()
    }

    /// Swing bends time inside each quarter so that its midpoint lands late.
    /// In meters that count eighths or shorter it would move the beat itself, so it is off.
    fn swung(&self, p: f64) -> f64 {
        let quarter = WHOLE / 4.0;
        if self.unit > 4 || self.swing <= 50.0 {
            return p;
        }
        let base = (p / quarter + EPS).floor() * quarter;
        let (f, s) = ((p - base) / quarter, self.swing / 100.0);
        let g = if f < 0.5 { f * 2.0 * s } else { s + (f - 0.5) * 2.0 * (1.0 - s) };
        // A half-finished last quarter must not push a note past the bar line.
        (base + g * quarter).min(self.bar_ticks() - EPS * 10.0)
    }

    pub fn beat_at(&self, pos: f64) -> usize {
        ((pos / self.unit_ticks() + 1e-4).floor() as usize).min(self.beats - 1)
    }

    /// Everything that happens in one bar, in order, with coinciding strikes merged.
    pub fn bar_events(&self) -> Vec<BarEvent> {
        let mut out: Vec<BarEvent> = (0..self.beats)
            .map(|b| BarEvent { pos: b as f64 * self.unit_ticks(), beat: b, on_beat: true, heard: 0, seen: 0 })
            .collect();
        for (i, l) in self.layers.iter().enumerate() {
            if !l.hear && !l.see {
                continue;
            }
            for pos in self.strikes(i) {
                let at = match out.iter().position(|e| (e.pos - pos).abs() < 0.01) {
                    Some(k) => k,
                    None => {
                        out.push(BarEvent { pos, beat: self.beat_at(pos), on_beat: false, heard: 0, seen: 0 });
                        out.len() - 1
                    }
                };
                out[at].heard |= (l.hear as u16) << i;
                out[at].seen |= (l.see as u16) << i;
            }
        }
        out.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        out
    }
}

/// A moment inside the bar. `heard` and `seen` are bit sets of layer indices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarEvent {
    pub pos: f64,
    pub beat: usize,
    pub on_beat: bool,
    pub heard: u16,
    pub seen: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub time: f64,
    pub at: BarEvent,
    /// Negative during the count-in, then 0, 1, 2…
    pub bar: i64,
    pub accent: Accent,
    /// True in the silent bars of the gap trainer.
    pub gap: bool,
    pub secs_per_tick: f64,
}

/// Walks the bar grid. Only the next strike is ever computed, so a tempo or
/// rhythm change takes effect at once rather than at the next bar.
pub struct Scheduler {
    grid: Vec<BarEvent>,
    base_pos: f64,
    base_time: f64,
    last: f64,
    bar: i64,
}

impl Scheduler {
    pub fn new(cfg: &Config, start: f64) -> Self {
        Scheduler { grid: cfg.bar_events(), base_pos: 0.0, base_time: start, last: -1.0, bar: -(cfg.count_in as i64) }
    }

    pub fn refresh(&mut self, cfg: &Config) {
        self.grid = cfg.bar_events();
    }

    /// If timers stalled (a sleeping laptop), skip ahead instead of firing a burst.
    /// What counts is how overdue the next strike is, not how long ago the last one was:
    /// at slow tempos the last one is always long ago.
    pub fn catch_up(&mut self, cfg: &Config, now: f64) {
        let next = self.grid.iter().map(|e| e.pos).find(|p| *p > self.last + EPS).unwrap_or(cfg.bar_ticks());
        let due = self.base_time + (next - self.base_pos).max(0.0) * cfg.secs_per_tick();
        if due < now - 0.25 {
            self.base_time += now - due;
        }
    }

    /// Emit all events before `until`. May raise `cfg.bpm` when the speed trainer is on.
    pub fn advance(&mut self, cfg: &mut Config, until: f64, mut emit: impl FnMut(Event)) {
        loop {
            let spt = cfg.secs_per_tick();
            match self.grid.iter().find(|e| e.pos > self.last + EPS).copied() {
                Some(at) => {
                    let time = self.base_time + (at.pos - self.base_pos).max(0.0) * spt;
                    if time >= until {
                        return;
                    }
                    self.base_pos = at.pos;
                    self.base_time = time;
                    self.last = at.pos;
                    let cycle = (cfg.gap_play + cfg.gap_mute) as i64;
                    emit(Event {
                        time,
                        at,
                        bar: self.bar,
                        accent: cfg.accents[at.beat.min(cfg.accents.len() - 1)],
                        gap: cfg.gap_on && self.bar >= 0 && self.bar % cycle >= cfg.gap_play as i64,
                        secs_per_tick: spt,
                    });
                }
                None => {
                    let end = self.base_time + (cfg.bar_ticks() - self.base_pos).max(0.0) * spt;
                    if end >= until {
                        return;
                    }
                    self.base_time = end;
                    self.base_pos = 0.0;
                    self.last = -1.0;
                    self.bar += 1;
                    if cfg.ramp_on && self.bar > 0 && self.bar % cfg.ramp_bars as i64 == 0 {
                        let d = cfg.ramp_target - cfg.bpm;
                        cfg.bpm += d.signum() * cfg.ramp_step.min(d.abs());
                    }
                }
            }
        }
    }
}

/// Tempo from taps. A pause of two seconds or more starts a new measurement.
/// (The slowest tempo that can be tapped is therefore 30 BPM.)
#[derive(Default)]
pub struct Tap(Vec<f64>);

impl Tap {
    pub fn tap(&mut self, now: f64) -> Option<f64> {
        if self.0.last().is_some_and(|l| now - l > 2.0) {
            self.0.clear();
        }
        self.0.push(now);
        if self.0.len() > 8 {
            self.0.remove(0);
        }
        let n = self.0.len();
        (n >= 2 && now > self.0[0]).then(|| (60.0 * (n - 1) as f64 / (now - self.0[0])).round().clamp(MIN_BPM, MAX_BPM))
    }
}

pub fn tempo_name(bpm: f64) -> &'static str {
    match bpm as u32 {
        0..=39 => "Grave",
        40..=59 => "Largo",
        60..=65 => "Larghetto",
        66..=75 => "Adagio",
        76..=107 => "Andante",
        108..=119 => "Moderato",
        120..=155 => "Allegro",
        156..=175 => "Vivace",
        176..=199 => "Presto",
        _ => "Prestissimo",
    }
}

pub const RHYTHMS: [(&str, &str); 11] = [
    ("common", "4/4 straight"),
    ("backbeat", "4/4 backbeat"),
    ("swing", "4/4 swing"),
    ("waltz", "3/4 waltz"),
    ("cut", "2/2 cut time"),
    ("polka", "2/4 polka"),
    ("five", "5/4 as 3+2"),
    ("jig", "6/8 jig"),
    ("seven", "7/8 as 2+2+3"),
    ("blues", "12/8 slow blues"),
    ("three", "3 against 4"),
];

/// Load a ready-made rhythm, leaving tempo, sound and trainers alone.
pub fn apply_rhythm(cfg: &mut Config, key: &str) {
    use Accent::*;
    // beats, unit, tempo note, accented beats, heard layers, seen layers, swing
    let eighth = WHOLE / 8.0;
    let (beats, unit, tempo, strong, hear, see, swing): (_, _, _, &[usize], &[usize], &[usize], _) = match key {
        "backbeat" => (4, 4, 2.0 * eighth, &[1, 3], &[3, 5], &[1, 3, 5], 50.0),
        "swing" => (4, 4, 2.0 * eighth, &[1, 3], &[3, 5], &[1, 3, 5], 67.0),
        "waltz" => (3, 4, 2.0 * eighth, &[0], &[3], &[0, 3], 50.0),
        "cut" => (2, 2, 4.0 * eighth, &[0], &[1], &[1, 3], 50.0),
        "polka" => (2, 4, 2.0 * eighth, &[0], &[3, 5], &[3, 5], 50.0),
        "five" => (5, 4, 2.0 * eighth, &[0, 3], &[3], &[3, 5], 50.0),
        "jig" => (6, 8, 3.0 * eighth, &[0, 3], &[5], &[2, 5], 50.0),
        "seven" => (7, 8, eighth, &[0, 2, 4], &[5], &[5], 50.0),
        "blues" => (12, 8, 3.0 * eighth, &[0, 3, 6, 9], &[5], &[2, 5], 50.0),
        "three" => (4, 4, 2.0 * eighth, &[0], &[3, POLY], &[3, POLY], 50.0),
        _ => (4, 4, 2.0 * eighth, &[0], &[3], &[1, 3], 50.0),
    };
    cfg.beats = beats;
    cfg.unit = unit;
    cfg.tempo_note = tempo;
    cfg.swing = swing;
    cfg.poly = 3;
    cfg.accents = (0..beats).map(|b| if strong.contains(&b) { Strong } else { Normal }).collect();
    for (i, l) in cfg.layers.iter_mut().enumerate() {
        l.hear = hear.contains(&i);
        l.see = see.contains(&i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(cfg: &mut Config, secs: f64) -> Vec<Event> {
        let mut out = vec![];
        Scheduler::new(cfg, 0.0).advance(cfg, secs, |e| out.push(e));
        out
    }
    fn only(cfg: &mut Config, hear: &[usize]) {
        for (i, l) in cfg.layers.iter_mut().enumerate() {
            l.hear = hear.contains(&i);
            l.see = false;
        }
    }

    #[test]
    fn quarters_at_120_are_half_a_second_apart() {
        let mut c = Config { bpm: 120.0, ..Default::default() };
        only(&mut c, &[3]);
        let ev = run(&mut c, 600.0);
        assert_eq!(ev.len(), 1200);
        for (i, e) in ev.iter().enumerate() {
            assert!((e.time - i as f64 * 0.5).abs() < 1e-7, "no drift over ten minutes");
        }
    }

    #[test]
    fn halves_only_sound_on_one_and_three() {
        let mut c = Config::default();
        only(&mut c, &[1]);
        let heard: Vec<_> = c.bar_events().iter().filter(|e| e.heard != 0).map(|e| e.beat).collect();
        assert_eq!(heard, [0, 2]);
    }

    #[test]
    fn eighths_and_triplets_merge_on_the_beat() {
        let mut c = Config::default();
        only(&mut c, &[5, 6]);
        // Per beat: the beat, one eighth off-beat, two triplet notes.
        assert_eq!(c.bar_events().len(), 16);
    }

    #[test]
    fn polyrhythm_and_swing_positions() {
        let mut c = Config { swing: 75.0, ..Default::default() };
        assert_eq!(c.strikes(5)[1], WHOLE / 4.0 * 0.75);
        c.poly = 3;
        assert!((c.strikes(POLY)[1] - WHOLE / 3.0).abs() < 1e-9);
        assert_eq!(c.strikes(POLY).len(), 3);
    }

    #[test]
    fn swing_leaves_eighth_meters_alone() {
        let mut c = Config { swing: 70.0, ..Default::default() };
        c.set_unit(8);
        assert_eq!(c.strikes(5)[1], WHOLE / 8.0);
    }

    #[test]
    fn changing_the_unit_moves_the_beat_layer() {
        let mut c = Config::default();
        only(&mut c, &[3]);
        c.set_unit(8);
        assert!(c.layers[5].hear && !c.layers[3].hear);
        assert_eq!(c.tempo_note, WHOLE / 8.0);
    }

    #[test]
    fn jig_tempo_counts_dotted_quarters() {
        let mut c = Config { bpm: 60.0, ..Default::default() };
        apply_rhythm(&mut c, "jig");
        assert!((c.bar_ticks() * c.secs_per_tick() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn ramp_climbs_then_holds_at_target() {
        let mut c = Config { bpm: 118.0, ramp_on: true, ramp_step: 5.0, ramp_bars: 2, ramp_target: 125.0, ..Default::default() };
        run(&mut c, 3.9);
        assert_eq!(c.bpm, 118.0);
        run(&mut c, 30.0);
        assert_eq!(c.bpm, 125.0);
    }

    /// Drive the scheduler as the app does, every 25 ms with a short look-ahead.
    fn live(c: &mut Config, secs: f64, asleep: std::ops::Range<f64>) -> Vec<f64> {
        let (mut s, mut out) = (Scheduler::new(c, 0.12), vec![]);
        for i in 0..(secs / 0.025) as usize {
            let now = i as f64 * 0.025;
            if !asleep.contains(&now) {
                s.catch_up(c, now);
                s.advance(c, now + 0.12, |e| if e.at.heard != 0 { out.push(e.time) });
            }
        }
        out
    }

    #[test]
    fn every_tempo_keeps_time_when_run_live() {
        for bpm in MIN_BPM as usize..=MAX_BPM as usize {
            for layer in [0, 1, 3, 5] {
                let mut c = Config { bpm: bpm as f64, ..Default::default() };
                only(&mut c, &[layer]);
                let gap = LAYERS[layer].ticks * c.secs_per_tick();
                let t = live(&mut c, gap * 4.0 + 1.0, 0.0..0.0);
                assert!(t.len() >= 4, "{bpm} BPM, layer {layer}: {} strikes", t.len());
                assert!(t.windows(2).all(|w| (w[1] - w[0] - gap).abs() < 1e-6), "{bpm} BPM, layer {layer}");
            }
        }
    }

    #[test]
    fn waking_from_sleep_resumes_without_a_burst() {
        for bpm in [40.0, 120.0] {
            let mut c = Config { bpm, ..Default::default() };
            only(&mut c, &[3]);
            let t = live(&mut c, 70.0, 5.0..60.0);
            let late: Vec<_> = t.iter().filter(|t| **t > 5.2).collect();
            assert!((60.0..60.3).contains(late[0]), "picks up at once");
            assert!(late.windows(2).all(|w| (w[1] - w[0] - 60.0 / bpm).abs() < 1e-6));
        }
    }

    #[test]
    fn count_in_then_gap_bars() {
        let mut c = Config { bpm: 240.0, count_in: 1, gap_on: true, gap_play: 1, gap_mute: 1, ..Default::default() };
        only(&mut c, &[3]);
        let ev = run(&mut c, 3.99);
        let bars: Vec<_> = ev.iter().step_by(4).map(|e| (e.bar, e.gap)).collect();
        assert_eq!(bars, [(-1, false), (0, false), (1, true), (2, false)]);
    }

    #[test]
    fn tempo_change_keeps_position() {
        let mut c = Config { bpm: 60.0, ..Default::default() };
        only(&mut c, &[3]);
        let mut s = Scheduler::new(&c, 0.0);
        let mut t = vec![];
        s.advance(&mut c, 1.5, |e| t.push(e.time));
        c.bpm = 120.0;
        s.advance(&mut c, 2.6, |e| t.push(e.time));
        assert_eq!(t, [0.0, 1.0, 1.5, 2.0, 2.5]);
    }

    #[test]
    fn shrinking_the_bar_midway_does_not_stall() {
        let mut c = Config { bpm: 60.0, ..Default::default() };
        let mut s = Scheduler::new(&c, 0.0);
        s.advance(&mut c, 3.9, |_| {});
        c.beats = 2;
        c.sanitize();
        s.refresh(&c);
        let mut n = 0;
        s.advance(&mut c, 8.0, |_| n += 1);
        assert!(n > 4);
    }

    #[test]
    fn taps_average_and_reset() {
        let mut t = Tap::default();
        assert_eq!(t.tap(10.0), None);
        assert_eq!(t.tap(10.5), Some(120.0));
        assert_eq!(t.tap(11.0), Some(120.0));
        assert_eq!(t.tap(20.0), None);
    }

    #[test]
    fn every_rhythm_is_valid_and_round_trips() {
        for (k, _) in RHYTHMS {
            let mut c = Config::default();
            apply_rhythm(&mut c, k);
            let mut d = c.clone();
            d.sanitize();
            assert_eq!(c, d, "{k}");
            let s = serde_json::to_string(&c).unwrap();
            assert_eq!(serde_json::from_str::<Config>(&s).unwrap(), c);
        }
        assert!(serde_json::from_str::<Config>("{\"bpm\":90}").is_ok(), "old saves still load");
    }
}
