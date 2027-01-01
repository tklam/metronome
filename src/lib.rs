//! A metronome in Rust and WebAssembly, kept company by a dancing Pacific parrotlet.

pub mod bird;
pub mod dance;
pub mod engine;
pub mod fretboard;
pub mod math;
pub mod music;
pub mod rig;
pub mod touch;
pub mod tuner;

#[cfg(target_arch = "wasm32")]
mod app;
#[cfg(target_arch = "wasm32")]
mod audio;
#[cfg(target_arch = "wasm32")]
mod render;
