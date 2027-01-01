//! Glue between the page, the scheduler, the audio and the bird.
//!
//! Inputs carry the id of the setting they edit; buttons carry `data-a` (action)
//! and `data-v` (argument). One listener per event type serves the whole page.

use crate::audio::{Audio, SOUNDS};
use crate::dance;
use crate::engine::*;
use crate::fretboard::{self, Chord, Shape, Step};
use crate::math::{v, V3};
use crate::render::{Camera, Renderer};
use crate::music::{self, Player, Score};
use crate::rig::Pose;
use crate::touch::{self, Part, Touch};
use crate::tuner;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt::Write;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlCanvasElement, HtmlElement, HtmlInputElement, HtmlSelectElement, Window};

const STORE: &str = "parrotlet-metronome";

/// name, mode ("light", "dark" or "" to follow the device), ground colour, accent colour.
/// The stylesheet derives every shade from these two hues at fixed lightness, so no
/// theme, built in or custom, can glare or lose contrast.
const THEMES: [(&str, &str, &str, &str); 7] = [
    ("Auto", "", "", ""),
    ("Linen", "light", "#d9b79a", "#17766f"),
    ("Sage", "light", "#a9bf9d", "#8a5a2b"),
    ("Mist", "light", "#a9b9cc", "#3c62a8"),
    ("Dusk", "dark", "#8a5346", "#5fc4b8"),
    ("Forest", "dark", "#3f6b57", "#e0b27a"),
    ("Charcoal", "dark", "#505c70", "#8fb4ea"),
];

const PROGRESSIONS: [(&str, &str); 10] = [
    ("Am F C G", "Anthem: Am F C G"),
    ("Em C G D", "Power ballad: Em C G D"),
    ("Am G F E7", "Andalusian: Am G F E7"),
    ("Am Dm G C F Bm7b5 E7 Am", "Circle of fifths: Am Dm G C F Bm7b5 E7 Am"),
    ("Em D C B7", "Neoclassical: Em D C B7"),
    ("E5 G5 A5 C5", "Metal riff: E5 G5 A5 C5"),
    ("Dm7 G7 Cmaj7", "Jazz: Dm7 G7 Cmaj7"),
    ("Bm7b5 E7b9 Am", "Minor jazz: Bm7b5 E7b9 Am"),
    ("A7 D7 A7 E7", "Blues: A7 D7 A7 E7"),
    ("Am C#m Fm", "Key changes: Am C#m Fm"),
];
const ROOTS: [&str; 17] = ["A", "A#", "Bb", "B", "C", "C#", "Db", "D", "D#", "Eb", "E", "F", "F#", "Gb", "G", "G#", "Ab"];
const KINDS: [(&str, &str); 24] = [
    ("", "major"), ("m", "minor, m"), ("5", "power chord, 5"), ("7", "dominant, 7"), ("m7", "minor seventh, m7"), ("maj7", "major seventh, maj7"),
    ("sus2", "sus2"), ("sus4", "sus4"), ("add9", "add9"), ("6", "sixth, 6"), ("m6", "minor sixth, m6"), ("9", "ninth, 9"),
    ("m9", "minor ninth, m9"), ("maj9", "major ninth, maj9"), ("13", "thirteenth, 13"), ("dim", "diminished, dim"), ("dim7", "diminished seventh, dim7"), ("m7b5", "half-diminished, m7b5"),
    ("aug", "augmented, aug"), ("7b9", "7b9"), ("7#9", "7#9"), ("7#11", "7#11"), ("7alt", "altered, 7alt"), ("m(maj7)", "minor, major seventh, m(maj7)"),
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Theme {
    name: String,
    mode: String,
    ground: String,
    accent: String,
}
impl Default for Theme {
    fn default() -> Self {
        Theme { name: "Forest".into(), mode: "light".into(), ground: "#a9bf9d".into(), accent: "#17766f".into() }
    }
}

/// Settings that are not part of a metronome setup.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    master: f64,
    music: f64,
    pulse: bool,
    depth: f64,
    /// Index into `music::FAMILIES`, or -1 to play each piece on its own instrument.
    instrument: i32,
    shuffle: bool,
    session: f64,
    piece: usize,
    tone_hz: f64,
    tone_wave: String,
    tone_volume: f64,
    a4: f64,
    /// "auto", "fine" or "light".
    detail: String,
    /// The chord sequence as typed.
    chords: String,
    chords_repeat: bool,
    /// A key of `fretboard::ZONES`.
    neck: String,
    /// What the dots say: "notes", "fingers" or "degrees".
    dots: String,
}
impl Default for Prefs {
    fn default() -> Self {
        Prefs { master: 0.9, music: 0.7, pulse: true, depth: 0.5, instrument: -1, shuffle: false, session: 0.0, piece: 0, tone_hz: 440.0, tone_wave: "sine".into(), tone_volume: 0.5, a4: 440.0, detail: "auto".into(), chords: "Am F C G".into(), chords_repeat: true, neck: "any".into(), dots: "notes".into() }
    }
}
impl Prefs {
    fn sanitize(&mut self) {
        let d = Prefs::default();
        for (x, lo, hi, or) in [
            (&mut self.master, 0.0, 1.0, d.master),
            (&mut self.music, 0.0, 1.0, d.music),
            (&mut self.depth, 0.0, 1.0, d.depth),
            (&mut self.session, 0.0, 600.0, d.session),
            (&mut self.tone_hz, 20.0, 16000.0, d.tone_hz),
            (&mut self.tone_volume, 0.0, 1.0, d.tone_volume),
            (&mut self.a4, 400.0, 480.0, d.a4),
        ] {
            *x = if x.is_finite() { x.clamp(lo, hi) } else { or };
        }
        self.instrument = self.instrument.clamp(-1, music::FAMILIES.len() as i32 - 1);
    }
}

#[derive(Deserialize)]
struct Track {
    title: String,
    composer: String,
    opus: String,
    instruments: String,
    #[serde(default)]
    style: String,
    secs: u32,
    licence: String,
    by: String,
    url: String,
    notes: String,
}

/// Trades sharpness for smoothness when the device cannot keep up.
struct Pace {
    /// Frames still to ignore: the first ones are slow while shaders and buffers settle in.
    warm_up: u32,
    sharp: f64,
    time: f32,
    frames: u32,
    /// Sharpness and frame time before the last cut, while finding out whether it helped.
    before: Option<(f64, f32)>,
    settled: bool,
}
impl Default for Pace {
    fn default() -> Self {
        Pace { warm_up: 30, sharp: 1.0, time: 0.0, frames: 0, before: None, settled: false }
    }
}
impl Pace {
    fn step(&mut self, dt: f32) {
        if self.settled || dt <= 0.0 || dt > 1.0 {
            return;
        }
        if self.warm_up > 0 {
            self.warm_up -= 1;
            return;
        }
        self.time += dt;
        self.frames += 1;
        if self.frames < 45 && (self.frames < 8 || self.time < 2.0) {
            return;
        }
        let mean = self.time / self.frames as f32;
        (self.time, self.frames) = (0.0, 0);
        if let Some((sharp, was)) = self.before.take() {
            if mean > was * 0.93 {
                // No faster, so pixels are not the limit (a battery saver holding 30 fps, say).
                self.sharp = sharp;
                self.settled = true;
                return;
            }
        }
        if mean > 1.0 / 48.0 && self.sharp > 0.55 {
            self.before = Some((self.sharp, mean));
            self.sharp *= 0.82;
        }
    }
}

/// A piece being played. Sound is rendered in short chunks a little ahead of time.
struct Study {
    player: Player,
    bus: web_sys::GainNode,
    /// When the next chunk begins, on the audio clock.
    next: f64,
}

struct Mic {
    stream: web_sys::MediaStream,
    source: web_sys::MediaStreamAudioSourceNode,
    ear: web_sys::AnalyserNode,
    samples: Vec<f32>,
    recent: VecDeque<f64>,
    heard: f64,
    looked: f64,
}

fn clock(secs: f64) -> String {
    format!("{}:{:02}", secs as u64 / 60, secs as u64 % 60)
}

fn is_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    config: Config,
    prefs: Prefs,
    theme: Theme,
    presets: Vec<(String, Config)>,
}

struct Run {
    sched: Scheduler,
    queue: VecDeque<Event>,
    /// The last event whose moment has passed.
    current: Option<Event>,
    started: f64,
}

