//! The kinds of part GT2 never sold: intake, manifold, camshafts, supercharger, final drive,
//! light wheels, anti-roll bars, ballast, wing and underbody. Each is a graded part with a serial of the second
//! generation; what the kind itself does (its [`base`] effects) is kept with the part under the house style's key, as a
//! vendor's style is, because there is no part of GT2's under it. Only kinds that both physics models feel are here.
//!
//! They are not among [`super::table::rolling`]: prizes, one-offs and the first generation's stock draw as they did.

use super::Effect::{self, *};
use super::roll::{Today, roll_now};
use super::stock::Stocked;
use super::table::{Brand, Family, ModDef, Range, VENDORS, b, m, t};
use super::{Grade, Make, vendor};

/// One of the kinds.
#[derive(Debug)]
pub struct NewKind {
    pub id: &'static str,
    /// Its name on the page.
    pub name: &'static str,
    pub family: Family,
    /// The stages' serial keys.
    pub keys: &'static [&'static str],
    /// The modifiers it draws from.
    pub(super) mods: &'static str,
    /// What a Standard one of each stage would cost; the maker's grade and the roll go on top ([`super::price`]).
    pub price: &'static [i64],
    /// What each stage does on any car: percent in hundredths, revs in rpm, weight in grams.
    base: &'static [&'static [(Effect, i32)]],
}

pub const KINDS: [NewKind; 12] = [
    NewKind {
        id: "air_intake",
        name: "Air intake",
        family: Family::Engine,
        keys: &["AF0"],
        mods: "TPQW",
        price: &[1_500],
        base: &[&[(RevResponse, 800), (PeakPower, 120), (LowTorque, -100)]],
    },
    NewKind {
        id: "exhaust_manifold",
        name: "Exhaust manifold",
        family: Family::Engine,
        keys: &["EM0"],
        mods: "PQBW",
        price: &[3_500],
        base: &[&[(Band, -180), (AllTorque, 200), (HighRevs, -150)]],
    },
    NewKind {
        id: "camshafts",
        name: "Camshafts",
        family: Family::Engine,
        keys: &["CS0"],
        mods: "PRBA",
        price: &[8_000],
        base: &[&[(PeakPower, 450), (LowTorque, -400), (RevLimit, 150), (Band, 120)]],
    },
    NewKind {
        id: "supercharger",
        name: "Supercharger",
        family: Family::Supercharger,
        keys: &["SC1", "SC2", "SC3"],
        mods: "PQTWA",
        price: &[6_000, 12_000, 22_000],
        base: &[
            &[(LowTorque, 500), (AllTorque, 400), (RevResponse, -300), (Weight, 12_000)],
            &[(LowTorque, 700), (AllTorque, 700), (RevResponse, -500), (Weight, 16_000)],
            &[(LowTorque, 900), (AllTorque, 1000), (RevResponse, -800), (Weight, 22_000)],
        ],
    },
    NewKind {
        id: "final_drive",
        name: "Final drive",
        family: Family::Drivetrain,
        keys: &["FD0"],
        mods: "TJW",
        price: &[3_500],
        base: &[&[(FinalDrive, 400)]],
    },
    NewKind {
        id: "light_wheels",
        name: "Light wheels",
        family: Family::Chassis,
        keys: &["WH0"],
        mods: "7SW",
        price: &[6_000],
        base: &[&[(UnsprungWeight, -1200), (WheelInertia, -1200), (Weight, -6_000)]],
    },
    NewKind {
        id: "anti_roll_bars",
        name: "Anti-roll bars",
        family: Family::Chassis,
        keys: &["AR1", "AR2"],
        mods: "YFRW",
        price: &[3_000, 6_500],
        base: &[
            &[(FrontRoll, 2500), (RearRoll, 2500), (Weight, 3_000)],
            &[(FrontRoll, 5000), (RearRoll, 5000), (Weight, 4_000)],
        ],
    },
    NewKind {
        id: "ballast",
        name: "Ballast",
        family: Family::Chassis,
        keys: &["BA0"],
        mods: "0",
        price: &[800],
        base: &[&[(BallastWeight, 50_000), (CenterOfGravity, -6_000)]],
    },
    NewKind {
        id: "wing",
        name: "Wing",
        family: Family::Aero,
        keys: &["WG1", "WG2", "WG3"],
        mods: "DAW",
        price: &[6_000, 14_000, 28_000],
        base: &[
            &[(FrontDownforce, 200), (RearDownforce, 900), (Drag, 100), (Weight, 5_000)],
            &[(FrontDownforce, 400), (RearDownforce, 1300), (Drag, 100), (Weight, 7_000)],
            &[(FrontDownforce, 600), (RearDownforce, 1800), (Drag, 200), (Weight, 10_000)],
        ],
    },
    NewKind {
        id: "underbody",
        name: "Underbody",
        family: Family::Aero,
        keys: &["FB0"],
        mods: "FDAW",
        price: &[12_000],
        base: &[&[(FrontDownforce, 300), (RearDownforce, 400), (Weight, 9_000)]],
    },
    NewKind {
        id: REVS[0],
        name: "Rev limiter",
        family: Family::Engine,
        keys: &["RV0"],
        mods: "TQ",
        price: &[2_000],
        base: &[&[(Limiter, -500)]],
    },
    NewKind {
        id: REVS[1],
        name: "Torque camshafts",
        family: Family::Engine,
        keys: &["CT1", "CT2", "CT3"],
        mods: "QBTW89",
        price: &[6_000, 9_500, 15_000],
        base: &[
            &[(LowTorque, 400), (PeakPower, -150), (Band, -150), (Limiter, -200)],
            &[(LowTorque, 650), (PeakPower, -300), (Band, -300), (Limiter, -400)],
            &[(LowTorque, 950), (PeakPower, -500), (Band, -450), (Limiter, -700)],
        ],
    },
];

