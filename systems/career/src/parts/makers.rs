//! The makers of every part outside the engine: the drivetrain, the chassis, the tires and the
//! electronics in the four tiers the engine's vendors ([`super::vendor`]) have, each maker with a house style. Their parts
//! are of the second generation and follow the vendors' rules for bonuses, prices and serials.
//!
//! Brakkel, Calder Voss, Vallora, Oberlund and the four tire makers were here before. Their parts of the first generation
//! stay what they are, and so do the four's parts of the kinds GT2 never sold ([`super::kinds`]): those have no house
//! style and do not count for the bonus of a match.

use super::Effect::{self, *};
use super::stock::{Stocked, of_vendor};
use super::table::{self, Brand, DIRT_STAGE, Family, ModDef, VENDORS, b, m};
use super::vendor::{HOUSE, House};
use super::{Grade, Make, Modifier, kinds};

const fn n(key: &'static str, name: &'static str, origin: &'static str, grade: Grade, family: Family) -> Brand {
    Brand { since: VENDORS, ..b(key, name, origin, grade, family) }
}

/// The makers that came with the four tiers (the others are among [`table::BRANDS`]).
pub const BRANDS: [Brand; 28] = [
    n("HP", "Harlan Pike", "USA", Grade::Budget, Family::Drivetrain),
    n("CR", "Cordavel", "Argentina", Grade::Budget, Family::Drivetrain),
    n("TA", "Tillman Axle", "USA", Grade::Budget, Family::Drivetrain),
    n("MN", "Mourenne", "France", Grade::Club, Family::Drivetrain),
    n("TS", "Tsurigane", "Japan", Grade::Club, Family::Drivetrain),
    n("GE", "Getreu", "Germany", Grade::Club, Family::Drivetrain),
    n("NZ", "Norteza", "Mexico", Grade::Tuned, Family::Drivetrain),
    n("VE", "Vireau", "France", Grade::Tuned, Family::Drivetrain),
    n("EH", "Eisenholt", "Germany", Grade::Works, Family::Drivetrain),
    n("KY", "Kiyotaki", "Japan", Grade::Works, Family::Drivetrain),
    n("BW", "Brackwell", "USA", Grade::Budget, Family::Chassis),
    n("AT", "Altiplana", "Peru", Grade::Budget, Family::Chassis),
    n("RC", "Riocura", "Chile", Grade::Budget, Family::Chassis),
    n("VC", "Vaucerne", "France", Grade::Club, Family::Chassis),
    n("HY", "Hayatori", "Japan", Grade::Club, Family::Chassis),
    n("MF", "Maddock Frame", "USA", Grade::Club, Family::Chassis),
    n("SV", "Steinvogt", "Germany", Grade::Tuned, Family::Chassis),
    n("SB", "Sabliere", "France", Grade::Tuned, Family::Chassis),
    n("CN", "Condorra", "Chile", Grade::Works, Family::Chassis),
    n("AS", "Asagawa", "Japan", Grade::Works, Family::Chassis),
    n("PK", "Prairie King", "USA", Grade::Budget, Family::Tires),
    n("CT", "Cactina", "Mexico", Grade::Budget, Family::Tires),
    n("RN", "Rillenhaus", "Germany", Grade::Club, Family::Tires),
    n("SM", "Semelle", "France", Grade::Club, Family::Tires),
    n("HM", "Ohmstead", "USA", Grade::Budget, Family::Electronics),
    n("FD", "Fildoux", "France", Grade::Club, Family::Electronics),
    n("RG", "Regelhorst", "Germany", Grade::Tuned, Family::Electronics),
    n("KJ", "Kanjiru", "Japan", Grade::Works, Family::Electronics),
];

type Amounts = &'static [(Effect, i32)];

/// A house style: the plus, and in its place on the kinds `on` another one; the minus of Budget and Club.
const fn h(key: &'static str, word: &'static str, plus: Amounts, (on, special): (&'static [&'static str], Amounts), minus: Amounts) -> House {
    House { key, word, plus, on, special, minus }
}

const ALL: (&[&str], Amounts) = (&[], &[]);
const LSD: &[&str] = &["lsd"];
const GEARS: &[&str] = &["transmission", "final_drive"];
const BRAKES: &[&str] = &["brakes"];

