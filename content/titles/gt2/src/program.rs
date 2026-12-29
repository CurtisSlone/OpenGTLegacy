//! GT2's program on the disc at hand: the name of its executable and where its tables are.
//!
//! The tables GT2's install reads (wheel templates, race tables, fonts, event lists) sit at fixed addresses of the
//! executable and the overlays. The addresses in the readers are those of one build; a later build has the same
//! tables a fixed distance further on ([`Build`]). Which of the two a program is, is read from the program itself:
//! the wheel templates have a fixed structure, so they are found at one place or the other. No serial, hash or
//! revision is asked for. A program with them at neither place is an error, not a guess.

use ovol::format::Error;
use title_disc::disc::DiscFiles;

use crate::draw::wheel;

/// The name most GT2 discs' Simulation executable has.
pub const USUAL: &str = "SCUS_944.88";

/// How a program's tables are placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    /// At the addresses the readers name.
    Named,
    /// Further on, by what [`Build::exe`] and [`Build::overlay`] add.
    Later,
}

/// A range of addresses and what the later build adds to them.
type Shift = (u32, u32, u32);

const EXE_SHIFTS: [Shift; 2] = [(0x8009_0ED0, 0x8009_1264, 0x2BC), (0x8009_1264, 0x801F_FFFF, 0x308)];
const OVERLAY_0: [Shift; 2] = [(0x8002_F1B8, 0x8002_F820, 0x54), (0x8004_6BB4, 0x8004_6E08, 0xE0)];
const OVERLAY_2: [Shift; 2] = [(0x8002_67B0, 0x8002_7000, 0x1C), (0x8002_729C, 0x8005_2000, 0x1D4)];
const OVERLAY_4: [Shift; 2] = [(0x8002_2998, 0x8002_2F40, 0x14), (0x8005_0B38, 0x8005_3000, 0x7C)];

impl Build {
    /// Where the executable's table named `addr` is.
    pub fn exe(self, addr: u32) -> u32 {
        self.moved(&EXE_SHIFTS, addr)
    }

    /// Where overlay `k`'s table named `addr` is.
    pub fn overlay(self, k: usize, addr: u32) -> u32 {
        match k {
            0 => self.moved(&OVERLAY_0, addr),
            2 => self.moved(&OVERLAY_2, addr),
            4 => self.moved(&OVERLAY_4, addr),
            _ => addr,
        }
    }

    fn moved(self, shifts: &[Shift], addr: u32) -> u32 {
        match self {
            Build::Named => addr,
            Build::Later => addr + shifts.iter().find(|s| (s.0..s.1).contains(&addr)).map_or(0, |s| s.2),
        }
    }
}

/// The executable's name on this disc: the usual one when it is there, else the file `SYSTEM.CNF` boots.
pub fn name(disc: &dyn DiscFiles) -> Result<String, Error> {
    if disc.size(USUAL).is_some() {
        return Ok(USUAL.to_string());
    }
    let missing = || Error("the game's program is not in this image".into());
    let boot = title_disc::disc::boot_file(disc).ok_or_else(missing)?;
    if disc.size(&boot).is_none() {
        return Err(missing());
    }
    Ok(boot)
}

/// The executable's name, its bytes and how its tables are placed.
pub fn read(disc: &dyn DiscFiles) -> Result<(String, Vec<u8>, Build), Error> {
    let name = name(disc)?;
    let exe = disc
        .file(&name)
        .ok_or_else(|| Error(format!("{name}: not in this image")))?;
    let build = build(&exe).map_err(|e| Error(format!("{name}: {}", e.0)))?;
    Ok((name, exe, build))
}

/// How an executable's tables are placed, from the wheel templates' structure.
pub fn build(exe: &[u8]) -> Result<Build, Error> {
    if exe.get(..8) != Some(b"PS-X EXE".as_slice()) {
        return Err(Error("not a PS-X EXE".into()));
    }
    [Build::Named, Build::Later]
        .into_iter()
        .find(|&b| wheel::templates_of(exe, b).is_ok())
        .ok_or_else(|| Error("its tables are not where this installer knows to look".into()))
}

#[cfg(test)]
mod tests;
