//! The gearbox ratio fill: resident `80074A48` and its three callers
//! (a gearbox fit / garage entry: [`super::fit::Fitter`]; race init `800346EC`: [`race_init_refill`]).
//! `gt2_world::physics::spec_expand` uses these (one implementation).

use classic_core::math::{div_shift, q12_mul as q12};

use super::race_spec::RaceSpec;

/// The fill's step table (resident `800920DA`): 6 bytes per gear count, rows 5..7 used (`max(n, 5)`); read from
/// the player's executable (held at load in physics' `classic::load::ClassicData`).
pub type GearFillTable = [[u8; 6]; 8];

#[inline]
fn s16(v: i32) -> i32 {
    v as i16 as i32
}

/// Resident `80075EBC`: tire width, sidewall and radius (m Q12) from the size codes.
pub fn tire_radius(rim: u8, width: u8, profile: i32) -> (i32, i32, i32) {
    let a = s16((width as i32 * 40960 + 20480) / 1000);
    let b = s16(a * profile / 20);
    let c = s16(b + rim as i32 * 1_040_384 / 20_000);
    (a, b, c)
}

/// Resident `80074A48`: an adjustable box's ratios (x 1000) from the target speed `level` (km/h), the final drive,
/// the rev limit, the gear count and the ratio axle's wheel radius (`80075F80`: FF the front, else the rear).
/// Index 0 = reverse (when n >= 2); the other indices are not written.
pub fn gear_fill(spec: &RaceSpec, level: i32, table: &GearFillTable) -> Vec<(usize, i32)> {
    let axle = if spec.drivetrain.layout == 1 { 0 } else { 1 };
    let t = &spec.tires[axle].size;
    let (_, _, r) = tire_radius(t.rim_inches, t.width_code, t.profile.0);
    let n = spec.gearbox.gear_count as usize;
    let tb = table[n.clamp(5, 7)];
    let fin = s16(spec.gearbox.final_drive.0);
    let t10 = ((level - 150) << 12) / 250;
    let t8 = (fin << 12) / 1000;
    let circ = (3217 * r * 8) >> 12;
    let t11 = div_shift(spec.engine.rev_limit.0 * 100 * circ, 1138 * level, 0);
    let top = div_shift(t11 / 60, t8, 0);
    let c = |b: u8| 0xC8000 / b as i32;
    let mut s7 = c(tb[1]) + q12(t10, c(tb[0]) - c(tb[1]));
    let s3 = c(tb[3]) + q12(t10, c(tb[2]) - c(tb[3]));
    let s1 = c(tb[5]) + q12(t10, c(tb[4]) - c(tb[5]));
    let mut out = vec![0i32; n + 1];
    let mut t12 = top;
    for i in (1..=n).rev() {
        let mut a0 = t12;
        if i == 1 {
            t12 = q12(t12, s1);
            a0 = t12;
        }
        out[i] = s16(q12(a0, 1000));
        t12 = q12(t12, s7);
        s7 = q12(s7, s3);
    }
    let mut res: Vec<(usize, i32)> = (1..=n).map(|i| (i, out[i])).collect();
    if n >= 2 {
        res.push((0, s16((3 * out[1] + out[2]) / 4)));
    }
    res
}

/// The fill as an array: `ratios[i]` for each index written (`None` = not written).
pub fn gear_fill_array(spec: &RaceSpec, level: i32, table: &GearFillTable) -> [Option<i32>; 8] {
    let mut a = [None; 8];
    for (i, v) in gear_fill(spec, level, table) {
        if i < 8 {
            a[i] = Some(v);
        }
    }
    a
}

/// The level argument for an auto level byte: 255 stays 255 (race init), else x 10 km/h.
pub fn race_level(auto_level: u8) -> i32 {
    if auto_level == 0xFF {
        0xFF
    } else {
        auto_level as i32 * 10
    }
}

/// Ovl0 `800346EC` (race init): a spec with an adjustable box and a non-zero auto level gets all 8 ratios set to
/// 0xFFFF, then the fill. Returns whether it ran. A garage set-up (flag 0x80) has `adjustable` cleared by the
/// builder, so only stock / opponent / license / arcade set-ups are refilled here.
pub fn race_init_refill(spec: &mut RaceSpec, table: &GearFillTable) -> bool {
    if !(spec.gearbox.adjustable && spec.gearbox.auto_level != 0) {
        return false;
    }
    let fill = gear_fill(spec, race_level(spec.gearbox.auto_level), table);
    for r in spec.gearbox.ratios.iter_mut() {
        r.0 = 0xFFFF;
    }
    // (a row with more gears than the 8 slots, which no GT2 car has, fills the slots there are)
    for (i, v) in fill {
        if let Some(r) = spec.gearbox.ratios.get_mut(i) {
            r.0 = v & 0xFFFF;
        }
    }
    true
}

#[cfg(test)]
mod tests;
