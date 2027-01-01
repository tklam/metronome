"""Composes the 100 "Metronome Originals": fifty songs of melodic speed metal, fifty of shred metal.

Each track is a whole song. It owns a chorus and a verse theme, a few riffs and a key, and a form
decides how they return: on the piano, under double bass drums, in twin-guitar thirds, a step higher at
the end. No existing melody, riff or title is quoted.

`compose(i)` returns notes as (quarter, length, pitch, velocity, family, channel), tempos as
(quarter, microseconds per quarter) and a description. The same i always gives the same song.

tools/build_library.py packs the songs for the web app. Run by itself, with nothing but Python, this file
writes them as standard MIDI files instead, which the app does not use:

    python3 tools/metal.py OUT_DIR           # all 100
    python3 tools/metal.py OUT_DIR 5 15 20   # only tracks 005, 015 and 020
    python3 tools/metal.py OUT_DIR 1 --seed 1234 --style ballad --key F#   # a new song

Without --seed, --style or --key the songs are the ones in the web app.
"""
import argparse, pathlib, random

# Families understood by src/music.rs.
PIANO, STRINGS, DRUMS, GUITAR, MUTED, BASS = 0, 2, 6, 7, 8, 9
# Channels: each electric guitar channel has its own amplifier.
RHYTHM, LOW, LEAD, TWIN, KEYS, PADS, KIT = 0, 1, 2, 3, 4, 5, 9
KICK, SNARE, HAT, OPEN, CRASH, RIDE, CHINA, BELL = 36, 38, 42, 46, 49, 51, 52, 53

# The player holds a beat to a whole number of sixteenths of a second, so tempos are named by that number:
# 4 = 240 bpm, 5 = 192, 6 = 160, 7 = 137, 8 = 120, 10 = 96, 11 = 87, 12 = 80.

MINOR = (0, 2, 3, 5, 7, 8, 10)
PHRYGIAN = (0, 1, 3, 5, 7, 8, 10)
CHORDS = {  # semitones above the tonic, then the triad
    "i": (0, (0, 3, 7)), "iv": (5, (0, 3, 7)), "v": (7, (0, 3, 7)), "V": (7, (0, 4, 7)), "III": (3, (0, 4, 7)),
    "VI": (8, (0, 4, 7)), "VII": (10, (0, 4, 7)), "ii": (2, (0, 3, 6)), "bII": (1, (0, 4, 7)), "I": (0, (0, 4, 7)),
    "vii": (11, (0, 3, 6)),
}

# ---- material: two-bar melody rhythms as (beat, length) ------------------------------------------------

SOARING = [
    [(0, 1.5), (1.5, .5), (2, 1), (3, 1), (4, 2.5), (6.5, .5), (7, 1)],
    [(0, 2), (2, 1), (3, 1), (4, 1.5), (5.5, .5), (6, 2)],
    [(0, 1), (1, .5), (1.5, 1.5), (3, 1), (4, 3), (7, .5), (7.5, .5)],
    [(.5, .5), (1, 1), (2, 1.5), (3.5, .5), (4, 2), (6, 1), (7, 1)],
    [(0, 3), (3, .5), (3.5, .5), (4, 1.5), (5.5, 1.5), (7, 1)],
    [(0, 1.5), (1.5, 1.5), (3, 1), (4, 1.5), (5.5, 1.5), (7, 1)],
]
SPOKEN = [
    [(.5, .5), (1, .5), (1.5, .5), (2, 1), (3, 1), (4, 1.5), (5.5, 1)],
    [(0, .5), (.5, .5), (1, 1), (2, .5), (2.5, .5), (3, 1), (4, 2)],
    [(1, .5), (1.5, .5), (2, .5), (2.5, 1), (3.5, .5), (4, 1), (5, 1.5)],
    [(0, 1), (1, .5), (1.5, 1), (2.5, .5), (3, 1), (4.5, .5), (5, 2)],
    [(.5, 1), (1.5, .5), (2, 1), (3, .5), (3.5, .5), (4, .5), (4.5, 2)],
]
CADENCE = [
    [(0, 1), (1, 1), (2, 1), (3, 1), (4, 4)],
    [(0, 1.5), (1.5, .5), (2, 1), (3, 1), (4, 3.5)],
    [(0, .5), (.5, .5), (1, 1), (2, 1.5), (3.5, .5), (4, 4)],
]
# Shapes in scale steps, stretched over a cell.
SHAPES = [(0, 2, 4, 3), (4, 2, 3, 0), (0, 1, 2, 4), (2, 4, 1, 2), (0, 4, 3, 2), (3, 2, 4, 5), (0, 3, 1, 4), (5, 4, 2, 3)]

X_CHORUS = ["VI VII i i VI VII III III VI VII i VI iv iv V V", "i VI III VII i VI iv V i VI III VII iv V i i",
            "III VII i v VI III iv V III VII i v VI VII i i", "i VII VI V i VII VI V iv VII III VI ii V i i",
            "VI VI VII VII v v i i VI VI VII VII iv V i i", "i iv VII III VI ii V i i iv VII III VI V i i",
            "iv VII III VI iv V i i iv VII III VI ii V i i"]
R_CHORUS = ["i i VI VII i i VI V i i VI VII iv V i i", "i VII VI VII i VII VI V i VII VI VII iv V i i",
            "VI VII i i VI VII i i VI VII III VI iv V i i", "iv iv i i VI VI VII VII iv iv i i VI V i i",
            "i III VII iv i III VI V i III VII iv VI V i i"]
VERSE = ["i i VI VII i i iv V", "i VI iv V i VI VII V", "i i VII VII VI VI V V", "i iv i V i iv VI V", "i v VI iv i v VI V"]
RISE = ["iv iv v v VI VI VII V", "VI VII i III iv iv V V", "iv VII III VI ii ii V V", "VI VI iv iv VII VII V V"]
CIRCLE = ["i iv VII III VI ii V i", "i V i VII III iv V V", "i VI ii V i iv V i", "iv VII III VI ii V i V", "i VII VI V i VII VI V",
          "i i VI VI iv iv V V", "VI VII i i VI VII V V", "i vii i V VI iv V V"]
DARK = ["i i i bII", "i i VI bII", "i bII i VII", "i i iv bII"]

# ---- material: riffs. A = struck, x = palm-muted root, - = hold, . = rest; figures are in scale steps --

