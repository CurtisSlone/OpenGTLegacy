//! Grouped fields of GT2's rows: the values a row keeps in numbered or per-axle fields, read and written as one
//! value. The engine's torque curve, the gear ratios, the four dampers and the two stabilizers.

use ovol::models::records::gt2_rows as r;

/// The engine row's 16 curve slots: engine speed (x 100 rpm) and torque (0.01 kgf.m).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineCurve {
    pub rpm: [u8; 16],
    pub torque: [u16; 16],
}

impl EngineCurve {
    /// The row's slots. The row's `n_points` says how many are the curve.
    pub fn of(e: &r::DbEngine) -> EngineCurve {
        EngineCurve {
            rpm: [
                e.rpm0, e.rpm1, e.rpm2, e.rpm3, e.rpm4, e.rpm5, e.rpm6, e.rpm7, e.rpm8, e.rpm9, e.rpm10, e.rpm11,
                e.rpm12, e.rpm13, e.rpm14, e.rpm15,
            ],
            torque: [
                e.torque0, e.torque1, e.torque2, e.torque3, e.torque4, e.torque5, e.torque6, e.torque7, e.torque8,
                e.torque9, e.torque10, e.torque11, e.torque12, e.torque13, e.torque14, e.torque15,
            ],
        }
    }

    /// Writes the 16 slots into the row. `n_points` is not changed.
    pub fn put(&self, e: &mut r::DbEngine) {
        [
            e.rpm0, e.rpm1, e.rpm2, e.rpm3, e.rpm4, e.rpm5, e.rpm6, e.rpm7, e.rpm8, e.rpm9, e.rpm10, e.rpm11,
            e.rpm12, e.rpm13, e.rpm14, e.rpm15,
        ] = self.rpm;
        [
            e.torque0, e.torque1, e.torque2, e.torque3, e.torque4, e.torque5, e.torque6, e.torque7, e.torque8,
            e.torque9, e.torque10, e.torque11, e.torque12, e.torque13, e.torque14, e.torque15,
        ] = self.torque;
    }
}

/// The gear row's 8 ratio slots (x 1000): reverse, then gears 1 to 7. 0xFFFF: no gear.
pub fn gear_ratios(g: &r::DbGear) -> [u16; 8] {
    [
        g.ratio0, g.ratio1, g.ratio2, g.ratio3, g.ratio4, g.ratio5, g.ratio6, g.ratio7,
    ]
}

/// Writes the 8 ratio slots (reverse, then gears 1 to 7). The gear count is not changed.
pub fn set_gear_ratios(g: &mut r::DbGear, slots: [u16; 8]) {
    [
        g.ratio0, g.ratio1, g.ratio2, g.ratio3, g.ratio4, g.ratio5, g.ratio6, g.ratio7,
    ] = slots;
}

/// A stepped row value: the value at the first and the last step, and the default step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepRange {
    pub min: u8,
    pub max: u8,
    /// The default step, from 1.
    pub default: u8,
}

/// One damper of the suspension row: its step count and its low speed and high speed forces (x 49 N).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DamperRow {
    pub steps: u8,
    pub low: StepRange,
    pub high: StepRange,
}

/// The suspension row's dampers: bound front, rebound front, bound rear, rebound rear.
pub fn dampers(su: &r::DbSuspension) -> [DamperRow; 4] {
    let of = |steps, lo: [u8; 3], hi: [u8; 3]| DamperRow {
        steps,
        low: StepRange { min: lo[0], max: lo[1], default: lo[2] },
        high: StepRange { min: hi[0], max: hi[1], default: hi[2] },
    };
    [
        of(
            su.bound_f_steps,
            [su.bound_f_lo_min, su.bound_f_lo_max, su.bound_f_lo_default],
            [su.bound_f_hi_min, su.bound_f_hi_max, su.bound_f_hi_default],
        ),
        of(
            su.rebound_f_steps,
            [su.rebound_f_lo_min, su.rebound_f_lo_max, su.rebound_f_lo_default],
            [su.rebound_f_hi_min, su.rebound_f_hi_max, su.rebound_f_hi_default],
        ),
        of(
            su.bound_r_steps,
            [su.bound_r_lo_min, su.bound_r_lo_max, su.bound_r_lo_default],
            [su.bound_r_hi_min, su.bound_r_hi_max, su.bound_r_hi_default],
        ),
        of(
            su.rebound_r_steps,
            [su.rebound_r_lo_min, su.rebound_r_lo_max, su.rebound_r_lo_default],
            [su.rebound_r_hi_min, su.rebound_r_hi_max, su.rebound_r_hi_default],
        ),
    ]
}

/// Writes the suspension row's dampers, in [`dampers`]' order.
pub fn set_dampers(su: &mut r::DbSuspension, d: [DamperRow; 4]) {
    let lo = |x: &DamperRow| [x.low.min, x.low.max, x.low.default];
    let hi = |x: &DamperRow| [x.high.min, x.high.max, x.high.default];
    su.bound_f_steps = d[0].steps;
    [su.bound_f_lo_min, su.bound_f_lo_max, su.bound_f_lo_default] = lo(&d[0]);
    [su.bound_f_hi_min, su.bound_f_hi_max, su.bound_f_hi_default] = hi(&d[0]);
    su.rebound_f_steps = d[1].steps;
    [su.rebound_f_lo_min, su.rebound_f_lo_max, su.rebound_f_lo_default] = lo(&d[1]);
    [su.rebound_f_hi_min, su.rebound_f_hi_max, su.rebound_f_hi_default] = hi(&d[1]);
    su.bound_r_steps = d[2].steps;
    [su.bound_r_lo_min, su.bound_r_lo_max, su.bound_r_lo_default] = lo(&d[2]);
    [su.bound_r_hi_min, su.bound_r_hi_max, su.bound_r_hi_default] = hi(&d[2]);
    su.rebound_r_steps = d[3].steps;
    [su.rebound_r_lo_min, su.rebound_r_lo_max, su.rebound_r_lo_default] = lo(&d[3]);
    [su.rebound_r_hi_min, su.rebound_r_hi_max, su.rebound_r_hi_default] = hi(&d[3]);
}

/// One axle's stabilizer on the suspension row: its step count and its values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StabilizerRow {
    pub steps: u8,
    pub range: StepRange,
}

impl StabilizerRow {
    /// A one-step row that holds `value`.
    pub const fn fixed(value: u8) -> StabilizerRow {
        StabilizerRow { steps: 1, range: StepRange { min: value, max: value, default: 1 } }
    }
}

/// The suspension row's stabilizers: front, rear.
pub fn stabilizers(su: &r::DbSuspension) -> [StabilizerRow; 2] {
    [
        StabilizerRow {
            steps: su.stab_steps_f,
            range: StepRange { min: su.stab_min_f, max: su.stab_max_f, default: su.stab_default_f },
        },
        StabilizerRow {
            steps: su.stab_steps_r,
            range: StepRange { min: su.stab_min_r, max: su.stab_max_r, default: su.stab_default_r },
        },
    ]
}

/// Writes the suspension row's stabilizers: front, rear.
pub fn set_stabilizers(su: &mut r::DbSuspension, s: [StabilizerRow; 2]) {
    let [f, r] = s;
    [su.stab_steps_f, su.stab_min_f, su.stab_max_f, su.stab_default_f] =
        [f.steps, f.range.min, f.range.max, f.range.default];
    [su.stab_steps_r, su.stab_min_r, su.stab_max_r, su.stab_default_r] =
        [r.steps, r.range.min, r.range.max, r.range.default];
}

#[cfg(test)]
mod tests;