/// The two kinds that take an engine's revs down: many of GT2's old V8s rev 2,000 rpm past their power. A
/// recording from before them has neither.
pub const REVS: [&str; 2] = ["rev_limiter", "torque_camshafts"];

/// The kind that gives up its place to `id`: an engine has one set of camshafts.
pub fn rival(id: &str) -> Option<&'static str> {
    match id {
        "camshafts" => Some(REVS[1]),
        "torque_camshafts" => Some("camshafts"),
        _ => None,
    }
}

/// The makers of the two families no other brand makes.
pub const BRANDS: [Brand; 4] = [
    Brand { since: VENDORS, ..b("BM", "Big Mabel", "USA", Grade::Club, Family::Supercharger) },
    Brand { since: VENDORS, ..b("HD", "Hochdrang", "Germany", Grade::Works, Family::Supercharger) },
    Brand { since: VENDORS, ..b("AB", "Aile Basse", "France", Grade::Tuned, Family::Aero) },
    Brand { since: VENDORS, ..b("TK", "Tsubakaze", "Japan", Grade::Works, Family::Aero) },
];

/// The modifiers only these kinds have.
pub(super) const MODS: [ModDef; 14] = [
    m('8', "Keeps its revs", Family::Engine, Limiter, (50, 100), (100, 200)),
    t('9', "Low end for revs", Family::Engine, LowTorque, (250, 500), (Limiter, (-200, -500))),
    m('P', "Peak power", Family::Supercharger, PeakPower, (200, 400), (400, 800)),
    m('Q', "Low-end torque", Family::Supercharger, LowTorque, (200, 400), (300, 700)),
    m('T', "Throttle response", Family::Supercharger, RevResponse, (300, 600), (500, 1200)),
    m('W', "Lighter parts", Family::Supercharger, Weight, (-1000, -3000), (-2000, -6000)),
    t('A', "Top end for response", Family::Supercharger, PeakPower, (600, 1000), (RevResponse, (-300, -600))),
    m('S', "Lighter rims", Family::Chassis, WheelInertia, (-300, -600), (-600, -1200)),
    m('F', "Front roll stiffness", Family::Chassis, FrontRoll, (300, 600), (500, 1000)),
    m('R', "Rear roll stiffness", Family::Chassis, RearRoll, (300, 600), (500, 1000)),
    m('D', "Rear downforce", Family::Aero, RearDownforce, (100, 200), (200, 400)),
    m('F', "Front downforce", Family::Aero, FrontDownforce, (100, 200), (200, 300)),
    m('A', "Less drag", Family::Aero, Drag, NO_LESS_DRAG.0, NO_LESS_DRAG.1),
    m('W', "Lighter parts", Family::Aero, Weight, (-1000, -2000), (-2000, -4000)),
];

const NO_LESS_DRAG: (Range, Range) = ((-50, -100), (-100, -200));

pub fn find(id: &str) -> Option<&'static NewKind> {
    KINDS.iter().find(|k| k.id == id)
}

/// `id` is one of these kinds.
pub fn is(id: &str) -> bool {
    find(id).is_some()
}

impl NewKind {
    pub fn stages(&self) -> u8 {
        self.keys.len() as u8
    }

    /// What a Standard one of `stage` would cost (None: there is no such stage).
    pub fn price_of(&self, stage: u8) -> Option<i64> {
        self.price.get(usize::from(stage).checked_sub(1)?).copied()
    }
}

/// What `kind` at `stage` does by itself from a maker of `grade`: a Budget one has three quarters of the gains and the
/// whole of the costs.
pub(super) fn base(kind: &str, stage: u8, grade: Grade) -> Option<Vec<(Effect, i32)>> {
    let all = find(kind)?.base.get(usize::from(stage).checked_sub(1)?)?;
    let gain = |e: Effect, v: i32| v > 0 && matches!(e, PeakPower | AllTorque | LowTorque | RevResponse | RevLimit);
    let share = |(e, v): (Effect, i32)| if grade == Grade::Budget && gain(e, v) { (e, v * 3 / 4) } else { (e, v) };
    Some(all.iter().copied().map(share).collect())
}