struct App {
    doc: Document,
    cfg: Config,
    presets: Vec<(String, Config)>,
    theme: Theme,
    ground: V3,
    audio: Option<Audio>,
    run: Option<Run>,
    tap: Tap,
    muted: bool,
    renderer: Option<Renderer>,
    pace: Pace,
    canvas: HtmlCanvasElement,
    cam: Camera,
    drag: Option<(f32, f32)>,
    touch: Touch,
    /// A press on the bird that becomes a poke if the pointer does not move away.
    pressed: Option<(Part, f32, f32)>,
    /// Distance to the finger while scratching.
    reach: f32,
    /// When a scratch started by the button ends.
    pet_until: f64,
    last_pose: Pose,
    prefs: Prefs,
    library: Vec<Track>,
    asked_library: bool,
    mode: String,
    search: String,
    composer: String,
    study: Option<Study>,
    session_end: Option<f64>,
    seeking: bool,
    dice: u32,
    mic: Option<Mic>,
    /// 0 standing about, 1 dancing; eased so that starting and stopping look natural.
    dancing: f32,
    last_dance: Pose,
    last_frame: f64,
    grid_shape: String,
    lit: Vec<Option<Element>>,
    lit_beat: Option<usize>,
    shown_bpm: f64,
    status: String,
    wake: Option<JsValue>,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn window() -> Window {
    web_sys::window().expect("runs in a browser")
}
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    // try_borrow: changing a control from code can fire its event while we hold the app.
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
fn options(items: &[(&str, &str)]) -> String {
    items.iter().fold(String::new(), |mut s, (k, n)| {
        let _ = write!(s, "<option value=\"{k}\">{n}</option>");
        s
    })
}
fn trim(x: f64) -> String {
    format!("{}", (x * 100.0).round() / 100.0)
}

impl App {
    fn el(&self, id: &str) -> Option<HtmlElement> {
        self.doc.get_element_by_id(id)?.dyn_into().ok()
    }
    fn text(&self, id: &str, s: &str) {
        if let Some(e) = self.el(id) {
            if e.text_content().as_deref() != Some(s) {
                e.set_text_content(Some(s));
            }
        }
    }
    fn html(&self, id: &str, s: &str) {
        if let Some(e) = self.el(id) {
            e.set_inner_html(s);
        }
    }
    fn set_value(&self, id: &str, s: &str) {
        let Some(e) = self.el(id) else { return };
        if let Some(i) = e.dyn_ref::<HtmlInputElement>() {
            if i.value() != s {
                i.set_value(s);
            }
        } else if let Some(i) = e.dyn_ref::<HtmlSelectElement>() {
            i.set_value(s);
        }
    }
    fn set_checked(&self, id: &str, on: bool) {
        if let Some(i) = self.el(id).and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
            i.set_checked(on);
        }
    }

    fn save(&self) {
        if let Ok(Some(s)) = window().local_storage() {
            let saved = Saved { config: self.cfg.clone(), presets: self.presets.clone(), theme: self.theme.clone(), prefs: self.prefs.clone() };
            if let Ok(json) = serde_json::to_string(&saved) {
                let _ = s.set_item(STORE, &json);
            }
        }
    }

    // ------------------------------------------------------------ scales

    fn draw_shapes(&self) {
        let (mut chords, bad) = fretboard::read(&self.prefs.chords);
        let extra = chords.len().saturating_sub(fretboard::MAX_CHORDS);
        chords.truncate(fretboard::MAX_CHORDS);
        let mut note = match chords.len() {
            0 => "Add a chord to begin. Names such as Am, F#m7b5, Cmaj7, E5, G7alt and D/F# all work.".to_string(),
            1 => "1 chord.".into(),
            n => format!("{n} chords."),
        };
        if !bad.is_empty() {
            let _ = write!(note, " Not a chord I know, so left out: {}.", bad.join(", "));
        }
        if extra > 0 {
            let _ = write!(note, " Only the first {} are used.", fretboard::MAX_CHORDS);
        }
        let steps = fretboard::plan(&chords, &self.prefs.neck, self.prefs.chords_repeat);
        let stuck: Vec<String> = steps.iter().enumerate().filter(|(_, s)| s.missed).map(|(i, _)| format!("{} ({})", i + 1, chords[i].name)).collect();
        if !stuck.is_empty() {
            let _ = write!(note, " No room on this part of the neck to go higher or lower as asked at chord {}.", stuck.join(", "));
        }
        self.text("chords_note", &note);
        self.draw_turns(&chords);
        let mut shapes: Vec<Shape> = vec![];
        for s in &steps {
            if !shapes.contains(&s.shape) {
                shapes.push(s.shape);
            }
        }
        // All diagrams show the same frets, so the eye can compare them, unless that would make them tiny.
        let low = shapes.iter().map(|s| s.lowest()).min().unwrap_or(1);
        let high = shapes.iter().map(|s| s.highest()).max().unwrap_or(1);
        let widest = shapes.iter().map(|s| s.highest() - s.lowest()).max().unwrap_or(0);
        let window = |s: &Shape| if high - low < 9 { (low, high) } else { (s.lowest(), (s.lowest() + widest).min(high)) };
        self.text("shapes_note", &match shapes.len() {
            0 => String::new(),
            1 if steps.len() == 1 => format!("One shape, frets {low} to {high}."),
            1 => format!("One shape covers every chord, frets {low} to {high}. Only the notes to land on change."),
            n => format!("{n} shapes to learn, all between frets {low} and {high}."),
        });

        let last = steps.len().saturating_sub(1);
        let before = |i: usize| if i > 0 { Some(i - 1) } else if self.prefs.chords_repeat && last > 0 { Some(last) } else { None };
        let mut cards: Vec<(usize, Vec<usize>)> = vec![];
        for i in 0..steps.len() {
            // A chord that comes back in the same way needs no second diagram.
            let same = |j: usize| {
                let change = |k: usize| before(k).map(|p| (steps[k].new_notes(&chords[k], &steps[p]), steps[p].shape.0[0][0]));
                chords[j].root == chords[i].root && chords[j].tones == chords[i].tones && steps[j] == steps[i] && change(j) == change(i)
            };
            match cards.iter_mut().find(|c| same(c.0)) {
                Some(c) => c.1.push(i + 1),
                None => cards.push((i, vec![i + 1])),
            }
        }
        let html = cards.iter().fold(String::new(), |mut s, (i, places)| {
            let (chord, step) = (&chords[*i], &steps[*i]);
            let from = before(*i).map(|p| &steps[p]);
            let fresh = from.map(|f| step.new_notes(chord, f)).unwrap_or_default();
            let change = match from {
                None => String::new(),
                Some(f) if f.scale == step.scale => format!(" Same notes as the {}.", if *i == 0 { "last chord" } else { "chord before" }),
                Some(_) => format!(" New here: {}.", fresh.join(", ")),
            };
            let shift = from.map_or(0, |f| step.shape.0[0][0] as i32 - f.shape.0[0][0] as i32);
            let shift = match shift {
                0 => String::new(),
                n => format!(" Move {} {} fret{}.", if n > 0 { "up" } else { "down" }, n.abs(), if n.abs() == 1 { "" } else { "s" }),
            };
            let (low, high) = window(&step.shape);
            let outside = if step.leaves_out(chord) { " One chord note lies outside this scale." } else { "" };
            let places = places.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ");
            let _ = write!(
                s,
                "<li><h3><b>{}</b>{}</h3><p class=\"hint\">Chord {places} of {}. Shape {} of {}, frets {} to {}.{shift}{change}{outside}</p><div class=\"neck\">{}</div><p class=\"hint\">Fingers from the thickest string: {}.</p></li>",
                escape(&chord.name), step.title(chord), steps.len(), step.number(), step.parent(chord), step.shape.lowest(), step.shape.highest(),
                self.neck(chord, step, from, low, high), step.shape.recipe()
            );
            s
        });
        self.html("shapes", &html);
    }

    /// A menu for every chord but the first: higher or lower than the one before it.
    fn draw_turns(&self, chords: &[Chord]) {
        // Rebuilding would drop keyboard focus; remember which menu had it.
        let focus = self.doc.active_element().map(|e| e.id()).filter(|i| i.starts_with("turn"));
        let menus = chords.iter().enumerate().skip(1).fold(String::new(), |mut s, (i, c)| {
            let choice = [(0, "Nearest"), (1, "Higher"), (-1, "Lower")]
                .map(|(t, n)| format!("<option value=\"{t}\"{}>{n}</option>", if t == c.turn { " selected" } else { "" }))
                .concat();
            let _ = write!(s, "<label><span>{}. <b>{}</b></span><select id=\"turn{i}\">{choice}</select></label>", i + 1, escape(&c.name));
            s
        });
        self.html("turns", &menus);
        if let Some(e) = self.el("turns_box") {
            let _ = e.toggle_attribute_with_force("hidden", menus.is_empty());
        }
        if let Some(e) = focus.and_then(|id| self.el(&id)) {
            let _ = e.focus();
        }
    }

