//! Chord names in, scale shapes for fast guitar playing out. No browser code.
//!
//! Every shape has three notes on each string, so the picking hand repeats one motion throughout.
//! `plan` decides in two steps. First it gives each chord a scale, by dynamic programming, so that as few
//! notes as possible change from chord to chord. Then it gives each scale one place on the neck, by branch
//! and bound, weighing stretches, irregular fingering and how far the hand moves at each chord change.
//! When some chords are asked to sound higher or lower than the one before, a scale may need several places,
//! so the second step goes chord by chord instead, again by dynamic programming.

/// Semitones above the tonic. The modes of these three cover every chord the parser knows.
const PARENTS: [[u8; 7]; 3] = [[0, 2, 4, 5, 7, 9, 11], [0, 2, 3, 5, 7, 8, 11], [0, 2, 3, 5, 7, 9, 11]];
const PARENT_NAMES: [&str; 3] = ["major", "harmonic minor", "melodic minor"];
const MODES: [[&str; 7]; 3] = [
    ["Ionian (major)", "Dorian", "Phrygian", "Lydian", "Mixolydian", "Aeolian (natural minor)", "Locrian"],
    ["harmonic minor", "Locrian ♮6", "Ionian ♯5", "Dorian ♯4", "Phrygian dominant", "Lydian ♯2", "ultralocrian"],
    ["melodic minor", "Dorian ♭2", "Lydian augmented", "Lydian dominant", "Mixolydian ♭6", "Locrian ♮2", "altered"],
];
/// How unusual each mode sounds over a chord, where 1 is as bad as one changed note.
const ODDITY: [[f64; 7]; 3] = [[0.0, 0.3, 0.5, 0.4, 0.3, 0.0, 0.8], [0.9, 2.5, 2.5, 2.5, 0.8, 2.5, 0.9], [1.2, 2.5, 1.5, 1.2, 1.5, 1.5, 1.2]];

/// Standard tuning, low string first, as MIDI notes.
const OPEN: [u8; 6] = [40, 45, 50, 55, 59, 64];
const LAST_FRET: u8 = 22;
pub const MAX_CHORDS: usize = 24;

/// Key, menu text, and the frets the first finger may start from on the low string.
pub const ZONES: [(&str, &str, u8, u8); 4] = [
    ("any", "Wherever is easiest", 1, 15),
    ("low", "Low, frets 1 to 5", 1, 5),
    ("middle", "Middle, frets 5 to 10", 5, 10),
    ("high", "High, frets 10 to 14", 10, 14),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Chord {
    pub name: String,
    /// 0 to 6 for C to B, and the sharps (or flats, below zero) on it.
    letter: usize,
    sharps: i32,
    pub root: u8,
    /// Semitones above the root.
    pub tones: Vec<u8>,
    /// 1 to play it higher than the chord before, -1 lower, 0 wherever is nearest.
    pub turn: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    parent: usize,
    tonic: u8,
}

/// Frets of the three notes on each string, low string first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape(pub [[u8; 3]; 6]);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub scale: Scale,
    /// Which degree of the parent scale the chord's root is, from 0.
    pub mode: usize,
    pub shape: Shape,
    /// True when the neck had no room to go higher or lower as asked.
    pub missed: bool,
}

fn letter(c: char) -> Option<(usize, i32)> {
    let i = "CDEFGAB".find(c.to_ascii_uppercase())?;
    Some((i, PARENTS[0][i] as i32))
}

/// Reads a note name from the front of `s`; gives its letter, sharps, pitch class and the rest.
fn note(s: &str) -> Option<(usize, i32, u8, &str)> {
    let (i, pitch) = letter(s.chars().next()?)?;
    let rest = &s[1..];
    let (sharps, rest) = match rest.chars().next() {
        Some('#') => (1, &rest[1..]),
        Some('b') => (-1, &rest[1..]),
        _ => (0, rest),
    };
    Some((i, sharps, (pitch + sharps).rem_euclid(12) as u8, rest))
}

