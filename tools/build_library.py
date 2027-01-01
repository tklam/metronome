#!/usr/bin/env python3
"""Build web/music.json, the study-mode library, from the Mutopia Project.

    python3 -I tools/build_library.py CACHE_DIR crawl     # catalogue pages
    python3 -I tools/build_library.py CACHE_DIR fetch     # MIDI and credits for the chosen pieces
    python3 -I tools/build_library.py CACHE_DIR pack      # write web/music.json and MUSIC_CREDITS.md

Only instrumental pieces under public-domain, CC BY or CC BY-SA terms are used.
Everything downloaded is cached, so each step can be rerun without new requests.
"""
import base64, collections, concurrent.futures as cf, hashlib, html, io, json, pathlib, re, sys, time
import urllib.parse, urllib.request, zipfile

SITE = "https://www.mutopiaproject.org/"
CACHE = pathlib.Path(sys.argv[1])
ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET, PER_COMPOSER = 200, 48
VOICES = re.compile(r"voi[cs]e|haute-contre|taille|soprani|c\.a\.t\.b|: basso, viola|vocal|choir|chorus|satb|soprano|tenore?\b|cantata|\baria\b|recitativ|\bmass\b|mezzo|baritone|\balto\b(?! (sax|rec))|\bbass\b solo|sing", re.I)
LICENCES = {"publicdomain", "cca", "ccasa"}


def get(url):
    f = CACHE / hashlib.sha1(url.encode()).hexdigest()
    if f.exists():
        return f.read_bytes()
    for attempt in range(3):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "music-library-builder/1.0"})
            data = urllib.request.urlopen(req, timeout=30).read(8_000_000)
            f.write_bytes(data)
            time.sleep(0.15)
            return data
        except Exception as e:
            err = e
            time.sleep(1 + attempt)
    print("failed", url, err, file=sys.stderr)
    return b""


def text(s):
    return " ".join(html.unescape(re.sub(r"<[^>]*>", " ", s)).split())


def page(style, start):
    q = urllib.parse.urlencode({"startat": start, "searchingfor": "", "Composer": "", "Instrument": "", "Style": style})
    return get(f"{SITE}cgibin/make-table.cgi?{q}").decode("utf-8", "replace")


def rows(s, style):
    for block in s.split('result-table">')[1:]:
        cells = re.findall(r"<td[^>]*>(.*?)</td>", block, re.S)
        ident = re.search(r"piece-info\.cgi\?id=(\d+)", block)
        mid = re.search(r'href="([^"]+\.mid|[^"]+-mids\.zip)"', block)
        lic = re.search(r'legal\.html#(\w+)"', block)
        if len(cells) < 9 or not (ident and mid):
            continue
        yield dict(id=int(ident[1]), title=text(cells[0]), composer=re.sub(r"^by ", "", text(cells[1])), opus=text(cells[2]),
                   instruments=re.sub(r"^for ", "", text(cells[4])), style=style, licence=lic[1] if lic else text(cells[9]), terms=text(cells[9]), mid=mid[1])


def crawl():
    found = {}
    with cf.ThreadPoolExecutor(4) as pool:
        for style in ("Baroque", "Classical"):
            start = 0
            while True:  # four pages at a time until one comes back empty
                pages = list(pool.map(lambda n: page(style, n), range(start, start + 40, 10)))
                got = [list(rows(p, style)) for p in pages]
                for r in sum(got, []):
                    found[r["id"]] = r
                if not all(got) or start > 2000:
                    break
                start += 40
    (CACHE / "catalogue.json").write_text(json.dumps(list(found.values()), ensure_ascii=False, indent=0))
    print(len(found), "pieces", collections.Counter(r["licence"] for r in found.values()))
    print(collections.Counter(r["composer"] for r in found.values()).most_common(40))


def chosen():
    """Take turns between composers, so that no one fills the library."""
    by = collections.defaultdict(list)
    seen = set()
    for r in json.loads((CACHE / "catalogue.json").read_text()):
        key = (r["composer"], r["title"].lower(), r["opus"])
        if r["licence"] not in LICENCES or VOICES.search(r["instruments"] + " " + r["title"]) or key in seen:
            continue
        # Mutopia's style labels are loose: keep to composers born 1560-1790 and long dead.
        years = re.search(r"\((?:c\.)?(\d{4})\D+(\d{4})\)", r["composer"])
        if not years or not 1560 <= int(years[1]) <= 1790:
            continue
        seen.add(key)
        by[r["composer"]].append(r)
    out = []
    for i in range(PER_COMPOSER):
        out += [v[i] for _, v in sorted(by.items(), key=lambda kv: -len(kv[1])) if i < len(v)]
    return out


