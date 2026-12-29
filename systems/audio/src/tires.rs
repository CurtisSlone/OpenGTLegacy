//! The tires of the titles whose `EngineSound` records name none: GT3's and GT4's own road squeal,
//! read from the race effects bank their installs keep, and GT2's where the title has none of its own (GT1) or it is not
//! there. The same files have their other race effects ([`crate::own`]).
//!
//! Both PS2 titles name their effects in a table (`GTSE`: +8 u32 where its names count from, +0xC u32 the count, then
//! {u32 name, u32 code} each). `on_skill` is the slide on the road. The code's top byte is the bank, 1 for the race's:
//! * GT3 (`gt3se01.ins`): bits 12 to 23 are the tone ([`tone`]).
//! * GT4 (`gt4race.ins`): the second byte is the program and the first the note, in Sony's sound bank form ([`program`]).
//!
//! GT3's is GT2's recording at a slightly lower pitch, GT4's one of its own. In both titles every wheel has a squeal of its
//! own, its volume and its pitch by how that wheel slides ([`Skid`]; the rules and the numbers are the titles' own,
//! the code is the game's).

use std::path::PathBuf;
use std::sync::Arc;

use ovol::io::Ovol;
use ovol::models::records::engine_sound::{self, BankSource, EffectRole, EngineEffect};

use crate::bank::{CarBanks, Effect, PITCH_RATE};
use crate::effects::{self, Loops};
use crate::le::{bytes, u16_at, u32_at};
use crate::own::{self, Own};

/// The effect both titles play for a tire that slides on the road.
const SQUEAL: &str = "on_skill";
/// The bank of the race's effects in an effect's code.
pub(crate) const RACE_BANK: u32 = 1;

/// One curve of a title's table, in its bytes: how much the wheel slides against what that gives, flat past both ends.
pub(crate) struct Curve {
    x: [u8; 4],
    y: [u8; 4],
    /// The table's scale for `y` (`y x scale / 2550`).
    scale: u8,
}

impl Curve {
    /// At slide `v`, `unit` of it one step of `x`.
    fn at(&self, v: f32, unit: f32) -> f32 {
        let x = |k: usize| f32::from(self.x[k]) * unit;
        let y = |k: usize| f32::from(self.y[k]) * f32::from(self.scale) / 2550.0;
        match (0..4).find(|&k| v < x(k)) {
            None => y(3),
            Some(0) => y(0),
            Some(k) => y(k - 1) + (y(k) - y(k - 1)) * (v - x(k - 1)) / (x(k) - x(k - 1)),
        }
    }
}

/// What a table makes of a wheel's slide (its volume, its pitch): the length of two parts, one by the speed to the
/// wheel's side and one by the slide along it, which has a curve for a locked and one for a spinning wheel.
pub(crate) struct Table {
    pub side: Curve,
    pub locked: Curve,
    pub spinning: Curve,
}

impl Table {
    /// `unit`: a step of the slide along.
    pub fn of(&self, side: f32, along: f32, unit: f32) -> f32 {
        let curve = if along < 0.0 { &self.spinning } else { &self.locked };
        self.side.at(side, 1.0 / 9.0).hypot(curve.at(along.abs(), unit))
    }
}

pub(crate) const fn curve(x: [u8; 4], y: [u8; 4], scale: u8) -> Curve {
    Curve { x, y, scale }
}

/// The tarmac's rows of the two titles' tables: by m/s / 9 to the side, and along by the slip ratio / 255 (GT3) or
/// m/s / 18 (GT4).
const GT3_VOLUME: Table = Table {
    side: curve([10, 86, 110, 135], [0, 152, 204, 255], 20),
    locked: curve([9, 80, 148, 255], [0, 100, 203, 203], 20),
    spinning: curve([9, 80, 148, 255], [0, 100, 203, 203], 30),
};
const GT3_PITCH: Table = Table {
    side: curve([4, 30, 54, 83], [0, 56, 116, 179], 5),
    locked: curve([0, 52, 184, 255], [0, 28, 104, 147], 8),
    spinning: curve([4, 64, 168, 255], [0, 36, 92, 147], 8),
};
const GT4_VOLUME: Table = Table {
    side: curve([8, 50, 122, 255], [0, 56, 128, 183], 30),
    locked: curve([25, 96, 204, 255], [0, 88, 143, 155], 30),
    spinning: curve([21, 96, 204, 255], [0, 88, 143, 155], 30),
};
const GT4_PITCH: Table = Table {
    side: curve([8, 36, 102, 255], [0, 48, 100, 123], 5),
    locked: curve([2, 64, 156, 255], [0, 80, 124, 155], 5),
    spinning: curve([4, 64, 156, 255], [0, 80, 124, 151], 5),
};
pub(crate) const RATIO: f32 = 1.0 / 255.0;
const ALONG: f32 = 1.0 / 18.0;
/// GT4's effects volume (115 of 128 in a new game), which counts twice for the wheels.
pub(crate) const VOLUME: f32 = 115.0 / 128.0 * 115.0 / 128.0;