impl Chord {
    pub fn parse(typed: &str) -> Option<Chord> {
        let plain = typed.replace('♯', "#").replace('♭', "b").replace(['Δ', '△'], "maj").replace(['°', 'º'], "dim").replace('ø', "m7b5").replace('−', "-");
        let (letter, sharps, root, rest) = note(&plain)?;
        let mut rest: String = rest.chars().filter(|c| !"(),".contains(*c)).collect();
        let mut bass = None;
        if let Some((front, low)) = rest.clone().split_once('/') {
            if low != "9" {
                let (.., pc, left) = note(low)?;
                if !left.is_empty() {
                    return None;
                }
                bass = Some((pc + 12 - root) % 12);
                rest = front.into();
            }
        }
        let (mut third, mut fifth, mut seventh) = (Some(4), Some(7), None);
        let (mut major, mut dim) = (false, false);
        let mut extra = vec![];
        let mut s = rest.as_str();
        let mut first = true;
        // Longest first, so that "maj" is not read as "m" and "b13" not as "b1".
        const WORDS: [&str; 35] = [
            "maj", "min", "dim", "aug", "sus2", "sus4", "sus", "add9", "add11", "add2", "add4", "alt", "no3", "no5", "6/9", "#11", "b13", "ma", "mi", "69", "11", "13",
            "b5", "#5", "b9", "#9", "M", "m", "-", "+", "5", "6", "7", "9", "2",
        ];
        while !s.is_empty() {
            let word = WORDS.iter().find(|w| {
                let Some(head) = s.get(..w.len()) else { return false };
                if w.len() >= 3 { head.eq_ignore_ascii_case(w) } else { head == **w }
            })?;
            s = &s[word.len()..];
            match *word {
                "maj" | "ma" | "M" => major = true,
                "min" | "mi" | "m" | "-" if first => third = Some(3),
                "dim" if first => (third, fifth, dim) = (Some(3), Some(6), true),
                "aug" | "+" | "#5" => fifth = Some(8),
                "b5" => fifth = Some(6),
                "5" if first => third = None,
                "sus2" => (third, extra) = (None, [extra, vec![2]].concat()),
                "sus4" | "sus" => (third, extra) = (None, [extra, vec![5]].concat()),
                "add9" | "add2" | "2" => extra.push(2),
                "add11" | "add4" => extra.push(5),
                "no3" => third = None,
                "no5" => fifth = None,
                "6" => extra.push(9),
                "69" | "6/9" => extra.extend([2, 9]),
                "b9" => extra.push(1),
                "#9" => extra.push(3),
                "#11" => extra.push(6),
                "b13" => extra.push(8),
                "alt" => (fifth, seventh, extra) = (Some(6), Some(10), vec![1, 3, 8]),
                "7" | "9" | "11" | "13" => {
                    seventh = Some(if major { 11 } else if dim { 9 } else { 10 });
                    match *word {
                        "9" => extra.push(2),
                        "11" => extra.extend([2, 5]),
                        "13" => extra.extend([2, 9]),
                        _ => {}
                    }
                }
                _ => return None,
            }
            first = false;
        }
        let mut tones: Vec<u8> = [Some(0), third, fifth, seventh, bass].into_iter().flatten().chain(extra).collect();
        tones.sort_unstable();
        tones.dedup();
        Some(Chord { name: typed.into(), letter, sharps, root, tones, turn: 0 })
    }
}

/// The words of a typed sequence, each a slice of it.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || ",;|>→–—".contains(c)).filter(|w| !w.is_empty() && *w != "-")
}

/// A chord may begin with a mark: ↑ or ^ for higher than the one before, ↓ or v for lower.
fn marked(word: &str) -> Option<Chord> {
    let (turn, name) = if let Some(n) = word.strip_prefix(['↑', '^']) {
        (1, n)
    } else if let Some(n) = word.strip_prefix(['↓', 'v']) {
        (-1, n)
    } else {
        (0, word)
    };
    Some(Chord { turn, ..Chord::parse(name)? })
}