/// How much of a bonus a stage of these kinds has, in percent, so that a good roll stays under the next stage. None: the
/// vendors' rule ([`vendor`]) holds.
pub(super) fn part_of_bonus(kind: &str, stage: u8, key: char) -> Option<i32> {
    match (kind, stage, key) {
        ("torque_camshafts", 1, '9') => return Some(40),
        ("torque_camshafts", 2, '9') => return Some(60),
        _ => {}
    }
    let k = find(kind).filter(|k| k.family != Family::Engine)?;
    Some(match (k.id, stage, key) {
        ("supercharger", 1, 'P' | 'Q' | 'A') => 40,
        ("supercharger", 2, 'P' | 'Q' | 'A') => 60,
        ("wing", 1, 'D') => 50,
        ("wing", 2, 'D') => 75,
        _ => 100,
    })
}

/// Everyone who makes `kind`, cheapest tier first.
pub fn makers(kind: &str) -> Vec<&'static Brand> {
    let Some(k) = find(kind) else { return Vec::new() };
    if k.family == Family::Engine {
        return vendor::vendors().collect();
    }
    let mut v: Vec<&'static Brand> =
        super::table::BRANDS.iter().chain(&BRANDS).filter(|b| b.family == k.family).collect();
    v.sort_by_key(|b| b.grade == Grade::Works);
    v
}

/// How often a Works maker outside the engine is in stock, in percent.
const WORKS_CHANCE: u64 = 32;

/// The makers with `kind` in stock in `period`: the engine's as their other parts ([`super::stock::vendors_in`]); of the
/// others the Club or Tuned one always and the Works one in about a third of the periods.
pub fn makers_in(period: u32, kind: &str, draw: &dyn Fn(&str) -> u64) -> Vec<&'static Brand> {
    if find(kind).is_some_and(|k| k.family == Family::Engine) {
        return super::stock::vendors_in(period, kind, draw);
    }
    let here = |b: &&Brand| {
        b.grade != Grade::Works || draw(&format!("stock {period} {kind} maker {}", b.key)) % 100 < WORKS_CHANCE
    };
    makers(kind).into_iter().filter(here).collect()
}

/// Maker `b`'s stage `stage` of `kind` in `period`, the `copy`th one made ([`super::stock::of_vendor`]'s rules).
pub fn of_maker(
    period: u32,
    kind: &'static str,
    stage: u8,
    b: &'static Brand,
    copy: u32,
    draw: &dyn Fn(&str) -> u64,
) -> Option<Stocked> {
    let from = match b.grade {
        Grade::Budget | Grade::Club => "shelf".to_string(),
        _ => format!("stock {period}"),
    };
    let at = |w: &str| draw(&format!("{from} {kind} {stage} {} {w} copy {copy}", b.key));
    roll_now(b, kind, stage, Today::default(), &at).map(|make| Stocked { kind, stage, make })
}

/// A setting a part of these kinds has.
#[derive(Debug, PartialEq, Eq)]
pub struct Dial {
    pub kind: &'static str,
    /// Its place among the kind's own (0 or 1).
    pub at: usize,
    pub name: &'static str,
    pub range: (i8, i8),
}

/// The settings; the part comes at 0.
pub const DIALS: [Dial; 6] = [
    Dial { kind: "final_drive", at: 0, name: "Final drive", range: (-12, 4) },
    Dial { kind: "anti_roll_bars", at: 0, name: "Front anti-roll bar", range: (-5, 5) },
    Dial { kind: "anti_roll_bars", at: 1, name: "Rear anti-roll bar", range: (-5, 5) },
    Dial { kind: "ballast", at: 0, name: "Ballast place", range: (0, 4) },
    Dial { kind: "wing", at: 0, name: "Wing angle", range: (-5, 5) },
    Dial { kind: REVS[0], at: 0, name: "Rev limit", range: (-8, 4) },
];

impl Dial {
    /// What `step` adds to the part `make`: a tenth of the part's own downforce and drag (wing) or stiffness (bars) a
    /// step, a percent of the final drive, a quarter of the way from the rear axle to the front one (ballast), 250 rpm (rev limiter).
    pub fn effects(&self, make: &Make, step: i8) -> Vec<(Effect, i32)> {
        let step = i32::from(step.clamp(self.range.0, self.range.1));
        let own = |e: Effect| make.mods.iter().flat_map(|m| &m.effects).filter(|x| x.0 == e).map(|x| x.1).sum::<i32>();
        let tenths = |of: &[Effect]| of.iter().map(|&e| (e, own(e) * step / 10)).filter(|x| x.1 != 0).collect();
        match (self.kind, self.at) {
            ("wing", _) => tenths(&[FrontDownforce, RearDownforce, Drag]),
            ("anti_roll_bars", 0) => tenths(&[FrontRoll]),
            ("anti_roll_bars", _) => tenths(&[RearRoll]),
            ("final_drive", _) => vec![(FinalDrive, step * 100)],
            ("rev_limiter", _) => vec![(Limiter, step * 250)],
            _ => vec![(BallastPlace, step * 2500)],
        }
    }
}

/// The settings of `kind`.
pub fn dials_of(kind: &str) -> impl Iterator<Item = &'static Dial> {
    DIALS.iter().filter(move |d| d.kind == kind)
}

#[cfg(test)]
mod tests;