    /// A fretboard diagram, thinnest string on top.
    fn neck(&self, chord: &Chord, step: &Step, from: Option<&Step>, low: u8, high: u8) -> String {
        const W: f64 = 46.0;
        const H: f64 = 32.0;
        let frets = (high - low + 1) as f64;
        let x = |fret: u8| 34.0 + ((fret - low) as f64 + 0.5) * W;
        let y = |string: usize| 20.0 + (5 - string) as f64 * H;
        let (right, bottom) = (34.0 + frets * W, y(0));
        let mut s = format!(
            "<svg viewBox=\"0 0 {} {}\" role=\"img\" aria-label=\"{} over {}, frets {} to {}\">",
            right + 6.0, bottom + 42.0, step.title(chord), escape(&chord.name), step.shape.lowest(), step.shape.highest()
        );
        for fret in low..=high {
            if [3, 5, 7, 9, 12, 15, 17, 19, 21].contains(&fret) {
                let _ = write!(s, "<rect class=\"mark\" x=\"{}\" y=\"{}\" width=\"{W}\" height=\"{}\"/>", x(fret) - W / 2.0, y(5), H * 5.0);
            }
            let _ = write!(s, "<text class=\"fret\" x=\"{}\" y=\"{}\">{fret}</text>", x(fret), bottom + 36.0);
        }
        for i in 0..=(high - low + 1) {
            let at = 34.0 + i as f64 * W;
            let _ = write!(s, "<line x1=\"{at}\" x2=\"{at}\" y1=\"{}\" y2=\"{bottom}\"/>", y(5));
        }
        for (string, row) in step.shape.0.iter().enumerate() {
            let at = y(string);
            let _ = write!(s, "<line x1=\"34\" x2=\"{right}\" y1=\"{at}\" y2=\"{at}\"/><text class=\"open\" x=\"12\" y=\"{}\">{}</text>", at + 5.0, ["E", "A", "D", "G", "B", "E"][string]);
            for (fret, finger) in row.iter().zip(Shape::fingers(row)) {
                let pitch = Shape::pitch(string, *fret);
                let above = (pitch + 12 - chord.root) % 12;
                let kind = if above == 0 { "root" } else if chord.tones.contains(&above) { "tone" } else { "" };
                let label = match self.prefs.dots.as_str() {
                    "fingers" => finger.to_string(),
                    "degrees" => step.degree(pitch).to_string(),
                    _ => step.name(chord, pitch),
                };
                let ring = if from.is_some_and(|f| !f.scale.has(pitch)) { format!("<circle class=\"ring\" cx=\"{}\" cy=\"{at}\" r=\"17\"/>", x(*fret)) } else { String::new() };
                let dot = if above == 0 {
                    format!("<rect x=\"{}\" y=\"{}\" width=\"26\" height=\"26\" rx=\"5\"/>", x(*fret) - 13.0, at - 13.0)
                } else {
                    format!("<circle cx=\"{}\" cy=\"{at}\" r=\"13\"/>", x(*fret))
                };
                let _ = write!(s, "<g class=\"{kind}\">{dot}{ring}<text x=\"{}\" y=\"{}\">{label}</text></g>", x(*fret), at + 5.0);
            }
        }
        s + "</svg>"
    }

    /// Replace the chord sequence, both as stored and as shown.
    fn set_chords(&mut self, text: String) {
        self.set_value("chords", &text);
        self.prefs.chords = text;
        self.draw_shapes();
        self.save();
    }

    // ------------------------------------------------------------ page

    fn fill_menus(&self) {
        self.html("rhythm", &format!("<option value=\"\">Load a rhythm</option>{}", options(&RHYTHMS)));
        self.html("sound", &options(&SOUNDS));
        self.html("dance", &options(&dance::MOVES));
        let notes = [("3360", "Whole"), ("2520", "Dotted half"), ("1680", "Half"), ("1260", "Dotted quarter"), ("840", "Quarter"), ("630", "Dotted eighth"), ("420", "Eighth"), ("210", "Sixteenth")];
        self.html("tempo_note", &options(&notes));
        let notes: String = (24..=108).map(|n| format!("<option value=\"{n}\">{}</option>", tuner::name(n))).collect();
        self.html("tone_note", &notes);
        let kinds: String = music::FAMILIES.iter().enumerate().map(|(i, n)| format!("<option value=\"{i}\">{n}</option>")).collect();
        let roots = ROOTS.map(|r| (r, r));
        self.html("chord_root", &options(&roots));
        self.html("chord_kind", &options(&KINDS));
        self.html("progression", &format!("<option value=\"\">Load a sequence</option>{}", options(&PROGRESSIONS)));
        self.html("neck", &options(&fretboard::ZONES.map(|z| (z.0, z.1))));
        self.set_value("chords", &self.prefs.chords);
        self.html("instrument", &format!("<option value=\"-1\">As written</option>{kinds}"));
    }

    /// Write the whole state to the page. Rebuilds the rhythm grid only when its shape changed.
    fn sync(&mut self) {
        let c = self.cfg.clone();
        for (id, x) in [
            ("bpm", c.bpm.round()),
            ("bpm_slider", c.bpm.min(300.0)),
            ("tempo_note", c.tempo_note),
            ("beats", c.beats as f64),
            ("unit", c.unit as f64),
            ("poly", c.poly as f64),
            ("swing", c.swing),
            ("volume", c.volume * 100.0),
            ("count_in", c.count_in as f64),
            ("ramp_step", c.ramp_step),
            ("ramp_bars", c.ramp_bars as f64),
            ("ramp_target", c.ramp_target),
            ("gap_play", c.gap_play as f64),
            ("gap_mute", c.gap_mute as f64),
            ("stop_minutes", c.stop_minutes),
            ("energy", c.energy * 100.0),
            ("offset_ms", c.offset_ms),
            ("master", self.prefs.master * 100.0),
            ("music", self.prefs.music * 100.0),
            ("depth", self.prefs.depth * 100.0),
            ("instrument", self.prefs.instrument as f64),
            ("session", self.prefs.session),
            ("tone_hz", self.prefs.tone_hz),
            ("tone_note", tuner::nearest(self.prefs.tone_hz, self.prefs.a4).0 as f64),
            ("tone_volume", self.prefs.tone_volume * 100.0),
            ("a4", self.prefs.a4),
        ] {
            self.set_value(id, &trim(x));
        }
        self.set_value("sound", &c.sound);
        self.set_value("dance", &c.dance);
        self.set_checked("ramp_on", c.ramp_on);
        self.set_checked("gap_on", c.gap_on);
        self.set_checked("flash", c.flash);
        self.text("tempo_name", tempo_name(c.bpm));
        self.text("swing_out", &if c.unit > 4 { "off in this meter".into() } else if c.swing <= 50.0 { "straight".into() } else { format!("{:.0}%", c.swing) });
        self.text("offset_out", &format!("{:+.0} ms", c.offset_ms));
        self.set_value("tone_wave", &self.prefs.tone_wave);
        self.set_value("detail", &self.prefs.detail);
        self.set_value("neck", &self.prefs.neck);
        self.set_value("dots", &self.prefs.dots);
        self.set_checked("chords_repeat", self.prefs.chords_repeat);
        self.set_checked("pulse", self.prefs.pulse);
        self.set_checked("shuffle", self.prefs.shuffle);
        for (id, x) in [("volume_out", c.volume), ("music_out", self.prefs.music), ("tone_out", self.prefs.tone_volume)] {
            self.text(id, &format!("{:.0}%", x * 100.0));
        }
        self.text("master_out", &if self.muted { "muted".into() } else { format!("{:.0}%", self.prefs.master * 100.0) });
        self.text("depth_out", &if self.prefs.pulse { format!("{:.0}%", self.prefs.depth * 100.0) } else { "off".into() });
        self.text("study_play", if self.study.is_some() { "Stop music" } else { "Play music" });
        self.text("tuner_toggle", if self.mic.is_some() { "Stop listening" } else { "Start listening" });
        self.text("energy_out", &format!("{:.0}%", c.energy * 100.0));
        self.text("mute", if self.muted { "Unmute" } else { "Mute" });
        let playing = self.run.is_some();
        self.text("play_label", if playing { "Stop" } else { "Start" });
        if let Some(b) = self.el("play") {
            let _ = b.class_list().toggle_with_force("playing", playing);
        }
        let tone = self.audio.as_ref().is_some_and(|a| a.tone_on());
        self.text("tone", if tone { "Stop tone" } else { "Play tone" });
        self.shown_bpm = c.bpm;

        let shape = format!("{:?}{:?}{}{}{}{}", c.accents, c.layers.iter().map(|l| (l.hear, l.see)).collect::<Vec<_>>(), c.beats, c.unit, c.poly, c.swing);
        if shape != self.grid_shape {
            self.grid_shape = shape;
            self.draw_grid();
        }
        for (i, l) in c.layers.iter().enumerate() {
            self.set_value(&format!("vol{i}"), &trim(l.volume * 100.0));
        }
        self.draw_presets();
    }

    fn draw_grid(&mut self) {
        // Rebuilding would drop keyboard focus; remember which control had it.
        let focus = self.doc.active_element().map(|e| e.id()).filter(|i| !i.is_empty());
        let c = &self.cfg;
        let pads: String = c.accents.iter().enumerate().fold(String::new(), |mut s, (i, a)| {
            let (n, a) = (i + 1, a.name());
            let _ = write!(s, "<button id=\"pad{i}\" class=\"pad {a}\" data-a=\"accent\" data-v=\"{i}\" aria-label=\"Beat {n}, {a}\" title=\"Beat {n}: {a}\"><i></i>{n}</button>");
            s
        });
        let bar = c.bar_ticks();
        let rows: String = LAYERS.iter().enumerate().fold(String::new(), |mut s, (i, def)| {
            let l = &c.layers[i];
            let strikes = c.strikes(i);
            let size = if strikes.len() > 64 { "tiny" } else if strikes.len() > 24 { "small" } else { "" };
            let dots = strikes.iter().enumerate().fold(String::new(), |mut d, (k, p)| {
                let _ = write!(d, "<i id=\"d{i}-{k}\" style=\"left:{:.3}%\"></i>", p / bar * 100.0);
                d
            });
            let name = if i == POLY { format!("{} across the bar", c.poly) } else { def.name.to_string() };
            let off = if l.hear || l.see { "" } else { " off" };
            let _ = write!(
                s,
                "<div class=\"row{off}\"><span>{name}</span>\
                 <button id=\"hear{i}\" data-a=\"hear\" data-v=\"{i}\" aria-pressed=\"{}\" aria-label=\"Hear: {name}\">Hear</button>\
                 <button id=\"see{i}\" data-a=\"see\" data-v=\"{i}\" aria-pressed=\"{}\" aria-label=\"See: {name}\">See</button>\
                 <div class=\"track {size}\"><div>{dots}</div></div>\
                 <input id=\"vol{i}\" type=\"range\" min=\"0\" max=\"100\" aria-label=\"Volume: {name}\" {}></div>",
                l.hear,
                l.see,
                if l.hear { "" } else { "disabled" }
            );
            s
        });
        self.html("pads", &pads);
        self.html("grid", &rows);
        self.lit = vec![None; LAYERS.len()];
        self.lit_beat = None;
        if let Some(e) = focus.and_then(|id| self.el(&id)) {
            let _ = e.focus();
        }
    }