/// The same text with the mark of one chord, counted from 0, changed.
pub fn set_turn(text: &str, index: usize, turn: i32) -> String {
    let Some((word, chord)) = words(text).filter_map(|w| Some((w, marked(w)?))).nth(index) else { return text.into() };
    let at = word.as_ptr() as usize - text.as_ptr() as usize;
    let mark = ["↓", "", "↑"][(turn.clamp(-1, 1) + 1) as usize];
    format!("{}{mark}{}{}", &text[..at], chord.name, &text[at + word.len()..])
}

/// Splits typed text into chords, and lists the words that are not chords.
pub fn read(text: &str) -> (Vec<Chord>, Vec<String>) {
    let (mut chords, mut bad) = (vec![], vec![]);
    for word in words(text) {
        match marked(word) {
            Some(c) => chords.push(c),
            None => bad.push(word.to_string()),
        }
    }
    (chords, bad)
}

impl Scale {
    pub fn has(self, pitch: u8) -> bool {
        PARENTS[self.parent].contains(&((pitch + 12 - self.tonic) % 12))
    }
    fn mode_of(self, root: u8) -> Option<usize> {
        PARENTS[self.parent].iter().position(|d| *d == (root + 12 - self.tonic) % 12)
    }
    /// How many notes of `self` are not in `other`.
    fn changes(self, other: Scale) -> usize {
        (0..12).filter(|p| self.has(*p) && !other.has(*p)).count()
    }
    /// After two changed notes it is a new key to the ear. Plain scales then matter more than saving a note.
    fn jolt(self, other: Scale) -> f64 {
        let n = self.changes(other) as f64;
        n.min(2.0) + (n - 2.0).max(0.0) * 0.2
    }

    fn shape(self, start: u8) -> Option<Shape> {
        let mut pitches = (OPEN[0] + start..).filter(|p| self.has(*p));
        let mut out = [[0; 3]; 6];
        for (row, open) in out.iter_mut().zip(OPEN) {
            for fret in row.iter_mut() {
                // Open strings would break the pattern.
                *fret = pitches.next()?.checked_sub(open).filter(|f| (1..=LAST_FRET).contains(f))?;
            }
        }
        (out[0][0] == start).then_some(Shape(out))
    }

    fn shapes(self, zone: &str) -> Vec<Shape> {
        let z = ZONES.iter().find(|z| z.0 == zone).unwrap_or(&ZONES[0]);
        (z.2..=z.3).filter_map(|f| self.shape(f)).collect()
    }
}

impl Shape {
    pub fn pitch(string: usize, fret: u8) -> u8 {
        (OPEN[string] + fret) % 12
    }
    pub fn lowest(&self) -> u8 {
        self.0.iter().map(|r| r[0]).min().unwrap_or(1)
    }
    pub fn highest(&self) -> u8 {
        self.0.iter().map(|r| r[2]).max().unwrap_or(1)
    }
    fn gaps(row: &[u8; 3]) -> (u8, u8) {
        (row[1] - row[0], row[2] - row[1])
    }
    /// Which finger plays each of the three notes on a string.
    pub fn fingers(row: &[u8; 3]) -> [u8; 3] {
        let (a, b) = Self::gaps(row);
        [1, if a > b { 3 } else { 2 }, 4]
    }
    /// The fingering in words, neighbouring strings alike put together.
    pub fn recipe(&self) -> String {
        let mut runs: Vec<(String, usize)> = vec![];
        for row in &self.0 {
            let [a, b, c] = Self::fingers(row);
            let text = format!("{a}-{b}-{c}{}", if row[2] - row[0] >= 4 { " wide" } else { "" });
            match runs.last_mut() {
                Some(r) if r.0 == text => r.1 += 1,
                _ => runs.push((text, 1)),
            }
        }
        runs.iter().map(|(t, n)| if *n > 1 { format!("{t} on {n} strings") } else { t.clone() }).collect::<Vec<_>>().join(", then ")
    }

