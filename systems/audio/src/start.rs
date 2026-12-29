//! The start's beeps: one at each of the race flow's cues before the start (3, 2 and 1 seconds to go) and another
//! as the race starts, as every title has them. The caller passes the cues; only the allowance for a late beep
//! ([`LATE`]) is kept here. A race plays its first player's car's title's: GT3's and GT4's `count_d` and
//! `count_s` from their installs, GT2's tones 0 to 3 for the others (GT1's are not read). Each is a pair, a left
//! and a right recording.
//!
//! GT3 keeps the pair as two tones of its race bank. GT4 has a bank for them (`gt4count.ins`), in Sony's form with two
//! more tables: effect programs (a tone for each key) and effect sequences, whose first notes are the pair.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use engine_audio::{Command, Source};
use ovol::io::Ovol;
use ovol::models::records::engine_sound::BankSource;

use crate::bank::{self, Effect, PITCH_RATE};
use crate::own::{self, Files};
use crate::split::START_VOICES;
use crate::tires::{Sample, Skid};
use crate::{effects, field::pan_levels, le};

/// A beep this late is still played (the picture or the recordings were not there yet), steps.
const LATE: i32 = 20;

/// One recording of a pair and its level on each side.
#[derive(Clone, Debug)]
struct Side {
    effect: Effect,
    gain: [f32; 2],
}

/// A title's two sounds.
#[derive(Clone, Debug, Default)]
struct Pairs {
    beep: Vec<Side>,
    go: Vec<Side>,
}

/// The start's sounds of every install, and where the race's countdown was last heard.
#[derive(Clone, Debug, Default)]
pub struct Start {
    /// By install.
    sounds: Vec<(PathBuf, Arc<Pairs>)>,
    /// What a car of any other install gets: GT2's.
    other: Option<Arc<Pairs>>,
    last: Option<i32>,
}

impl Start {
    /// The sounds of the installs at `roots`, and what did not read.
    pub fn load(roots: &[PathBuf]) -> (Start, Vec<String>) {
        let (mut s, mut why) = (Start::default(), Vec::new());
        for root in roots {
            // (a title that is not installed is no error here)
            let Ok(o) = Ovol::shared(root) else { continue };
            match pairs(&o) {
                Ok(Some((p, own))) => {
                    let p = Arc::new(p);
                    if !own {
                        s.other.get_or_insert(p.clone());
                    }
                    s.sounds.push((root.clone(), p));
                }
                Ok(None) => {}
                Err(e) => why.push(e),
            }
        }
        (s, why)
    }

    /// One tick's commands. `to_go`: the steps of 1/60 s to the start in the race heard (None: no race, or it is
    /// paused or not shown yet). `cues`: the steps to go at which a sound plays, falling; the last is the start's,
    /// the others are beeps. The race flow owns these moments; a cue is played when the count passes it. `root`:
    /// the first player's car's install.
    pub fn frame(&mut self, to_go: Option<i32>, cues: &[i32], root: &Path) -> Vec<Command> {
        let Some(now) = to_go else { return Vec::new() };
        let last = self.last.replace(now);
        // (a race that starts over counts from its first beep again)
        let last = last.filter(|l| *l >= now).unwrap_or(now + LATE);
        let Some(k) = cues.iter().position(|&b| last >= b && now < b) else { return Vec::new() };
        let own = self.sounds.iter().find(|s| s.0 == root).map(|s| &s.1);
        let Some(p) = own.or(self.other.as_ref()) else { return Vec::new() };
        let pair = if k + 1 == cues.len() { &p.go } else { &p.beep };
        let start = |(voice, s): (usize, &Side)| Command::Start {
            voice,
            source: Source::Samples { data: s.effect.samples.clone(), rate: PITCH_RATE, loop_start: None },
            pitch: s.effect.pitch as f32 / 4096.0,
            left: s.gain[0],
            right: s.gain[1],
            reverb: crate::reverb::EFFECT_SENDS,
        };
        START_VOICES.into_iter().zip(pair).map(start).collect()
    }

    /// The race is over.
    pub fn over(&mut self) {
        self.last = None;
    }
}

/// The sounds of install `o`, and whether they are only its own cars' (Ok(None): it has none known here).
fn pairs(o: &Ovol) -> Result<Option<(Pairs, bool)>, String> {
    // left, right
    let two = |e: [Effect; 2]| {
        let [a, b] = e;
        [(a, [1.0, 0.0]), (b, [0.0, 1.0])].map(|(effect, side)| {
            let level = f32::from(effect.volume.max(0)) / 16384.0;
            Side { gain: side.map(|s: f32| s * level), effect }
        })
    };
    if let Some(f) = own::files(o)? {
        let pair = |name: &str| if f.place.skid == Skid::Gt4 { gt4(o, &f, name) } else { Ok(two(f.pair(o, name)?).to_vec()) };
        return Ok(Some((Pairs { beep: pair("count_d")?, go: pair("count_s")? }, true)));
    }
    let Some([a, b, c, d]) = effects::start(o)? else { return Ok(None) };
    Ok(Some((Pairs { beep: two([a, b]).into(), go: two([c, d]).into() }, false)))
}