    fn draw_presets(&self) {
        let list = self.presets.iter().enumerate().fold(String::new(), |mut s, (i, (name, c))| {
            let _ = write!(
                s,
                "<li><button data-a=\"load\" data-v=\"{i}\"><b>{}</b> <span>{:.0} BPM, {}/{}</span></button>\
                 <button data-a=\"forget\" data-v=\"{i}\" aria-label=\"Delete {}\">Delete</button></li>",
                escape(name), c.bpm, c.beats, c.unit, escape(name)
            );
            s
        });
        self.html("presets", if list.is_empty() { "<li class=\"none\">Nothing saved yet. Name the current setup to keep it.</li>" } else { &list });
    }

    /// Apply the chosen theme to the page and to the light bouncing up at the bird.
    fn dress(&mut self) {
        let custom = self.theme.name == "Custom";
        let (mode, ground, accent) = match THEMES.iter().find(|t| t.0 == self.theme.name) {
            Some(t) => (t.1.to_string(), t.2.to_string(), t.3.to_string()),
            None => (self.theme.mode.clone(), self.theme.ground.clone(), self.theme.accent.clone()),
        };
        if let Some(root) = self.doc.document_element().and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
            let _ = root.set_attribute("data-mode", &mode);
            for (k, x) in [("--ground", &ground), ("--accent", &accent)] {
                let _ = if is_hex(x) { root.style().set_property(k, x) } else { root.style().remove_property(k).map(|_| ()) };
            }
        }
        let rgb = u32::from_str_radix(if is_hex(&ground) { &ground[1..] } else { "b0907a" }, 16).unwrap_or(0);
        let f = |s: u32| ((rgb >> s & 255) as f32 / 255.0).powf(2.2);
        self.ground = v(f(16), f(8), f(0));

