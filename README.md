# Parrotlet metronome

![A blue-green Pacific parrotlet on a branch, rendered by the app](docs/parrotlet.jpg)

A browser metronome, study player and tuner written in Rust (WebAssembly), kept company by a
rigged 3D Pacific parrotlet that dances to whatever rhythm you set and likes its head scratched.

- **Metronome:** any meter from 1/2 to 16/16, four accent levels per beat, and eleven note values (halves,
  quarters, eighths, triplets, a polyrhythm and more) that can each be heard, seen, or both. Swing, tap tempo,
  count-in, speed trainer, silent bars, practice timer, seven sounds, saved setups.
- **Study:** 200 baroque and classical instrumental pieces, played by a built-in synthesiser, with an
  optional 16 Hz pulse.
- **Tuner and tone generator:** chromatic, adjustable A4. The microphone is analysed on your device only.
- **The bird:** dances, looks at your pointer, and responds to touch.
- **Themes:** automatic, three light, three dark, or your own colours.

## Build and run

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version 0.2.132 --locked   # must match Cargo.lock
    ./build.sh
    python3 -m http.server 8080 --directory web

Then open http://localhost:8080. `cargo test` runs the timing, rig, mesh and dance tests natively.

## Host it on GitHub Pages

`.github/workflows/pages.yml` tests, builds and publishes the app on every push to `main`. Turn it on once
under **Settings > Pages > Source: GitHub Actions**.

## Where things are

| File | What it does |
| --- | --- |
| `src/engine.rs` | Settings, note grid, scheduler, trainers, tap tempo. No browser code. |
| `src/audio.rs` | Synthesised sounds, scheduled ahead on the Web Audio clock. |
| `src/rig.rs` | 38-bone skeleton, forward kinematics, leg IK that keeps the feet on the perch. |
| `src/bird.rs` | Builds the skinned mesh: body, individual feathers, wings, tail, beak, eyes, feet. |
| `src/dance.rs` | Moves as functions of musical time, plus breathing, blinking and glancing. |
| `src/touch.rs` | Hit testing and responses to touch. |
| `src/music.rs` | Study-mode synthesiser and the 16 Hz modulation. |
| `src/tuner.rs` | Pitch detection. |
| `src/render.rs` | WebGL2 renderer with shadows and feather shading. |
| `src/app.rs` | Page glue, themes, saved setups. |
| `tools/build_library.py` | Rebuilds `web/music.json` from the Mutopia Project. |

## The dance

The moves are modelled on those catalogued for Snowball the cockatoo in Keehn, Iversen, Schulz
and Patel, "Spontaneity and diversity of movement to music are not uniquely human",
*Current Biology* 29 (2019), R621, Table 1. They are hand-authored from those descriptions,
not motion-capture data. Hop and Wing flaps are additions.

## Themes

Each theme is two colours and a mode in `THEMES` (`src/app.rs`). `web/style.css` derives all shades
from them at fixed lightness, so a new theme keeps readable contrast.

## About the 16 Hz pulse

It follows Woods et al., "Rapid modulation in music supports attention in listeners with attentional
difficulties", *Communications Biology* 7 (2024), 1376: the 200 Hz to 1 kHz band is modulated at 16 Hz, in step
with the beat. That study found a benefit for listeners with more ADHD symptoms, not for everyone; it did
not use classical music, and two of its authors had ties to Brain.fm, which made some of the music tested. Treat it as
something to try, not a proven aid.

## Licence

The code is under the GNU General Public License, version 3 or later: see [LICENSE](LICENSE).

The music data in `web/music.json` is separate. Each edition keeps its own terms (public domain, CC BY or
CC BY-SA), listed with its editor in [MUSIC_CREDITS.md](MUSIC_CREDITS.md).
