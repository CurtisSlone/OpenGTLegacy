//! The GT2 presenter's shared rules: GT2's integer forms of spec values, and GT2's own rules for the values a
//! title does not store in GT2's form (brakes, travel, inertias, stabilizer classes, tire size codes, the
//! custom gearbox fill).

use ovol::models::records::gt2_rows as r;
use ovol::models::records::spec::Layout;

use crate::fields::{StabilizerRow, StepRange};

/// A value in GT2's byte: `x / scale` rounded, capped to 0..=255.
pub fn u8_(x: f64, scale: f64) -> u8 {
    (x / scale).round().clamp(0.0, 255.0) as u8
}

/// A value in GT2's 16 bits: `x / scale` rounded, capped to 0..=65535.
pub fn u16_(x: f64, scale: f64) -> u16 {
    (x / scale).round().clamp(0.0, 65535.0) as u16
}

/// The rows' units in the spec's: one step of a row value in meters, N.m, rpm, a ratio, a share, radians or
/// newtons.
pub const MM: f64 = 0.001;
pub const KGFM_100: f64 = 0.098;
pub const RPM_100: f64 = 100.0;
pub const RPM_10: f64 = 10.0;
pub const RATIO: f64 = 0.001;
pub const PCT: f64 = 0.01;
pub const DEG_10: f64 = std::f64::consts::PI / 1800.0;
pub const BRAKE_STEP: f64 = 98.0;
pub const DAMPER_N: f64 = 49.0;
pub const INCH: f64 = 0.0254;
pub const PROFILE: f64 = 0.05;

/// The layout's GT2 byte.
pub fn layout_byte(l: Layout) -> u8 {
    l as u8
}

/// A required value, or what is missing.
pub fn need<T: Copy>(v: Option<T>, what: &str) -> Result<T, String> {
    v.ok_or_else(|| format!("{what}: no value (record and donor)"))
}

/// GT2's brake steps are 46 + 5 k.
fn brake_ladder(tenths: i64, lo: u8, hi: u8) -> u8 {
    let k = (tenths - 460 + 25).div_euclid(50);
    (46 + 5 * k).clamp(i64::from(lo), i64::from(hi)) as u8
}

/// GT4's front brake byte to GT2's front step (road cars).
pub fn gt4_brake_front(b: u8) -> Option<u8> {
    (b != 0).then(|| brake_ladder(1720 * 10 / i64::from(b), 46, 86))
}

/// GT2's front brake step from the mass.
pub fn gt2_brake_front_by_mass(kg: f64, race: bool) -> u8 {
    let kg = kg.round().max(1.0) as i64;
    let (k, lo, hi) = if race { (115_500, 96, 136) } else { (64_500, 46, 86) };
    brake_ladder(k * 10 / kg, lo, hi)
}

/// (front, rear, handbrake) from the front step (GT2: rear = front - 12; handbrake 50 on front 46, else 60).
pub fn gt2_brakes(front: u8) -> (u8, u8, u8) {
    (front, front.saturating_sub(12), if front == 46 { 50 } else { 60 })
}

/// GT2's travel table: (race, ride height / 10 mm, bump, droop).
const TRAVEL: &[(bool, u8, u8, u8)] = &[
    (false, 8, 35, 60),
    (false, 10, 40, 70),
    (false, 11, 40, 70),
    (false, 12, 45, 70),
    (false, 13, 45, 80),
    (false, 14, 45, 80),
    (false, 15, 45, 80),
    (false, 16, 50, 80),
    (false, 17, 50, 90),
    (false, 18, 55, 90),
    (false, 19, 55, 90),
    (false, 20, 55, 90),
    (true, 7, 35, 60),
    (true, 8, 35, 60),
    (true, 9, 40, 60),
    (true, 10, 40, 70),
    (true, 11, 40, 60),
    (true, 12, 40, 70),
    (true, 13, 45, 80),
    (true, 14, 45, 140),
    (true, 15, 45, 145),
];

/// GT2's (bump, droop) mm for a stock ride height.
pub fn gt2_travel_mm(ride_mm: f64, race: bool) -> (u8, u8) {
    let band = (ride_mm.round().max(0.0) as i64 / 10) as i32;
    TRAVEL
        .iter()
        .filter(|r| r.0 == race)
        .min_by_key(|r| (i32::from(r.1) - band).abs())
        .map_or((45, 80), |r| (r.2, r.3))
}

/// GT2's bump rubber (front, rear) by layout.
pub fn gt2_bump_rubber(layout: u8) -> (u8, u8) {
    if layout == 3 || layout == 4 { (5, 6) } else { (6, 5) }
}

/// The axles a layout byte drives (front, rear): 1 front, 2 both, any other the rear.
pub fn driven_axles(layout: u8) -> (bool, bool) {
    (layout == 1 || layout == 2, layout != 1)
}

/// GT2's drive inertia steps (front, rear) from the driven axles.
pub fn gt2_drive_inertia(front: bool, rear: bool) -> [u8; 2] {
    match (front, rear) {
        (true, true) => [12, 12],
        (true, false) => [16, 0],
        _ => [0, 16],
    }
}

