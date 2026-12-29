//! GT2's race effects bank (`sound/se01.ins`, in the disc part a GT2 install keeps), for the tones no `EngineSound`
//! record names: the kerb and the dirt loop. Its turbo whine (tone 17) is not read: no car has one.

use std::sync::Arc;

use ovol::io::Ovol;
use ovol::models::records::engine_sound::{self, BankSource, EffectRole};

use crate::bank::{self, Effect, PITCH_RATE};
use crate::disc::{Part, stored};

const FILE: &str = "sound/se01.ins";
/// The tones of the loops (`8002F4D4`: 15 kerb, 14 dirt).
const LOOP_TONES: [usize; 2] = [15, 14];
const BLOW_OFF_TONE: usize = 10;
const SQUEAL_TONE: usize = 11;
/// The crash (one-shot 5): one for walls and cars alike.
const CRASH_TONE: usize = 5;

/// A loop, and how long it takes to fall silent after its key-off.
#[derive(Clone, Debug)]
pub struct LoopTone {
    pub effect: Effect,
    pub release_s: f32,
}

/// The whine (None for every title), the kerb and the dirt loop, the same for every car of a title.
pub type Loops = Arc<[Option<LoopTone>; 3]>;

/// The loops of the install `o` (Ok(None): not a GT2 install).
pub(crate) fn loops(o: &Ovol) -> Result<Option<Loops>, String> {
    let Some((source, bytes)) = stored(o, Part::Gt2("sound"), FILE)? else { return Ok(None) };
    let [kerb, dirt] = LOOP_TONES.map(|t| {
        let effect = tone(o, &source, &bytes, t)?;
        Ok::<_, String>(LoopTone { effect, release_s: release_s(&bytes, t)? })
    });
    Ok(Some(Arc::new([None, Some(kerb?), Some(dirt?)])))
}

/// The blow-off and the squeal of the GT2 install `o`.
pub(crate) fn blow_off_and_squeal(o: &Ovol) -> Result<Option<(Effect, Effect)>, String> {
    let Some((source, bytes)) = stored(o, Part::Gt2("sound"), FILE)? else { return Ok(None) };
    Ok(Some((tone(o, &source, &bytes, BLOW_OFF_TONE)?, tone(o, &source, &bytes, SQUEAL_TONE)?)))
}

/// The crash of the GT2 install `o`.
pub(crate) fn crash(o: &Ovol) -> Result<Option<Effect>, String> {
    let Some((source, bytes)) = stored(o, Part::Gt2("sound"), FILE)? else { return Ok(None) };
    tone(o, &source, &bytes, CRASH_TONE).map(Some)
}

/// The start's two pairs of the GT2 install `o` (one-shots 0 and 1, left and right, at 3, 2 and 1; 2 and 3 as it goes).
pub(crate) fn start(o: &Ovol) -> Result<Option<[Effect; 4]>, String> {
    let Some((source, bytes)) = stored(o, Part::Gt2("sound"), FILE)? else { return Ok(None) };
    let t = |n| tone(o, &source, &bytes, n);
    Ok(Some([t(0)?, t(1)?, t(2)?, t(3)?]))
}

fn tone(o: &Ovol, source: &BankSource, bytes: &[u8], t: usize) -> Result<Effect, String> {
    // (the role is the record's; these are played by number)
    let e = engine_sound::from_inst(bytes, t, EffectRole::Squeal, source.clone())
        .map_err(|e| format!("{FILE} tone {t}: {e}"))?;
    bank::effect(o, &e)
}

/// How long tone `t`'s key-off takes: the SPU's linear release at the tone's shift (its ADSR word, +0x10), a 12 ms
/// fade for the short and the exponential ones.
fn release_s(bytes: &[u8], t: usize) -> Result<f32, String> {
    let word = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let table = word(0x1C).ok_or("INST: cut")?;
    let sr = word(usize::from(table) + 20 * t + 0x12).ok_or("INST: cut")?;
    let shift = i32::from(sr & 0x1F);
    if sr & 0x20 != 0 {
        return Ok(0.0);
    }
    // 8 x 2^(11 - shift) a step up to shift 11, then 8 every 2^(shift - 11) samples
    Ok((4096.0 * f64::from(shift - 11).exp2() / f64::from(PITCH_RATE)) as f32)
}
