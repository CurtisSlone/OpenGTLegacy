//! The brands, the parts that roll and their modifiers. Generation 1 of the
//! tables. Amounts may be tuned by play before graded parts ship; after that a change is a new generation, because a
//! serial number decodes by the generation it names.

use super::Effect::{self, *};
use super::{Grade, kinds, makers};

/// The tables' generation, as serial numbers name it: of every part but the engine's vendors' ([`VENDORS`]).
pub const GENERATION: u8 = 1;
/// The engine vendors' generation ([`super::vendor`]): their house styles, the Budget and Club grades, and bonuses that
/// work at some revs only.
pub const VENDORS: u8 = 2;

/// The modifier lists' families: a brand makes the parts of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Engine,
    Drivetrain,
    Chassis,
    Tires,
    /// Only the kinds GT2 never sold ([`super::kinds`]).
    Supercharger,
    Aero,
    /// Stability and traction control, the brake controller and the yaw control ([`super::makers`]).
    Electronics,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Brand {
    /// The serial's first two characters. A tire brand has one key per grade.
    pub key: &'static str,
    pub name: &'static str,
    pub origin: &'static str,
    pub grade: Grade,
    pub family: Family,
    /// The modifier whose range the brand moves up by a quarter of its width, and the one it moves down (tires).
    pub lean: Option<(char, char)>,
    /// The first generation with its parts.
    pub since: u8,
}

/// An engine vendor of the second generation.
const fn v(key: &'static str, name: &'static str, origin: &'static str, grade: Grade) -> Brand {
    Brand { since: VENDORS, ..b(key, name, origin, grade, Family::Engine) }
}

pub(super) const fn b(key: &'static str, name: &'static str, origin: &'static str, grade: Grade, family: Family) -> Brand {
    Brand {
        key,
        name,
        origin,
        grade,
        family,
        lean: None,
        since: GENERATION,
    }
}

const fn tire(key: &'static str, name: &'static str, origin: &'static str, grade: Grade, up: char, down: char) -> Brand {
    Brand {
        lean: Some((up, down)),
        ..b(key, name, origin, grade, Family::Tires)
    }
}

pub const BRANDS: [Brand; 26] = [
    b("SH", "Shiroku", "Japan", Grade::Tuned, Family::Engine),
    b("BK", "Brakkel", "Germany", Grade::Tuned, Family::Drivetrain),
    b("VA", "Vallora", "Italy", Grade::Tuned, Family::Chassis),
    b("CV", "Corvane", "UK", Grade::Works, Family::Engine),
    b("CD", "Calder Voss", "USA", Grade::Works, Family::Drivetrain),
    b("BD", "Oberlund", "Sweden", Grade::Works, Family::Chassis),
    tire("GR", "Garra", "Spain", Grade::Tuned, '2', '3'),
    tire("GX", "Garra", "Spain", Grade::Works, '2', '3'),
    tire("RB", "Ironbark", "Australia", Grade::Tuned, '3', '2'),
    tire("RX", "Ironbark", "Australia", Grade::Works, '3', '2'),
    tire("KP", "Kipina", "Finland", Grade::Tuned, '4', '3'),
    tire("KX", "Kipina", "Finland", Grade::Works, '4', '3'),
    tire("MR", "Murram", "Kenya", Grade::Tuned, '5', '4'),
    tire("MX", "Murram", "Kenya", Grade::Works, '5', '4'),
    v("DH", "Dunhollow", "USA", Grade::Budget),
    v("KZ", "Kazemori", "Japan", Grade::Budget),
    v("TV", "Tolvarez", "Mexico", Grade::Budget),
    v("DR", "Delmaurac", "France", Grade::Club),
    v("QZ", "Quetzara", "Mexico", Grade::Club),
    v("CM", "Cutler Mays", "USA", Grade::Club),
    v("WB", "Weissbrunn", "Germany", Grade::Club),
    v("RH", "Rauhfeld", "Germany", Grade::Tuned),
    v("AV", "Auvrelle", "France", Grade::Tuned),
    v("FS", "Faiscara", "Brazil", Grade::Tuned),
    v("PM", "Pampeiro", "Brazil", Grade::Works),
    v("KR", "Kuromine", "Japan", Grade::Works),
];

pub fn brand(key: &str) -> Option<&'static Brand> {
    BRANDS.iter().chain(&kinds::BRANDS).chain(&makers::BRANDS).find(|b| b.key == key)
}

/// A rolling part kind: its family, its stages' serial keys and the modifiers it draws from.
struct Kind {
    id: &'static str,
    family: Family,
    keys: &'static [&'static str],
    mods: &'static str,
}