const GT4_BANK: &str = "GT4.VOL/sound/gt4count.ins";

fn gt4(o: &Ovol, f: &Files, name: &str) -> Result<Vec<Side>, String> {
    let (source, b) = f.stored(o, GT4_BANK)?;
    let notes = f.code(name).and_then(|c| notes(&b, c)).map_err(|e| format!("{GT4_BANK}: {name}: {e}"))?;
    let side = |n: &Note| {
        let effect = tone(&b, n, source.clone()).and_then(|e| Ok((bank::effect(o, &e.0)?, e.1)));
        let (effect, pan) = effect.map_err(|e| format!("{GT4_BANK}: {name}: {e}"))?;
        let level = f32::from(effect.volume.max(0)) / 16384.0;
        Ok(Side { gain: pan_levels(pan).map(|p| p * level), effect })
    };
    notes.iter().map(side).collect()
}

/// A note of an effect sequence: the key, its velocity and the effect program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Note {
    key: u8,
    velocity: u8,
    program: u8,
}

/// The table in slot `n` of a GT4 bank's header.
fn slot(b: &[u8], n: usize) -> Result<usize, String> {
    const HEAD: usize = 0x20;
    let at = le::u32_at(b, HEAD + 0x10 + 4 * n)?;
    if at == u32::MAX { Err(format!("no table {n}")) } else { Ok(HEAD + at as usize) }
}

/// Entry `n` of a table (u16 the last one's number, then each one's offset from `from`).
fn entry(b: &[u8], table: usize, n: usize, from: usize) -> Result<usize, String> {
    let u16_at = |at| le::u16_at(b, at);
    if n > usize::from(u16_at(table)?) {
        return Err(format!("no entry {n}"));
    }
    match u16_at(table + 2 + 2 * n)? {
        u16::MAX => Err(format!("no entry {n}")),
        at => Ok(from + usize::from(at)),
    }
}

/// The notes effect `code` starts with: its second byte is 1 for a sequence, its third the set and the last the entry. A
/// sequence: `A0 key velocity program`, then the time to the next event (0 here).
fn notes(b: &[u8], code: u32) -> Result<Vec<Note>, String> {
    let [entry_, set, kind, bank] = code.to_le_bytes();
    if (kind, bank) != (1, 2) {
        return Err(format!("{code:#010x} is no sequence of this bank"));
    }
    let table = slot(b, 3)?;
    // (the sets' offsets are even: their low bit does not count)
    let set = entry(b, table, usize::from(set), table)?;
    let set = table + ((set - table) & !1);
    let mut at = entry(b, set, usize::from(entry_), table)?;
    let mut out = Vec::new();
    while out.len() < START_VOICES.len() {
        let [event, key, velocity, program, time] = le::bytes::<5>(b, at)?;
        if event != 0xA0 {
            break;
        }
        if velocity > 0 {
            out.push(Note { key, velocity, program });
        }
        // (0 in one byte or two)
        at += match time {
            0 => 5,
            0x80 if b.get(at + 5) == Some(&0) => 6,
            _ => break,
        };
    }
    if out.is_empty() { Err("it starts with no note".into()) } else { Ok(out) }
}

/// The tone of effect program `n.program` for key `n.key`, its level the program's, its own and the velocity's, and its
/// pan, -1..1. A program: 8 bytes (+1 its level, +6 its first key and +7 its last), then 16 a key (+2 the root note, +3 the
/// fine tune, +5 u8 and +6 u16 the sample's start / 8, +12 the level, +13 the pan).
fn tone(b: &[u8], n: &Note, source: BankSource) -> Result<(ovol::models::records::engine_sound::EngineEffect, f64), String> {
    let table = slot(b, 5)?;
    let at = entry(b, table, usize::from(n.program), table)?;
    let head: [u8; 8] = le::bytes(b, at)?;
    if !(head[6]..=head[7]).contains(&n.key) {
        return Err(format!("program {} has no key {}", n.program, n.key));
    }
    let t: [u8; 16] = le::bytes(b, at + 8 + 16 * usize::from(n.key - head[6]))?;
    let level = [head[1], t[12], n.velocity].iter().map(|&v| f64::from(v) / 127.0).product::<f64>();
    let note = f64::from(n.key) + f64::from(t[3] as i8) / 16.0 - f64::from(t[2]);
    let sample = Sample {
        data: le::u32_at(b, 0x14)?,
        offset: (u32::from(t[5]) << 16 | u32::from(u16::from_le_bytes([t[6], t[7]]))) * 8,
        rate: f64::from(PITCH_RATE) * (note / 12.0).exp2(),
        volume: (level.min(1.0) * 16384.0) as i16,
    };
    Ok((sample.effect(b, source)?, (f64::from(t[13]) / 63.5 - 1.0).clamp(-1.0, 1.0)))
}

#[cfg(test)]
mod tests;
