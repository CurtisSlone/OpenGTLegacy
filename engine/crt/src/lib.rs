//! engine-crt: the CRT as a simulated device.
//!
//! A picture goes in as a video signal (the PS1's clocks, the cable); the tube is simulated at the display's size:
//! the beam (a spot that grows with its current), the mask, a persistent phosphor buffer that lives across fields,
//! the glass, and the mapping to an sRGB display. CPU code, deterministic (fixed loop order; threads only split
//! independent rows). This crate is the reference: engine-render's GPU pass (the renderer's last stage) builds its
//! tables from a [`tube::Tube`] of the same size and is checked against it.
mod mask;
pub mod phosphor;
pub mod profile;
pub mod signal;
pub mod supersample;
pub mod tube;