/// The part kinds that roll (the ids are the shop's). The electronics have makers of their
/// own ([`makers`]); the racing modification stays Standard.
const KINDS: [Kind; 16] = [
    Kind { id: "na_tune", family: Family::Engine, keys: &["NA1", "NA2", "NA3"], mods: "PQBRTWAC" },
    Kind { id: "computer", family: Family::Engine, keys: &["CP0"], mods: "PQBRAC" },
    Kind { id: "port_polish", family: Family::Engine, keys: &["PP0"], mods: "PQBTA" },
    Kind { id: "engine_balance", family: Family::Engine, keys: &["EB0"], mods: "PRTWC" },
    Kind { id: "displacement", family: Family::Engine, keys: &["DP1", "DP2"], mods: "PQTWC" },
    Kind { id: "muffler", family: Family::Engine, keys: &["MF1", "MF2", "MF3"], mods: "PQBWA" },
    Kind { id: "turbo", family: Family::Engine, keys: &["TB1", "TB2", "TB3", "TB4"], mods: "GSNHWDE" },
    Kind { id: "intercooler", family: Family::Engine, keys: &["XC1", "XC2"], mods: "GSNHWE" },
    Kind { id: "flywheel", family: Family::Drivetrain, keys: &["FW1", "FW2", "FW3"], mods: "FTJW" },
    Kind { id: "clutch", family: Family::Drivetrain, keys: &["CH1", "CH2", "CH3"], mods: "FTJWX" },
    Kind { id: "transmission", family: Family::Drivetrain, keys: &["TM1", "TM2", "TMC"], mods: "FJVWX" },
    Kind { id: "driveshaft", family: Family::Drivetrain, keys: &["DS0"], mods: "TJW" },
    Kind { id: "suspension", family: Family::Chassis, keys: &["SP1", "SP2", "SP3"], mods: "VY0W7" },
    Kind { id: "brakes", family: Family::Chassis, keys: &["BR0"], mods: "MW7" },
    Kind { id: "weight_reduction", family: Family::Chassis, keys: &["WR1", "WR2", "WR3"], mods: "K01" },
    Kind { id: "tires", family: Family::Tires, keys: &["TSP", "THD", "TMD", "TSF", "TSS", "TSM", "TDT"], mods: "2346" },
];

/// The LSD's keys by shop stage: its fourth stage is the one full custom, and its fifth is among the electronics ([`makers`]).
const LSD: Kind = Kind { id: "lsd", family: Family::Drivetrain, keys: &["DF1", "DF2", "DF3", "DFC"], mods: "ZVJW" };

fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().chain([&LSD]).find(|k| k.id == id)
}

/// The serial key of a part kind and stage, None when it does not roll.
pub fn part_key(id: &str, stage: u8) -> Option<&'static str> {
    if let Some((key, _)) = makers::electronic(id, stage) {
        return Some(key);
    }
    let keys = kind(id).map(|k| k.keys).or_else(|| kinds::find(id).map(|k| k.keys))?;
    keys.get(usize::from(stage).checked_sub(1)?).copied()
}

/// The part kind and stage of a serial key.
pub fn part_of_key(key: &str) -> Option<(&'static str, u8)> {
    let found = KINDS
        .iter()
        .chain([&LSD])
        .map(|k| (k.id, k.keys))
        .chain(kinds::KINDS.iter().map(|k| (k.id, k.keys)))
        .find_map(|(id, keys)| keys.iter().position(|x| *x == key).map(|i| (id, i as u8 + 1)));
    found.or_else(|| makers::electronic_of_key(key))
}

/// Every part kind and stage of GT2's that rolls (the others: [`kinds::KINDS`]).
pub fn rolling() -> impl Iterator<Item = (&'static str, u8)> {
    KINDS.iter().chain([&LSD]).flat_map(|k| (1..=k.keys.len() as u8).map(|s| (k.id, s)))
}

/// The brands that make `id` parts of `grade` (`vendors`: the second generation's among them).
pub fn brands_of(id: &str, grade: Grade, vendors: bool) -> impl Iterator<Item = &'static Brand> {
    let family = family(id);
    let known = move |b: &Brand| vendors || b.since == GENERATION;
    BRANDS.iter().filter(move |b| b.grade == grade && Some(b.family) == family && known(b))
}

/// The part kinds of `family` with how many stages each has.
pub fn kinds_in(family: Family) -> impl Iterator<Item = (&'static str, u8)> {
    KINDS.iter().chain([&LSD]).filter(move |k| k.family == family).map(|k| (k.id, k.keys.len() as u8))
}