    /// What slows the hands down or is hard to remember, whatever came before.
    fn effort(&self) -> f64 {
        let mm = |fret: u8| 648.0 * 2f64.powf(-(fret as f64) / 12.0);
        let stretch: f64 = self.0.iter().map(|r| ((mm(r[0]) - mm(r[2]) - 65.0) / 20.0).max(0.0)).sum();
        let cramped = self.0[0][0].saturating_sub(12) as f64;
        let pairs = || self.0.windows(2);
        let drift: f64 = pairs().map(|w| w[0][0].abs_diff(w[1][0]) as f64).sum();
        let refinger = pairs().filter(|w| Self::gaps(&w[0]) != Self::gaps(&w[1])).count() as f64;
        stretch / 3.0 + cramped * 0.3 + drift * 0.15 + refinger * 0.25
    }

    /// Do the notes of `to` lie at least a semitone higher on average (or lower, for a turn of -1)?
    fn turns(&self, to: &Shape, turn: i32) -> bool {
        let sum = |s: &Shape| s.0.iter().flatten().map(|f| *f as i32).sum::<i32>();
        turn == 0 || (sum(to) - sum(self)) * turn >= 18
    }

    /// What it costs to go from one shape to another in the middle of a run.
    fn switch(&self, to: &Shape) -> f64 {
        let shift = self.0.iter().zip(&to.0).map(|(a, b)| a[0].abs_diff(b[0]) as f64).sum::<f64>() / 6.0;
        let new = self.0.iter().zip(&to.0).map(|(a, b)| b.iter().filter(|f| !a.contains(f)).count()).sum::<usize>() as f64;
        // The same shape moved along the neck is nothing new to learn.
        let by = to.0[0][0] as i32 - self.0[0][0] as i32;
        let moved = self.0.iter().flatten().zip(to.0.iter().flatten()).all(|(a, b)| *b as i32 - *a as i32 == by);
        shift * 0.6 + if moved { new.min(2.0) * 0.25 } else { new * 0.25 }
    }
}

/// The scales that hold the most of a chord, each with how odd it sounds there.
fn candidates(chord: &Chord) -> Vec<(Scale, f64)> {
    let mut found = vec![];
    for parent in 0..3 {
        for tonic in 0..12 {
            let scale = Scale { parent, tonic };
            let Some(mode) = scale.mode_of(chord.root) else { continue };
            // A scale may have to leave out a colour note (7#9 has both thirds), but never the real third.
            let third = if chord.tones.contains(&4) { 4 } else { 3 };
            let missing: u32 = chord.tones.iter().filter(|t| !scale.has(chord.root + **t)).map(|t| if *t == third { 9 } else { 1 }).sum();
            found.push((missing, scale, ODDITY[parent][mode]));
        }
    }
    let least = found.iter().map(|f| f.0).min().unwrap_or(0);
    found.into_iter().filter(|f| f.0 == least).map(|(_, s, c)| (s, c)).collect()
}

fn choose_scales(chords: &[Chord], repeats: bool) -> Vec<Scale> {
    let options: Vec<Vec<(Scale, f64)>> = chords.iter().map(candidates).collect();
    let Some(first) = options.first() else { return vec![] };
    let mut best = (f64::INFINITY, vec![]);
    // Fixing the first scale lets the way back to it be counted exactly.
    for &(start, odd) in first {
        // The first chord usually names the key, so its plainest scale counts double.
        let mut paths = vec![(odd * 2.0, vec![start])];
        for here in &options[1..] {
            paths = here
                .iter()
                .filter_map(|&(s, odd)| {
                    let with = |p: &(f64, Vec<Scale>)| p.0 + odd + p.1.last().map_or(0.0, |l| s.jolt(*l));
                    let p = paths.iter().min_by(|a, b| with(a).total_cmp(&with(b)))?;
                    Some((with(p), [p.1.as_slice(), &[s]].concat()))
                })
                .collect();
        }
        for (cost, path) in paths {
            let back = if repeats { path.last().map_or(0.0, |l| start.jolt(*l)) } else { 0.0 };
            if cost + back < best.0 - 1e-9 {
                best = (cost + back, path);
            }
        }
    }
    best.1
}