/// How a wheel slides.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slide {
    /// It is on the tarmac (or just left it).
    pub on: bool,
    /// To its side, m/s, and along: positive locked, negative spinning, in m/s and as a slip ratio, -1..1.
    pub side: f32,
    pub along: f32,
    pub ratio: f32,
    /// What is under it (GT2's codes: 0 tarmac, 1 curb, 2 to 4 grass, gravel and sand, off the road, 5 dirt), and whether
    /// it is down on it, or just left it.
    pub surface: u8,
    pub down: bool,
    /// The speed of its rim and of its hub, m/s, and its load, N.
    pub rim: f32,
    pub hub: f32,
    pub load: f32,
}

/// Where a car's tires are heard from: each has a gain of its own in GT3 and GT4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The car the view rides on, from behind it, and from inside it.
    #[default]
    Behind,
    Inside,
    /// Another car.
    Other,
    /// Any car, from a camera that rides none.
    Outside,
}

/// How a title's squeal follows the slide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Skid {
    /// GT2's: one sound for the car, at the sum of its wheels.
    #[default]
    Still,
    /// A sound for each wheel.
    Gt3,
    Gt4,
}

impl Skid {
    /// A wheel's pitch, of the recording's own.
    pub(crate) fn pitch(self, s: &Slide) -> f32 {
        match self {
            Skid::Still => 1.0,
            Skid::Gt3 => 0.75 + GT3_PITCH.of(s.side, s.ratio, RATIO),
            Skid::Gt4 => 0.5 + GT4_PITCH.of(s.side, s.along, ALONG),
        }
    }

    /// A wheel's level on each side, straight ahead, of the engine's at full throttle (both titles turn the engine up
    /// until it plays at full scale, so full scale is 1 here). `tone`: the recording's own level.
    pub(crate) fn level(self, s: &Slide, view: View, tone: f32) -> f32 {
        use std::f32::consts::FRAC_1_SQRT_2;
        if !s.on {
            return 0.0;
        }
        match self {
            Skid::Still => 0.0,
            Skid::Gt3 => {
                let gain = match view {
                    View::Behind | View::Inside => 0.6,
                    View::Other => 0.3,
                    View::Outside => 0.5,
                };
                (FRAC_1_SQRT_2 * gain * GT3_VOLUME.of(s.side, s.ratio, RATIO)).min(1.0) * tone
            }
            Skid::Gt4 => {
                let gain = match view {
                    View::Behind => 2.2,
                    View::Inside => 3.5,
                    View::Other => 0.5,
                    View::Outside => 5.0,
                };
                // (a voice goes to twice full before its recording's level)
                let level = FRAC_1_SQRT_2 * VOLUME * gain * GT4_VOLUME.of(s.side, s.along, ALONG);
                (level.min(2.0) * tone).min(1.0)
            }
        }
    }
}

/// Where a title keeps its race effects: the end of its disc part's ID, the effect table and the race's bank.
pub(crate) struct Place {
    pub part: &'static str,
    pub table: &'static str,
    pub bank: &'static str,
    /// The title, as its squeal follows the slide.
    pub skid: Skid,
    pub read: fn(&[u8], u32, BankSource) -> Result<EngineEffect, String>,
}

