//! GT2's engine sound sets as `EngineSound` records (CARSOUND).
//!
//! GT2.VOL's `engine` folder holds per sound set `NNNNN` nine `ENGN` banks: `NNNNN.es` (layer A, the engine) and
//! `NNNNN_n0..n3.es`, `NNNNN_t0..t3.es` (layer B, the exhaust by muffler stage, with a turbo kit). The folder is the
//! disc part `engine` (crate::parts), its files sorted by name, so a file's `Source` number is its place in that
//! list. A record names each bank's part and number and holds the bank's table; the bytes stay in the part.
//! `ene_n.es` / `ene_t.es` (the opponents' two engines) have no set number and are not records yet.
//!
//! The blow-off (the whoosh GT2 plays when a turbo car's throttle drops from boost, so at its shifts) is tone
//! [`BLOW_OFF_TONE`] of the race effects bank [`EFFECTS_BANK`] (part `sound`), one tone for every set: each record
//! carries it as its `BlowOff` effect. GT2 has no other shift sound. The tarmac squeal
//! loop is tone [`SQUEAL_TONE`] of the same bank, each record's `Squeal` effect.

use std::collections::BTreeMap;

use title_disc::disc::DiscFiles;
use ovol::models::records::engine_sound::{
    self, BankRole, BankSource, EffectRole, EngineBank, EngineEffect, EngineSound,
};

use crate::parts;

/// The folder (and disc part) holding the banks.
pub const FOLDER: &str = "engine";

/// The title's prefix in the records' IDs.
pub const PREFIX: &str = "gt2";

/// The race effects bank (`INST`, 18 tones; ovl0 `80018734` loads it) and its folder (the disc part).
pub const EFFECTS_BANK: &str = "sound/se01.ins";
pub const EFFECTS_FOLDER: &str = "sound";

/// The blow-off's tone in [`EFFECTS_BANK`] (ovl0 `800181F8` one-shot 4: tone 10).
pub const BLOW_OFF_TONE: usize = 10;
/// The tarmac squeal loop's tone (`8002F4D4[1]`: tone 11).
pub const SQUEAL_TONE: usize = 11;

/// The effects every set carries, from the disc's effects bank: (role, tone).
pub const EFFECTS: [(EffectRole, usize); 2] = [(EffectRole::BlowOff, BLOW_OFF_TONE), (EffectRole::Squeal, SQUEAL_TONE)];

/// Effect `role` (tone `tone`) from the disc's effects bank (Err: no bank, or the tone does not read).
pub fn effect(disc: &dyn DiscFiles, identity: &str, role: EffectRole, tone: usize) -> Result<EngineEffect, String> {
    let pre = format!("{EFFECTS_FOLDER}/");
    let k = disc
        .paths()
        .into_iter()
        .filter(|p| p.starts_with(&pre))
        .position(|p| p == EFFECTS_BANK)
        .ok_or_else(|| format!("{EFFECTS_BANK}: not in this image"))?;
    let bytes = disc
        .file(EFFECTS_BANK)
        .ok_or_else(|| format!("{EFFECTS_BANK}: unreadable"))?;
    let source = BankSource {
        part: parts::part_id(identity, EFFECTS_FOLDER),
        file: u32::try_from(k).map_err(|_| "too many files")?,
        offset: 0,
        data: 0,
    };
    engine_sound::from_inst(&bytes, tone, role, source).map_err(|e| format!("{EFFECTS_BANK} tone {tone}: {e}"))
}

/// `engine/NNNNN.es` -> (set, engine); `engine/NNNNN_n2.es` -> (set, Normal2); `_t0..t3` -> Turbo0..3.
pub fn bank_name(path: &str) -> Option<(u32, BankRole)> {
    let stem = path.strip_prefix("engine/")?.strip_suffix(".es")?;
    let (num, suffix) = match stem.split_once('_') {
        Some((n, s)) => (n, Some(s)),
        None => (stem, None),
    };
    if num.len() != 5 || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let set = num.parse().ok()?;
    let role = match suffix {
        None => BankRole::Engine,
        Some(s) => {
            let (kind, stage) = (s.get(..1)?, s.get(1..)?.parse::<usize>().ok()?);
            if stage > 3 || s.len() != 2 {
                return None;
            }
            match kind {
                "n" => BankRole::ALL[1 + stage],
                "t" => BankRole::ALL[5 + stage],
                _ => return None,
            }
        }
    };
    Some((set, role))
}

/// Every sound set on the disc with its banks, and the files each record reads (for its origin). A bank that does
/// not read as `ENGN` is left out of its set and noted; a set with no bank is not written.
pub fn sets(disc: &dyn DiscFiles, identity: &str) -> (Vec<(EngineSound, Vec<String>)>, Vec<String>) {
    let part = parts::part_id(identity, FOLDER);
    let pre = format!("{FOLDER}/");
    let files: Vec<String> = disc.paths().into_iter().filter(|p| p.starts_with(&pre)).collect();
    let mut by_set: BTreeMap<u32, (Vec<EngineBank>, Vec<String>)> = BTreeMap::new();
    let mut notes = Vec::new();
    let mut effects = Vec::new();
    for (role, tone) in EFFECTS {
        match effect(disc, identity, role, tone) {
            Ok(e) => effects.push(e),
            Err(e) => notes.push(format!("sound {role:?}: left out: {e}")),
        }
    }
    let inputs_all: Vec<String> = if effects.is_empty() {
        Vec::new()
    } else {
        vec![EFFECTS_BANK.to_string()]
    };
    for (k, path) in files.iter().enumerate() {
        let Some((set, role)) = bank_name(path) else { continue };
        let Some(bytes) = disc.file(path) else {
            notes.push(format!("sound {path}: unreadable"));
            continue;
        };
        match engine_sound::from_engn(&bytes) {
            Ok((data, layers)) => {
                let e = by_set.entry(set).or_default();
                e.0.push(EngineBank {
                    role,
                    source: BankSource {
                        part: part.clone(),
                        file: k as u32,
                        offset: 0,
                        data,
                    },
                    layers,
                });
                e.1.push(path.clone());
            }
            Err(e) => notes.push(format!("sound {path}: left out: {e}")),
        }
    }
    let out = by_set
        .into_iter()
        .map(|(set, (mut banks, mut inputs))| {
            banks.sort_by_key(|b| b.role);
            inputs.extend(inputs_all.iter().cloned());
            (
                EngineSound {
                    id: engine_sound::id(PREFIX, set),
                    set,
                    banks,
                    effects: effects.clone(),
                },
                inputs,
            )
        })
        .collect();
    (out, notes)
}

#[cfg(test)]
mod tests;