/// The styles, for a gearbox, an LSD, a suspension, a tire or an electronic part (the other kinds have a third). Percent in
/// hundredths, weight in grams, heights in micrometers. Budget parts lose [`less`] beside their minus.
pub const HOUSES: [House; 40] = [
    // drivetrain
    h("HP", "tough, heavy", &[(AllTorque, 40)], ALL, &[(Weight, 4000)]),
    h("CR", "light, slow shifts", &[(Weight, -4000)], ALL, &[(ShiftTime, 400)]),
    h("TA", "locks hard", &[(Weight, -2000)], (LSD, &[(LsdLock, 1000)]), &[(RevResponse, -300)]),
    h("MN", "smooth, loses little", &[(AllTorque, 70)], ALL, &[(ShiftTime, 300)]),
    h("TS", "close gears", &[(ShiftTime, -600)], (GEARS, &[(FinalDrive, 250)]), &[(Weight, 1500)]),
    h("GE", "long gears", &[(RevResponse, 400)], (GEARS, &[(FinalDrive, -250)]), &[(Weight, 1500)]),
    h("BK", "all-rounder", &[(RevResponse, 300), (ShiftTime, -300)], ALL, &[]),
    h("NZ", "quick revs", &[(RevResponse, 600)], ALL, &[]),
    h("VE", "soft lock", &[(Weight, -3000)], (LSD, &[(LsdLock, -800)]), &[]),
    h("CD", "all-rounder", &[(AllTorque, 100), (RevResponse, 400)], ALL, &[]),
    h("EH", "top speed", &[(AllTorque, 150)], (GEARS, &[(FinalDrive, -300), (AllTorque, 100)]), &[]),
    h("KY", "a lock you can tune", &[(ShiftTime, -800)], (LSD, &[(LsdLock, 800), (SettingRange, 1000)]), &[]),
    // chassis
    h("BW", "stiff, heavy", &[(RollStiffness, 500)], ALL, &[(Weight, 5000)]),
    h("AT", "soft over bumps, tall", &[(UnsprungWeight, -500)], ALL, &[(CenterOfGravity, 2000)]),
    h("RC", "cheap weight", &[(Weight, -4000)], ALL, &[(CenterOfGravity, 2500)]),
    h("VC", "calm", &[(FrontRoll, 500)], ALL, &[(Weight, 2000)]),
    h("HY", "low", &[(CenterOfGravity, -3000)], ALL, &[(Weight, 2000)]),
    h("MF", "light brakes", &[(UnsprungWeight, -300)], (BRAKES, &[(UnsprungWeight, -700)]), &[(Weight, 2000)]),
    h("VA", "all-rounder", &[(RollStiffness, 300), (CenterOfGravity, -1500)], ALL, &[]),
    h("SV", "light brakes", &[(UnsprungWeight, -500)], (BRAKES, &[(UnsprungWeight, -1000)]), &[]),
    h("SB", "light parts", &[(Weight, -6000)], ALL, &[]),
    h("BD", "all-rounder", &[(RollStiffness, 400), (CenterOfGravity, -3000)], ALL, &[]),
    h("CN", "hills", &[(Weight, -6000), (UnsprungWeight, -300)], ALL, &[]),
    h("AS", "turn-in", &[(RearRoll, 900), (CenterOfGravity, -1500)], ALL, &[]),
    // tires
    h("PK", "lasts very long, less grip", &[(TireWear, -2000)], ALL, &[(TireGrip, -50)]),
    h("CT", "wears slowly, warms slowly", &[(TireWear, -1000)], ALL, &[(WarmUp, 1500)]),
    h("RN", "all-rounder", &[(TireGrip, 30), (TireWear, -300)], ALL, &[(WarmUp, 500)]),
    h("SM", "soft", &[(TireGrip, 60)], ALL, &[(TireWear, 2000)]),
    h("GR", "grip", &[(TireGrip, 50)], ALL, &[]),
    h("GX", "grip", &[(TireGrip, 80)], ALL, &[]),
    h("RB", "wears slowly", &[(TireWear, -1000)], ALL, &[]),
    h("RX", "wears slowly", &[(TireWear, -1500)], ALL, &[]),
    h("KP", "warm at once", &[(WarmUp, -2000)], ALL, &[]),
    h("KX", "warm at once", &[(WarmUp, -3000)], ALL, &[]),
    h("MR", "dirt", &[(TireGrip, 80)], ALL, &[]),
    h("MX", "dirt", &[(TireGrip, 120)], ALL, &[]),
    // electronics: each kind takes what it can do
    h(
        "HM",
        "late and rough",
        &[(AscHard, 2000), (TcsHard, 2000), (BrakeBias, 500), (YawForce, 1000)],
        ALL,
        &[(AscEarly, -1500), (TcsEarly, -1500), (Weight, 1000)],
    ),
    h(
        "FD",
        "early and mild",
        &[(AscEarly, 1200), (TcsEarly, 1200), (BrakeBias, -500), (Weight, -1000)],
        ALL,
        &[(AscHard, -1500), (TcsHard, -1500), (YawForce, -500)],
    ),
    h("RG", "strict, early", &[(AscEarly, 2000), (TcsEarly, 2000), (BrakeBias, 800), (YawForce, 1000)], ALL, &[]),
    h(
        "KJ",
        "fine steps",
        &[(AscEarly, 1200), (AscHard, 1200), (TcsEarly, 1200), (TcsHard, 1200), (BrakeBalanceRange, 2000), (YawForce, 1500)],
        ALL,
        &[],
    ),
];