def fetch():
    todo = chosen()[:330]  # spares for those that turn out too short, silent or broken
    urls = [u for r in todo for u in (r["mid"], f"{SITE}cgibin/piece-info.cgi?id={r['id']}")]
    with cf.ThreadPoolExecutor(4) as pool:
        sizes = [len(x) for x in pool.map(get, urls)]
    print(len(urls), "files,", sum(s == 0 for s in sizes), "failed")


# ---------------------------------------------------------------- MIDI

def read_midi(b):
    """-> notes [(start, length, pitch, velocity, program, channel)] and tempos [(start, µs)], in quarters."""
    if b[:4] != b"MThd":
        raise ValueError("not MIDI")
    tracks, division = int.from_bytes(b[10:12], "big"), int.from_bytes(b[12:14], "big")
    if division & 0x8000 or not division:
        raise ValueError("SMPTE time")
    pos, notes, tempos, program = 14, [], [], {}
    for _ in range(tracks):
        if b[pos:pos + 4] != b"MTrk":
            break
        end = pos + 8 + int.from_bytes(b[pos + 4:pos + 8], "big")
        pos, t, status, on = pos + 8, 0, 0, {}

        def var():
            nonlocal pos
            x = 0
            while True:
                c = b[pos]; pos += 1
                x = x << 7 | c & 127
                if c < 128:
                    return x
        while pos < end:
            t += var()
            if b[pos] & 128:
                status = b[pos]; pos += 1
            if status == 0xFF:
                kind = b[pos]; pos += 1
                n = var()
                if kind == 0x51:
                    tempos.append((t / division, int.from_bytes(b[pos:pos + n], "big")))
                pos += n
            elif status in (0xF0, 0xF7):
                n = var(); pos += n
            else:
                kind, ch = status >> 4, status & 15
                x = b[pos]; y = b[pos + 1] if kind not in (12, 13) else 0
                pos += 1 if kind in (12, 13) else 2
                if kind == 12:
                    program[ch] = x
                elif kind in (8, 9):
                    if (ch, x) in on:
                        s, v, p = on.pop((ch, x))
                        if t > s:
                            notes.append((s / division, (t - s) / division, x, v, p, ch))
                    if kind == 9 and y and ch != 9:
                        on[ch, x] = (t, y, program.get(ch, 0))
        pos = end
    return sorted(notes), sorted(tempos) or [(0, 500000)]


def family(program, instruments):
    """0 keyboard, 1 plucked, 2 bowed, 3 wind, 4 organ, 5 harpsichord"""
    if program in (6, 7): return 5
    if 16 <= program <= 23: return 4
    if 24 <= program <= 31 or program in (45, 46): return 1
    if 40 <= program <= 55: return 2
    if 56 <= program <= 79: return 3
    words = instruments.lower()
    if program < 8:  # LilyPond's default; go by the title page instead
        for w, f in (("harpsichord", 5), ("organ", 4), ("guitar", 1), ("lute", 1), ("harp", 1), ("piano", 0), ("clav", 5)):
            if w in words: return f
        for w, f in (("violin", 2), ("viola", 2), ("cello", 2), ("string", 2), ("flute", 3), ("recorder", 3), ("oboe", 3)):
            if w in words: return f
    return 0


def varint(n):
    out = bytearray()
    while n > 127:
        out.append(n & 127 | 128); n >>= 7
    out.append(n)
    return out


STEP = 240  # time units in a quarter note


