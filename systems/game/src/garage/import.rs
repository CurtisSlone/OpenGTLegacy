//! A GT2 save's garage, read only: a slot file (`.gt2s`, magic `GT2S`) or GT2's own save from a memory card
//! ([`super::cards`] finds it in the card's file). Every garage car
//! (code, body, stored set-up, color, parts owned, value, dirt), the current car, the transmission choice and player
//! 1's controller set-up. Nothing is written; the file is not copied (a drive's recording keeps only the car's words,
//! an import's the garage it made, in the game's own format).

use std::path::Path;

use cardb::setup::SETUP_SIZE;
use engine_storage::bytes::{Fault, Reader, Refuse, crc32};
use profile_classic::pad::{ControllerSetup, SETUP_BLOCK};

use super::cards;

/// A car to drive from a save: GT2's car code, its body (a modification's, else the car), the stored set-up and
/// the transmission (0 automatic, 1 manual).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GarageCar {
    pub car: u32,
    pub body: u32,
    pub transmission: u8,
    pub setup: [u8; SETUP_SIZE],
}

impl GarageCar {
    /// `CAR BODY TRANSMISSION SETUP` (hex words; the set-up as one hex string): the recording's and script's words.
    pub fn words(&self) -> String {
        let hex: String = self.setup.iter().map(|b| format!("{b:02x}")).collect();
        format!("{:08x} {:08x} {} {hex}", self.car, self.body, self.transmission)
    }

    pub fn parse(w: &[&str]) -> Result<GarageCar, String> {
        let bad =
            || format!("garage car {w:?}: CAR BODY TRANSMISSION SETUP (hex, hex, 0 or 1, {SETUP_SIZE} bytes hex)");
        let [car, body, t, hex] = w else { return Err(bad()) };
        let car = u32::from_str_radix(car, 16).map_err(|_| bad())?;
        let body = u32::from_str_radix(body, 16).map_err(|_| bad())?;
        let transmission: u8 = t.parse().ok().filter(|t| *t < 2).ok_or_else(bad)?;
        if hex.len() != 2 * SETUP_SIZE || !hex.is_ascii() {
            return Err(bad());
        }
        let mut setup = [0u8; SETUP_SIZE];
        for (i, b) in setup.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| bad())?;
        }
        Ok(GarageCar {
            car,
            body,
            transmission,
            setup,
        })
    }

    /// GT2's car code as text (`c-30n`: 5 characters of 6 bits).
    pub fn code_text(code: u32) -> String {
        ovol::models::records::codes::code_text(code)
    }
}

/// A free drive on `course` (`-`: the default course) with the current car of the save at `save`.
pub fn drive_request(course: &str, save: &Path) -> Result<crate::DriveRequest, String> {
    let g = SaveGarage::read(save)?;
    let car = g.current_car().map_err(|e| format!("{}: {e}", save.display()))?;
    Ok(crate::DriveRequest {
        course: (course != "-").then(|| course.to_string()),
        demo: 59,
        garage: Some(car.clone()),
        paint: None,
        car: None,
        own_setup: None,
        parts: Default::default(),
        mode: crate::race::RaceMode::Free,
        tires: Default::default(),
        field: None,
        others: Vec::new(),
        own_event: None,
        league: None,
        drivers: None,
        kept: None,
    })
}

/// What GT2 keeps of a garage car past its code, body and set-up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CarDetails {
    /// The color index in the car's color list.
    pub color: u32,
    /// Bit n: GT2's shop item n bought.
    pub parts: u64,
    /// Credits: the price paid plus the parts bought.
    pub value: i64,
    /// The dirt carried between races (the car wash zeroes it).
    pub dirt: u16,
}

/// What a save gives the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveGarage {
    /// The garage's cars (with the save's transmission each).
    pub cars: Vec<GarageCar>,
    /// Each car's other facts, in the same order.
    pub details: Vec<CarDetails>,
    /// The credits (GT2's garage struct +0x4014; the slot file's PROG chunk), when read.
    pub credits: Option<i64>,
    /// The current car's index.
    pub current: Option<usize>,
    /// Player 1's controller set-up.
    pub controls: ControllerSetup,
    /// Cars with a content ID (cars added to the game, not GT2's own): code and ID.
    pub added: Vec<(u32, String)>,
    /// The save's byte at +0xB0 (the Chase View option, 0 or 1): the byte GT2's chase-camera lag spring reads
    /// (`8003E890`: `*(u8 *)(801C9340 + 176)`), so the lag setting a race starts with.
    pub chase_view: u8,
    /// The save's race options as a race set-up copies them (language, Arcade damage and laps, tire damage, battle
    /// damage and laps, handicap, slow-car boost).
    pub race_options: [u8; 8],
}