SPEED = ["A-xxxxxxA-xxA-xx", "A-xxx-xxA-xxA-A-", "xxxxA-xxxxA-A-A-", "A--xA--xA-xxxxxx", "A-xxA-xxA-xxA-A-", "x-xxx-xxA-xxA-A-"]
TURN = ["A-A-xxxxA-A-A-A-", "A--A--A--A--A-A-", "A-xxA-xxA-A-A-A-", "A---A-A-A---xxxx", "xxA-xxA-xxA-A-A-"]
PICKED = ["AxxAxxAxxAxxAxAx", "xAxAxxAxAxAxxAxA", "AAxxAAxxAAxxAAAA", "AxAxAAAAAxAxAAAA", "xxAAxxAAxAxAAAAA", "AAAxAAAxAAAxAAAA"]
GROOVE = ["A-.xA-.xx.A-A-xx", "A-.A-.xxA-.A-.A-", "x.xA-.x.xxA-.xA-", "A--A--xxx.A-xxA-"]
CHUG = ["xx.xx.xx.xx.xxxx", "x..x..x.x..x..xx", "xxx.xxx.xx.xx.A-", "x.xxx.xxx.xxA-A-", "xxxx..xxxx..A-A-"]
TREMOLO = ["AAAAAAAAAAAAAAAA"]
OPEN_CHORD = ["A-------A-----A-", "A-----A-----A---", "A-A-A-A-A-A-A-A-", "A---A-A-A---A-A-", "A-xxA-xxA-xxA-xx"]
TRIPLE = ["A-xA-xA-xA-A", "A-AA-xA-AxxA", "xxxA-AxxxA-A", "A-xxxxA-xA-x", "AxxAxxAxxAAA"]
TRIPLE_TURN = ["A-AA-AA-AA-A", "AAAAAAAAAAAA", "A--A--A-AA-A"]
TRIPLE_OPEN = ["A--A-AA--A-A", "A-----A--A-A", "A-xA-xA-xA-x"]
BRIGHT = [(0, 2, 1, 4), (0, 5, 4, 2), (0, 6, 5, 4), (0, 3, 2, 1), (4, 3, 2, 1), (0, 2, 3, 4)]
WINDING = [(0, 2, 4, 7, 4, 2), (7, 6, 4, 2, 3, 1), (0, 1, 2, 4, 2, 1), (4, 7, 6, 4, 3, 2, 1), (0, 4, 2, 7, 6, 4, 5, 3), (7, 9, 8, 7, 6, 4, 3, 1)]
EVIL = [(0, 1, 6, 5), (0, 6, 5, 1), (0, 3, 1, 6), (6, 5, 3, 1), (0, 1, 3, 4, 3, 1), (0, 8, 7, 6)]  # semitones

BEATS = {  # kick, snare, cymbal; the cymbal's sound is chosen by the section
    "speed": ("x.....x.x.x...x.", "....x.......x...", "x.x.x.x.x.x.x.x."),
    "double": ("xxxxxxxxxxxxxxxx", "....x.......x...", "x...x...x...x..."),
    "skank": ("x...x...x...x...", "..x...x...x...x.", "x.x.x.x.x.x.x.x."),
    "blast": ("x.x.x.x.x.x.x.x.", ".x.x.x.x.x.x.x.x", "x...x...x...x..."),
    "rock": ("x.....x.x.......", "....x.......x...", "x.x.x.x.x.x.x.x."),
    "groove": ("x..x..x...xx..x.", "....x.......x...", "x.x.x.x.x.x.x.x."),
    "half": ("x.....xx..x...xx", "........x.......", "x...x...x...x..."),
    "ballad": ("x.......x.x.....", "....x.......x...", "x.x.x.x.x.x.x.x."),
    "toms": ("x...x...x...x...", "", ""),
    "shuffle": ("x....xx.x..x", "...x.....x..", "x.xx.xx.xx.x"),
    "shuffle2": ("xxxxxxxxxxxx", "...x.....x..", "x..x..x..x.."),
}


