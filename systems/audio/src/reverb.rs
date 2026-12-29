//! GT2's reverb: one preset for the whole game, set at boot and never changed.
//!
//! * Boot (`80010E14`): `80079E08(4)` writes reverb mode 4, libspu's "Studio C" (also called "Studio Large"): the work
//!   area start from the executable's `80092B88[4]` (0xF204: 28,640 bytes) and the 32 reverb registers from
//!   `80092B9C[4]` (64-byte rows); `80079FF0(1)` turns the reverb on; `8007A014(4095, 4095)` sets the output depth
//!   to 4095 of 32768 (12.5 %) on both sides. No code changes any of it later (no tunnel or per-course reverb).
//! * Sends: every engine key-on asks for the reverb (`80078B98`, flag 1; player and opponents alike); one-shots and
//!   loops take it from their bank tone's flag (`INST` tone +0xA bit 0). In `sound/se01.ins` the blow-off (tone 10)
//!   and the tarmac squeal (tone 11) have the flag clear: [`ENGINE_SENDS`], [`EFFECT_SENDS`].
//!
//! [`boot`] reads the preset from the GT2 install's stored executable (`cd/SCUS_944.88` in the disc part `cd`), as
//! GT2's boot does. With no GT2 install it uses [`STUDIO_C`], the same registers as PsyQ's table (checked equal to
//! the disc's by `tests/gt2_reverb.rs`).

use std::path::Path;

use engine_audio::{Preset, ReverbSetting};
use title_disc::disc::InMemory;
use ovol::io::read::Ovol;
use ovol::models::container::kind::Kind;

use crate::disc::{gt2_place, key};

/// The reverb mode GT2's boot selects (`80079E08(4)`).
pub const MODE: u32 = 4;
/// The output depth GT2's boot sets on both sides (`8007A014(4095, 4095)`), Q15.
pub const DEPTH: i16 = 4095;
/// The engine layers' voices feed the reverb (`80078B98`: every engine key-on carries flag 1).
pub const ENGINE_SENDS: bool = true;
/// The blow-off and the squeal do not (their `se01.ins` tones 10 and 11 have flag bit 0 clear).
pub const EFFECT_SENDS: bool = false;

/// PsyQ's "Studio C" (also called "Studio Large"): the registers as GT2's executable holds them for mode 4.
pub const STUDIO_C: [u16; 32] = [
    0x00E3, 0x00A9, 0x6F60, 0x4FA8, 0xBCE0, 0x4510, 0xBEF0, 0xA680, //
    0x5680, 0x52C0, 0x0DFB, 0x0B58, 0x0D09, 0x0A3C, 0x0BD9, 0x0973, //
    0x0B59, 0x08DA, 0x08D9, 0x05E9, 0x07EC, 0x04B0, 0x06EF, 0x03D2, //
    0x05EA, 0x031D, 0x031C, 0x0238, 0x0154, 0x00AA, 0x8000, 0x8000,
];
/// Studio C's work area start in 8-byte units (its size: `(0x10000 - start) x 8` = 28,640 bytes).
pub const STUDIO_C_START: u16 = 0xF204;

/// The executable's tables (RAM addresses): the work area starts by mode (u16) and the presets (0x40 bytes each).
const ESA_TABLE: u32 = 0x8009_2B88;
const PRESET_TABLE: u32 = 0x8009_2B9C;
/// How much further on a program may have them (GT2's second build), and how the first begins in both.
const MOVED: [u32; 2] = [0, 0x308];
const ESA_BEGINS: [u8; 4] = [0xFE, 0xFF, 0x28, 0xFB];
/// The stored executable in the disc part `cd`, by its usual name (else the file `SYSTEM.CNF` boots).
const EXE: &str = "cd/SCUS_944.88";

/// Where a preset came from, for game.log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresetFrom {
    /// Read from this install's stored executable.
    Disc(String),
    /// [`STUDIO_C`] (no GT2 install, or its executable did not read: the reason).
    Table(String),
}