        let mut s = String::new();
        for (name, mode, ground, accent) in THEMES.iter().copied().chain([("Custom", "", self.theme.ground.as_str(), self.theme.accent.as_str())]) {
            let kind = match (name, mode) {
                ("Auto", _) => "follows device",
                ("Custom", _) => "your colours",
                (_, m) => m,
            };
            let colours = if is_hex(ground) && is_hex(accent) { format!("style=\"--g:{ground};--a:{accent}\"") } else { String::new() };
            let _ = write!(
                s,
                "<button id=\"theme-{name}\" class=\"swatch\" data-a=\"theme\" data-v=\"{name}\" aria-pressed=\"{}\"><i {colours}></i><b>{name}</b><small>{kind}</small></button>",
                name == self.theme.name
            );
        }
        self.html("themes", &s);
        if let Some(e) = self.el("custom_theme") {
            let _ = e.toggle_attribute_with_force("hidden", !custom);
        }
        self.set_value("theme_mode", &self.theme.mode);
        self.set_value("theme_ground", &self.theme.ground);
        self.set_value("theme_accent", &self.theme.accent);
    }

    // ------------------------------------------------------------ actions

    fn changed(&mut self) {
        self.cfg.sanitize();
        self.prefs.sanitize();
        let cfg = self.cfg.clone();
        if let Some(r) = &mut self.run {
            r.sched.refresh(&cfg);
        }
        if let Some(a) = &mut self.audio {
            let p = &self.prefs;
            a.set_master(if self.muted { 0.0 } else { p.master });
            a.set_volume(cfg.volume);
            a.set_music_volume(p.music);
            if a.tone_on() {
                let _ = a.play_tone(p.tone_hz, &p.tone_wave, p.tone_volume);
            }
        }
        self.sync();
        self.save();
    }

    /// Browsers only allow sound after a click or key press, so this is made on first use.
    fn wake_audio(&mut self) -> bool {
        if self.audio.is_none() {
            match Audio::new() {
                Ok(a) => self.audio = Some(a),
                Err(_) => {
                    self.text("status", "This browser would not open an audio output.");
                    return false;
                }
            }
        }
        if let Some(a) = &self.audio {
            let _ = a.ctx.resume();
            a.set_master(if self.muted { 0.0 } else { self.prefs.master });
            a.set_volume(self.cfg.volume);
            a.set_music_volume(self.prefs.music);
        }
        true
    }

    fn toggle(&mut self) {
        if self.run.is_some() {
            return self.stop();
        }
        if !self.wake_audio() {
            return;
        }
        self.hush();
        let Some(a) = &self.audio else { return };
        let start = a.now() + 0.12;
        self.run = Some(Run { sched: Scheduler::new(&self.cfg, start), queue: VecDeque::new(), current: None, started: start });
        self.tick();
        self.sync();
        self.keep_awake(true);
    }

    fn stop(&mut self) {
        self.run = None;
        if let Some(a) = &mut self.audio {
            let _ = a.silence();
        }
        self.unlight();
        if self.study.is_none() {
            self.keep_awake(false);
        }
        self.sync();
        self.save();
    }

    /// Keep the screen on while playing, where the browser can.
    fn keep_awake(&mut self, on: bool) {
        let get = |o: &JsValue, k: &str| js_sys::Reflect::get(o, &k.into()).ok().filter(|x| !x.is_undefined() && !x.is_null());
        if !on {
            if let Some(p) = self.wake.take() {
                let release = Closure::once_into_js(move |lock: JsValue| {
                    if let Some(f) = js_sys::Reflect::get(&lock, &"release".into()).ok().and_then(|f| f.dyn_into::<js_sys::Function>().ok()) {
                        let _ = f.call0(&lock);
                    }
                });
                if let Some(then) = get(&p, "then").and_then(|f| f.dyn_into::<js_sys::Function>().ok()) {
                    let _ = then.call2(&p, &release, &js_sys::Function::new_no_args(""));
                }
            }
            return;
        }
        let nav: JsValue = match get(&window(), "navigator") {
            Some(n) => n,
            None => return,
        };
        let Some(lock) = get(&nav, "wakeLock") else { return };
        let Some(f) = get(&lock, "request").and_then(|f| f.dyn_into::<js_sys::Function>().ok()) else { return };
        if let Ok(p) = f.call1(&lock, &"screen".into()) {
            // A refusal is fine; just do not let it surface as an unhandled rejection.
            if let Some(catch) = get(&p, "catch").and_then(|f| f.dyn_into::<js_sys::Function>().ok()) {
                let _ = catch.call1(&p, &js_sys::Function::new_no_args(""));
            }
            self.wake = Some(p);
        }
    }

    fn click(&mut self, action: &str, arg: &str) {
        let n: usize = arg.parse().unwrap_or(0);
        match action {
            "play" => return self.toggle(),
            "tap" => {
                if let Some(bpm) = self.tap.tap(window().performance().map_or(0.0, |p| p.now()) / 1000.0) {
                    self.cfg.bpm = bpm;
                }
            }
            "bpm" => self.cfg.bpm = (self.cfg.bpm + arg.parse::<f64>().unwrap_or(0.0)).round(),
            "times" => self.cfg.bpm *= arg.parse::<f64>().unwrap_or(1.0),
            "mute" => self.muted = !self.muted,
            "accent" if n < self.cfg.accents.len() => self.cfg.accents[n] = self.cfg.accents[n].next(),
            "hear" if n < LAYERS.len() => self.cfg.layers[n].hear ^= true,
            "see" if n < LAYERS.len() => self.cfg.layers[n].see ^= true,
            "tone" => {
                if self.wake_audio() {
                    if let Some(a) = &mut self.audio {
                        if a.tone_on() {
                            a.stop_tone();
                        } else {
                            let _ = a.play_tone(self.prefs.tone_hz, &self.prefs.tone_wave, self.prefs.tone_volume);
                        }
                    }
                }
            }
            "tuner" => return self.toggle_mic(),
            "tab" => return self.show_tab(arg),
            "chord_add" => {
                let picked = |id| self.el(id).and_then(|e| e.dyn_into::<HtmlSelectElement>().ok()).map(|s| s.value()).unwrap_or_default();
                let text = format!("{} {}{}", self.prefs.chords.trim(), picked("chord_root"), picked("chord_kind"));
                return self.set_chords(text.trim().into());
            }
            "chord_undo" => {
                let text = self.prefs.chords.trim().rsplit_once(char::is_whitespace).map_or("", |t| t.0).trim().to_string();
                return self.set_chords(text);
            }
            "chord_clear" => return self.set_chords(String::new()),
            "study" => return self.toggle_study(),
            "piece" => {
                self.prefs.piece = n;
                return self.play_piece(0.0);
            }
            "skip" => return self.skip(arg == "-1"),
            "random" => return self.random_piece(),
            "pet" => {
                self.pet_until = self.last_frame + 2.6;
                self.touch.scratch(v(0.17, 1.28, 0.13));
                return;
            }
            "save" => {
                let typed = self.el("preset_name").and_then(|e| e.dyn_into::<HtmlInputElement>().ok());
                let name = typed.as_ref().map(|i| i.value().trim().to_string()).unwrap_or_default();
                let name = if name.is_empty() { format!("{} at {:.0}", tempo_name(self.cfg.bpm), self.cfg.bpm) } else { name };
                match self.presets.iter_mut().find(|p| p.0 == name) {
                    Some(p) => p.1 = self.cfg.clone(),
                    None => self.presets.push((name, self.cfg.clone())),
                }
                if let Some(i) = typed {
                    i.set_value("");
                }
            }
            "load" if n < self.presets.len() => self.cfg = self.presets[n].1.clone(),
            "forget" if n < self.presets.len() => {
                self.presets.remove(n);
            }
            "theme" => {
                // Start a custom theme from the one it replaces.
                if let (true, Some(t)) = (arg == "Custom", THEMES.iter().find(|t| t.0 == self.theme.name && !t.1.is_empty())) {
                    (self.theme.mode, self.theme.ground, self.theme.accent) = (t.1.into(), t.2.into(), t.3.into());
                }
                self.theme.name = arg.into();
                self.dress();
                if let Some(e) = self.el(&format!("theme-{arg}")) {
                    let _ = e.focus();
                }
            }
            "reset" => self.cfg = Config::default(),
            "view" => self.cam = Camera { yaw: 0.6, pitch: 0.07, zoom: 1.0 },
            _ => return,
        }
        self.changed();
    }

    fn input(&mut self, id: &str, value: &str, checked: bool) {
        if let Some(part) = id.strip_prefix("theme_") {
            match part {
                "mode" if value == "light" || value == "dark" => self.theme.mode = value.into(),
                "ground" if is_hex(value) => self.theme.ground = value.into(),
                "accent" if is_hex(value) => self.theme.accent = value.into(),
                _ => return,
            }
            self.dress();
            return self.save();
        }
        if let Some(i) = id.strip_prefix("turn").and_then(|i| i.parse::<usize>().ok()) {
            return self.set_chords(fretboard::set_turn(&self.prefs.chords, i, value.parse().unwrap_or(0)));
        }
        match id {
            "chords" => self.prefs.chords = value.into(),
            "neck" => self.prefs.neck = value.into(),
            "dots" => self.prefs.dots = value.into(),
            "chords_repeat" => self.prefs.chords_repeat = checked,
            "progression" => {
                self.set_value("progression", "");
                if !value.is_empty() {
                    self.set_chords(value.into());
                }
                return;
            }
            _ => {}
        }
        if matches!(id, "chords" | "neck" | "dots" | "chords_repeat") {
            self.draw_shapes();
            return self.save();
        }
        let c = &mut self.cfg;
        if let Some(i) = id.strip_prefix("vol").and_then(|i| i.parse::<usize>().ok()) {
            if let (Some(l), Ok(x)) = (c.layers.get_mut(i), value.parse::<f64>()) {
                l.volume = x / 100.0;
            }
            return self.changed();
        }
        match id {
            "pulse" => self.prefs.pulse = checked,
            "shuffle" => self.prefs.shuffle = checked,
            "tone_wave" => self.prefs.tone_wave = value.into(),
            "detail" => {
                if self.prefs.detail != value {
                    self.prefs.detail = value.into();
                    let _ = grow();
                }
            }
            "search" => {
                self.search = value.to_lowercase();
                return self.draw_library();
            }
            "composer" => {
                self.composer = value.into();
                return self.draw_library();
            }
            "sound" => c.sound = value.into(),
            "dance" => c.dance = value.into(),
            "ramp_on" => c.ramp_on = checked,
            "gap_on" => c.gap_on = checked,
            "flash" => c.flash = checked,
            "rhythm" => {
                if !value.is_empty() {
                    apply_rhythm(c, value);
                }
                self.set_value("rhythm", "");
            }
            _ => {
                let Ok(x) = value.parse::<f64>() else { return self.sync() };
                let whole = x.round().max(0.0);
                match id {
                    "bpm" | "bpm_slider" => c.bpm = x,
                    "tempo_note" => c.tempo_note = x,
                    "beats" => {
                        let n = (whole as usize).clamp(1, 16);
                        c.accents.resize(n, Accent::Normal);
                        c.beats = n;
                    }
                    "unit" => c.set_unit(if [2, 4, 8, 16].contains(&(whole as usize)) { whole as usize } else { 4 }),
                    "poly" => c.poly = whole as usize,
                    "swing" => c.swing = x,
                    "volume" => c.volume = x / 100.0,
                    "master" => {
                        self.prefs.master = x / 100.0;
                        self.muted = false;
                    }
                    "music" => self.prefs.music = x / 100.0,
                    "depth" => self.prefs.depth = x / 100.0,
                    "instrument" => self.prefs.instrument = x as i32,
                    "session" => {
                        self.prefs.session = x;
                        self.session_end = None; // counted afresh from now
                    }
                    "seek" => {
                        self.seeking = false;
                        return self.seek(x);
                    }
                    "a4" => {
                        // Keep the same note sounding at the new pitch standard.
                        let old = self.prefs.a4;
                        self.prefs.a4 = x.clamp(400.0, 480.0);
                        self.prefs.tone_hz *= self.prefs.a4 / old;
                    }
                    "tone_hz" => self.prefs.tone_hz = x,
                    "tone_note" => self.prefs.tone_hz = self.prefs.a4 * 2f64.powf((x - 69.0) / 12.0),
                    "tone_volume" => self.prefs.tone_volume = x / 100.0,
                    "count_in" => c.count_in = whole as u32,
                    "ramp_step" => c.ramp_step = x,
                    "ramp_bars" => c.ramp_bars = whole as u32,
                    "ramp_target" => c.ramp_target = x,
                    "gap_play" => c.gap_play = whole as u32,
                    "gap_mute" => c.gap_mute = whole as u32,
                    "stop_minutes" => c.stop_minutes = x,
                    "energy" => c.energy = x / 100.0,
                    "offset_ms" => c.offset_ms = x,
                    _ => return,
                }
            }
        }
        self.changed();
    }

    // ------------------------------------------------------------ time

    // ------------------------------------------------------------ study mode

    fn show_tab(&mut self, name: &str) {
        for t in ["metronome", "study", "scales", "tuner", "look"] {
            if let Some(e) = self.el(&format!("tab-{t}")) {
                let _ = e.toggle_attribute_with_force("hidden", t != name);
            }
            if let Some(e) = self.el(&format!("to-{t}")) {
                let _ = e.set_attribute("aria-selected", if t == name { "true" } else { "false" });
            }
        }
        if let Some(p) = self.el("panel") {
            p.set_scroll_top(0);
        }
        // Phones show a smaller player on the other tabs: see the end of style.css.
        if let Some(root) = self.doc.document_element() {
            let _ = root.set_attribute("data-tab", name);
        }
        window().scroll_to_with_x_and_y(0.0, 0.0);
        if name == "study" {
            self.ask_library();
        }
        if name == "scales" {
            self.draw_shapes();
        }
        // Metronome, study and tuner are activities, and changing activity stops the last one.
        // The scales are practised along with the sound, and the bird-and-theme tab is only settings.
        if !matches!(name, "look" | "scales") && name != self.mode {
            self.mode = name.into();
            self.hush();
            self.sync();
        }
    }

    /// Stop everything that sounds or listens.
    fn hush(&mut self) {
        if self.run.is_some() {
            self.stop();
        }
        if self.study.is_some() {
            self.stop_study();
        }
        if let Some(a) = &mut self.audio {
            a.stop_tone();
        }
        if self.mic.is_some() {
            self.toggle_mic();
        }
    }

    fn ask_library(&mut self) {
        if self.asked_library {
            return;
        }
        self.asked_library = true;
        self.text("library_note", "Loading the library");
        wasm_bindgen_futures::spawn_local(async {
            let got = async {
                let r = wasm_bindgen_futures::JsFuture::from(window().fetch_with_str("music.json")).await?;
                let r: web_sys::Response = r.dyn_into()?;
                if !r.ok() {
                    return Err(JsValue::from("the library is missing"));
                }
                let text = wasm_bindgen_futures::JsFuture::from(r.text()?).await?.as_string().unwrap_or_default();
                serde_json::from_str::<Vec<Track>>(&text).map_err(|e| JsValue::from(e.to_string()))
            }
            .await;
            with(|a| match got {
                Ok(list) => {
                    a.library = list;
                    a.prefs.piece = a.prefs.piece.min(a.library.len().saturating_sub(1));
                    let mut names: Vec<&str> = a.library.iter().map(|t| t.composer.as_str()).collect();
                    names.sort_by_key(|n| n.rsplit(' ').next().unwrap_or(n).to_string());
                    names.dedup();
                    let menu: String = names.iter().map(|n| format!("<option value=\"{0}\">{0}</option>", escape(n))).collect();
                    a.html("composer", &format!("<option value=\"\">All composers</option>{menu}"));
                    a.draw_library();
                }
                Err(e) => {
                    web_sys::console::error_1(&e);
                    a.asked_library = false;
                    a.text("library_note", "The library could not be loaded. Open this tab again to retry.");
                }
            });
        });
    }

    /// Does a piece pass the search box and the composer menu?
    fn listed(&self, t: &Track) -> bool {
        let words = format!("{} {} {} {} {}", t.title, t.composer, t.opus, t.instruments, t.style).to_lowercase();
        (self.composer.is_empty() || t.composer == self.composer) && self.search.split_whitespace().all(|w| words.contains(w))
    }

    fn roll(&mut self, n: usize) -> usize {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 17;
        self.dice ^= self.dice << 5;
        self.dice as usize % n
    }

    /// Play a piece picked at random from those the library is showing.
    fn random_piece(&mut self) {
        let mut from: Vec<usize> = (0..self.library.len()).filter(|&i| self.listed(&self.library[i])).collect();
        if from.len() > 1 {
            from.retain(|&i| i != self.prefs.piece);
        }
        if from.is_empty() {
            return self.text("library_note", "No piece matches the search, so there is nothing to pick from.");
        }
        self.prefs.piece = from[self.roll(from.len())];
        self.play_piece(0.0);
    }

    fn draw_library(&self) {
        let mut shown = 0;
        let rows = self.library.iter().enumerate().fold(String::new(), |mut s, (i, t)| {
            if !self.listed(t) {
                return s;
            }
            shown += 1;
            let now = if i == self.prefs.piece { " aria-current=\"true\"" } else { "" };
            let _ = write!(
                s,
                "<li><button id=\"piece{i}\" data-a=\"piece\" data-v=\"{i}\"{now}><b>{}</b><span>{}, {}</span><time>{}</time></button></li>",
                escape(&t.title), escape(&t.composer), escape(&t.instruments), clock(t.secs as f64)
            );
            s
        });
        self.html("library", &rows);
        let hours = self.library.iter().map(|t| t.secs as f64).sum::<f64>() / 3600.0;
        self.text("library_note", &format!("{shown} of {} pieces, {hours:.0} hours in all", self.library.len()));
        if let Some(t) = self.library.get(self.prefs.piece) {
            self.text("now_title", &t.title);
            let opus = if t.opus.is_empty() { String::new() } else { format!(", {}", t.opus) };
            self.text("now_by", &format!("{}{opus}", t.composer));
            let who = if t.by.is_empty() { "a Mutopia volunteer".into() } else { escape(&t.by) };
            let source = if t.url.contains("mutopiaproject.org") {
                "Mutopia Project"
            } else {
                "project source"
            };
            self.html("now_credit", &format!("Edition by {who}, <a href=\"{}\" target=\"_blank\" rel=\"noopener\">{source}</a>, {}", escape(&t.url), escape(&t.licence)));
        }
    }

    fn toggle_study(&mut self) {
        if self.study.is_some() {
            self.stop_study();
            self.sync();
        } else {
            self.play_piece(0.0);
        }
    }

    fn stop_study(&mut self) {
        if let Some(s) = self.study.take() {
            let _ = s.bus.disconnect();
        }
        self.session_end = None;
        if self.run.is_none() {
            self.keep_awake(false);
        }
    }

    fn play_piece(&mut self, from: f64) {
        if self.library.is_empty() || !self.wake_audio() {
            return;
        }
        let ends = self.session_end;
        self.hush();
        let Some(score) = self.library.get(self.prefs.piece).and_then(|t| Score::unpack(&music::base64(&t.notes)?)) else {
            return self.text("library_note", "That piece could not be read.");
        };
        let Some(a) = &self.audio else { return };
        let Ok(bus) = a.music_bus() else { return };
        let mut player = Player::new(score, a.ctx.sample_rate());
        player.seek(from);
        self.session_end = ends;
        self.study = Some(Study { player, bus, next: a.now() + 0.1 });
        self.pump();
        self.draw_library();
        self.sync();
        self.save();
        self.keep_awake(true);
    }

    fn seek(&mut self, percent: f64) {
        if let Some(t) = self.library.get(self.prefs.piece) {
            let at = t.secs as f64 * percent / 100.0;
            self.play_piece(at);
        }
    }

    fn skip(&mut self, back: bool) {
        let n = self.library.len();
        if n == 0 {
            return;
        }
        let i = self.prefs.piece;
        self.prefs.piece = if back {
            (i + n - 1) % n
        } else if self.prefs.shuffle && n > 1 {
            (i + 1 + self.roll(n - 1)) % n
        } else {
            (i + 1) % n
        };
        self.play_piece(0.0);
    }

    /// Render and queue music until enough is waiting.
    fn pump(&mut self) {
        let (Some(a), Some(s)) = (&self.audio, &mut self.study) else { return };
        let now = a.now();
        if self.prefs.session > 0.0 {
            let end = *self.session_end.get_or_insert(now + self.prefs.session * 60.0);
            if now >= end {
                self.stop_study();
                self.sync();
                self.text("library_note", "Session finished. Time for a break.");
                return;
            }
        }
        let ahead = if self.doc.hidden() { 3.0 } else { 0.6 };
        let depth = if self.prefs.pulse { self.prefs.depth as f32 } else { 0.0 };
        let instrument = u8::try_from(self.prefs.instrument).ok();
        if s.next < now {
            s.next = now + 0.05;
        }
        let rate = a.ctx.sample_rate();
        let n = (rate * 0.2) as usize;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        while s.next < now + ahead && !s.player.finished() {
            s.player.render(&mut l, &mut r, depth, instrument);
            if a.play_chunk(&s.bus, &l, &r, s.next).is_err() {
                break;
            }
            s.next += n as f64 / rate as f64;
        }
        if s.player.finished() && s.next <= now + 0.1 {
            self.skip(false);
        }
    }

    // ------------------------------------------------------------ tuner

    fn toggle_mic(&mut self) {
        if let Some(m) = self.mic.take() {
            let _ = m.source.disconnect();
            for t in m.stream.get_tracks().iter() {
                if let Ok(t) = t.dyn_into::<web_sys::MediaStreamTrack>() {
                    t.stop();
                }
            }
            self.text("tuner_note", "Stopped. The microphone is off.");
            return self.sync();
        }
        if !self.wake_audio() {
            return;
        }
        // Absent on plain http pages other than localhost.
        let devices = js_sys::Reflect::get(&window().navigator(), &"mediaDevices".into()).ok().and_then(|d| d.dyn_into::<web_sys::MediaDevices>().ok());
        let Some(devices) = devices else {
            return self.text("tuner_note", "This page may not use the microphone. Open the app over https or on localhost.");
        };
        let audio = js_sys::Object::new();
        for k in ["echoCancellation", "noiseSuppression", "autoGainControl"] {
            let _ = js_sys::Reflect::set(&audio, &k.into(), &false.into());
        }
        let want = web_sys::MediaStreamConstraints::new();
        want.set_audio(&audio);
        let Ok(asked) = devices.get_user_media_with_constraints(&want) else { return };
        self.text("tuner_note", "Waiting for permission to use the microphone");
        wasm_bindgen_futures::spawn_local(async move {
            let got = wasm_bindgen_futures::JsFuture::from(asked).await;
            with(|a| {
                let opened = got.and_then(|s| s.dyn_into::<web_sys::MediaStream>()).and_then(|stream| {
                    let ctx = &a.audio.as_ref().ok_or("no audio")?.ctx;
                    let (source, ear) = (ctx.create_media_stream_source(&stream)?, ctx.create_analyser()?);
                    ear.set_fft_size(4096);
                    source.connect_with_audio_node(&ear)?;
                    Ok(Mic { stream, source, ear, samples: vec![0.0; 4096], recent: VecDeque::new(), heard: 0.0, looked: 0.0 })
                });
                match opened {
                    Ok(m) => {
                        a.mic = Some(m);
                        a.text("tuner_note", "Listening. Play or sing one steady note. Nothing is recorded or sent.");
                        a.sync();
                    }
                    Err(_) => a.text("tuner_note", "No microphone: it was refused, or none is connected."),
                }
            });
        });
    }

    fn listen_for_pitch(&mut self, t: f64) {
        let (Some(m), Some(a)) = (&mut self.mic, &self.audio) else { return };
        if t - m.looked < 0.07 {
            return;
        }
        m.looked = t;
        m.ear.get_float_time_domain_data(&mut m.samples);
        match tuner::pitch(&m.samples, a.ctx.sample_rate()) {
            Some((hz, _)) => {
                let hz = hz as f64;
                // A new note: forget the old one rather than sliding to it.
                if m.recent.back().is_some_and(|l| (hz / l).log2().abs() > 0.04) {
                    m.recent.clear();
                }
                m.recent.push_back(hz);
                if m.recent.len() > 5 {
                    m.recent.pop_front();
                }
                m.heard = t;
            }
            None if t - m.heard > 1.5 => m.recent.clear(),
            None => return,
        }
        let mut sorted: Vec<f64> = m.recent.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let Some(&hz) = sorted.get(sorted.len() / 2) else {
            self.text("tune_note", "–");
            self.text("tune_cents", "Nothing heard");
            return;
        };
        let (note, cents) = tuner::nearest(hz, self.prefs.a4);
        self.text("tune_note", &tuner::name(note));
        let word = if cents.abs() < 3.0 { "in tune" } else if cents < 0.0 { "flat: raise it" } else { "sharp: lower it" };
        self.text("tune_cents", &format!("{hz:.1} Hz, {cents:+.0} cents, {word}"));
        if let Some(d) = self.el("dial") {
            let _ = d.style().set_property("--at", &format!("{:.1}%", 50.0 + cents));
            let _ = d.class_list().toggle_with_force("good", cents.abs() < 3.0);
        }
    }

    /// Runs every 25 ms: schedule whatever falls inside the look-ahead window.
    fn tick(&mut self) {
        self.pump();
        let (Some(a), Some(r)) = (&self.audio, &mut self.run) else { return };
        let now = a.now();
        // Hidden tabs get timers only about once a second, so look further ahead there.
        let ahead = if self.doc.hidden() { 2.2 } else { 0.12 };
        r.sched.catch_up(&self.cfg, now);
        let (played, mut events) = (self.cfg.clone(), vec![]);
        r.sched.advance(&mut self.cfg, now + ahead, |e| events.push(e));
        for e in events {
            let _ = a.play(&played, &e);
            r.queue.push_back(e);
        }
        if self.cfg.stop_minutes > 0.0 && now - r.started >= self.cfg.stop_minutes * 60.0 {
            self.stop();
            self.status = "Practice time is up.".into();
            self.text("status", "Practice time is up.");
        }
    }

    fn unlight(&mut self) {
        for e in self.lit.iter_mut().filter_map(|e| e.take()) {
            let _ = e.class_list().remove_1("on");
        }
        if let Some(b) = self.lit_beat.take() {
            if let Some(e) = self.el(&format!("pad{b}")) {
                let _ = e.class_list().remove_1("on");
            }
        }
        if let Some(e) = self.el("flash_sheet") {
            let _ = e.style().set_property("opacity", "0");
        }
        self.text("count", "");
    }

    fn light(&mut self, e: &Event) {
        if e.at.on_beat && self.lit_beat != Some(e.at.beat) {
            if let Some(p) = self.lit_beat.and_then(|b| self.el(&format!("pad{b}"))) {
                let _ = p.class_list().remove_1("on");
            }
            if let Some(p) = self.el(&format!("pad{}", e.at.beat)) {
                let _ = p.class_list().add_1("on");
            }
            self.lit_beat = Some(e.at.beat);
        }
        for i in 0..LAYERS.len() {
            if e.at.seen >> i & 1 == 0 || !self.cfg.layers[i].see {
                continue;
            }
            if let Some(old) = self.lit[i].take() {
                let _ = old.class_list().remove_1("on");
            }
            if e.bar < 0 || e.gap {
                continue;
            }
            let k = self.cfg.strikes(i).iter().position(|p| (p - e.at.pos).abs() < 0.01);
            if let Some(d) = k.and_then(|k| self.doc.get_element_by_id(&format!("d{i}-{k}"))) {
                let _ = d.class_list().add_1("on");
                self.lit[i] = Some(d);
            }
        }
    }

    fn frame(&mut self, ms: f64) {
        let t = ms / 1000.0;
        let gap = (t - self.last_frame) as f32;
        let dt = gap.clamp(0.0, 0.1);
        self.last_frame = t;

        // What is being heard right now, not what was last scheduled.
        let heard_now = self.audio.as_ref().map_or(0.0, |a| a.now() - a.latency() - self.cfg.offset_ms / 1000.0);
        let mut due = vec![];
        if let Some(r) = &mut self.run {
            while r.queue.front().is_some_and(|e| e.time <= heard_now) {
                due.extend(r.queue.pop_front());
            }
        }
        for e in due {
            self.light(&e);
            if let Some(r) = &mut self.run {
                r.current = Some(e);
            }
        }

        let mut active = false;
        let mut flash = 0.0;
        if let Some((e, started)) = self.run.as_ref().and_then(|r| r.current.map(|e| (e, r.started))) {
            let pos = (e.at.pos + (heard_now - e.time).max(0.0) / e.secs_per_tick).min(self.cfg.bar_ticks() - 1e-3);
            active = e.bar >= 0 && !e.gap;
            if active {
                self.last_dance = dance::dance(&self.cfg, e.bar, pos);
            }
            let beat = e.at.beat + 1;
            let secs = (heard_now - started).max(0.0) as u64;
            let status = if e.bar < 0 {
                "Counting in".to_string()
            } else if e.gap {
                format!("Bar {}, silent: keep the time yourself", e.bar + 1)
            } else {
                format!("Bar {}, {}:{:02}", e.bar + 1, secs / 60, secs % 60)
            };
            if status != self.status {
                self.text("status", &status);
                self.status = status;
            }
            self.text("count", &if e.bar < 0 { beat.to_string() } else { String::new() });
            // Only strong beats flash, and never faster than twice a second.
            if self.cfg.flash && active && e.accent == Accent::Strong && self.cfg.bar_ticks() * e.secs_per_tick > 0.5 {
                let into = pos - (e.at.beat as f64) * self.cfg.unit_ticks();
                let alone = self.cfg.unit_ticks() * e.secs_per_tick >= 0.5 || e.at.beat == 0;
                if alone {
                    flash = (1.0 - into * e.secs_per_tick / 0.16).clamp(0.0, 1.0) * 0.5;
                }
            }
        } else if self.run.is_none() && !self.status.starts_with("Practice") && self.status != "Ready" {
            self.status = "Ready".into();
            self.text("status", "Press Start or the space bar");
        }
        if let (true, Some(f)) = (self.cfg.flash, self.el("flash_sheet")) {
            let _ = f.style().set_property("opacity", &format!("{flash:.2}"));
        }
        if (self.cfg.bpm - self.shown_bpm).abs() > 1e-9 {
            self.sync(); // the speed trainer moved the tempo
        }

        self.listen_for_pitch(t);
        let playing = self.audio.as_ref().zip(self.study.as_ref()).map(|(a, s)| (s.player.position() - (s.next - a.now()) - a.latency(), &s.player));
        if let Some((at, player)) = playing {
            let at = at.clamp(0.0, player.score.secs);
            if self.run.is_none() {
                // With no metronome running, the bird moves gently to the music.
                let spq = player.score.secs_per_quarter(at);
                let mut c = Config { bpm: 60.0 / spq, energy: self.cfg.energy * 0.5, dance: self.cfg.dance.clone(), ..Config::default() };
                c.layers[5].see = false;
                let q = player.score.quarters(at);
                self.last_dance = dance::dance(&c, (q / 4.0) as i64, (q % 4.0) * WHOLE / 4.0);
                active = true;
            }
            self.text("now_time", &format!("{} of {}", clock(at), clock(player.score.secs)));
            if !self.seeking {
                self.set_value("seek", &format!("{:.1}", at / player.score.secs * 100.0));
            }
        }

        if self.pet_until > 0.0 && t > self.pet_until {
            self.pet_until = 0.0;
            self.touch.release();
        }
        self.touch.step(dt);
        let goal = if active { 1.0 } else { 0.0 };
        self.dancing += (goal - self.dancing) * (1.0 - (-dt * 9.0).exp());
        let Some(r) = &self.renderer else { return };
        if self.canvas.get_bounding_client_rect().bottom() <= 0.0 {
            return; // scrolled out of sight
        }
        self.pace.step(gap);
        let (w, h) = (self.canvas.client_width() as f64, self.canvas.client_height() as f64);
        let dpr = window().device_pixel_ratio().clamp(1.0, if r.fine { 2.0 } else { 1.5 }) * self.pace.sharp;
        let size = ((w * dpr) as u32, (h * dpr) as u32);
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        if (self.canvas.width(), self.canvas.height()) != size {
            self.canvas.set_width(size.0);
            self.canvas.set_height(size.1);
        }
        let idle = dance::idle((t % 3600.0) as f32);
        let mut pose = idle.mix(self.last_dance.add(idle.scaled(0.25)), self.dancing);
        pose.blink = dance::blink((t % 3600.0) as f32);
        let pose = self.touch.apply(self.touch.watch(pose, 1.0 - self.dancing).limited()).limited();
        self.last_pose = pose;
        r.draw(&pose, &self.cam, (size.0 as i32, size.1 as i32), self.ground);
    }

    fn pointer(&mut self, e: &web_sys::PointerEvent) {
        let Some(r) = &self.renderer else { return };
        let (x, y) = (e.client_x() as f32, e.client_y() as f32);
        let b = self.canvas.get_bounding_client_rect();
        let (w, h) = (b.width().max(1.0) as f32, b.height().max(1.0) as f32);
        let (sx, sy) = ((x - b.left() as f32) / w * 2.0 - 1.0, 1.0 - (y - b.top() as f32) / h * 2.0);
        let (eye, dir) = self.cam.ray(w / h, sx, sy);
        match e.type_().as_str() {
            "pointerdown" => match touch::hit(&r.rig, &self.last_pose, eye, dir) {
                Some((Part::Head, at)) => {
                    self.reach = (at - eye).len();
                    self.pet_until = 0.0;
                    self.touch.scratch(at);
                }
                other => {
                    self.pressed = other.map(|(part, _)| (part, x, y));
                    self.drag = Some((x, y));
                }
            },
            "pointermove" => {
                if self.touch.scratching() && self.pet_until == 0.0 {
                    return self.touch.scratch(eye + dir * self.reach);
                }
                if let Some((px, py)) = self.drag {
                    // A small wobble is still a tap.
                    if self.pressed.is_some_and(|(_, ax, ay)| (x - ax).hypot(y - ay) < 7.0) {
                        return;
                    }
                    self.pressed = None;
                    self.cam.yaw -= (x - px) * 0.01;
                    self.cam.pitch = (self.cam.pitch + (y - py) * 0.006).clamp(-0.25, 0.9);
                    self.drag = Some((x, y));
                    return;
                }
                // Look at whoever is hovering: a point between the bird and the viewer.
                let near = eye + dir * (eye.len() - 1.3) - v(0.0, 1.11, 0.17);
                self.touch.notice(near.0.atan2(near.2.max(0.05)), -near.1.atan2(near.0.hypot(near.2)));
                let on_head = matches!(touch::hit(&r.rig, &self.last_pose, eye, dir), Some((Part::Head, _)));
                let _ = self.canvas.style().set_property("cursor", if on_head { "pointer" } else { "grab" });
            }
            kind => {
                if let (Some((part, ..)), "pointerup") = (self.pressed, kind) {
                    self.touch.poke(part);
                }
                self.pressed = None;
                self.drag = None;
                if self.pet_until == 0.0 {
                    self.touch.release();
                }
            }
        }
    }

    /// Returns true when the key was ours.
    fn key(&mut self, key: &str, shift: bool, target: Option<Element>) -> bool {
        let tag = target.map(|t| t.tag_name()).unwrap_or_default();
        let typing = matches!(tag.as_str(), "INPUT" | "SELECT" | "TEXTAREA");
        if typing || (key == " " && matches!(tag.as_str(), "BUTTON" | "SUMMARY")) {
            return false;
        }
        let step = if shift { "10" } else { "1" };
        match key {
            " " => self.toggle(),
            "t" | "T" => self.click("tap", ""),
            "m" | "M" => self.click("mute", ""),
            "p" | "P" => {
                self.ask_library();
                self.toggle_study();
            }
            "ArrowUp" | "ArrowRight" | "+" | "=" => self.click("bpm", step),
            "ArrowDown" | "ArrowLeft" | "-" => self.click("bpm", &format!("-{step}")),
            _ => return false,
        }
        true
    }
}