/// Finds the cheapest choice of one shape per scale.
struct Search {
    shapes: Vec<Vec<Shape>>,
    /// `between[a][i][b][j]`: cost of all changes between scale a in shape i and scale b in shape j.
    between: Vec<Vec<Vec<Vec<f64>>>>,
    best: f64,
    pick: Vec<usize>,
    /// Keeps freak input from freezing the page. Real progressions come nowhere near it.
    budget: u32,
}
impl Search {
    /// `costs[b][j]` is the cost of shape j for scale b, given everything chosen so far.
    fn go(&mut self, chosen: &mut Vec<usize>, spent: f64, costs: &[Vec<f64>]) {
        let a = chosen.len();
        if a == self.shapes.len() {
            if spent < self.best {
                self.best = spent;
                self.pick = chosen.clone();
            }
            return;
        }
        let mut order: Vec<usize> = (0..costs[a].len()).collect();
        order.sort_by(|i, j| costs[a][*i].total_cmp(&costs[a][*j]));
        for i in order {
            if self.budget == 0 && !self.pick.is_empty() {
                return;
            }
            self.budget = self.budget.saturating_sub(1);
            let spent = spent + costs[a][i];
            let mut next = costs.to_vec();
            for b in a + 1..next.len() {
                for (j, c) in next[b].iter_mut().enumerate() {
                    *c += self.between[a][i][b][j];
                }
            }
            let rest: f64 = next[a + 1..].iter().map(|c| c.iter().copied().fold(f64::INFINITY, f64::min)).sum();
            if spent + rest < self.best - 1e-9 {
                chosen.push(i);
                self.go(chosen, spent, &next);
                chosen.pop();
            }
        }
    }
}

/// Easier to remember when the lowest note is the root of the chord that brings the scale in.
fn off_root(shape: &Shape, root: u8) -> f64 {
    if Shape::pitch(0, shape.0[0][0]) == root { 0.0 } else { 0.5 }
}

/// One shape per chord, going higher and lower as asked. Misses a turn only where there is no room for it.
fn climb(chords: &[Chord], scales: &[Scale], zone: &str, repeats: bool) -> Vec<Shape> {
    const MISS: f64 = 1000.0;
    let options: Vec<Vec<Shape>> = scales.iter().map(|s| s.shapes(zone)).collect();
    let Some(first) = options.first() else { return vec![] };
    let mut best = (f64::INFINITY, vec![]);
    for &start in first {
        let mut paths = vec![(start.effort() + off_root(&start, chords[0].root), vec![start])];
        for i in 1..chords.len() {
            paths = options[i]
                .iter()
                .filter_map(|s| {
                    let own = s.effort() + if scales[i] == scales[i - 1] { 0.0 } else { off_root(s, chords[i].root) };
                    let with = |p: &(f64, Vec<Shape>)| {
                        let last = &p.1[i - 1];
                        p.0 + own + last.switch(s) + if last.turns(s, chords[i].turn) { 0.0 } else { MISS }
                    };
                    let p = paths.iter().min_by(|a, b| with(a).total_cmp(&with(b)))?;
                    Some((with(p), [p.1.as_slice(), &[*s]].concat()))
                })
                .collect();
        }
        for (cost, path) in paths {
            let cost = cost + if repeats { path[path.len() - 1].switch(&start) } else { 0.0 };
            if cost < best.0 - 1e-9 {
                best = (cost, path);
            }
        }
    }
    best.1
}

/// The first chord has none before it, so its turn is ignored.
pub fn plan(chords: &[Chord], zone: &str, repeats: bool) -> Vec<Step> {
    let scales = choose_scales(chords, repeats);
    let turning = chords.iter().skip(1).any(|c| c.turn != 0);
    let shapes = if turning { climb(chords, &scales, zone, repeats) } else { settle(chords, &scales, zone, repeats) };
    (0..shapes.len())
        .filter_map(|i| {
            let missed = i > 0 && !shapes[i - 1].turns(&shapes[i], chords[i].turn);
            Some(Step { scale: scales[i], mode: scales[i].mode_of(chords[i].root)?, shape: shapes[i], missed })
        })
        .collect()
}

