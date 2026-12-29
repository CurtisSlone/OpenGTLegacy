//! The menus' sounds (GT2's resident `80060750(k)`): nine effects, each a pair of
//! tones of GT2's system sounds bank [`BANK`], which the install keeps with the disc's other files. A pair of one tone
//! plays it centered; a pair of two plays the first on the left and the second on the right. GT2 plays them at full
//! level times the options' effects volume, each tone at its own pitch, with no reverb. The tones' envelopes are not
//! modeled: a tone plays through once.

use std::path::Path;

use engine_audio::{Command, Source};
use ovol::io::Ovol;
use ovol::models::records::engine_sound::{self, EffectRole};

use crate::bank::{self, Effect, PITCH_RATE};
use crate::disc::{self, Part};
use crate::engine::{CENTER_PAN, SQUEAL_VOICE};

/// GT2's system sounds bank and its disc part.
pub const BANK: &str = "sound/sys.ins";
const PART: &str = "sound";

/// The effects' tones (`80091304`): (left, right).
pub const PAIRS: [(usize, usize); 9] =
    [(2, 2), (5, 5), (6, 6), (3, 4), (8, 9), (7, 7), (1, 1), (0, 0), (10, 10)];

/// The two voices the menus play on, after the car's.
pub const FIRST_VOICE: usize = SQUEAL_VOICE + 1;

/// The menus' sounds, read and decoded.
pub struct MenuSounds {
    tones: Vec<Effect>,
}

impl MenuSounds {
    /// From the first of `roots` with a GT2 install (Ok(None): none of them has one).
    pub fn load(roots: &[impl AsRef<Path>]) -> Result<Option<MenuSounds>, String> {
        for root in roots {
            let Ok(o) = Ovol::shared(root.as_ref()) else { continue };
            let Some((source, bytes)) = disc::stored(&o, Part::Gt2(PART), BANK)? else { continue };
            let tones = (0..=10)
                .map(|t| {
                    // (the role is the record's; these are played by number)
                    let e = engine_sound::from_inst(&bytes, t, EffectRole::BlowOff, source.clone())
                        .map_err(|e| format!("{BANK} tone {t}: {e}"))?;
                    bank::effect(&o, &e)
                })
                .collect::<Result<_, String>>()?;
            return Ok(Some(MenuSounds { tones }));
        }
        Ok(None)
    }

    /// GT2's menu effect `k` at `level` (0 to 1).
    pub fn play(&self, k: usize, level: f32) -> Vec<Command> {
        let Some(&(a, b)) = PAIRS.get(k) else { return Vec::new() };
        let one = |voice: usize, tone: usize, left: f32, right: f32| {
            let e = self.tones.get(tone)?;
            let v = level.clamp(0.0, 1.0) * f32::from(e.volume.max(0)) / 16384.0;
            Some(Command::Start {
                voice: FIRST_VOICE + voice,
                // (none of the disc's menu tones loops)
                source: Source::Samples { data: e.samples.clone(), rate: PITCH_RATE, loop_start: None },
                pitch: e.pitch as f32 / 4096.0,
                left: v * left,
                right: v * right,
                reverb: crate::reverb::EFFECT_SENDS,
            })
        };
        if a == b {
            one(0, a, CENTER_PAN, CENTER_PAN).into_iter().collect()
        } else {
            [one(0, a, 1.0, 0.0), one(1, b, 0.0, 1.0)].into_iter().flatten().collect()
        }
    }
}