def pack_metal_track(index):
    """Create an original multi-part synthesized metal arrangement."""
    style_index = index % 3
    styles = ("Heavy metal", "Death metal", "Japanese neoclassical metal")
    style = styles[style_index]
    roots = (38, 40, 43, 45, 33, 35, 36, 41)
    root = roots[(index // 3) % len(roots)]
    tonic = root + (index % 5)
    bpm = (118 + index % 17) if style_index == 0 else ((148 + index % 31) if style_index == 1 else (132 + index % 23))
    bars = 48
    scales = (
        (0, 3, 5, 7, 10, 12, 15, 17),
        (0, 1, 3, 5, 6, 10, 12, 13),
        (0, 2, 3, 5, 7, 8, 11, 12),
    )
    scale = scales[(index // 3) % len(scales)]
    progression = (0, 5, 3, 6) if style_index != 2 else (0, 5, 6, 4)
    lead_motifs = (
        (0, 2, 4, 3, 2, 1, 4, 6),
        (4, 3, 2, 0, 1, 2, 4, 7),
        (0, 4, 3, 6, 4, 2, 1, 0),
        (6, 4, 2, 3, 5, 4, 2, 1),
    )
    motif = lead_motifs[(index // 3) % len(lead_motifs)]

    notes = []
    for bar in range(bars):
        chord = progression[(bar // 4) % len(progression)]
        chord_root = tonic + scale[chord]
        section = bar // 8
        fill = bar % 8 == 7

        # Palm-muted low-string chugs and power-chord hits form the rhythm-guitar part.
        guitar_steps = (0, 0, 0, 3, 0, 0, 5, 3) if style_index != 1 else (0, 0, 3, 0, 0, 5, 3, 0)
        for eighth in range(8):
            q = bar * 4 + eighth * 0.5
            step = guitar_steps[(eighth + section) % len(guitar_steps)]
            root_note = chord_root + scale[step % len(scale)]
            length = 0.28 if style_index == 1 else 0.38
            velocity = 104 if eighth in (0, 4) else 88
            notes.append((q, length, root_note, velocity, 7, 0))
            if eighth in (0, 4) or (style_index == 2 and eighth == 6):
                notes.append((q, length * 1.5, root_note + 7, velocity - 8, 7, 0))

            # Bass follows the riff, with occasional octave pickups into the next bar.
            bass_pitch = chord_root - 24 + scale[step % len(scale)]
            if fill and eighth == 7:
                bass_pitch += 12
            notes.append((q, 0.36 if style_index == 1 else 0.46, bass_pitch, 94, 7, 1))

        # A separate melodic lead answers the riff with a changing, singable phrase.
        if bar % 2 == 0 or fill:
            for beat in range(4):
                motif_i = (beat + bar // 2 + section) % len(motif)
                degree = motif[motif_i]
                pitch = tonic + scale[degree] + 12
                if style_index == 2:
                    pitch += 12
                if bar % 8 >= 4:
                    pitch += 12
                q = bar * 4 + beat + (0.5 if beat == 3 and fill else 0.0)
                duration = (1.35 if beat in (0, 2) else 0.72) if style_index != 1 else 0.62
                notes.append((q, duration, pitch, 82 + (beat % 2) * 8, 7, 2))
                if style_index == 2 and beat in (1, 3):
                    notes.append((q + 0.5, 0.35, pitch + 4, 72, 7, 2))

        # Drum kit: kick, backbeat snare, hats and section accents.
        for beat in range(4):
            q = bar * 4 + beat
            kick_beats = (0, 2) if style_index != 1 else (0, 1, 2, 3)
            if beat in kick_beats:
                notes.append((q, 0.12, 36, 110, 6, 9))
            if style_index != 1 and beat in (1, 3):
                notes.append((q, 0.13, 38, 104, 6, 9))
            elif style_index == 1 and beat in (2,):
                notes.append((q, 0.13, 38, 100, 6, 9))
        hat_step = 0.5 if style_index != 1 else 0.25
        hat_count = int(4 / hat_step)
        for h in range(hat_count):
            q = bar * 4 + h * hat_step
            open_hat = h == hat_count - 1 and bar % 2 == 1
            notes.append((q, 0.18 if open_hat else 0.06, 46 if open_hat else 42, 66 if h % 2 else 78, 6, 9))
        if bar % 8 == 0:
            notes.append((bar * 4, 0.55, 49, 92, 6, 9))

    notes.sort(key=lambda n: n[0])
    packed = bytearray()
    packed += varint(1)
    packed += varint(0)
    packed += varint(round(60_000_000 / bpm))
    packed += varint(len(notes))
    last = 0
    for q, length, pitch, velocity, family, channel in notes:
        start = round(q * STEP)
        packed += varint(start - last)
        packed += varint(max(1, round(length * STEP)))
        packed += bytes([pitch, velocity, family << 4 | channel])
        last = start

    secs = bars * 4 * 60.0 / bpm
    title_words = (
        "Iron Circuit",
        "Crimson Ascension",
        "Black Anvil",
        "Neon Requiem",
        "Thousand Blades",
        "Midnight Overture",
        "Furnace Kingdom",
        "Eclipse Engine",
        "Silent Guillotine",
        "Shattered Halo",
    )
    title = f"{title_words[index % len(title_words)]} {index + 1:03d}"
    opus = ("Classic riff study" if style_index == 0 else
            ("Blast-section study" if style_index == 1 else "Neoclassical lead study"))
    return dict(
        title=title,
        composer="Metronome Originals",
        opus=opus,
        instruments="Electric guitar, bass, melodic lead and drums",
        style=style,
        secs=round(secs),
        licence="CC0 1.0 Universal",
        by="Metronome project",
        url="https://github.com/tklam/metronome",
        notes=base64.b64encode(packed).decode(),
    )


def pack_notes(notes, tempos, instruments):
    first = notes[0][0]
    out = bytearray()
    tempos = [(max(0, t - first), us) for t, us in tempos]
    # Only the last tempo at or before the start matters.
    early = [x for x in tempos if x[0] == 0]
    tempos = ([(0, early[-1][1])] if early else [(0, 500000)]) + [x for x in tempos if x[0] > 0]
    out += varint(len(tempos)); last = 0
    for t, us in tempos:
        t = round(t * STEP); out += varint(t - last) + varint(us); last = t
    out += varint(len(notes)); last = 0
    for s, n, pitch, vel, prog, ch in notes:
        s = round((s - first) * STEP)
        out += varint(s - last) + varint(max(1, round(n * STEP))) + bytes([pitch, vel, family(prog, instruments) << 4 | ch])
        last = s
    secs, at, rate = 0.0, 0, tempos[0][1]
    end = max(s + n for s, n, *_ in notes) - first
    for t, us in tempos[1:] + [(end, 0)]:
        t = min(t, end); secs += (t - at) * rate / 1e6; at, rate = t, us
    return bytes(out), secs


def pack():
    out, credits, original_credits = [], [], []
    counts = collections.Counter()
    for r in chosen():
        if len(out) >= TARGET:
            break
        if not (CACHE / hashlib.sha1(r["mid"].encode()).hexdigest()).exists():
            continue
        data = get(r["mid"])
        try:
            if data[:2] == b"PK":
                z = zipfile.ZipFile(io.BytesIO(data))
                files = [z.read(i) for i in sorted(z.infolist(), key=lambda i: i.filename) if i.filename.lower().endswith((".mid", ".midi")) and i.file_size < 2_000_000]
            else:
                files = [data]
            best = None
            for f in files:  # one movement per piece: the longest that suits
                notes, tempos = read_midi(f)
                if len(notes) < 60:
                    continue
                packed, secs = pack_notes(notes, tempos, r["instruments"])
                if 40 <= secs <= 900 and len(notes) / secs < 40 and (not best or secs > best[1]):
                    best = packed, secs, len(files)
        except Exception as e:
            print("skip", r["title"], repr(e), file=sys.stderr)
            continue
        if not best:
            continue
        info = get(f"{SITE}cgibin/piece-info.cgi?id={r['id']}").decode("utf-8", "replace")
        who = re.search(r"<b>Maintainer:</b>(.*?)</td>", info, re.S)
        who = text(who[1]) if who else ""
        if not who and r["licence"] != "publicdomain":
            continue  # these licences require a name to credit
        composer, years = re.match(r"(.*?)\s*(\([^)]*\))?$", r["composer"]).groups()
        url = f"{SITE}cgibin/piece-info.cgi?id={r['id']}"
        title = r["title"] + (" (one movement)" if best[2] > 1 else "")
        out.append(dict(title=title, composer=composer, opus=r["opus"], instruments=r["instruments"], style=r["style"], secs=round(best[1]),
                        licence=r["terms"], by=who, url=url, notes=base64.b64encode(best[0]).decode()))
        credits.append(f"| {title} | {composer} | {who or 'see source'} | {r['terms']} | [source]({url}) |")
        counts[composer] += 1
    original_tracks = [pack_metal_track(i) for i in range(100)]
    out.extend(original_tracks)
    for track in original_tracks:
        original_credits.append(
            f"| {track['title']} | Metronome Originals | Metronome project | CC0 1.0 Universal | "
            "[project source](https://github.com/tklam/metronome) |"
        )
    (ROOT / "web/music.json").write_text("[\n" + ",\n".join(json.dumps(x, ensure_ascii=False) for x in out) + "\n]\n")
    (ROOT / "MUSIC_CREDITS.md").write_text(
        "# Music credits\n\nThe compositions are in the public domain. The digital editions come from the "
        "[Mutopia Project](https://www.mutopiaproject.org/) and keep the licence their typesetter chose "
        "([details](https://www.mutopiaproject.org/legal.html)). Changes made here: MIDI converted to a compact note list, "
        "one movement kept where a piece has several, and instruments and tempo adjusted on playback.\n\n"
        "| Piece | Composer | Edition by | Licence | |\n| --- | --- | --- | --- | --- |\n" + "\n".join(credits) + "\n\n"
        "## Original metal tracks\n\n"
        "The 100 original heavy, death, and Japanese neoclassical-metal tracks are synthesized from procedural riff "
        "patterns by this project and are dedicated under [CC0 1.0 Universal](https://creativecommons.org/publicdomain/zero/1.0/). "
        "They do not reproduce specific songs or copyrighted arrangements.\n\n"
        "| Piece | Composer | Edition by | Licence | |\n| --- | --- | --- | --- | --- |\n" + "\n".join(original_credits) + "\n")
    print(len(out), "pieces,", round(sum(x["secs"] for x in out) / 3600, 1), "hours,", (ROOT / "web/music.json").stat().st_size // 1024, "KB")
    print(counts.most_common(), "no credit:", sum(not x["by"] for x in out))


{"crawl": crawl, "fetch": fetch, "pack": pack}[sys.argv[2]]()
