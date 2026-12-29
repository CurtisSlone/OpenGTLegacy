//! Classic-only helpers on typed data: the game's lookup tables (sine, atan) as values read once from the player's
//! executable, with GT2's lookups on them (`80081A00`,
//! `80082D24`). The integer helpers without tables are `classic_core::math`'s (used by dependency).
//!
//! The tables are game data: the loader reads them at start from the player's own files; nothing ships them.

/// The sine table (5120 x s16 Q12: the cosine is the same table 1024 entries on) and the atan tables
/// (4097 x s16 `atan(i / 4096)` in 4096ths of a turn, the per-octant mirror and base).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassicTables {
    pub sine: Vec<i16>,
    pub atan: Vec<i16>,
    pub atan_mirror: [i8; 8],
    pub atan_base: [i16; 8],
}

impl ClassicTables {
    /// `sin(a)` Q12, GT2 angle (4096 a turn): `sine[a & 4095]`.
    #[inline]
    pub fn sin(&self, a: i32) -> i32 {
        self.sine[(a & 4095) as usize] as i32
    }

    /// `cos(a)` Q12: `sine[(a & 4095) + 1024]`.
    #[inline]
    pub fn cos(&self, a: i32) -> i32 {
        self.sine[((a & 4095) + 1024) as usize] as i32
    }

    /// Resident `80082D24`: the angle of (x, y) (both taken as s16) from the atan table.
    pub fn atan_oct(&self, x: i32, y: i32) -> i32 {
        let (x, y) = (x as i16 as i32, y as i16 as i32);
        if (x | y) == 0 {
            return 0;
        }
        let (ay, ax) = (y.unsigned_abs(), x.unsigned_abs());
        let flat = ay < ax;
        let (num, den) = if flat { (ay << 12, ax) } else { (ax << 12, ay) };
        let t = self.atan[(num / den) as usize] as i32;
        let oct = ((x >> 31) & 4) as usize | ((y >> 31) & 2) as usize | flat as usize;
        ((t ^ self.atan_mirror[oct] as i32).wrapping_add(self.atan_base[oct] as i32)) as i16 as i32
    }

    /// Resident `80081A00` `atan2s(a0, a1)`: scale both to 16 bits by the GTE's leading-bit count, then
    /// [`ClassicTables::atan_oct`]; 4096 to a turn, `atan2s(dh, l) = atan(dh / l)`.
    pub fn atan2s(&self, a0: i32, a1: i32) -> i32 {
        let v = ((a1 ^ (a1 >> 31)) | (a0 ^ (a0 >> 31))) as u32;
        let lz = classic_core::math::lzcr(v);
        let sh = (18 - lz as i32).max(0) as u32;
        self.atan_oct(a0.wrapping_shr(sh), a1.wrapping_shr(sh)) as i16 as i32
    }
}

#[cfg(test)]
mod tests;