fn listen<E: JsCast + wasm_bindgen::convert::FromWasmAbi + 'static>(target: &web_sys::EventTarget, kind: &str, f: impl FnMut(E) + 'static) {
    let c = Closure::<dyn FnMut(E)>::new(f);
    let _ = target.add_event_listener_with_callback(kind, c.as_ref().unchecked_ref());
    c.forget();
}

fn closest(e: &web_sys::Event, selector: &str) -> Option<Element> {
    e.target()?.dyn_into::<Element>().ok()?.closest(selector).ok()?
}

fn edit(e: &web_sys::Event) {
    let Some(t) = e.target() else { return };
    if let Some(i) = t.dyn_ref::<HtmlInputElement>() {
        // Typed numbers count once finished, or "120" would pass through 1 and 12.
        let number = i.type_() == "number" || i.id() == "seek";
        if i.id() == "seek" && e.type_() == "input" {
            with(|a| a.seeking = true);
        }
        if (i.type_() != "text" || i.id() == "chords") && number == (e.type_() == "change") {
            with(|a| a.input(&i.id(), &i.value(), i.checked()));
        }
    } else if let Some(s) = t.dyn_ref::<HtmlSelectElement>() {
        if e.type_() == "change" {
            with(|a| a.input(&s.id(), &s.value(), false));
        }
    }
}