/// What an electronic part of `kind` can do beside its weight.
fn does(kind: &str) -> &'static [Effect] {
    match kind {
        "asc" => &[AscEarly, AscHard],
        "tcs" => &[TcsEarly, TcsHard],
        "brake_controller" => &[BrakeBias, BrakeBalanceRange],
        _ => &[YawForce],
    }
}

/// The electronic parts: GT2's kind and stage, the serial's key and the bonuses it draws from. The fifth LSD is the yaw
/// control. They are not among [`table::rolling`], as the kinds GT2 never sold are not.
const ELECTRONICS: [(&str, u8, &str, &str); 4] =
    [("asc", 1, "AC0", "ESW"), ("tcs", 1, "TC0", "NCW"), ("brake_controller", 1, "BC0", "MFR"), ("lsd", 5, "YC0", "YW")];

/// The bonuses only these parts have.
pub(super) const MODS: [ModDef; 9] = [
    m('E', "Steps in earlier", Family::Electronics, AscEarly, (800, 1600), (1500, 3000)),
    m('S', "Brakes harder", Family::Electronics, AscHard, (800, 1600), (1500, 3000)),
    m('N', "Steps in earlier", Family::Electronics, TcsEarly, (800, 1600), (1500, 3000)),
    m('C', "Cuts harder", Family::Electronics, TcsHard, (800, 1600), (1500, 3000)),
    m('M', "Brake balance range", Family::Electronics, BrakeBalanceRange, (400, 1000), (1000, 2000)),
    m('F', "More front brake", Family::Electronics, BrakeBias, (300, 600), (500, 1000)),
    m('R', "More rear brake", Family::Electronics, BrakeBias, (-300, -600), (-500, -1000)),
    m('Y', "Turns in harder", Family::Electronics, YawForce, (400, 800), (800, 1500)),
    m('W', "Lighter parts", Family::Electronics, Weight, (-1000, -1500), (-1000, -2500)),
];

/// The serial's key of an electronic part, and its bonuses' keys.
pub(super) fn electronic(kind: &str, stage: u8) -> Option<(&'static str, &'static str)> {
    ELECTRONICS.iter().find(|e| (e.0, e.1) == (kind, stage)).map(|e| (e.2, e.3))
}

/// The electronic part of a serial's key.
pub(super) fn electronic_of_key(key: &str) -> Option<(&'static str, u8)> {
    ELECTRONICS.iter().find(|e| e.2 == key).map(|e| (e.0, e.1))
}

/// Every kind and stage of GT2's outside the engine that has makers.
pub fn parts() -> impl Iterator<Item = (&'static str, u8)> {
    let old = table::rolling().filter(|(k, _)| table::family(k) != Some(Family::Engine));
    old.chain(ELECTRONICS.iter().map(|e| (e.0, e.1)))
}

/// GT2's part `kind` at `stage` has a Budget or a Club maker, so it is always for sale in their form: the engine's, and
/// those of [`parts`].
pub fn always_made(kind: &str, stage: u8) -> bool {
    !kinds::is(kind) && table::part_key(kind, stage).is_some()
}

const TIERS: [Grade; 4] = [Grade::Budget, Grade::Club, Grade::Tuned, Grade::Works];