pub(crate) const PLACES: [Place; 2] = [
    Place { part: "-sound", table: "sound/se.inf", bank: "sound/gt3se01.ins", skid: Skid::Gt3, read: gt3 },
    Place {
        part: "-sound--files",
        table: "GT4.VOL/sound/gt4se.inf",
        bank: "GT4.VOL/sound/gt4race.ins",
        skid: Skid::Gt4,
        read: gt4,
    },
];

/// A title's tires.
#[derive(Clone, Debug, Default)]
pub struct Tires {
    pub squeal: Option<Effect>,
    pub skid: Skid,
    /// The curb and the dirt (the first, the turbo whine, is None: no car has one).
    pub loops: Option<Loops>,
    /// The title's own blow-off ([`own::blow_off_level`]) and its other effects.
    pub blow_off: Option<Effect>,
    pub own: Option<Arc<Own>>,
    /// Why some of the title's own sounds did not read, when its bank is there.
    pub why: Option<String>,
}

impl Tires {
    /// A car's banks with these tires.
    pub(crate) fn onto(self, b: &mut CarBanks) {
        (b.squeal, b.skid, b.loops, b.loops_error) = (self.squeal, self.skid, self.loops, self.why);
        b.own = self.own;
        if self.blow_off.is_some() {
            b.blow_off = self.blow_off;
        }
    }
}

/// The tires of install `o`'s cars; `roots`: the installs, for GT2's.
pub(crate) fn load(o: &Ovol, roots: &[PathBuf]) -> Result<Tires, String> {
    let mut t = Tires::default();
    for root in roots {
        // (a title that is not installed is no error here)
        let Ok(gt2) = Ovol::shared(root) else { continue };
        let Some(l) = effects::loops(&gt2)? else { continue };
        t.squeal = effects::blow_off_and_squeal(&gt2)?.map(|(_, s)| s);
        t.loops = Some(Arc::new([None, l[1].clone(), l[2].clone()]));
        break;
    }
    // (a bank that does not read leaves the car GT2's sounds)
    let files = own::files(o).unwrap_or_else(|e| {
        t.why = Some(e);
        None
    });
    if let Some(f) = files {
        let mut read = |name: &str| match f.effect(o, name) {
            Ok(e) => Some(e),
            Err(e) => {
                t.why.get_or_insert(e);
                None
            }
        };
        let squeal = read(SQUEAL);
        t.blow_off = read("b_off");
        let [rumble, loose, dirt, road, cabin] = ["rumble", "off_skill", "off_roadnoiz", "on_road", "in_car"].map(&mut read);
        let wind = f.wind(o).map_err(|e| t.why.get_or_insert(e).len()).ok();
        if squeal.is_some() {
            (t.squeal, t.skid) = (squeal, f.place.skid);
        }
        // (GT2's curb and dirt only for what the title's own bank did not give)
        let [_, gt2s_kerb, gt2s_dirt] = t.loops.as_deref().cloned().unwrap_or_default();
        t.loops = Some(Arc::new([None, gt2s_kerb.filter(|_| rumble.is_none()), gt2s_dirt.filter(|_| dirt.is_none())]));
        t.own = Some(Arc::new(Own { title: f.place.skid, rumble, loose, dirt, road, cabin, wind }));
    }
    Ok(t)
}

/// The code of effect `name` in a `GTSE` table.
pub(crate) fn code(b: &[u8], name: &str) -> Result<u32, String> {
    if !b.starts_with(b"GTSE") {
        return Err("not an effect table".into());
    }
    let (base, n) = (u32_at(b, 8)?, u32_at(b, 12)? as usize);
    for at in (0..n).map(|k| 16 + 8 * k) {
        let text = u32_at(b, at)?.checked_sub(base).ok_or("a name before the table")? as usize;
        let text = b.get(text..).ok_or("a name past the table")?;
        if text.split(|&c| c == 0).next() == Some(name.as_bytes()) {
            return u32_at(b, at + 4);
        }
    }
    Err(format!("no effect {name}"))
}

fn gt3(b: &[u8], code: u32, source: BankSource) -> Result<EngineEffect, String> {
    tone(b, (code >> 12 & 0xFFF) as usize, source)
}