/// The family a part kind belongs to (None: it does not roll).
pub fn family(id: &str) -> Option<Family> {
    kind(id).map(|k| k.family).or_else(|| kinds::find(id).map(|k| k.family))
}

/// The family whose makers make `id` at `stage`: the LSD's, but for its fifth stage, the yaw control.
pub fn family_of(id: &str, stage: u8) -> Option<Family> {
    if makers::electronic(id, stage).is_some() { Some(Family::Electronics) } else { family(id) }
}

/// An amount's range over the steps 0 to 31, weakest first.
pub type Range = (i32, i32);

#[derive(Debug)]
pub struct ModDef {
    /// The serial key.
    pub key: char,
    pub name: &'static str,
    /// The family it belongs to (some modifiers have other ranges in another).
    pub family: Family,
    pub gain: (Effect, Range, Range),
    /// A trade-off's loss, over the same steps (Works only).
    pub cost: Option<(Effect, Range)>,
    /// Rolls up or down: the steps 0 to 15 are the negative half, the strongest first.
    pub signed: bool,
}

/// No Tuned range: the modifier rolls on Works parts only.
const WORKS_ONLY: Range = (0, 0);

pub(super) const fn m(key: char, name: &'static str, family: Family, e: Effect, tuned: Range, works: Range) -> ModDef {
    ModDef {
        key,
        name,
        family,
        gain: (e, tuned, works),
        cost: None,
        signed: false,
    }
}

pub(super) const fn t(key: char, name: &'static str, family: Family, e: Effect, works: Range, cost: (Effect, Range)) -> ModDef {
    ModDef {
        cost: Some(cost),
        ..m(key, name, family, e, WORKS_ONLY, works)
    }
}

/// Every modifier. Percent in hundredths, weight in grams, heights in micrometers.
pub const MODS: [ModDef; 34] = [
    // engine
    m('P', "Peak power", Family::Engine, PeakPower, (200, 400), (400, 800)),
    m('Q', "Low-end torque", Family::Engine, LowTorque, (200, 400), (300, 700)),
    ModDef {
        signed: true,
        ..m('B', "Power band", Family::Engine, Band, (100, 250), (200, 600))
    },
    m('R', "Rev limit", Family::Engine, RevLimit, (100, 200), (200, 500)),
    m('T', "Throttle response", Family::Engine, RevResponse, (300, 600), (500, 1200)),
    m('W', "Lighter parts", Family::Engine, Weight, (-1000, -3000), (-2000, -6000)),
    t('A', "Top end for low end", Family::Engine, PeakPower, (300, 600), (LowTorque, (-200, -500))),
    t('C', "Rev limit for torque", Family::Engine, RevLimit, (300, 600), (AllTorque, (-200, -400))),
    // turbo
    m('G', "Peak boost", Family::Engine, Boost, (200, 400), (400, 900)),
    m('S', "Spool", Family::Engine, Spool, (-150, -300), (-300, -700)),
    m('N', "Boost response", Family::Engine, Lag, (-500, -1000), (-1000, -2000)),
    m('H', "Boost hold", Family::Engine, PeakPower, (200, 400), (300, 800)),
    t('D', "Peak boost for spool", Family::Engine, Boost, (600, 1000), (Spool, (300, 600))),
    t('E', "Response for top end", Family::Engine, Lag, (-1500, -2500), (PeakPower, (-200, -400))),
    // drivetrain
    m('F', "Shift time", Family::Drivetrain, ShiftTime, (-500, -1000), (-1000, -2000)),
    m('T', "Rev response", Family::Drivetrain, RevResponse, (300, 600), (600, 1200)),
    m('J', "Drivetrain loss", Family::Drivetrain, AllTorque, (100, 200), (200, 400)),
    m('V', "Setting range", Family::Drivetrain, SettingRange, (400, 600), (1000, 1500)),
    m('Z', "Lock response", Family::Drivetrain, LsdLock, (400, 600), (1000, 1500)),
    m('W', "Lighter parts", Family::Drivetrain, Weight, (-1000, -3000), (-2000, -8000)),
    // the loss comes by itself: a quicker shift passes a harder jolt to the wheels
    m('X', "Quick shift, harder jolt", Family::Drivetrain, ShiftTime, WORKS_ONLY, (-2000, -3000)),
    // chassis
    m('V', "Setting range", Family::Chassis, SettingRange, (500, 1000), (1000, 2000)),
    m('Y', "Roll stiffness", Family::Chassis, RollStiffness, (300, 600), (500, 1000)),
    m('0', "Center of gravity", Family::Chassis, CenterOfGravity, (-2000, -5000), (-5000, -12000)),
    m('W', "Lighter parts", Family::Chassis, Weight, (-1000, -3000), (-2000, -6000)),
    m('7', "Unsprung weight", Family::Chassis, UnsprungWeight, (-300, -600), (-600, -1200)),
    m('M', "Brake balance range", Family::Chassis, BrakeBalanceRange, (400, 600), (800, 1200)),
    m('K', "Extra weight off", Family::Chassis, Weight, (-5000, -15000), (-10000, -35000)),
    t('1', "Weight for stiffness", Family::Chassis, Weight, (-20000, -40000), (RollStiffness, (-300, -600))),
    // tires
    m('2', "Grip", Family::Tires, TireGrip, (50, 150), (100, 250)),
    m('3', "Wear", Family::Tires, TireWear, (-500, -1500), (-1000, -2500)),
    m('4', "Warm-up", Family::Tires, WarmUp, (-1000, -2500), (-2000, -5000)),
    m('5', "Dirt grip", Family::Tires, TireGrip, (100, 200), (200, 400)),
    t('6', "Grip for wear", Family::Tires, TireGrip, (250, 350), (TireWear, (2000, 3500))),
];