class Song:
    def __init__(self, seed, tonic, low, mode=MINOR):
        self.r = random.Random(seed)
        self.tonic, self.low, self.mode = tonic, low, mode
        self.notes, self.tempos, self.q = [], [], 0.0

    # ---- pitch ----
    def scale(self, chord):
        """Pitch classes in use over a chord: the leading note appears with the dominant."""
        s = list(self.mode)
        if chord in ("V", "vii"):
            s[6] = 11
            s[1] = 2
        elif chord == "bII":
            s[1] = 1
        elif chord == "ii":
            s[1] = 2
        elif chord == "I":
            s[2] = 4
        return {(self.tonic + x) % 12 for x in s}

    def tones(self, chord):
        off, triad = CHORDS[chord]
        return [(self.tonic + off + x) % 12 for x in triad]

    def root(self, chord):
        p = self.tonic + CHORDS[chord][0]
        while p - 12 >= self.low:
            p -= 12
        return p

    def climb(self, p, steps, chord):
        s = self.scale(chord)
        while steps:
            p += 1 if steps > 0 else -1
            if p % 12 in s:
                steps -= 1 if steps > 0 else -1
        return p

    def near(self, p, pcs, lo=0, hi=127):
        return min((x for x in range(lo, hi + 1) if x % 12 in pcs), key=lambda x: (abs(x - p), x))

    @property
    def high(self):
        """The tonic in the register where tunes are sung."""
        return 57 + (self.tonic - 57) % 12

    # ---- writing ----
    def add(self, at, length, pitch, vel, family, ch):
        self.notes.append((self.q + at, length, int(pitch), max(20, min(127, int(vel + self.r.uniform(-4, 4)))), family, ch))

    def tempo(self, pulses):
        us = pulses * 62500
        if self.tempos and self.tempos[-1][0] == self.q:
            self.tempos.pop()
        if not self.tempos or self.tempos[-1][1] != us:
            self.tempos.append((self.q, us))

    def harmony(self, prog, bars, beats=4):
        names = prog.split()
        return [names[int(b / beats) % len(names)] for b in range(bars * 4)]  # one per beat

    # ---- tunes ----
    def theme(self, prog, cells, beats, lift=0):
        """An eight-bar (or shorter) tune: statement, answer, climb and cadence over `prog`.

        Pitches are chosen together by dynamic programming: chord notes where the ear expects them, mostly
        steps, a shape that the answer repeats in sequence, and a close on the home chord."""
        r, n = self.r, len(cells)
        harm = self.harmony(prog, n * 2, beats)
        base, lo, hi = self.high, self.high - 3, self.high + 17
        shape, other = r.sample(SHAPES, 2)
        level = [lift, lift + r.choice((-1, 1, 2)), lift + r.choice((3, 4)), lift + 1] if n == 4 else [lift + 2 * k for k in range(n)]
        events, target = [], []
        for c, cell in enumerate(cells):
            sh = other if n == 4 and c == 2 else shape
            if c == n - 1:
                sh = (4, 3, 1, 0) if n == 4 else (2, 3, 4, 5)
            for k, (b, d) in enumerate(cell):
                x = k / max(1, len(cell) - 1) * 3
                i = min(2, int(x))
                deg = level[c] * (c < n - 1 or n < 4) + sh[i] + (sh[i + 1] - sh[i]) * (x - i)
                events.append((c * 8 + b, d))
                target.append(base + deg * 12 / 7)
        leap = {0: 1.1, 1: .1, 2: 0, 3: .35, 4: .4, 5: .8, 7: 1.2, 8: 1.9, 9: 2.2, 12: 1.9}
        cost, back = {}, []
        for k, (b, d) in enumerate(events):
            chord = harm[int(b)]
            tones, sc = self.tones(chord), self.scale(chord)
            strong = b % 2 == 0 or d >= 1.5
            new, link = {}, {}
            for p in range(lo, hi + 1):
                if p % 12 not in sc:
                    continue
                here = abs(p - target[k]) * .28 + r.random() * .5
                if p % 12 not in tones:
                    here += 3.2 if strong else .5
                if k == len(events) - 1:
                    here += {0: 0, 3: 1, 7: 1}.get((p - self.tonic) % 12, 6) if n == 4 else 0
                if not cost:
                    new[p], link[p] = here, None
                    continue
                def step(o):
                    c = cost[o] + leap.get(abs(p - o), 3.5)
                    return c + (2.5 if (o - self.tonic) % 12 == 11 and p - o not in (0, 1) else 0)
                o = min(cost, key=step)
                new[p], link[p] = step(o) + here, o
            cost = new
            back.append(link)
        p = min(cost, key=cost.get)
        line = []
        for link in reversed(back):
            line.append(p)
            p = link[p]
        line.reverse()
        return dict(harm=harm, bars=n * 2, tune=[(b, d, p - self.tonic) for (b, d), p in zip(events, line)])

    def sing(self, th, scale, ch=LEAD, family=GUITAR, vel=98, twin=0, octave=0, upto=None, at=0.0):
        """Play a theme; `scale` is quarters per written beat. twin: 1 a third above, -1 below."""
        for b, d, p in th["tune"]:
            if upto and b >= upto:
                break
            p += self.tonic + octave * 12
            accent = 5 if b % 4 == 0 else 0
            length = d * scale * (.96 if d >= 1 else .9)
            self.add(at + b * scale, length, p, vel + accent, family, ch)
            if twin:
                self.add(at + b * scale, length, self.third(p, th["harm"][int(b)], twin, d >= 1), vel - 10, family, TWIN)

    def third(self, p, chord, way, chordal):
        if chordal:
            pcs = self.tones(chord)
            for gap in (3, 4, 5, 6, 7, 8):
                if (p + way * gap) % 12 in pcs:
                    return p + way * gap
        return self.climb(p, 2 * way, chord)

    def stretched(self, th, scale):
        return [th["harm"][min(len(th["harm"]) - 1, int(b / scale))] for b in range(int(th["bars"] * 4 * scale))]

    # ---- rhythm section ----
    def riff(self, harm, cells, chords=True, evil=False, vel=104, bass=True, twin=False, bass_runs=True, octave=0):
        """Guitar and bass from a cycle of (pattern, figure) bars. Returns where the guitar struck."""
        hits, bars = [], len(harm) // 4
        for bar in range(bars):
            pat, fig = cells[bar % len(cells)]
            step, k, n = 4 / len(pat), 0, 0
            while k < len(pat):
                c, at = pat[k], bar * 4 + k * step
                chord = harm[min(len(harm) - 1, int(at + 1e-6))]
                root = self.root(chord)
                hold = 1
                while k + hold < len(pat) and pat[k + hold] == "-":
                    hold += 1
                p = root
                if c == "A":
                    d = fig[(n // 4 if pat in TREMOLO else n) % len(fig)]
                    p = root + d if evil else self.climb(root, d, chord)
                    n += 1
                    long = hold > 1
                    self.add(at, step * hold * (.94 if long else .86), p + octave, vel + (6 if k == 0 else 0), GUITAR, RHYTHM)
                    if chords and long:
                        self.add(at, step * hold * .94, p + octave + (6 if chord in ("ii", "vii") and d == 0 else 7), vel - 6, GUITAR, RHYTHM)
                    if twin:
                        q = p + 12
                        self.add(at, step * hold * .9, q, vel - 8, GUITAR, LEAD)
                        self.add(at, step * hold * .9, q + 3 if evil else self.climb(q, 2, chord), vel - 14, GUITAR, TWIN)
                elif c == "x":
                    self.add(at, step * .8, p, vel - 12 + (8 if k % 4 == 0 else 0), MUTED, RHYTHM)
                if c in "Ax":
                    hits.append(at)
                    if bass and (c == "A" and hold > 1 or k % 2 == 0):
                        self.add(at, step * max(hold, 2 if k + 1 < len(pat) and pat[k + 1] != "." else 1) * .92, p - 12, 100, BASS, LOW)
                k += hold if c in "A" else 1
        return hits

    def walk(self, harm, busy=True, vel=98):
        """A bass line of its own: roots and fifths, then steps into the next chord."""
        beats = len(harm)
        for b in range(beats):
            chord, nxt = harm[b], harm[(b + 1) % beats]
            p, goal = self.root(chord) - 12, self.root(nxt) - 12
            if nxt != chord and b % 2:
                a = self.climb(goal, 1 if p > goal else -1, chord)
                line = (self.climb(goal, 2 if p > goal else -2, chord), a)
            else:
                line = ((p, p), (p, p + 12), (p + (6 if chord in ("ii", "vii") else 7), p))[b % 3 if busy else 0]
            for k, x in enumerate(line):
                self.add(b + k / 2, .46, max(24, x), vel - 6 * k, BASS, LOW)

    def drums(self, bars, beat, cym=HAT, lock=None, fill=1, crash=4, vel=104):
        kick, snare, top = BEATS[beat]
        n = len(kick)
        step = 4 / n
        end = bars * 4 - {0: 0, 1: 2, 2: 4}[fill]
        for bar in range(bars):
            o = bar * 4
            struck = crash and bar % crash == 0
            if struck:
                self.add(o, 1.5, CRASH, 108, DRUMS, KIT)
            for k in range(n):
                at = o + k * step
                if at >= end - 1e-6:
                    break
                main = k % (n // 4) == 0
                if lock is None and kick[k] == "x":
                    self.add(at, .1, KICK, vel + (6 if main else -4), DRUMS, KIT)
                if snare and snare[k] == "x":
                    self.add(at, .12, SNARE, vel + 8 if beat != "blast" else vel - 2, DRUMS, KIT)
                if top and top[k] == "x" and not (struck and k == 0):
                    self.add(at, .1, cym, 88 if main else 70, DRUMS, KIT)
                if beat == "toms" and not k % 2:
                    self.add(at, .2, (41, 41, 45, 41, 43, 41, 47, 45)[k // 2], 92 if main else 76, DRUMS, KIT)
        if lock is not None:
            for at in lock:
                if at < end - 1e-6:
                    self.add(at, .1, KICK, vel, DRUMS, KIT)
        if fill:
            self.fill(end, bars * 4 - end, 3 if n == 12 else 4)

    def fill(self, at, beats, sub):
        r, n = self.r, int(beats * sub)
        kind = r.randrange(4)
        toms = (48, 47, 45, 43, 41)
        for k in range(n):
            t, x = at + k / sub, k / n
            drum = toms[int(x * 5)]
            if kind == 0:
                drum = SNARE if x < .25 else toms[1 + int((x - .25) / .75 * 4)]
            elif kind == 1 and k % sub >= sub - 2:
                drum = KICK
            elif kind == 2:
                drum = SNARE if k % sub == 0 else drum
            elif kind == 3 and k % 3 == 2:
                drum = KICK
            self.add(t, .15, drum, 92 + 18 * x, DRUMS, KIT)
            if k % sub == 0 and drum != KICK:
                self.add(t, .1, KICK, 92, DRUMS, KIT)

    # ---- keyboards ----
    def piano(self, harm, vel=66, rate=2, low=True):
        """Broken chords, a new hand position for each harmony."""
        for b, chord in enumerate(harm):
            root = 36 + (self.tonic + CHORDS[chord][0] - 36) % 12
            a, c, e = CHORDS[chord][1]
            figure = (0, e, 12, 12 + c, 12 + e, 12 + c, 12, e) if rate == 2 else (0, e, 12, 12 + c, 12 + e, 24, 12 + e, 12 + c)
            fresh = b == 0 or harm[b - 1] != chord or b % 4 == 0
            self.phase = 0 if fresh else self.phase + rate
            for k in range(rate):
                i = (self.phase + k) % 8
                self.add(b + k / rate, 1.6 / rate, root + figure[i], vel + (8 if i == 0 else -4), PIANO, KEYS)
            if low and fresh:
                self.add(b, 2, root - 12, vel + 4, PIANO, KEYS)

    def strings(self, harm, vel=62, octave=0):
        """Held triads that move as little as possible."""
        b, last = 0, [55, 60, 64]
        while b < len(harm):
            n = 1
            while b + n < len(harm) and harm[b + n] == harm[b] and n < 8:
                n += 1
            best = None
            for inv in range(3):
                t = [x % 12 for x in self.tones(harm[b])]
                t = t[inv:] + t[:inv]
                for o in (48, 60):
                    v = [o + t[0]]
                    for x in t[1:]:
                        v.append(v[-1] + (x - v[-1]) % 12)
                    c = sum(abs(x - y) for x, y in zip(v, last))
                    if best is None or c < best[0]:
                        best = c, v
            last = best[1]
            for p in last:
                self.add(b, n * .99, p + 12 * octave, vel, STRINGS, PADS)
            b += n

    # ---- solos ----
    def lick(self, kind, at, beats, sub, p, harm, vel=100, twin=False, ch=LEAD):
        """Fill `beats` with `sub` notes a beat, starting near p. Returns the last pitch."""
        lo, hi = self.high - 2, min(90, self.high + 24)
        n = int(beats * sub)
        r = self.r
        up = p < (lo + hi) / 2
        seq, chord0 = [], None
        degree = 0
        for k in range(n):
            chord = harm[int(at + k / sub + 1e-6) % len(harm)]
            sc = self.scale(chord)
            notes = [x for x in range(lo, hi + 1) if x % 12 in sc]
            if kind in ("sweep", "skip", "roll"):
                notes = [x for x in range(lo, hi + 1) if x % 12 in self.tones(chord)]
            if chord != chord0 or k == 0:
                here = seq[-1] if seq else p
                start = min(range(len(notes)), key=lambda i: abs(notes[i] - here))
                if kind in ("sweep", "roll"):
                    start = min(start, max(0, len(notes) - 6))
                chord0, since = chord, 0
            m = len(notes)
            j = since
            if kind == "run":
                pos = j if up else -j
            elif kind == "fours":
                pos = (j // 4 + j % 4) * (1 if up else -1)
            elif kind == "threes":
                pos = (j // 3 + j % 3) * (1 if up else -1)
            elif kind == "sweep":
                pos = (0, 1, 2, 3, 4, 5, 4, 3, 2, 1)[j % 10]
            elif kind == "skip":
                pos = (0, 2, 1, 3, 2, 4, 3, 5)[j % 8] * (1 if up else -1)
            elif kind == "roll":
                pos = (0, 1, 2, 3, 2, 1)[j % 6] if sub % 3 == 0 else (0, 1, 2, 1, 3, 2, 1, 2)[j % 8]
            elif kind == "pedal":
                pos = 0 if j % 2 == 0 else -(1 + (j // 2) % 7)
            elif kind == "turn":
                pos = (0, 1, 0, -1)[j % 4] + (j // 4) * (1 if up else -1)
            i = start + pos
            span = 2 * (m - 1)  # fold back at the ends of the neck
            i %= span
            seq.append(notes[i if i < m else span - i])
            since += 1
        for k, x in enumerate(seq):
            t = at + k / sub
            self.add(t, .95 / sub, x, vel + (8 if k % sub == 0 else 0), GUITAR, ch)
            if twin:
                chord = harm[int(t + 1e-6) % len(harm)]
                self.add(t, .95 / sub, self.climb(x, 2, chord), vel - 10, GUITAR, TWIN)
        return seq[-1]

    def cry(self, at, beats, p, harm, twin=False):
        """A phrase that breathes: a pickup turn, then a long chord note with vibrato."""
        chord = harm[int(at) % len(harm)]
        top = self.near(p + self.r.choice((2, 4, 5)), self.tones(chord), self.high + 3, self.high + 22)
        figure = self.r.choice((((0, .5, 1), (.5, .5, 2), (1, 2, 1), (3, .5, 0), (3.5, .5, -1)),
                                ((0, 2.5, 0), (2.5, .5, -1), (3, .5, 0), (3.5, .5, 1)),
                                ((0, 1.5, 0), (1.5, .5, -1), (2, 1.5, -2), (3.5, .5, -1))))
        for b, d, s in figure:
            b, d = b * beats / 4, d * beats / 4
            c = harm[int(at + b) % len(harm)]
            x = self.near(top, self.scale(c))
            x = self.climb(x, s, c) if s else x
            if d >= 1:
                x = self.near(x, self.tones(c))
            self.add(at + b, d * .96, x, 106, GUITAR, LEAD)
            if twin:
                self.add(at + b, d * .96, self.third(x, c, -1, d >= 1), 94, GUITAR, TWIN)
            p = x
        return p

    def solo(self, harm, sub, flavour, twin_from=None, at=0):
        """Four-bar sentences: sing, run, sing or arpeggiate, run up to a held note."""
        r, p, bars = self.r, self.high + 7, len(harm) // 4
        kinds = {"x": ["fours", "run", "sweep", "pedal", "threes", "sweep"],
                 "shred": ["skip", "fours", "roll", "turn", "threes", "sweep", "pedal", "run"]}[flavour]
        bag = []
        def draw():
            if not bag:
                bag.extend(r.sample(kinds, len(kinds)))
            return bag.pop()
        plans = ("crly", "ccrr", "lrcr", "rrcy") if flavour == "x" else ("rrly", "lrrc", "crrr", "llry")
        for s in range(0, bars, 4):
            twin = twin_from is not None and s >= twin_from
            plan, same = r.choice(plans), draw()
            if twin:
                plan, same = "llly", r.choice(("sweep", "fours", "pedal", "roll"))
            for b in range(min(4, bars - s)):
                t, c = at + (s + b) * 4, plan[b]
                if c == "c":
                    p = self.cry(t, 4, p, harm, twin)
                elif c == "y":
                    p = self.lick("run", t, 2, sub, p, harm, twin=twin)
                    chord = harm[int(t + 2) % len(harm)]
                    p = self.near(p, self.tones(chord), self.high + 5, self.high + 24)
                    self.add(t + 2, 1.9, p, 112, GUITAR, LEAD)
                    if twin:
                        self.add(t + 2, 1.9, self.third(p, chord, -1, True), 98, GUITAR, TWIN)
                else:
                    p = self.lick(same if c == "l" else draw(), t, 4, sub, p, harm, twin=twin)

    # ---- joints ----
    def stop(self, chord="V", beats=4, sub=4, lead=True):
        """The band hits and falls silent; a run leads into what comes next."""
        for at in (0, .75) if beats >= 4 else (0,):
            p = self.root(chord)
            for x, f, ch in ((p, GUITAR, RHYTHM), (p + 7, GUITAR, RHYTHM), (p - 12, BASS, LOW)):
                self.add(at, .4, x, 112, f, ch)
            for d in (KICK, SNARE, CRASH):
                self.add(at, .4, d, 112, DRUMS, KIT)
        if lead:
            self.lick(self.r.choice(("run", "fours", "threes")), 1.5 if beats >= 4 else 1, beats - (1.5 if beats >= 4 else 1), sub, self.high + 2, [chord] * beats, 106)
        self.q += beats

    def ending(self, kind, theme=None, slow=12):
        if kind == "piano":
            self.tempo(slow)
            harm = theme["harm"][-16:]
            self.piano(harm, 58)
            self.strings(harm, 50)
            base = (theme["bars"] * 4 - 16)
            for b, d, p in theme["tune"]:
                if b >= base:
                    self.add(b - base, d, p + self.tonic + 12, 74, PIANO, KEYS)
            self.q += 16
            for k, x in enumerate((0, 7, 12, 15, 19, 24)):
                self.add(k * .25, 6, 36 + self.tonic % 12 + x, 56, PIANO, KEYS)
            self.q += 8
            return
        names = ("VI", "VII", "i") if kind == "rise" else ("i", "bII", "i") if kind == "evil" else ("iv", "V", "i")
        for at, c in zip((0, 2, 4), names):
            p, long = self.root(c), 7 if at == 4 else 1.7
            for x, f, ch in ((p, GUITAR, RHYTHM), (p + 7, GUITAR, RHYTHM), (p + 12, GUITAR, RHYTHM), (p - 12, BASS, LOW)):
                self.add(at, long, x, 112, f, ch)
            top = self.near(self.high + 12, self.tones(c))
            self.add(at, long, top, 108, GUITAR, LEAD)
            self.add(at, long, self.third(top, c, -1, True), 96, GUITAR, TWIN)
            for d in (KICK, CRASH):
                self.add(at, 1, d, 115, DRUMS, KIT)
            if at < 4:
                for k in range(8):
                    self.add(at + k / 4, .1, (SNARE, SNARE, 48, 48, 45, 45, 41, 41)[k] if at else KICK, 98, DRUMS, KIT)
        self.q += 12


def cells(r, main, turn, figures, calm=False):
    """Four bars that state a riff, repeat it, and turn it round."""
    a, b = r.sample(main, 2) if len(main) > 1 else main * 2
    t = r.choice(turn)
    f, g = r.sample(figures, 2)
    if calm:
        f = (0,)
    return r.choice(([(a, f), (a, f), (a, f), (t, g)], [(a, f), (b, f), (a, f), (t, g)], [(a, f), (a, g), (b, f), (t, g)]))


# ---- forms ---------------------------------------------------------------------------------------------

def band_theme(s, th, scale, beat, patterns, cym=RIDE, twin=0, pads=False, keys=False, octave=0, fill=1, vel=100, walk=False):
    """A theme with the whole band beneath it."""
    harm = s.stretched(th, scale)
    pats = s.r.sample(patterns, 2)
    lock = s.riff(harm, [(pats[0], (0,))] * 3 + [(pats[1], (0,))], bass=not walk)
    if walk:
        s.walk(harm)
    s.sing(th, scale, vel=vel + 8, twin=twin, octave=octave)
    if pads:
        s.strings(harm, 60)
    if keys:
        s.piano(harm, 72, 2, False)
    s.drums(len(harm) // 4, beat, cym, fill=fill, lock=lock if beat in ("groove", "half") else None)
    s.q += len(harm)


def riff_part(s, bars, prog, cs, beat, cym=HAT, lock=False, beats=4, fill=1, **kw):
    harm = s.harmony(prog, bars, beats)
    hits = s.riff(harm, cs, **kw)
    s.drums(bars, beat, cym, lock=hits if lock else None, fill=fill)
    s.q += bars * 4


def solo_part(s, bars, prog, sub, flavour, beat, patterns, twin_from=None, pads=False):
    harm = s.harmony(prog, bars)
    pats = s.r.sample(patterns, 2)
    s.riff(harm, [(pats[0], (0,)), (pats[0], (0,)), (pats[0], (0,)), (pats[1], (0,))], vel=94, bass=False)
    s.walk(harm)
    if pads:
        s.strings(harm, 56)
    s.solo(harm, sub, flavour, twin_from)
    s.drums(bars, beat, RIDE)
    s.q += bars * 4


def quiet(s, th, scale, tempo, upto=None, pads=True, lead=PIANO, rate=2):
    """A theme alone on the piano, with strings."""
    s.tempo(tempo)
    beats = int((upto or th["bars"] * 4) * scale)
    harm = s.stretched(th, scale)[:beats]
    s.piano(harm, 62, rate)
    if pads:
        s.strings(harm, 52)
    if lead == PIANO:
        s.sing(th, scale, KEYS, PIANO, 84, octave=1, upto=upto)
    else:
        s.sing(th, scale, LEAD, GUITAR, 92, upto=upto)
    s.q += beats


def themes(s, choruses, verse_bars=8):
    r = s.r
    a, b = r.sample(SOARING, 2)
    chorus = s.theme(r.choice(choruses), [a, a, b, r.choice(CADENCE)], 2, lift=2)
    a, b = r.sample(SPOKEN, 2)
    verse = s.theme(r.choice(VERSE), [a, a, b, r.choice(CADENCE)][: verse_bars // 2], 4 if verse_bars == 8 else 2)
    rise = s.theme(r.choice(RISE), [r.choice(SOARING), r.choice(SOARING)], 1, lift=1)
    return chorus, verse, rise


def x_epic(s, v):
    """Piano prelude, speed metal, twin leads, a hush, and the chorus again a step higher."""
    r = s.r
    chorus, verse, rise = themes(s, X_CHORUS, 4)
    main = cells(r, SPEED, TURN, BRIGHT)
    quiet(s, chorus, 1, r.choice((10, 11)), upto=(16, 32)[v % 2])
    s.tempo(5)
    if v % 3 == 0:
        s.stop("V")
    riff_part(s, 8, r.choice(("i i VI VII", "i VI VII i", "i i i V")), main, "speed", OPEN)
    band_theme(s, verse, 2, "speed", SPEED, HAT)
    if v % 2:
        riff_part(s, 4, "i", main, "double", CRASH)
        band_theme(s, verse, 2, "double", SPEED, HAT)
    band_theme(s, rise, 2, "toms" if v % 3 else "skank", OPEN_CHORD, pads=True, fill=2)
    band_theme(s, chorus, 2, "double", OPEN_CHORD, RIDE, twin=-1, pads=True)
    if v % 4 == 1:
        riff_part(s, 8, r.choice(DARK), cells(r, TREMOLO, CHUG, EVIL), "blast", CHINA, evil=True)
    else:
        riff_part(s, 4, "i i VI V", main, "skank", CRASH)
    solo_part(s, 16, r.choice(CIRCLE), 4, "x", "double", SPEED, 8 if v % 2 else 12, pads=True)
    quiet(s, chorus, 1, r.choice((11, 12)), upto=16)
    s.tempo(5)
    s.stop("V")
    s.tonic += r.choice((1, 2))
    band_theme(s, chorus, 2, "double", OPEN_CHORD, CRASH, twin=1, pads=True, keys=True, vel=104)
    s.ending(("rise", "piano", "fourth")[v % 3], chorus)


def x_ballad(s, v):
    """A piano song that the band enters twice, each time larger."""
    r, t = s.r, s.r.choice((10, 11, 12))
    chorus, verse, rise = themes(s, X_CHORUS)
    quiet(s, chorus, 1, t, upto=16, pads=False)
    quiet(s, verse, 1, t, upto=None)
    harm = s.stretched(rise, 1)
    s.piano(harm, 70)
    s.strings(harm, 64)
    s.sing(rise, 1, vel=92)
    s.walk(harm, False, 84)
    s.drums(4, "ballad", HAT, fill=2, crash=0, vel=92)
    s.q += 16
    heavy = ["A-----A-A---A---", "A-------A---A-A-", "A---A-----A-A---"]
    band_theme(s, chorus, 1, "ballad", heavy, RIDE, pads=True, keys=True)
    if v % 2:  # the storm in the middle: double time, same pulse
        s.tempo(5)
        riff_part(s, 8, r.choice(("i VI VII V", "i i VI bII")), cells(r, SPEED, TURN, BRIGHT), "double", CRASH)
        solo_part(s, 16, r.choice(CIRCLE), 4, "x", "speed", SPEED, 8, pads=True)
        s.stop("V")
        s.tempo(t)
    else:
        harm = s.harmony(r.choice(CIRCLE), 8)
        s.riff(harm, [(p, (0,)) for p in heavy], bass=False)
        s.walk(harm)
        s.strings(harm, 60)
        s.solo(harm, 6, "x", 4)
        s.drums(8, "ballad", RIDE)
        s.q += 32
    quiet(s, verse, 1, t, upto=16)
    s.tonic += r.choice((1, 2))
    band_theme(s, chorus, 1, "half" if v % 3 == 2 else "ballad", heavy, CRASH, twin=-1, pads=True, keys=True, vel=106)
    s.ending("piano", chorus, t + 1)


def x_violence(s, v):
    """Thrash and death metal first, with a tune breaking through the middle."""
    r = s.r
    chorus, verse, _ = themes(s, X_CHORUS, 4)
    main, dark = cells(r, SPEED, TURN, BRIGHT), cells(r, TREMOLO, TURN, EVIL)
    crush = cells(r, CHUG, CHUG, EVIL)
    s.tempo(5)
    if v % 2:
        riff_part(s, 8, r.choice(DARK), dark, "blast", CRASH, evil=True)
    else:
        riff_part(s, 4, "i", main, "toms", fill=2)
    riff_part(s, 8, r.choice(DARK), main, "skank", HAT)
    band_theme(s, verse, 2, "skank", SPEED, HAT)
    riff_part(s, 8, r.choice(DARK), dark, "blast", CHINA, evil=True)
    band_theme(s, chorus, 2, "double", OPEN_CHORD, RIDE, twin=-1, pads=v % 3 == 0)
    s.tempo(r.choice((7, 8)))
    riff_part(s, 8, r.choice(DARK), crush, "half", CHINA, lock=True, evil=True)
    s.tempo(5)
    s.stop("V")
    solo_part(s, 16, r.choice(CIRCLE), 4, "x", "double", SPEED, 12)
    riff_part(s, 4, "i", main, "skank", CRASH)
    band_theme(s, chorus, 2, "double", SPEED, CRASH, twin=1, pads=True, vel=104)
    riff_part(s, 4, r.choice(DARK), dark, "blast", CRASH, evil=True, fill=2)
    s.ending("evil" if v % 2 else "fourth")


def x_symphony(s, v):
    """Strings and drums set out a classical sequence; the guitars take it over."""
    r, t = s.r, (6, 5, 7)[v % 3]
    k = 1 if t == 7 else 2
    chorus, verse, rise = themes(s, X_CHORUS, 8 if k == 1 else 4)
    main = cells(r, SPEED, TURN, BRIGHT)
    prog = r.choice(CIRCLE)
    s.tempo(t)
    harm = s.harmony(prog, 8)
    s.strings(harm, 72)
    s.strings(harm, 54, 1)
    s.piano(harm, 70, 4)
    s.q += 16
    s.drums(4, "toms", fill=2)
    s.q += 16
    harm = s.harmony(prog, 8)
    s.riff(harm, main)
    s.solo(harm, 4, "x", 0)
    s.strings(harm, 62)
    s.drums(8, "double", CRASH)
    s.q += 32
    band_theme(s, verse, k, "speed", SPEED, HAT)
    band_theme(s, rise, k, "double", OPEN_CHORD, pads=True, fill=2)
    band_theme(s, chorus, k, "double", OPEN_CHORD, RIDE, pads=True, keys=True)
    riff_part(s, 4, "i i VI V", main, "skank", CRASH)
    band_theme(s, verse, k, "speed", SPEED, RIDE, twin=1)
    solo_part(s, 16, r.choice(CIRCLE), 4 if t < 7 else 6, "x", "double", SPEED, 8, pads=True)
    quiet(s, rise, 1, r.choice((10, 11)))
    s.tempo(t)
    s.stop("V")
    s.tonic += r.choice((0, 1, 2))
    band_theme(s, chorus, k, "double", SPEED, CRASH, twin=-1, pads=True, keys=True, vel=104)
    s.ending(("fourth", "rise", "piano")[v % 3], chorus)


def x_gallop(s, v):
    """Mid-tempo heavy metal with a broad chorus."""
    r, t = s.r, (7, 6)[v % 2]
    chorus, verse, rise = themes(s, X_CHORUS)
    main = cells(r, SPEED[1:], TURN, BRIGHT)
    k = 1
    if v % 2:
        quiet(s, rise, 1, 10)
    s.tempo(t)
    riff_part(s, 4, "i", main, "toms", fill=2)
    riff_part(s, 8, r.choice(("i i VI VII", "i VII VI V")), main, "groove", OPEN, lock=True)
    band_theme(s, verse, k, "rock", SPEED, HAT)
    band_theme(s, rise, k, "toms", OPEN_CHORD, pads=True, fill=2)
    band_theme(s, chorus, k, "rock", OPEN_CHORD, RIDE, twin=-1, pads=True, walk=True)
    riff_part(s, 4, "i i VI V", main, "groove", CRASH, lock=True)
    band_theme(s, verse, k, "groove", SPEED, HAT)
    band_theme(s, chorus, k, "double", OPEN_CHORD, RIDE, twin=-1, pads=True)
    riff_part(s, 8, r.choice(DARK), cells(r, CHUG, CHUG, EVIL), "half", CHINA, lock=True, evil=True)
    solo_part(s, 16, r.choice(CIRCLE), 6 if t == 7 else 4, "x", "double", SPEED, 8, pads=True)
    s.stop("V")
    s.tonic += r.choice((1, 2))
    band_theme(s, chorus, k, "double", OPEN_CHORD, CRASH, twin=1, pads=True, keys=True, vel=104)
    s.ending("rise" if v % 3 else "piano", chorus)


def r_shred(s, v):
    """An instrumental built on a picked theme, traded and then harmonised."""
    r, t = s.r, (6, 7)[v % 2]
    sub = 4 if t == 6 else 6
    chorus, _, rise = themes(s, R_CHORUS)
    main, second = cells(r, PICKED, PICKED, WINDING), cells(r, SPEED, TURN, WINDING)
    prog = r.choice(("i i VI VII", "i VII VI V", "i i iv V"))
    s.tempo(t)
    if v % 3:
        s.riff(s.harmony("i", 4), main, chords=False, bass=False)
        for b in range(16):
            s.add(b, .1, HAT, 84, DRUMS, KIT)
        s.q += 16
    else:
        s.stop("i", 4, sub)
    riff_part(s, 8, prog, main, "speed", HAT, chords=False, octave=0)
    riff_part(s, 8, prog, main, "double", RIDE, chords=False, twin=True)
    band_theme(s, chorus, 1, "groove", GROOVE, RIDE, walk=True)
    solo_part(s, 8, r.choice(CIRCLE), sub, "shred", "speed", SPEED)
    riff_part(s, 4, prog, main, "double", CRASH, chords=False, twin=True)
    s.stop("V", 4, sub)
    riff_part(s, 8, r.choice(DARK), second, "skank", CHINA)
    solo_part(s, 16, r.choice(CIRCLE), sub, "shred", "double", SPEED, 8)
    band_theme(s, rise, 1, "toms", OPEN_CHORD, fill=2)
    band_theme(s, chorus, 1, "double", OPEN_CHORD, CRASH, twin=1, vel=104)
    riff_part(s, 8, prog, main, "double", CRASH, chords=False, twin=True, fill=2)
    s.ending("fourth" if v % 2 else "rise")


def r_speed(s, v):
    """Flat-out street metal: riff, verse, chorus, and two guitars racing."""
    r = s.r
    chorus, verse, _ = themes(s, R_CHORUS, 4)
    main, break_ = cells(r, SPEED, TURN, WINDING), cells(r, PICKED, TURN, WINDING)
    s.tempo(5)
    if v % 2:
        s.lick("sweep", 0, 8, 4, s.high, s.harmony("i V", 2), twin=True)
        s.q += 8
    s.stop("V")
    riff_part(s, 8, r.choice(("i", "i i VI VII")), main, "speed", OPEN)
    band_theme(s, verse, 2, "speed", SPEED, HAT)
    riff_part(s, 4, "i", main, "skank", CRASH)
    band_theme(s, chorus, 2, "double", OPEN_CHORD, RIDE, twin=1 if v % 2 else -1)
    riff_part(s, 8, "i i iv V", break_, "double", CRASH, chords=False, twin=True)
    solo_part(s, 24 if v % 3 == 0 else 16, r.choice(CIRCLE), 4, "shred", "double", SPEED, 8)
    if v % 2 == 0:
        riff_part(s, 8, r.choice(DARK), cells(r, TREMOLO, CHUG, EVIL), "blast", CHINA, evil=True)
    s.stop("V")
    band_theme(s, verse, 2, "double", SPEED, RIDE)
    band_theme(s, chorus, 2, "double", OPEN_CHORD, CRASH, twin=1, vel=104)
    riff_part(s, 4, "i", main, "double", CRASH, fill=2)
    s.ending("rise" if v % 2 else "fourth")


def r_shuffle(s, v):
    """A fast metal shuffle in triplets."""
    r, t = s.r, (6, 7, 8)[v % 3]
    chorus, verse, rise = themes(s, R_CHORUS)
    main = cells(r, TRIPLE, TRIPLE_TURN, WINDING)
    lively = cells(r, TRIPLE, TRIPLE_TURN, BRIGHT)
    sub = 6 if t > 6 else 3
    s.tempo(t)
    riff_part(s, 4, "i", main, "shuffle", HAT, chords=v % 2 == 0)
    riff_part(s, 8, r.choice(("i i VI VII", "i i iv V", "i VII VI V")), main, "shuffle", OPEN, twin=v % 2 == 1)
    band_theme(s, verse, 1, "shuffle", TRIPLE, HAT)
    band_theme(s, rise, 1, "shuffle2", TRIPLE_OPEN, fill=2)
    band_theme(s, chorus, 1, "shuffle", TRIPLE_OPEN, RIDE, twin=-1)
    riff_part(s, 8, "i i iv V", lively, "shuffle2", CRASH, twin=True)
    band_theme(s, verse, 1, "shuffle", TRIPLE, RIDE)
    solo_part(s, 16, r.choice(CIRCLE), sub, "shred", "shuffle2", TRIPLE, 8)
    s.stop("V", 4, sub)
    band_theme(s, chorus, 1, "shuffle2", TRIPLE_OPEN, CRASH, twin=1, vel=104)
    riff_part(s, 8, "i i VI V", main, "shuffle2", CRASH, twin=True, fill=2)
    s.ending("rise" if v % 2 else "fourth")


def r_death(s, v):
    """Technical death metal: blasts, stop-start chugs, and shred over the wreckage."""
    r, t = s.r, (6, 5)[v % 2]
    chorus, _, _ = themes(s, R_CHORUS)
    dark, crush = cells(r, TREMOLO, TURN, EVIL), cells(r, CHUG, TURN, EVIL)
    tech = cells(r, PICKED, PICKED, EVIL)
    k = 2
    s.tempo(t)
    riff_part(s, 8, r.choice(DARK), crush, "groove", CHINA, lock=True, evil=True, fill=2)
    riff_part(s, 8, r.choice(DARK), dark, "blast", CRASH, evil=True)
    riff_part(s, 8, r.choice(DARK), tech, "skank", HAT, evil=True, chords=False)
    riff_part(s, 8, r.choice(DARK), tech, "double", RIDE, evil=True, chords=False, twin=True)
    s.stop("V")
    band_theme(s, chorus, k, "blast" if v % 3 == 0 else "double", OPEN_CHORD, RIDE, twin=-1)
    s.tempo(8)
    riff_part(s, 8, r.choice(DARK), crush, "half", CHINA, lock=True, evil=True)
    s.tempo(t)
    solo_part(s, 16, r.choice(CIRCLE), 4, "shred", "double", SPEED, 12)
    riff_part(s, 8, r.choice(DARK), dark, "blast", CHINA, evil=True)
    band_theme(s, chorus, k, "double", OPEN_CHORD, CRASH, twin=1, vel=104)
    riff_part(s, 8, r.choice(DARK), crush, "groove", CRASH, lock=True, evil=True, fill=2)
    s.ending("evil")


def r_groove(s, v):
    """Syncopated heavy metal with a busy bass and sextuplet solos."""
    r, t = s.r, (8, 7)[v % 2]
    chorus, verse, rise = themes(s, R_CHORUS)
    main, run = cells(r, GROOVE, TURN, WINDING), cells(r, PICKED, PICKED, WINDING)
    s.tempo(t)
    if v % 2:
        s.walk(s.harmony("i i VI V", 4))
        s.drums(4, "groove", HAT, crash=0)
        s.q += 16
    riff_part(s, 8, r.choice(("i", "i i VI VII")), main, "groove", OPEN, lock=True)
    band_theme(s, verse, 1, "groove", GROOVE, HAT)
    band_theme(s, rise, 1, "toms", OPEN_CHORD, fill=2)
    band_theme(s, chorus, 1, "rock", OPEN_CHORD, RIDE, twin=-1, walk=True)
    riff_part(s, 4, "i i iv V", run, "double", CRASH, chords=False, twin=True)
    s.stop("V", 4, 6)
    solo_part(s, 16, r.choice(CIRCLE), 6, "shred", "groove", GROOVE, 8)
    riff_part(s, 4, r.choice(DARK), cells(r, CHUG, TURN, EVIL), "half", CHINA, lock=True, evil=True)
    band_theme(s, chorus, 1, "double", OPEN_CHORD, CRASH, twin=1, vel=104)
    riff_part(s, 4, "i i VI V", main, "double", CRASH, fill=2)
    s.ending("rise" if v % 2 else "fourth")


X = [(x_epic, "Speed metal epic with piano prelude"), (x_violence, "Thrash and death metal with a melodic chorus"),
     (x_ballad, "Piano power ballad"), (x_symphony, "Symphonic speed metal"), (x_gallop, "Anthemic heavy metal")]
R = [(r_shred, "Instrumental shred"), (r_death, "Technical death metal"), (r_speed, "Speed metal with twin leads"),
     (r_shuffle, "Metal shuffle"), (r_groove, "Syncopated heavy metal")]
KEYS_X, KEYS_R = (40, 38, 42, 45, 41, 37, 43, 39, 44, 40), (40, 45, 42, 38, 44, 41, 40, 43, 39, 42)


STYLES = {"epic": x_epic, "thrash": x_violence, "ballad": x_ballad, "symphonic": x_symphony, "anthem": x_gallop,
          "shred": r_shred, "death": r_death, "speed": r_speed, "shuffle": r_shuffle, "groove": r_groove}
NOTES = {"C": 36, "C#": 37, "Db": 37, "D": 38, "D#": 39, "Eb": 39, "E": 40, "F": 41, "F#": 42, "Gb": 42,
         "G": 43, "G#": 44, "Ab": 44, "A": 45, "A#": 46, "Bb": 46, "B": 47}


def compose(i, seed=None, style=None, key=None):
    """Even indices are melodic speed metal, odd ones shred; v tells apart the ten songs that share a form.

    `seed` gives other songs of the same plan, `style` (from STYLES) another form, `key` (from NOTES) another
    minor key to start in. Left out, they give the song in the web app."""
    n = i // 2
    form, label = (R if i % 2 else X)[n % 5]
    v = n // 5
    tonic = (KEYS_R if i % 2 else KEYS_X)[(v + 3 * (n % 5)) % 10]
    if style:
        form, label = next(x for x in X + R if x[0] is STYLES[style])
    japan = form in [x[0] for x in X]
    if key:
        tonic = NOTES[key]
    dark = form in (x_violence, r_death)
    s = Song(7001 + i if seed is None else f"{seed}/{i}", tonic, min(tonic, 37 if dark or tonic < 40 else 40), MINOR)
    form(s, v)
    notes = sorted(s.notes, key=lambda x: (x[0], x[5], x[2]))
    kinds = {x[4] for x in notes}
    players = "Twin electric guitars, bass" + (", piano" if PIANO in kinds else "") + (", strings" if STRINGS in kinds else "") + " and drums"
    return dict(notes=notes, tempos=s.tempos, opus=label, style="Japanese speed metal" if japan else "Shred metal",
                death=dark, instruments=players)


TITLES = ("Iron Circuit", "Crimson Ascension", "Black Anvil", "Neon Requiem", "Thousand Blades", "Midnight Overture",
          "Furnace Kingdom", "Eclipse Engine", "Silent Guillotine", "Shattered Halo")


def title(i):
    return f"{TITLES[i % 10]} {i + 1:03d}"


# ---- MIDI files ----------------------------------------------------------------------------------------

TICKS = 480  # per quarter note
# Name, MIDI channel, General MIDI program (from 0). Palm mutes get their own track, as they need their own sound.
PARTS = {RHYTHM: ("Rhythm guitar", 0, 30), LOW: ("Bass", 1, 34), LEAD: ("Lead guitar", 2, 30), TWIN: ("Lead guitar 2", 3, 29),
         KEYS: ("Piano", 4, 0), PADS: ("Strings", 5, 48), KIT: ("Drums", 9, 0)}
PALM = ("Rhythm guitar, palm-muted", 6, 28)


def variant(seed=None, style=None, key=None):
    """What sets a song apart from the one in the web app, for its title; empty if nothing does."""
    parts = [f"seed {seed}"] * (seed is not None) + [style] * bool(style) + [f"{key} minor"] * bool(key)
    return f" ({', '.join(parts)})" if parts else ""


def midi(i, **options):
    """Song i as the bytes of a format 1 MIDI file: a tempo track, then one track for each part.
    `options` are those of compose()."""
    def size(n):
        out = [n & 127]
        while n := n >> 7:
            out.append(n & 127 | 128)
        return bytes(reversed(out))

    def meta(kind, data):
        return bytes([255, kind]) + size(len(data)) + data

    def track(events):  # (tick, order within the tick, message)
        out, last = bytearray(), 0
        for tick, _, message in sorted(events):
            out += size(tick - last) + message
            last = tick
        out += size(0) + meta(0x2F, b"")
        return b"MTrk" + len(out).to_bytes(4, "big") + out

    song = compose(i, **options)
    parts = {}
    for q, length, pitch, vel, family, ch in song["notes"]:
        start = round(q * TICKS)
        held = parts.setdefault(PALM if family == MUTED else PARTS[ch], {}).setdefault(pitch, {})
        end, loud = max(start + 1, round((q + length) * TICKS)), vel
        if start in held:  # two parts of the texture meet on one note
            end, loud = max(end, held[start][0]), max(vel, held[start][1])
        held[start] = end, loud
    tracks = [track([(0, 0, meta(3, (title(i) + variant(**options)).encode())), (0, 1, meta(2, b"CC0 1.0 Universal, Metronome project")),
                     (0, 2, meta(1, song["opus"].encode())), (0, 3, meta(0x58, bytes([4, 2, 24, 8])))]
                    + [(round(q * TICKS), 4, meta(0x51, us.to_bytes(3, "big"))) for q, us in song["tempos"]])]
    for (name, ch, program), pitches in sorted(parts.items(), key=lambda x: x[0][1]):
        events = [(0, 0, meta(3, name.encode())), (0, 1, bytes([0xC0 | ch, program]))]
        for pitch, held in pitches.items():
            starts = sorted(held)
            for start, after in zip(starts, starts[1:] + [None]):
                end, vel = held[start]
                # A key must be let go before it is struck again.
                end = min(end, after) if after else end
                events += [(start, 3, bytes([0x90 | ch, pitch, vel])), (end, 2, bytes([0x80 | ch, pitch, 0]))]
        tracks.append(track(events))
    head = b"".join(n.to_bytes(2, "big") for n in (1, len(tracks), TICKS))
    return b"MThd" + len(head).to_bytes(4, "big") + head + b"".join(tracks)


def main():
    ap = argparse.ArgumentParser(description="Write the original metal songs as MIDI files.")
    ap.add_argument("out", type=pathlib.Path, help="folder for the .mid files; made if missing")
    ap.add_argument("track", type=int, nargs="*", help="track numbers, 1 to 100 (default: all)")
    ap.add_argument("--seed", type=int, help="any whole number: other songs, the same each time for the same number")
    ap.add_argument("--style", choices=STYLES, help="make every track this kind of song")
    ap.add_argument("--key", choices=NOTES, metavar="NOTE", help="start every track in this minor key: C, C#, Db ... B")
    args = ap.parse_args()
    options = dict(seed=args.seed, style=args.style, key=args.key)
    if bad := [n for n in args.track if not 1 <= n <= 100]:
        ap.error(f"no such track: {bad[0]}")
    args.out.mkdir(parents=True, exist_ok=True)
    numbers = args.track or range(1, 101)
    for n in numbers:
        (args.out / f"{n:03d} {title(n - 1)[:-4]}{variant(**options)}.mid").write_bytes(midi(n - 1, **options))
    print(len(numbers), "MIDI files written to", args.out)


if __name__ == "__main__":
    main()
