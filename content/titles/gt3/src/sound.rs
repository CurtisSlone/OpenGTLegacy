//! GT3's engine sound sets as `EngineSound` records (CARSOUND).
//!
//! GT3.VOL keeps GT2's scheme: per sound id `NNNNN` an engine bank `sound/engine/NNNNN`
//! (GT2's layer A) and exhaust banks `sound/normal0..3/NNNNN`, `sound/turbo0..3/NNNNN` (layer B), all `ENGN`, read
//! by ovol's `engine_sound::sets`. A car names its id in its engine part (`Gt3Engine.sound_id`).

/// The title's prefix in the records' IDs.
pub const PREFIX: &str = "gt3";
