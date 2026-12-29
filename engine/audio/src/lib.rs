//! The engine's sound output.
//!
//! * [`Mixer`]: up to [`VOICES`] voices, each a [`Source`] played at a pitch with a left and a right level. Every
//!   change is ramped (a pitch or level set at 30 Hz glides over 0.04 s), so updates once a tick do not click or
//!   step. Plain code: it runs on the device's thread, and in tests without a device.
//! * [`Command`]: what the game sends. The game never touches the mixer; it sends commands over a channel that the
//!   device's callback drains without blocking (the sim and the window never wait on sound).
//! * [`Output`]: the audio device (WASAPI on Windows, CoreAudio on macOS, the PulseAudio or PipeWire server on Linux), behind the
//!   `device` feature. Opening it can fail (no device, no feature): the caller logs the error and runs without
//!   sound.
//! * [`Feed`], [`Resampler`] and [`StreamCommand`]: music, decoded a little at a time on another thread, played
//!   beside the voices.
//! * [`adpcm`] and [`xa`]: the PlayStation's two 4-bit sample formats.
//! * [`Preset`] and [`ReverbSetting`]: one reverb unit in the shape of the PlayStation SPU's (a preset of 32
//!   registers and a work area, an output depth). Each voice's send is set when it starts; the title picks the
//!   preset, the depth and the sends.

pub mod adpcm;
mod mixer;
mod output;
#[cfg(all(feature = "device", target_os = "linux"))]
mod pulse;
mod reverb;
mod stream;
pub mod xa;

pub use mixer::{Command, Mixer, ReverbSetting, Source, VOICES};
pub use output::{DEVICE, DeviceError, Opening, Output};
pub use reverb::Preset;
pub use stream::{Feed, Resampler, StreamCommand};

/// How long a pitch or level change sent once a tick takes to reach its target (a little more than a 30 Hz tick, so
/// one ramp runs into the next).
const UPDATE_RAMP_S: f32 = 0.040;
/// How long a voice takes to fade in at its start and out at its stop.
const FADE_S: f32 = 0.012;