/// Tone `n` of a GT3 `INST` file: +0x14 u32 where its samples start, +0x18 and +0x1C u32 the tones' count and place, and
/// 24 bytes a tone, GT2's fields with a longer start: u32 the sample's start / 8, +6 s16 the level (Q14), +8 u16 the root
/// note x 256, +0x10 u8 the note it is played at.
pub(crate) fn tone(b: &[u8], n: usize, source: BankSource) -> Result<EngineEffect, String> {
    if !b.starts_with(b"INST") {
        return Err("not an INST bank".into());
    }
    if n >= u32_at(b, 0x18)? as usize {
        return Err(format!("no tone {n}"));
    }
    let t: [u8; 24] = bytes(b, u32_at(b, 0x1C)? as usize + 24 * n)?;
    let root = f64::from(u16::from_le_bytes([t[8], t[9]])) / 256.0;
    let sample = Sample {
        data: u32_at(b, 0x14)?,
        offset: u32::from_le_bytes([t[0], t[1], t[2], t[3]]).checked_mul(8).ok_or("a start past the file")?,
        rate: f64::from(PITCH_RATE) * ((f64::from(t[16]) - root) / 12.0).exp2(),
        volume: i16::from_le_bytes([t[6], t[7]]),
    };
    sample.effect(b, source)
}

/// A sample of a bank: where the bank's samples start, where it starts in them, its rate and its level (Q14).
pub(crate) struct Sample {
    pub data: u32,
    pub offset: u32,
    pub rate: f64,
    pub volume: i16,
}

impl Sample {
    pub fn effect(self, b: &[u8], source: BankSource) -> Result<EngineEffect, String> {
        let samples = b.get(self.data as usize..).ok_or("its samples are past the file")?;
        let (loop_start, frames, repeats) = engine_sound::one_shot(samples, self.offset as usize)?;
        Ok(EngineEffect {
            role: EffectRole::Squeal,
            source: BankSource { data: self.data, ..source },
            offset: self.offset,
            frames,
            loop_start: repeats.then_some(loop_start),
            pitch: (4096.0 * self.rate / f64::from(PITCH_RATE)).round().max(1.0) as u32,
            volume: self.volume,
        })
    }
}

fn gt4(b: &[u8], code: u32, source: BankSource) -> Result<EngineEffect, String> {
    program(b, (code >> 8 & 0xFF) as usize, code as u8, source)
}

/// Note `note` of program `n` in a GT4 `INST` file: +0x14 u32 where its samples start, and at +0x20 Sony's bank header
/// (`SShd` at its +0xC; +0x10 u32 the program table). The table: u16 the last program's number, then each program's
/// offset from the table (0xFFFF: none). A program: 8 bytes (the first: its last split's number), then 16 a split: the
/// lowest and the highest note, the root note, a fine tune (signed, 16ths of a half tone, added to the note), 2 flag bytes, u16 the sample's start / 8,
/// the envelope's 4 bytes, the level (of 127).
fn program(b: &[u8], n: usize, note: u8, source: BankSource) -> Result<EngineEffect, String> {
    const HEAD: usize = 0x20;
    if !b.starts_with(b"INST") || bytes(b, HEAD + 0xC)? != *b"SShd" {
        return Err("not a bank of GT4's form".into());
    }
    let table = HEAD + u32_at(b, HEAD + 0x10)? as usize;
    if n > usize::from(u16_at(b, table)?) {
        return Err(format!("no program {n}"));
    }
    let at = match u16_at(b, table + 2 + 2 * n)? {
        u16::MAX => return Err(format!("no program {n}")),
        at => table + usize::from(at),
    };
    let splits = usize::from(bytes::<1>(b, at)?[0]) + 1;
    for k in 0..splits {
        let s: [u8; 16] = bytes(b, at + 8 + 16 * k)?;
        if !(s[0]..=s[1]).contains(&note) {
            continue;
        }
        let tune = f64::from(s[3] as i8) / 16.0;
        let sample = Sample {
            data: u32_at(b, 0x14)?,
            offset: u32::from(u16::from_le_bytes([s[6], s[7]])) * 8,
            rate: f64::from(PITCH_RATE) * ((f64::from(note) + tune - f64::from(s[2])) / 12.0).exp2(),
            volume: (i32::from(s[12]) * 0x4000 / 127) as i16,
        };
        return sample.effect(b, source);
    }
    Err(format!("program {n} has no note {note}"))
}

#[cfg(test)]
mod tests;
