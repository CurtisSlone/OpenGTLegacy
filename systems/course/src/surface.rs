//! A course record's surface codes and flag bits as GT2's:
//! what the presentation needs of them, GT2's code per source code byte and the pit flag's bits.
//!
//! * A listed code takes its ground's GT2 code: tarmac 0, kerb 1, grass 2, gravel and sand 3, off road 4, dirt 5
//!   (GT4's snow courses store dirt: GT2's dirt either way), out of bounds 6, no surface 7. A code marked unknown is
//!   not listed.
//! * A code the record does not list takes GT2's own meaning (codes 0..7 as GT2's, any other off road 4).
//!   A record with no `surfaces` at all (GT1, GT2: the title's own codes) reads codes 0..7 as
//!   GT2's and its zone bit 1 (0x02) as the pit lane (the map its GT1 and GT2 records carry).
//! * The pit bits: the zones marked pit; a record whose `surfaces` names no zones takes 0x01 (GT3 and GT4's pit flag,
//!   legacy's rule for a map with no flags).

use ovol::models::records::course::{Ground, Physics, Zone};

/// GT2's code of each source code byte and the source bits that mark the pit lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeMap {
    pub gt2: [u8; 256],
    pub pit_mask: u8,
}

/// A ground kind as GT2's code (None: not decoded, the code is read as unlisted).
pub fn ground_code(g: Ground) -> Option<u8> {
    Some(match g {
        Ground::Tarmac => 0,
        Ground::Kerb => 1,
        Ground::Grass => 2,
        Ground::Gravel | Ground::Sand => 3,
        Ground::Offroad => 4,
        Ground::Dirt => 5,
        Ground::OutOfBounds => 6,
        Ground::Nothing => 7,
        Ground::Unknown => return None,
    })
}

/// GT2's own meaning of a code no map lists (legacy `SurfaceKind::default_gt2_kind(c).gt2_code()`).
pub fn default_gt2_code(c: u8) -> u8 {
    if c <= 7 { c } else { 4 }
}

impl CodeMap {
    /// The record's map.
    pub fn of(p: &Physics) -> CodeMap {
        let Some(s) = &p.surfaces else {
            return CodeMap {
                gt2: std::array::from_fn(|c| default_gt2_code(c as u8)),
                pit_mask: 0x02,
            };
        };
        let mut gt2: [u8; 256] = std::array::from_fn(|c| default_gt2_code(c as u8));
        for c in &s.codes {
            if let Some(g) = ground_code(c.ground) {
                gt2[c.code as usize] = g;
            }
        }
        let pit_mask = if s.zones.is_empty() {
            0x01
        } else {
            s.zones.iter().filter(|z| z.zone == Zone::Pit).fold(0, |a, z| a | z.bit)
        };
        CodeMap { gt2, pit_mask }
    }
}