/// Everyone who makes `kind` at `stage` outside the engine, cheapest tier first; of the kinds GT2 never sold only the new
/// makers (the others: [`kinds::makers`]).
pub fn makers(kind: &str, stage: u8) -> Vec<&'static Brand> {
    let family = table::family_of(kind, stage).filter(|f| *f != Family::Engine);
    let all = || table::BRANDS.iter().filter(|_| !kinds::is(kind)).chain(&BRANDS);
    // (nobody makes a name with a lump of lead but the heavy one)
    let does = |b: &&Brand| Some(b.family) == family && (kind != "ballast" || b.key == "BW");
    TIERS.into_iter().flat_map(|g| all().filter(move |b| b.grade == g)).filter(does).collect()
}

/// `b` came with the four tiers.
pub fn is_new(b: &Brand) -> bool {
    BRANDS.iter().any(|x| x.key == b.key)
}

/// The part `make` of `kind` is one of these makers' of today, with their house style: what a save from before them cannot
/// hold, and what counts for the bonus of a match.
pub fn is_part(kind: &str, make: &Make) -> bool {
    make.generation == VENDORS
        && table::brand(&make.brand).is_some_and(|b| is_new(b) || (!kinds::is(kind) && table::BRANDS.contains(b) && b.family != Family::Engine))
}

/// How often a new maker has a kind in stock, in percent: Tuned, Works (Budget and Club: always).
const CHANCE: [(Grade, u64); 2] = [(Grade::Tuned, 50), (Grade::Works, 30)];

/// The new makers with `kind` at `stage` in stock in `period`.
pub fn makers_in(period: u32, kind: &str, stage: u8, draw: &dyn Fn(&str) -> u64) -> Vec<&'static Brand> {
    let here = |b: &&Brand| {
        is_new(b)
            && CHANCE.iter().find(|c| c.0 == b.grade).is_none_or(|c| {
                draw(&format!("stock {period} {kind} maker {}", b.key)) % 100 < c.1
            })
    };
    makers(kind, stage).into_iter().filter(here).collect()
}

/// Maker `b`'s `copy`th part of `kind` and `stage` in `period`: a Budget or Club one is the same all career.
pub fn of_maker(period: u32, kind: &'static str, stage: u8, b: &'static Brand, copy: u32, draw: &dyn Fn(&str) -> u64) -> Option<Stocked> {
    of_vendor(period, kind, stage, b, copy, draw)
}

/// A part of the stock there always was ([`super::stock::stock`]) as its maker makes it today: the same day, the same
/// bonuses, and the house style with them. A kit's piece and an engine's part stay as they are.
pub fn today(mut s: Stocked) -> Stocked {
    let b = table::brand(&s.make.brand).filter(|b| b.family != Family::Engine && s.make.kit.is_none() && s.make.generation < VENDORS);
    if let Some(style) = b.and_then(|b| style(b, s.kind, s.stage)) {
        s.make.generation = VENDORS;
        s.make.mods.push(style);
        in_class(s.kind, s.stage, &mut s.make.mods);
    }
    s
}

/// The most grip a tire's bonuses and house style add together, in hundredths of a percent: a hard, a medium and a soft
/// stay under GT2's next compound (3.1, 3.0 and 2.9% away).
const IN_CLASS: [(u8, i32); 3] = [(2, 300), (3, 290), (4, 280)];

/// Keeps a tire of the second generation in its compound class: the house style, the last of `mods`, gives what is too much.
pub(super) fn in_class(kind: &str, stage: u8, mods: &mut [Modifier]) {
    let Some((_, most)) = IN_CLASS.iter().find(|c| kind == "tires" && c.0 == stage) else { return };
    let over = mods.iter().flat_map(|m| &m.effects).filter(|e| e.0 == TireGrip).map(|e| e.1).sum::<i32>() - most;
    if let Some(style) = mods.last_mut().filter(|m| m.key == HOUSE && over > 0) {
        let effects = std::mem::take(&mut style.effects);
        style.effects = summed(effects.into_iter().chain([(TireGrip, -over)]));
    }
}

/// What a Budget part gives less than GT2's.
fn less(kind: &str, stage: u8) -> &'static [(Effect, i32)] {
    match (kind, stage) {
        ("clutch" | "flywheel" | "driveshaft", _) => &[(RevResponse, -300)],
        ("transmission", _) => &[(ShiftTime, 400)],
        ("lsd", 1..=4) => &[(LsdLock, -400)],
        ("suspension", _) => &[(RollStiffness, -300)],
        ("brakes", _) => &[(UnsprungWeight, 300)],
        ("weight_reduction", 1) => &[(Weight, 2000)],
        ("weight_reduction", _) => &[(Weight, 4000)],
        ("tires", _) => &[(TireGrip, -60)],
        ("asc", _) => &[(AscHard, -500)],
        ("tcs", _) => &[(TcsHard, -500)],
        ("lsd", _) => &[(YawForce, -500)],
        ("brake_controller", _) => &[(BrakeBalanceRange, -500)],
        _ => &[],
    }
}