/// GT2's inertia steps from the mass: yaw, pitch, roll.
pub fn inertia_rule(mass: f64) -> (u8, u8, u8) {
    let w = mass.round() as u32;
    ((w * 31 / 800).min(255) as u8, 90, ((w + 16) / 32).min(255) as u8)
}

/// A stabilizer class table: (source stock front, rear) -> GT2 (front, rear); the nearest front row (then rear).
pub fn stab_by_table(t: &[StabRow], v: (u8, u8)) -> (u8, u8) {
    t.iter()
        .min_by_key(|r| {
            (
                (i32::from(r.0.0) - i32::from(v.0)).abs(),
                (i32::from(r.0.1) - i32::from(v.1)).abs(),
            )
        })
        .map_or((50, 35), |r| r.1)
}

/// A stabilizer table row: (source stock front, rear), (GT2 front, rear).
pub type StabRow = ((u8, u8), (u8, u8));

pub const GT4_STAB_TABLE: [((u8, u8), (u8, u8)); 4] = [
    ((80, 60), (20, 10)),
    ((110, 85), (20, 10)),
    ((140, 110), (80, 60)),
    ((170, 135), (80, 60)),
];
pub const GT3_STAB_TABLE: [((u8, u8), (u8, u8)); 6] = [
    ((5, 3), (20, 10)),
    ((10, 5), (20, 10)),
    ((20, 10), (80, 60)),
    ((50, 35), (80, 60)),
    ((80, 60), (80, 60)),
    ((110, 85), (110, 85)),
];
/// GT2's race cars' stabilizer option, front and rear: 7 steps, the default step 4.
pub const GT2_RACE_STAB_OPTION: [StabilizerRow; 2] = [
    StabilizerRow { steps: 7, range: StepRange { min: 20, max: 200, default: 4 } },
    StabilizerRow { steps: 7, range: StepRange { min: 10, max: 160, default: 4 } },
];

/// GT2's tire size row of a size in meters: the nearest width code (`code x 10 + 5` mm; the wider on a tie), the
/// profile in 5 % steps, the nearest whole inch.
pub fn tire_size(width_m: f64, aspect: f64, rim_m: f64) -> Result<r::DbTireSize, String> {
    let mm = (width_m * 1000.0).round() as u32;
    if !(5..=2555).contains(&mm) {
        return Err(format!("tire width {mm} mm: no GT2 size code near it"));
    }
    let code = ((mm + 5) / 10 - 1 + u32::from(!(mm + 5).is_multiple_of(10) && mm.is_multiple_of(10))).min(255);
    let rim_x10 = (rim_m / INCH * 10.0).round() as u32;
    Ok(r::DbTireSize {
        rim: ((rim_x10 + 5) / 10).min(255) as u8,
        width: code as u8,
        profile: u8_(aspect, PROFILE),
        unread_03: 0,
    })
}

/// The largest torque point GT2's engine code holds, in the row's unit (0.01 kgf.m): its conversion to 1/4 N.m
/// multiplies by 160564 in 32 bits, so a point over 13374 (1311.5 N.m) wraps to a negative torque. An imported or
/// fitted curve is capped there.
pub const TORQUE_MAX: f64 = 13374.0;

/// A torque curve point (rpm, N.m) in the engine row's units: x 100 rpm and 0.01 kgf.m.
pub fn curve_point(p: &[f64; 2]) -> (u8, u16) {
    (u8_(p[0], RPM_100), u16_(p[1], KGFM_100))
}

/// GT2's custom box ratio fill in real units (resident `80074A48`): index 0 reverse.
pub fn gear_fill(n: u8, level_kmh: f64, rev: f64, fin: f64, radius_m: f64) -> Option<Vec<f64>> {
    const STEPS: [[u8; 6]; 3] = [
        [155, 165, 188, 190, 190, 200],
        [165, 175, 190, 192, 190, 200],
        [170, 180, 192, 194, 190, 200],
    ];
    if !(1..=7).contains(&n) || rev <= 0.0 || fin <= 0.0 || radius_m <= 0.0 || level_kmh <= 0.0 {
        return None;
    }
    let b = STEPS[n.max(5) as usize - 5];
    let t = (level_kmh - 150.0) / 250.0;
    let c = |x: u8| 200.0 / f64::from(x);
    let mut s7 = c(b[1]) + t * (c(b[0]) - c(b[1]));
    let s3 = c(b[3]) + t * (c(b[2]) - c(b[3]));
    let s1 = c(b[5]) + t * (c(b[4]) - c(b[5]));
    let mut g = rev / 60.0 * std::f64::consts::TAU * radius_m / (level_kmh / 3.6) / fin;
    let mut r = vec![0.0; n as usize + 1];
    for i in (1..=n as usize).rev() {
        if i == 1 {
            g *= s1;
        }
        r[i] = g;
        g *= s7;
        s7 *= s3;
    }
    r[0] = if n >= 2 { (3.0 * r[1] + r[2]) / 4.0 } else { r[1] };
    Some(r)
}