/// One shape per scale, so that there is as little as possible to learn.
fn settle(chords: &[Chord], scales: &[Scale], zone: &str, repeats: bool) -> Vec<Shape> {
    let mut own: Vec<Scale> = vec![];
    let at: Vec<usize> = scales
        .iter()
        .map(|s| own.iter().position(|o| o == s).unwrap_or_else(|| { own.push(*s); own.len() - 1 }))
        .collect();
    let n = own.len();
    let shapes: Vec<Vec<Shape>> = own.iter().map(|s| s.shapes(zone)).collect();
    let mut changes = vec![vec![0.0; n]; n];
    let back = at.last().copied().zip(at.first().copied()).filter(|_| repeats);
    for (a, b) in at.windows(2).map(|w| (w[0], w[1])).chain(back).filter(|(a, b)| a != b) {
        changes[a.min(b)][a.max(b)] += 1.0;
    }
    let between = (0..n)
        .map(|a| shapes[a].iter().map(|s| (0..n).map(|b| shapes[b].iter().map(|t| if changes[a][b] > 0.0 { changes[a][b] * s.switch(t) } else { 0.0 }).collect()).collect()).collect())
        .collect();
    let costs: Vec<Vec<f64>> = (0..n)
        .map(|a| {
            let root = chords[at.iter().position(|x| *x == a).unwrap_or(0)].root;
            shapes[a].iter().map(|s| s.effort() + off_root(s, root)).collect()
        })
        .collect();
    let mut search = Search { shapes, between, best: f64::INFINITY, pick: vec![], budget: 20_000 };
    search.go(&mut vec![], 0.0, &costs);
    at.iter().filter_map(|a| Some(search.shapes[*a][*search.pick.get(*a)?])).collect()
}

