//! Every sound is synthesised and scheduled on the audio clock, so timing does not
//! depend on how busy the page is.

use crate::engine::{Accent, Config, Event, POLY};
use wasm_bindgen::JsValue;
use web_sys::{AudioBuffer, AudioContext, BiquadFilterType, GainNode, OscillatorNode, OscillatorType};

pub const SOUNDS: [(&str, &str); 7] = [
    ("wood", "Woodblock"),
    ("click", "Mechanical click"),
    ("beep", "Electronic beep"),
    ("bell", "Cowbell"),
    ("sticks", "Rim and sticks"),
    ("kit", "Drum kit"),
    ("chirp", "Parrotlet chirp"),
];

pub struct Audio {
    pub ctx: AudioContext,
    /// Everything passes through here: the overall volume, and mute.
    out: GainNode,
    clicks: GainNode,
    music: GainNode,
    /// Replaced on stop, which silences anything already scheduled.
    bus: GainNode,
    noise: AudioBuffer,
    tone: Option<(OscillatorNode, GainNode)>,
}

/// What a strike sounds like: how prominent, and how loud.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    Strong,
    Beat,
    Sub,
    Poly,
}

impl Audio {
    pub fn new() -> Result<Audio, JsValue> {
        let ctx = AudioContext::new()?;
        let out = ctx.create_gain()?;
        out.connect_with_audio_node(&ctx.destination())?;
        let (clicks, music) = (ctx.create_gain()?, ctx.create_gain()?);
        clicks.connect_with_audio_node(&out)?;
        music.connect_with_audio_node(&out)?;
        let bus = ctx.create_gain()?;
        bus.connect_with_audio_node(&clicks)?;
        let n = ctx.sample_rate() as u32 / 2;
        let noise = ctx.create_buffer(1, n, ctx.sample_rate())?;
        let mut x = 0x1234_5678u32;
        let data: Vec<f32> = (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as f32 / u32::MAX as f32 * 2.0 - 1.0
            })
            .collect();
        noise.copy_to_channel(&data, 0)?;
        Ok(Audio { ctx, out, clicks, music, bus, noise, tone: None })
    }

    pub fn now(&self) -> f64 {
        self.ctx.current_time()
    }

    /// Delay between scheduling and hearing, as far as the browser knows it.
    pub fn latency(&self) -> f64 {
        ["outputLatency", "baseLatency"]
            .iter()
            .filter_map(|k| js_sys::Reflect::get(&self.ctx, &(*k).into()).ok()?.as_f64())
            .find(|x| *x > 0.0)
            .unwrap_or(0.0)
    }

    pub fn set_master(&self, v: f64) {
        let _ = self.out.gain().set_target_at_time((v * v) as f32, self.now(), 0.01);
    }
    pub fn set_volume(&self, v: f64) {
        // Squared, so the slider feels even to the ear.
        let _ = self.clicks.gain().set_target_at_time((v * v * 1.4) as f32, self.now(), 0.01);
    }

    pub fn silence(&mut self) -> Result<(), JsValue> {
        self.bus.disconnect()?;
        self.bus = self.ctx.create_gain()?;
        self.bus.connect_with_audio_node(&self.clicks)?;
        Ok(())
    }

    fn envelope(&self, t: f64, peak: f64, decay: f64) -> Result<GainNode, JsValue> {
        let g = self.ctx.create_gain()?;
        g.gain().set_value_at_time(0.0, t)?;
        g.gain().linear_ramp_to_value_at_time(peak as f32, t + 0.001)?;
        g.gain().exponential_ramp_to_value_at_time(0.0001, t + decay)?;
        g.connect_with_audio_node(&self.bus)?;
        Ok(g)
    }

    fn tone(&self, t: f64, kind: OscillatorType, from: f64, to: f64, peak: f64, decay: f64) -> Result<(), JsValue> {
        let o = self.ctx.create_oscillator()?;
        o.set_type(kind);
        o.frequency().set_value_at_time(from as f32, t)?;
        if from != to {
            o.frequency().exponential_ramp_to_value_at_time(to as f32, t + decay * 0.6)?;
        }
        o.connect_with_audio_node(self.envelope(t, peak, decay)?.as_ref())?;
        o.start_with_when(t)?;
        o.stop_with_when(t + decay + 0.01)
    }

    fn hiss(&self, t: f64, kind: BiquadFilterType, freq: f64, q: f64, peak: f64, decay: f64) -> Result<(), JsValue> {
        let s = self.ctx.create_buffer_source()?;
        s.set_buffer(Some(&self.noise));
        let f = self.ctx.create_biquad_filter()?;
        f.set_type(kind);
        f.frequency().set_value(freq as f32);
        f.q().set_value(q as f32);
        s.connect_with_audio_node(&f)?;
        f.connect_with_audio_node(self.envelope(t, peak, decay)?.as_ref())?;
        s.start_with_when(t)?;
        AsRef::<web_sys::AudioScheduledSourceNode>::as_ref(&s).stop_with_when(t + decay + 0.01)
    }

    fn strike(&self, sound: &str, role: Role, t: f64, g: f64) -> Result<(), JsValue> {
        use BiquadFilterType::{Bandpass, Highpass};
        use OscillatorType::{Sine, Square, Triangle};
        // Strong beats ring higher, subdivisions lower and shorter.
        let pick = |strong: f64, beat: f64, sub: f64, poly: f64| match role {
            Role::Strong => strong,
            Role::Beat => beat,
            Role::Sub => sub,
            Role::Poly => poly,
        };
        match sound {
            "click" => {
                self.hiss(t, Bandpass, pick(3600., 2500., 1900., 5200.), 3.0, g * 2.2, 0.022)?;
                self.tone(t, Triangle, pick(2100., 1500., 1150., 2900.), 300.0, g * 0.5, 0.018)
            }
            "beep" => self.tone(t, Sine, pick(1760., 1174.7, 880., 1396.9), pick(1760., 1174.7, 880., 1396.9), g * 0.7, pick(0.11, 0.09, 0.05, 0.07)),
            "bell" => {
                let f = pick(1.18, 1.0, 0.84, 1.5);
                self.tone(t, Square, 540. * f, 540. * f, g * 0.22, pick(0.34, 0.24, 0.09, 0.16))?;
                self.tone(t, Square, 803. * f, 803. * f, g * 0.20, pick(0.28, 0.2, 0.07, 0.13))
            }
            "sticks" => {
                self.hiss(t, Highpass, pick(2200., 3200., 5200., 4200.), 0.8, g * 0.7, pick(0.05, 0.035, 0.022, 0.03))?;
                self.tone(t, Triangle, pick(820., 1650., 2300., 1240.), pick(780., 1600., 2250., 1200.), g * 0.7, 0.035)
            }
            "kit" => match role {
                Role::Strong => {
                    self.tone(t, Sine, 160., 46., g * 1.3, 0.30)?;
                    self.hiss(t, Bandpass, 2600., 1.0, g * 0.35, 0.012)
                }
                Role::Beat => {
                    self.tone(t, Triangle, 230., 170., g * 0.55, 0.11)?;
                    self.hiss(t, Highpass, 1700., 0.7, g * 0.75, 0.14)
                }
                Role::Sub => self.hiss(t, Highpass, 7800., 0.9, g * 0.8, 0.05),
                Role::Poly => self.tone(t, Sine, 420., 300., g * 0.8, 0.16),
            },
            "chirp" => {
                let f = pick(1.0, 0.84, 0.72, 1.2);
                let d = pick(0.085, 0.065, 0.04, 0.055);
                self.tone(t, Sine, 3300. * f, 5200. * f, g * 0.55, d)?;
                self.tone(t, Triangle, 1650. * f, 2600. * f, g * 0.2, d)?;
                if role == Role::Strong {
                    self.tone(t + 0.055, Sine, 5000., 3500., g * 0.45, 0.07)?;
                }
                Ok(())
            }
            _ => {
                let f = pick(1480., 1080., 820., 1900.);
                self.tone(t, Sine, f * 1.04, f, g * 0.95, pick(0.085, 0.07, 0.05, 0.06))?;
                self.tone(t, Sine, f * 2.42, f * 2.4, g * 0.25, 0.025)?;
                self.hiss(t, Bandpass, f * 2.0, 1.5, g * 0.35, 0.008)
            }
        }
    }

    pub fn play(&self, cfg: &Config, e: &Event) -> Result<(), JsValue> {
        let t = e.time.max(self.now());
        if e.bar < 0 {
            // Counting in: plain beats, whatever the rhythm is set to.
            return if e.at.on_beat {
                self.strike("sticks", if e.at.beat == 0 { Role::Strong } else { Role::Beat }, t, 0.7)
            } else {
                Ok(())
            };
        }
        if e.gap || e.accent == Accent::Rest || e.at.heard == 0 {
            return Ok(());
        }
        let volume = |bits: u16| {
            (0..cfg.layers.len()).filter(|i| bits >> i & 1 == 1).map(|i| cfg.layers[i].volume).fold(0.0, f64::max)
        };
        let (poly, plain) = (e.at.heard & 1 << POLY, e.at.heard & !(1 << POLY));
        if plain != 0 {
            let (role, gain) = match (e.at.on_beat, e.accent) {
                (true, Accent::Strong) => (Role::Strong, 1.0),
                (true, a) => (Role::Beat, a.gain()),
                _ => (Role::Sub, 0.5),
            };
            self.strike(&cfg.sound, role, t, gain * volume(plain))?;
        }
        if poly != 0 {
            self.strike(&cfg.sound, Role::Poly, t, 0.6 * volume(poly))?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ tone

    pub fn tone_on(&self) -> bool {
        self.tone.is_some()
    }

    pub fn stop_tone(&mut self) {
        if let Some((o, g)) = self.tone.take() {
            let now = self.now();
            let _ = g.gain().set_target_at_time(0.0, now, 0.03);
            let _ = o.stop_with_when(now + 0.3);
        }
    }

    /// Start the tone, or glide the running one to new settings.
    pub fn play_tone(&mut self, hz: f64, wave: &str, volume: f64) -> Result<(), JsValue> {
        let now = self.now();
        if self.tone.is_none() {
            let g = self.ctx.create_gain()?;
            g.gain().set_value(0.0);
            g.connect_with_audio_node(&self.out)?;
            let o = self.ctx.create_oscillator()?;
            o.frequency().set_value(hz as f32);
            o.connect_with_audio_node(&g)?;
            o.start()?;
            self.tone = Some((o, g));
        }
        if let Some((o, g)) = &self.tone {
            // Waves rich in overtones sound louder at the same level.
            let (kind, level) = match wave {
                "triangle" => (OscillatorType::Triangle, 0.45),
                "square" => (OscillatorType::Square, 0.16),
                "sawtooth" => (OscillatorType::Sawtooth, 0.20),
                _ => (OscillatorType::Sine, 0.50),
            };
            o.set_type(kind);
            o.frequency().set_target_at_time(hz as f32, now, 0.01)?;
            g.gain().set_target_at_time((volume * volume * level) as f32, now, 0.02)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ study music

    /// A fresh path to the speakers for one stretch of music; disconnecting it silences that stretch.
    pub fn music_bus(&self) -> Result<GainNode, JsValue> {
        let g = self.ctx.create_gain()?;
        g.connect_with_audio_node(&self.music)?;
        Ok(g)
    }
    pub fn set_music_volume(&self, v: f64) {
        let _ = self.music.gain().set_target_at_time((v * v * 2.2) as f32, self.now(), 0.02);
    }
    pub fn play_chunk(&self, bus: &GainNode, left: &[f32], right: &[f32], at: f64) -> Result<(), JsValue> {
        let b = self.ctx.create_buffer(2, left.len() as u32, self.ctx.sample_rate())?;
        b.copy_to_channel(left, 0)?;
        b.copy_to_channel(right, 1)?;
        let s = self.ctx.create_buffer_source()?;
        s.set_buffer(Some(&b));
        s.connect_with_audio_node(bus)?;
        s.start_with_when(at)
    }
}