/// The tires' dirt class: one modifier of its own.
pub(super) const DIRT_STAGE: u8 = 7;

/// The modifiers a part of this kind and stage draws from at `grade`.
pub fn mods_of(id: &str, stage: u8, grade: Grade) -> Vec<&'static ModDef> {
    let electronic = makers::electronic(id, stage).map(|(_, mods)| (mods, Family::Electronics));
    let found = electronic.or_else(|| kind(id).map(|k| (k.mods, k.family))).or_else(|| kinds::find(id).map(|k| (k.mods, k.family)));
    let Some((mods, family)) = found.filter(|_| part_key(id, stage).is_some()) else {
        return Vec::new();
    };
    let keys = if id == "tires" && stage == DIRT_STAGE { "5" } else { mods };
    // only the full custom gearbox and LSD have settings to open wider
    let shut = matches!((id, stage), ("transmission", 1 | 2) | ("lsd", 1..=3));
    keys.chars()
        .filter(|c| !(shut && *c == 'V'))
        .filter_map(|c| mod_def(c, family))
        .filter(|d| match grade {
            Grade::Standard | Grade::Kit | Grade::Exclusive | Grade::OneOff => false,
            Grade::Budget | Grade::Club | Grade::Tuned => d.gain.1 != WORKS_ONLY,
            Grade::Works => true,
        })
        .collect()
}

pub fn mod_def(key: char, family: Family) -> Option<&'static ModDef> {
    MODS.iter().chain(&kinds::MODS).chain(&makers::MODS).find(|d| d.key == key && d.family == family)
}

impl ModDef {
    pub fn trade_off(&self) -> bool {
        self.cost.is_some() || self.key == 'X'
    }

    /// The amounts at `step` (0 to 31) for `brand`.
    pub fn effects(&self, brand: &Brand, step: u8) -> Vec<(Effect, i32)> {
        let step = i32::from(step.min(31));
        let works = !matches!(brand.grade, Grade::Budget | Grade::Club | Grade::Tuned);
        let range = if works { self.gain.2 } else { self.gain.1 };
        let range = lean(range, self.key, brand.lean);
        let gain = if self.signed {
            // 0: the strongest down, 15: the weakest down, 16: the weakest up, 31: the strongest up
            if step < 16 { -at(range, 15 - step, 15) } else { at(range, step - 16, 15) }
        } else {
            at(range, step, 31)
        };
        let mut out = vec![(self.gain.0, gain)];
        if let Some((e, r)) = self.cost {
            out.push((e, at(r, step, 31)));
        }
        out
    }
}

/// `r` at step `s` of `n`, rounded to nearest.
pub(super) fn at((lo, hi): Range, s: i32, n: i32) -> i32 {
    let d = (hi - lo) * s;
    lo + (d + d.signum() * n / 2) / n
}

/// A brand's lean: the favored modifier's range starts a quarter of its width higher, the other one's ends a quarter
/// lower. Neither leaves the grade's range.
fn lean((lo, hi): Range, key: char, lean: Option<(char, char)>) -> Range {
    let q = (hi - lo) / 4;
    match lean {
        Some((up, _)) if up == key => (lo + q, hi),
        Some((_, down)) if down == key => (lo, hi - q),
        _ => (lo, hi),
    }
}

#[cfg(test)]
mod tests;