fn animate() {
    let f = std::rc::Rc::new(RefCell::new(None::<Closure<dyn FnMut(f64)>>));
    let g = f.clone();
    *g.borrow_mut() = Some(Closure::new(move |ms: f64| {
        with(|a| a.frame(ms));
        if let Some(c) = f.borrow().as_ref() {
            let _ = window().request_animation_frame(c.as_ref().unchecked_ref());
        }
    }));
    if let Some(c) = g.borrow().as_ref() {
        let _ = window().request_animation_frame(c.as_ref().unchecked_ref());
    };
}

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let doc = window().document().ok_or("no document")?;
    let canvas: HtmlCanvasElement = doc.get_element_by_id("bird").ok_or("no canvas")?.dyn_into()?;
    let stored = window().local_storage().ok().flatten().and_then(|s| s.get_item(STORE).ok().flatten());
    let mut saved: Saved = match stored.and_then(|s| serde_json::from_str(&s).ok()) {
        Some(s) => s,
        None => {
            let mut s = Saved::default();
            let calm = window().match_media("(prefers-reduced-motion: reduce)").ok().flatten().is_some_and(|m| m.matches());
            if calm {
                s.config.energy = 0.3;
            }
            s
        }
    };
    saved.config.sanitize();
    saved.prefs.sanitize();
    saved.presets.iter_mut().for_each(|p| p.1.sanitize());

    let mut app = App {
        cfg: saved.config,
        presets: saved.presets,
        theme: saved.theme,
        ground: v(0.5, 0.4, 0.3),
        audio: None,
        run: None,
        tap: Tap::default(),
        muted: false,
        renderer: None,
        pace: Pace::default(),
        cam: Camera { yaw: 0.6, pitch: 0.07, zoom: 1.0 },
        drag: None,
        touch: Touch::default(),
        pressed: None,
        reach: 0.0,
        pet_until: 0.0,
        last_pose: Pose::default(),
        prefs: saved.prefs,
        library: vec![],
        asked_library: false,
        mode: "metronome".into(),
        search: String::new(),
        composer: String::new(),
        study: None,
        session_end: None,
        seeking: false,
        dice: (js_sys::Math::random() * 4e9) as u32 | 1,
        mic: None,
        dancing: 0.0,
        last_dance: Pose::default(),
        last_frame: 0.0,
        grid_shape: String::new(),
        lit: vec![],
        lit_beat: None,
        shown_bpm: 0.0,
        status: String::new(),
        wake: None,
        canvas: canvas.clone(),
        doc: doc.clone(),
    };
    app.fill_menus();
    app.dress();
    app.sync();
    APP.with(|a| *a.borrow_mut() = Some(app));

    listen(&doc, "click", |e: web_sys::MouseEvent| {
        if let Some(b) = closest(&e, "[data-a]") {
            let get = |k: &str| b.get_attribute(k).unwrap_or_default();
            with(|a| a.click(&get("data-a"), &get("data-v")));
            // After a mouse click, give the space bar back to Start/Stop.
            if e.detail() > 0 {
                if let Some(f) = window().document().and_then(|d| d.active_element()).and_then(|f| f.dyn_into::<HtmlElement>().ok()) {
                    let _ = f.blur();
                }
            }
        }
    });
    listen(&doc, "input", |e: web_sys::Event| edit(&e));
    listen(&doc, "change", |e: web_sys::Event| edit(&e));
    listen(&doc, "keydown", |e: web_sys::KeyboardEvent| {
        let target = e.target().and_then(|t| t.dyn_into::<Element>().ok());
        if target.as_ref().is_some_and(|t| t.id() == "preset_name") && e.key() == "Enter" {
            with(|a| a.click("save", ""));
            return;
        }
        if e.ctrl_key() || e.meta_key() || e.alt_key() || (e.repeat() && e.key() == " ") {
            return;
        }
        if with(|a| a.key(&e.key(), e.shift_key(), target)) == Some(true) {
            e.prevent_default();
        }
    });
    listen(&doc, "visibilitychange", |_: web_sys::Event| {
        with(|a| {
            a.tick();
            if a.run.is_some() && !a.doc.hidden() {
                a.keep_awake(true); // the browser drops the lock when hidden
            }
        });
    });
    for kind in ["pointerdown", "pointermove", "pointerup", "pointercancel"] {
        let c = canvas.clone();
        listen(&canvas, kind, move |e: web_sys::PointerEvent| {
            if e.type_() == "pointerdown" {
                let _ = c.set_pointer_capture(e.pointer_id());
            }
            with(|a| a.pointer(&e));
        });
    }
    // A finger on the bird's head scratches it; anywhere else it may still scroll the page.
    listen(&canvas, "touchstart", |e: web_sys::Event| {
        if with(|a| a.touch.scratching()) == Some(true) {
            e.prevent_default();
        }
    });
    let tick = Closure::<dyn FnMut()>::new(|| {
        with(|a| a.tick());
    });
    window().set_interval_with_callback_and_timeout_and_arguments_0(tick.as_ref().unchecked_ref(), 25)?;
    tick.forget();
    animate();
    grow()?;
    Ok(())
}

/// Build the bird at the chosen level of detail. It takes a moment, so let the page appear first.
fn grow() -> Result<(), JsValue> {
    let build = Closure::once_into_js(|| {
        let Some((canvas, detail)) = with(|a| (a.canvas.clone(), a.prefs.detail.clone())) else { return };
        let touch = window().match_media("(pointer: coarse)").ok().flatten().is_some_and(|m| m.matches());
        let fine = detail == "fine" || (detail != "light" && !touch);
        let made = Renderer::new(&canvas, fine);
        with(|a| match made {
            Ok(r) => {
                a.pace = Pace::default();
                a.renderer = Some(r);
            }
            Err(e) => {
                web_sys::console::error_1(&e);
                a.text("no_bird", "The 3D bird needs WebGL 2, which this browser has turned off. The metronome itself still works.");
            }
        });
    });
    window().set_timeout_with_callback_and_timeout_and_arguments_0(build.unchecked_ref(), 30)?;
    Ok(())
}