/// The plus of `h` on a part: its other one on the kinds that have one, and only what the part can do.
fn plus(h: &House, kind: &str, stage: u8) -> Vec<(Effect, i32)> {
    // (a gearbox with its ratios to set says what they are, and what nobody can set is not opened wider)
    let other = h.on.contains(&kind) && (kind, stage) != ("transmission", 3);
    let v = if other { h.special } else { h.plus };
    v.iter().copied().filter(|e| e.0 != SettingRange || stage == 4).collect()
}

/// The house style of `b` on GT2's part `kind` at `stage`, as a modifier.
pub(super) fn style(b: &Brand, kind: &str, stage: u8) -> Option<Modifier> {
    let h = house(b.key)?;
    if table::family_of(kind, stage) != Some(b.family) {
        return None;
    }
    let mut v: Vec<(Effect, i32)> = match b.family {
        Family::Electronics => {
            let can = |e: &(Effect, i32)| e.0 == Weight || does(kind).contains(&e.0);
            h.plus.iter().chain(h.minus).copied().filter(can).collect()
        }
        // (nothing but grip acts on dirt: every maker's are a little of its own there, Murram's the most)
        Family::Tires if stage == DIRT_STAGE => {
            vec![(TireGrip, if matches!(b.key, "MR" | "MX") { h.plus[0].1 } else { 20 })]
        }
        // (on the road Murram's are behind Garra's, or they would be the tires to buy for everything)
        Family::Tires if matches!(b.key, "MR" | "MX") => vec![(TireGrip, h.plus[0].1 * 2 / 5)],
        Family::Tires => plus(h, kind, stage).into_iter().chain(h.minus.iter().copied()).collect(),
        _ => {
            let whole = matches!(kind, "transmission" | "lsd" | "suspension") || h.on.contains(&kind);
            let part = if whole { 1 } else { 3 };
            plus(h, kind, stage).into_iter().chain(h.minus.iter().copied()).map(|(e, v)| (e, v / part)).collect()
        }
    };
    if b.grade == Grade::Budget {
        v.extend(less(kind, stage));
    }
    Some(Modifier { key: HOUSE, step: 0, effects: summed(v) })
}

/// The house style of a new maker on a kind GT2 never sold, which does `base` by itself.
pub(super) fn style_of_kind(b: &Brand, kind: &str, base: Vec<(Effect, i32)>) -> Option<Modifier> {
    let h = house(b.key).filter(|_| is_new(b))?;
    let part = if h.on.contains(&kind) { 1 } else { 3 };
    let more = plus(h, kind, 1).into_iter().map(|(e, v)| (e, v / part)).chain(h.minus.iter().map(|&(e, v)| (e, v / 3)));
    Some(Modifier { key: HOUSE, step: 0, effects: summed(base.into_iter().chain(more)) })
}

/// The amounts with one of each effect, and none that are nothing.
fn summed(v: impl IntoIterator<Item = (Effect, i32)>) -> Vec<(Effect, i32)> {
    let mut out: Vec<(Effect, i32)> = Vec::new();
    for (e, v) in v {
        match out.iter_mut().find(|x| x.0 == e) {
            Some(x) => x.1 += v,
            None => out.push((e, v)),
        }
    }
    out.retain(|e| e.1 != 0);
    out
}

/// The house style of the maker `key`, one of these.
pub fn house(key: &str) -> Option<&'static House> {
    HOUSES.iter().find(|h| h.key == key)
}

/// What the second, and again the third part of the maker `h` on a car adds, for the kinds `on` of its parts there: half of
/// its plus; an electronics maker's only for what those parts do.
pub(super) fn step_bonus<'a>(h: &'a House, on: &'a [&'a str]) -> impl Iterator<Item = (Effect, i32)> + 'a {
    let electronics = table::brand(h.key).is_some_and(|b| b.family == Family::Electronics);
    let can = move |e: Effect| !electronics || on.iter().any(|k| does(k).contains(&e));
    h.plus.iter().filter(move |e| can(e.0) && e.0 != BrakeBalanceRange).map(|&(e, v)| (e, v / 2))
}

#[cfg(test)]
mod tests;