impl Step {
    /// The name of a pitch in this scale, each degree on its own letter.
    pub fn name(&self, chord: &Chord, pitch: u8) -> String {
        let Some(at) = self.scale.mode_of(pitch) else { return String::new() };
        let letter = (chord.letter + at + 7 - self.mode) % 7;
        let sharps = (pitch as i32 % 12 - PARENTS[0][letter] as i32 + 18).rem_euclid(12) - 6;
        let sign = if sharps < 0 { "♭" } else { "♯" };
        format!("{}{}", &"CDEFGAB"[letter..=letter], sign.repeat(sharps.unsigned_abs() as usize))
    }
    pub fn title(&self, chord: &Chord) -> String {
        format!("{} {}", self.name(chord, chord.root), MODES[self.scale.parent][self.mode])
    }
    pub fn parent(&self, chord: &Chord) -> String {
        format!("{} {}", self.name(chord, self.scale.tonic), PARENT_NAMES[self.scale.parent])
    }
    /// Shapes are numbered by the degree of the parent scale they start on.
    pub fn number(&self) -> usize {
        self.scale.mode_of(Shape::pitch(0, self.shape.0[0][0])).unwrap_or(0) + 1
    }
    /// 1 for the root, up to 7.
    pub fn degree(&self, pitch: u8) -> usize {
        self.scale.mode_of(pitch).map_or(0, |d| (d + 7 - self.mode) % 7 + 1)
    }
    /// Notes here that the other scale lacks.
    pub fn new_notes(&self, chord: &Chord, other: &Step) -> Vec<String> {
        (0..12).filter(|p| self.scale.has(*p) && !other.scale.has(*p)).map(|p| self.name(chord, p)).collect()
    }
    /// True when the scale has to leave out one of the chord's own notes.
    pub fn leaves_out(&self, chord: &Chord) -> bool {
        chord.tones.iter().any(|t| !self.scale.has(chord.root + t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(text: &str, zone: &str, repeats: bool) -> (Vec<Chord>, Vec<Step>) {
        let (chords, bad) = read(text);
        assert!(bad.is_empty(), "{bad:?}");
        let s = plan(&chords, zone, repeats);
        assert_eq!(s.len(), chords.len());
        (chords, s)
    }
    fn titles(text: &str) -> Vec<String> {
        let (c, s) = steps(text, "any", true);
        c.iter().zip(&s).map(|(c, s)| s.title(c)).collect()
    }

    #[test]
    fn reads_chord_names() {
        for (name, tones) in [
            ("C", vec![0, 4, 7]),
            ("am", vec![0, 3, 7]),
            ("Bb", vec![0, 4, 7]),
            ("F#m7b5", vec![0, 3, 6, 10]),
            ("Bø", vec![0, 3, 6, 10]),
            ("Cmaj7", vec![0, 4, 7, 11]),
            ("CM7", vec![0, 4, 7, 11]),
            ("Cm(maj7)", vec![0, 3, 7, 11]),
            ("E5", vec![0, 7]),
            ("G#dim7", vec![0, 3, 6, 9]),
            ("Dsus4", vec![0, 5, 7]),
            ("E7#9", vec![0, 3, 4, 7, 10]),
            ("C6/9", vec![0, 2, 4, 7, 9]),
            ("Am/G", vec![0, 3, 7, 10]),
            ("E♭+", vec![0, 4, 8]),
            ("G13", vec![0, 2, 4, 7, 9, 10]),
        ] {
            assert_eq!(Chord::parse(name).unwrap_or_else(|| panic!("{name}")).tones, tones, "{name}");
        }
        for bad in ["H", "Cfoo", "C/", "C/x", "", "♯", "Cé", "C7é"] {
            assert!(Chord::parse(bad).is_none(), "{bad}");
        }
        let (c, bad) = read("Am - F | C, G7 oops");
        assert_eq!((c.len(), bad), (4, vec!["oops".to_string()]));
    }

    #[test]
    fn scales_follow_the_key() {
        assert_eq!(titles("Am F C G"), ["A Aeolian (natural minor)", "F Lydian", "C Ionian (major)", "G Mixolydian"]);
        assert_eq!(titles("Dm7 G7 Cmaj7"), ["D Dorian", "G Mixolydian", "C Ionian (major)"]);
        assert_eq!(titles("Am Dm E7")[2], "E Phrygian dominant");
        assert!(titles("Am C#m Fm").iter().all(|t| t.ends_with("Aeolian (natural minor)")));
        assert_eq!(titles("Bm7b5 E7b9 Am"), ["B Locrian", "E Phrygian dominant", "A Aeolian (natural minor)"]);
        assert_eq!(titles("G7alt"), ["G altered"]);
        assert_eq!(titles("F#m"), ["F♯ Aeolian (natural minor)"]);
    }

    #[test]
    fn one_key_needs_one_shape() {
        let (_, s) = steps("Em C G D Am Bm", "any", true);
        assert!(s.iter().all(|x| x.shape == s[0].shape));
    }

    #[test]
    fn a_changed_note_barely_moves_the_hand() {
        for zone in ZONES {
            let (c, s) = steps("Am Dm E7", zone.0, true);
            assert_eq!(s[2].new_notes(&c[2], &s[1]), ["G♯"]);
            for (a, b) in s[1].shape.0.iter().zip(&s[2].shape.0) {
                assert!(a[0].abs_diff(b[0]) <= 1, "{:?} {:?}", s[1].shape, s[2].shape);
            }
        }
    }

    #[test]
    fn every_scale_has_playable_shapes_everywhere() {
        for parent in 0..3 {
            for tonic in 0..12 {
                let scale = Scale { parent, tonic };
                for zone in ZONES {
                    let shapes = scale.shapes(zone.0);
                    assert!(!shapes.is_empty(), "{scale:?} {}", zone.0);
                    for s in shapes {
                        for (string, row) in s.0.iter().enumerate() {
                            assert!(row[0] < row[1] && row[1] < row[2] && row[2] - row[0] <= 4);
                            assert!(row.iter().all(|f| scale.has(Shape::pitch(string, *f))));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn spells_each_degree_on_its_own_letter() {
        let (c, s) = steps("Ebm", "any", false);
        let mut names: Vec<String> = (0..12).filter(|p| s[0].scale.has(*p)).map(|p| s[0].name(&c[0], p)).collect();
        names.sort();
        assert_eq!(names, ["A♭", "B♭", "C♭", "D♭", "E♭", "F", "G♭"]);
    }

    /// The search must agree with trying everything.
    #[test]
    fn search_finds_the_cheapest() {
        for text in ["Cm7 F#m7 A7b9", "Am E7 Bbmaj7#11", "Cmaj7 Ebmaj7 Bmaj7"] {
            let (chords, s) = steps(text, "any", true);
            let cost = |p: &[Shape]| -> f64 {
                let own: f64 = p.iter().zip(&chords).map(|(s, c)| s.effort() + if Shape::pitch(0, s.0[0][0]) == c.root { 0.0 } else { 0.5 }).sum();
                // Changes are counted once per pair, in order of first appearance.
                own + p[0].switch(&p[1]) + p[1].switch(&p[2]) + p[0].switch(&p[2])
            };
            assert!(s[0].scale != s[1].scale && s[1].scale != s[2].scale && s[0].scale != s[2].scale, "{text}");
            let all: Vec<Vec<Shape>> = s.iter().map(|x| x.scale.shapes("any")).collect();
            let mut least = f64::INFINITY;
            for a in &all[0] {
                for b in &all[1] {
                    for c in &all[2] {
                        least = least.min(cost(&[*a, *b, *c]));
                    }
                }
            }
            assert!((cost(&[s[0].shape, s[1].shape, s[2].shape]) - least).abs() < 1e-9, "{text}");
        }
    }

    #[test]
    fn chords_go_higher_and_lower_as_asked() {
        let (c, s) = steps("Am ^F ↑C vG ↓Dm E7", "any", true);
        assert_eq!(c.iter().map(|c| c.turn).collect::<Vec<_>>(), [0, 1, 1, -1, -1, 0]);
        assert_eq!(c[1].name, "F");
        let mean = |s: &Step| s.shape.0.iter().flatten().map(|f| *f as f64).sum::<f64>() / 18.0;
        for i in 1..c.len() {
            assert!(!s[i].missed && (mean(&s[i]) - mean(&s[i - 1])) * c[i].turn as f64 >= c[i].turn.abs() as f64, "chord {i}");
        }
        // Each climb goes to the next shape along, not further than it must.
        assert!(s[1].shape.0[0][0] - s[0].shape.0[0][0] <= 2);
        // A long climb starts low enough to fit.
        assert!(steps("C ^F ^G ^C ^F ^G ^C", "any", true).1.iter().all(|s| !s.missed));
        // With no room, as many chords as possible still climb, and the rest say so.
        let (_, s) = steps("C ^F ^G ^C ^F ^G", "low", false);
        let room = s[0].scale.shapes("low").len();
        assert!(room < 6);
        assert_eq!(s.iter().filter(|s| s.missed).count(), 5 / room);
    }

    #[test]
    fn marks_can_be_changed_in_place() {
        assert_eq!(set_turn("Am, oops F |C", 1, 1), "Am, oops ↑F |C");
        assert_eq!(set_turn("Am ↑F C", 1, -1), "Am ↓F C");
        assert_eq!(set_turn("Am ^F C", 1, 0), "Am F C");
        assert_eq!(set_turn("Am", 4, 1), "Am");
    }

    #[test]
    fn freak_input_still_ends() {
        let (_, s) = steps("C7alt F#maj7 Bdim7 Ebm7 A7b9 D+ Abmaj7 Gm6 E7#9 C#5 Bbsus4 F13 Dbm7b5 Gmaj7 B7#11 Am Ebmaj9 C#m F#7 D Ab7alt Em Bbm E6/9", "any", true);
        assert_eq!(s.len(), 24);
        let _ = plan(&[], "any", true);
    }
}