/// A preset from a work area start and registers.
pub fn preset(start: u16, registers: [u16; 32]) -> Preset {
    Preset {
        registers,
        work_bytes: (0x1_0000 - u32::from(start)) << 3,
    }
}

/// GT2's boot reverb: from the first of `roots` that holds a GT2 install whose executable reads, else
/// [`STUDIO_C`].
pub fn boot(roots: &[impl AsRef<Path>]) -> (ReverbSetting, PresetFrom) {
    let mut why = "no GT2 install".to_string();
    for root in roots {
        match from_install(root.as_ref()) {
            Ok(Some((p, part))) => {
                return (
                    ReverbSetting {
                        preset: p,
                        depth: [DEPTH; 2],
                    },
                    PresetFrom::Disc(part),
                );
            }
            Ok(None) => {}
            Err(e) => why = e,
        }
    }
    (
        ReverbSetting {
            preset: preset(STUDIO_C_START, STUDIO_C),
            depth: [DEPTH; 2],
        },
        PresetFrom::Table(why),
    )
}

/// The program file the stored `SYSTEM.CNF` names, as the part `cd` names it.
fn boot_file(o: &Ovol) -> Option<String> {
    let (part, file) = gt2_place(o, "cd", "cd/SYSTEM.CNF").ok()??;
    let k = key(&part, Kind::Source, file);
    let cnf = o.which(&k)?.1.unpacked(&k)?.ok()?;
    let one = InMemory([("SYSTEM.CNF".to_string(), cnf)].into());
    title_disc::disc::boot_file(&one).map(|n| format!("cd/{n}"))
}

/// The preset from the GT2 install at `root` (Ok(None): no GT2 install there), and the part it came from.
pub fn from_install(root: &Path) -> Result<Option<(Preset, String)>, String> {
    let Ok(o) = Ovol::shared(root) else { return Ok(None) };
    let (exe, at) = match gt2_place(&o, "cd", EXE) {
        Err(why) => {
            let exe = boot_file(&o).ok_or(why)?;
            let at = gt2_place(&o, "cd", &exe)?;
            (exe, at)
        }
        at => (EXE.to_string(), at?),
    };
    let Some((part, file)) = at else { return Ok(None) };
    let k = key(&part, Kind::Source, file);
    let (_, vol) = o.which(&k).ok_or_else(|| format!("{part} {exe}: not installed"))?;
    let read = |at: usize, n: usize| -> Result<Vec<u8>, String> {
        let b = vol
            .unpacked_range(&k, at..at + n)
            .ok_or_else(|| format!("{part} {exe}: gone"))?
            .map_err(|e| format!("{part} {exe}: {e}"))?;
        if b.len() == n {
            Ok(b)
        } else {
            Err(format!("{part} {exe}: {} of {n} bytes at {at:#x}", b.len()))
        }
    };
    let head = read(0, 0x20)?;
    if &head[..8] != b"PS-X EXE" {
        return Err(format!("{part} {exe}: not a PS-X EXE"));
    }
    let load = u32::from_le_bytes([head[0x18], head[0x19], head[0x1A], head[0x1B]]);
    let at = |addr: u32| -> Result<usize, String> {
        addr.checked_sub(load)
            .map(|o| o as usize + 0x800)
            .ok_or_else(|| format!("{part} {exe}: {addr:#x} before the load address {load:#x}"))
    };
    let mut moved = None;
    for m in MOVED {
        if read(at(ESA_TABLE + m)?, 4)? == ESA_BEGINS {
            moved = Some(m);
            break;
        }
    }
    let moved = moved.ok_or_else(|| format!("{part} {exe}: its reverb table is not where it is known to be"))?;
    let s = read(at(ESA_TABLE + moved + 2 * MODE)?, 2)?;
    let start = u16::from_le_bytes([s[0], s[1]]);
    let r = read(at(PRESET_TABLE + moved + 0x40 * MODE)?, 0x40)?;
    let registers: [u16; 32] = core::array::from_fn(|i| u16::from_le_bytes([r[2 * i], r[2 * i + 1]]));
    Ok(Some((preset(start, registers), part)))
}

#[cfg(test)]
mod tests;