impl SaveGarage {
    /// The current car.
    pub fn current_car(&self) -> Result<&GarageCar, String> {
        self.current
            .and_then(|i| self.cars.get(i))
            .ok_or_else(|| "the save's garage has no current car".to_string())
    }

    /// Reads `path`: a slot file (`GT2S`) or a memory card's file ([`super::cards`]).
    pub fn read(path: &Path) -> Result<SaveGarage, String> {
        let b = cards::bytes_of(path).map_err(|e| format!("{}: {e}", path.display()))?;
        cards::save_in(&b, &cards::name_of(path)).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// The errors of a slot file chunk's fields: the chunk's tag goes into the message.
struct Chunk(&'static str);

impl Refuse for Chunk {
    type Error = String;
    fn refuse(&self, _: Fault) -> String {
        format!("chunk {}: short", self.0)
    }
}

/// A reader of one chunk's fields.
type R<'a> = Reader<'a, Chunk>;

/// The slot file: the header's CRC, then the chunks (tag, length, CRC, data), each checked.
pub(super) fn from_slot(b: &[u8]) -> Result<SaveGarage, String> {
    if b.len() < 16 {
        return Err("short slot file".into());
    }
    let stored = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
    if crc32(&b[16..]) != stored {
        return Err("slot file damaged (header CRC)".into());
    }
    let (mut opts, mut garg, mut cids, mut prog) = (None, None, None, None);
    let mut at = 16;
    while at < b.len() {
        let head = b.get(at..at + 12).ok_or("short chunk header")?;
        let tag = &head[0..4];
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let crc = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
        let data = b
            .get(at + 12..(at + 12).saturating_add(len))
            .ok_or_else(|| format!("chunk {}: short", String::from_utf8_lossy(tag)))?;
        if crc32(data) != crc {
            return Err(format!("chunk {} damaged (CRC)", String::from_utf8_lossy(tag)));
        }
        match tag {
            b"OPTS" => opts = Some(data),
            b"GARG" => garg = Some(data),
            b"CIDS" => cids = Some(data),
            b"PROG" => prog = Some(data),
            _ => {}
        }
        at += 12 + len;
    }
    // OPTS: race options (8 bytes), view options (6), audio (2), transmission, the player name, two pad set-ups
    let mut r = R::new(opts.ok_or("no OPTS chunk")?, Chunk("OPTS"));
    // race options 0..8, view options 8..14 (replay info, camera, chase view, course map, view angle, ghost)
    let race_options: [u8; 8] = r.take(8)?.try_into().map_err(|_| "chunk OPTS: short race options")?;
    r.take(2)?;
    let chase_view = r.u8()?;
    r.take(5)?;
    let transmission = r.u8()?;
    if transmission > 1 {
        return Err(format!("chunk OPTS: transmission {transmission}"));
    }
    r.text_lossy()?;
    let block: &[u8; SETUP_BLOCK] = r.take(SETUP_BLOCK)?.try_into().map_err(|_| "chunk OPTS: short")?;
    let controls = ControllerSetup::from_block(block);
    // GARG: capacity, current (-1 none), count, then the cars
    let mut r = R::new(garg.ok_or("no GARG chunk")?, Chunk("GARG"));
    r.u32()?;
    let current = r.u32()? as i32;
    let n = r.u32()? as usize;
    let mut cars = Vec::new();
    let mut details = Vec::new();
    for _ in 0..n {
        let car = r.u32()?;
        let body = r.u32()?;
        let color = r.u32()?;
        let setup: [u8; SETUP_SIZE] = r.take(SETUP_SIZE)?.try_into().map_err(|_| "chunk GARG: short")?;
        let parts = u64::from(r.u32()?) | (u64::from(r.u32()?) << 32);
        let value = (u64::from(r.u32()?) | (u64::from(r.u32()?) << 32)) as i64;
        let dirt = r.u16()?;
        // weight, layout, torque, power, figure flags, acquired, acquired day
        r.take(2 + 1 + 2 + 2 + 1 + 1 + 4)?;
        cars.push(GarageCar {
            car,
            body,
            transmission,
            setup,
        });
        details.push(CarDetails {
            color,
            parts,
            value,
            dirt,
        });
    }
    let current = usize::try_from(current).ok().filter(|i| *i < cars.len());
    let mut added = Vec::new();
    if let Some(c) = cids {
        let mut r = R::new(c, Chunk("CIDS"));
        for _ in 0..r.u16()? {
            let code = r.u32()?;
            added.push((code, r.text_lossy()?));
        }
    }
    // PROG: days u32, credits i64
    let credits = match prog {
        Some(p) => {
            let mut r = R::new(p, Chunk("PROG"));
            r.u32()?;
            Some((u64::from(r.u32()?) | (u64::from(r.u32()?) << 32)) as i64)
        }
        None => None,
    };
    Ok(SaveGarage {
        cars,
        details,
        credits,
        current,
        controls,
        added,
        chase_view,
        race_options,
    })
}

/// The bytes of GT2's save file its checksum covers (the header of 0x200 and the block of 0x7C9C); the CRC-32 is after
/// them.
pub(super) const CHECKED: usize = 0x7E9C;

/// GT2's save file (its blocks in order): the checksum, then the save past the file's header. The game itself refuses one
/// whose checksum is wrong.
pub(super) fn from_game(file: &[u8]) -> Result<SaveGarage, String> {
    let (body, sum) = file.get(..CHECKED + 4).ok_or("card: short GT2 file")?.split_at(CHECKED);
    if crc32(body).to_le_bytes() != *sum {
        return Err("card: the save's checksum is wrong".into());
    }
    let save = &body[0x200..];
    let at = |o: usize, n: usize| {
        save.get(o..o + n)
            .ok_or_else(|| format!("card: short GT2 file at {o:#x}"))
    };
    let s16 = |o: usize| at(o, 2).map(|s| i16::from_le_bytes([s[0], s[1]]));
    let u32_at = |o: usize| at(o, 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let count = s16(0x3C74)?;
    let count = usize::try_from(count).ok().filter(|n| *n <= 100).ok_or_else(|| format!("card: {count} cars"))?;
    let transmission = at(0x7C8E, 1)?[0].min(1);
    let mut cars = Vec::new();
    let mut details = Vec::new();
    for i in 0..count {
        let base = 0x3C78 + 164 * i;
        cars.push(GarageCar {
            car: u32_at(base)?,
            body: u32_at(base + 0x8C)?,
            transmission,
            setup: at(base + 8, SETUP_SIZE)?.try_into().map_err(|_| "card: short car")?,
        });
        // parts owned: 7 bytes, bit n = shop item n
        let mut parts = 0u64;
        for (k, b) in at(base + 0x9A, 7)?.iter().enumerate() {
            parts |= u64::from(*b) << (8 * k);
        }
        details.push(CarDetails {
            color: u32_at(base + 4)?,
            parts,
            value: i64::from(u32_at(base + 0x90)? as i32),
            dirt: u16::from_le_bytes([at(base + 0xA2, 1)?[0], at(base + 0xA3, 1)?[0]]),
        });
    }
    let current = usize::try_from(s16(0x7C8C)?).ok().filter(|i| *i < cars.len());
    let block: &[u8; SETUP_BLOCK] = at(0x0A, SETUP_BLOCK)?.try_into().map_err(|_| "card: short set-up")?;
    Ok(SaveGarage {
        cars,
        details,
        credits: Some(i64::from(u32_at(0x3C74 + 0x4014)? as i32)),
        current,
        controls: ControllerSetup::from_block(block),
        added: Vec::new(),
        chase_view: at(0xB0, 1)?[0],
        // the card block: language at +0, the other seven at +2..+9
        race_options: {
            let mut o = [0u8; 8];
            o[0] = at(0, 1)?[0];
            o[1..].copy_from_slice(at(2, 7)?);
            o
        },
    })
}

#[cfg(test)]
mod tests;
