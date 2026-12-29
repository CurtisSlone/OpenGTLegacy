//! One-off parts: parts the game makes up itself from the career's seed, one copy each, for one
//! period of GT Auto's stock. A Tuned or Works maker's part with a mix no normal roll of that maker has ([`Mix`]), and a
//! name of its own ([`names`]).
//!
//! The third generation of the part tables: the amounts of the bonuses a normal part cannot have are here, the others
//! are the maker's own. Nothing is stored of what was not bought: the period's draws say which part it was.
//!
//! The serial has six groups, `RH-TB3-R9NG40-0A7-3-C`: maker, part, bonuses, the name's number, generation, check. A bonus has
//! three characters as the second generation's; the third one is `0` for one the maker's normal parts have too, `N` for
//! one of another part kind, `S` for a stronger one with its drawback, and `B`, `M`, `H` for one that works at low, middle or
//! high revs.

pub mod names;

use super::roll::{clash, pick, step};
use super::serial::{digit, value};
use super::stock::{Stocked, vendors_in};
use super::table::{self, Brand, Family, ModDef, Range, at};
use super::vendor::{self, HOUSE};
use super::{Effect, Grade, Make, Modifier};

/// How many periods of the stock in a hundred have a one-off.
pub const CHANCE: u64 = 67;

/// The generation in a one-off's serial.
pub const GENERATION: u8 = 3;

/// What makes a one-off one of a kind, kept with the part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OneOff {
    /// Its name's number ([`names::name`]): no two of a career have the same.
    pub number: u16,
    /// The name it was made with, so a later change of the word lists does not change a part somebody owns.
    pub name: String,
}

/// What a one-off has that the maker's normal parts cannot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mix {
    /// A bonus of another part kind of the same family.
    Borrowed,
    /// Two bonuses that work at some revs only (a normal Tuned part has one at most, a Works one may have two already).
    TwoWhens,
    /// A bonus stronger than any normal one, with a drawback.
    Strong,
}

/// A one-off's strong bonus: the range of its gain and its drawback, on Tuned and on Works. (0, 0): not on that grade.
struct Strong {
    key: char,
    family: Family,
    gain: [Range; 2],
    cost: Effect,
    loss: [Range; 2],
}

const fn s(key: char, family: Family, gain: [Range; 2], cost: Effect, loss: [Range; 2]) -> Strong {
    Strong { key, family, gain, cost, loss }
}

const NOT: Range = (0, 0);
const KG: [Range; 2] = [(2000, 4000), (4000, 8000)];
const LOW: [Range; 2] = [(-200, -300), (-300, -500)];
const TOP: [Range; 2] = [(-100, -200), (-200, -300)];
const DRAG: [Range; 2] = [(-50, -100), (-100, -150)];
const TALL: [Range; 2] = [(2000, 4000), (4000, 6000)];
const ROLL: [Range; 2] = [(-200, -300), (-300, -500)];

/// The strong bonuses. Each starts a tenth over the best a normal part of the grade can have, its trade-offs among them.
/// Left out: peak power, low-end torque and boost hold (the maker's bonuses at some revs and its trade-offs are that already),
/// the power band (it moves up or down, neither is clearly better), and a Works tire's grip (it would pass the next class).
const STRONG: [Strong; 22] = [
    s('R', Family::Engine, [(220, 300), (660, 800)], Effect::LowTorque, LOW),
    s('T', Family::Engine, [(660, 800), (1320, 1600)], Effect::LowTorque, LOW),
    s('W', Family::Engine, [(-3300, -4500), (-6600, -8500)], Effect::RevLimit, [(-150, -250), (-250, -400)]),
    s('G', Family::Engine, [(450, 600), (1100, 1300)], Effect::Lag, [(500, 800), (1000, 1500)]),
    s('S', Family::Engine, [(-330, -450), (-770, -1000)], Effect::PeakPower, TOP),
    s('N', Family::Engine, [(-1100, -1500), (-2750, -3200)], Effect::PeakPower, TOP),
    s('F', Family::Drivetrain, [(-1100, -1500), (-3300, -3800)], Effect::Weight, KG),
    s('T', Family::Drivetrain, [(660, 850), (1320, 1700)], Effect::AllTorque, DRAG),
    s('J', Family::Drivetrain, [(220, 300), (440, 520)], Effect::RevResponse, [(-300, -500), (-500, -800)]),
    s('V', Family::Drivetrain, [(700, 900), (1650, 2000)], Effect::Weight, KG),
    s('Z', Family::Drivetrain, [(700, 900), (1650, 2000)], Effect::Weight, KG),
    s('W', Family::Drivetrain, [(-3300, -4500), (-8800, -11_000)], Effect::AllTorque, DRAG),
    s('V', Family::Chassis, [(1100, 1400), (2200, 2600)], Effect::Weight, KG),
    s('Y', Family::Chassis, [(660, 850), (1100, 1400)], Effect::CenterOfGravity, TALL),
    s('0', Family::Chassis, [(-5500, -7500), (-13_200, -16_000)], Effect::RollStiffness, ROLL),
    s('W', Family::Chassis, [(-3300, -4500), (-6600, -8500)], Effect::RollStiffness, ROLL),
    s('7', Family::Chassis, [(-660, -850), (-1320, -1700)], Effect::Weight, KG),
    s('M', Family::Chassis, [(660, 850), (1320, 1600)], Effect::Weight, KG),
    s('K', Family::Chassis, [(-16_500, -21_000), (-44_000, -50_000)], Effect::CenterOfGravity, TALL),
    s('2', Family::Tires, [(170, 220), NOT], Effect::TireWear, [(1000, 1500), NOT]),
    s('3', Family::Tires, [(-1650, -2100), (-2750, -3300)], Effect::TireGrip, [(-30, -50), (-40, -70)]),
    s('4', Family::Tires, [(-2750, -3500), (-5500, -6500)], Effect::TireWear, [(1000, 1500), (1500, 2500)]),
];

/// The bonuses another part kind of the family can borrow: those that do something on every car the part goes on. Left out: the
/// turbo's on parts of a car that may have none, the settings' ranges and the LSD's lock (they open what that part alone
/// has), the power band, the trade-offs, and what every kind of the family has anyway.
const BORROWED: [(Family, &str); 3] = [(Family::Engine, "QRTW"), (Family::Drivetrain, "FT"), (Family::Chassis, "Y07K")];

/// The two bonuses at some revs, before the stage's share: peak power at middle or high revs, over the best a normal part
/// has, and low torque at low revs.
const WHENS: [(char, Range); 2] = [('P', (680, 800)), ('Q', (350, 550))];

/// What a page says `e` is: a bonus at low revs does what one on low torque does, one at high revs what one on peak power
/// does.
pub fn line(e: Effect) -> Effect {
    match e {
        Effect::LowRevs => Effect::LowTorque,
        Effect::HighRevs => Effect::PeakPower,
        Effect::Limiter => Effect::RevLimit,
        _ => e,
    }
}

/// How good `v` of `e` is: more is better for some, less for others.
pub fn gain(e: Effect, v: i32) -> i32 {
    use Effect::*;
    match e {
        Spool | Lag | ShiftTime | CenterOfGravity | UnsprungWeight | Weight | TireWear | WarmUp | SpoolShare => -v,
        _ => v,
    }
}

/// The part a one-off can be: kind, stage.
type At<'a> = (&'a str, u8);

/// The bonuses maker `b`'s normal parts have, without the trade-offs and the power band (it moves up or down, so it is no gain
/// by itself).
fn own(b: &Brand, (kind, stage): At<'_>) -> Vec<&'static ModDef> {
    table::mods_of(kind, stage, b.grade).into_iter().filter(|d| !d.trade_off() && !d.signed).collect()
}

/// The best a normal part of `b` has of `e`'s line from one bonus (0: it cannot have it).
fn best(b: &Brand, at: At<'_>, e: Effect) -> i32 {
    let normal = |d: &ModDef| {
        let often = if matches!(d.key, 'P' | 'Q' | 'H') && b.family == Family::Engine { 3 } else { 2 };
        let of = |v: Vec<(Effect, i32)>| v.into_iter().filter(|(x, _)| line(*x) == line(e)).map(|(x, v)| gain(x, v) * often / 2).max();
        of(plain(d, b, at, 31).effects)
    };
    table::mods_of(at.0, at.1, b.grade).into_iter().filter_map(normal).max().unwrap_or(0).max(0)
}

/// The maker's own bonus `d`.
fn plain(d: &ModDef, b: &Brand, at: At<'_>, step: u8) -> Modifier {
    match b.family {
        Family::Engine => vendor::bonus(d, b, at, step, vendor::When::Always),
        _ => Modifier { key: d.key, step, effects: d.effects(b, step) },
    }
}

/// How much of a torque amount a part of this kind and stage has, in percent: the gain as the vendors' bonuses, a drawback at
/// least half, so that it is one on the small parts too.
fn share(family: Family, (kind, stage): At<'_>, key: char) -> i32 {
    if family == Family::Engine && vendor::GIVES_POWER.contains(&key) { vendor::part_of_bonus(kind, stage) } else { 100 }
}

/// A bonus that gives power makes a one-off only where the part gives this much of it: on a first muffler or intercooler it
/// would be half a percent.
const LEAST: i32 = 33;

fn strong(x: &Strong, b: &Brand, part: At<'_>, step: u8) -> Option<Modifier> {
    let d = own(b, part).into_iter().find(|d| d.key == x.key && d.family == x.family)?;
    let g = usize::from(b.grade == Grade::Works);
    if x.gain[g] == NOT {
        return None;
    }
    let n = i32::from(step.min(31));
    let gain = at(x.gain[g], n, 31) * share(x.family, part, x.key) / 100;
    let loss = at(x.loss[g], n, 31);
    let loss = match x.cost {
        Effect::LowTorque | Effect::PeakPower => loss * share(x.family, part, 'P').max(50) / 100,
        _ => loss,
    };
    Some(Modifier { key: x.key, step, effects: vec![(d.gain.0, gain), (x.cost, loss)] })
}

/// The strong bonuses of `b`'s part: a drawback never lies on what the maker is known for.
fn strongs(b: &Brand, part: At<'_>) -> Vec<&'static Strong> {
    // (the engine's: the other makers' one-offs are made as before they had a style)
    let house = vendor::house(b.key).filter(|_| b.family == Family::Engine).map_or(&[][..], |h| h.plus);
    let known = |e: Effect| house.iter().any(|h| line(h.0) == line(e)) || (e == Effect::PeakPower && b.key == "PM");
    let on = |x: &Strong| share(x.family, part, x.key) >= LEAST && strong(x, b, part, 0).is_some();
    STRONG.iter().filter(|x| x.family == b.family && !known(x.cost) && on(x)).collect()
}

/// The least step of a borrowed bonus.
const BORROWED_FROM: u8 = 16;

/// The bonuses `b`'s part can borrow: what it has of them is clearly more than a normal one can have.
fn borrowed(b: &Brand, part: At<'_>) -> Vec<&'static ModDef> {
    let keys = BORROWED.iter().find(|(f, _)| *f == b.family).map_or("", |(_, k)| k);
    let has = table::mods_of(part.0, part.1, b.grade);
    let more = |d: &&ModDef| {
        let (e, v) = plain(d, b, part, BORROWED_FROM).effects[0];
        gain(e, v) * 10 >= best(b, part, e) * 11
    };
    keys.chars()
        .filter_map(|k| table::mod_def(k, b.family))
        .filter(|d| !has.iter().any(|h| h.key == d.key))
        .filter(|d| share(d.family, part, d.key) >= LEAST)
        .filter(more)
        .collect()
}

/// A Tuned vendor's part whose normal ones have both of [`WHENS`], one at a time.
fn two_whens(b: &Brand, part: At<'_>) -> bool {
    let big = share(b.family, part, 'P') >= LEAST;
    b.family == Family::Engine && b.grade == Grade::Tuned && big && WHENS.iter().all(|w| own(b, part).iter().any(|d| d.key == w.0))
}

fn when(k: usize, part: At<'_>, step: u8, at_revs: Effect) -> Modifier {
    let (key, range) = WHENS[k];
    let v = at(range, i32::from(step.min(31)), 31) * vendor::part_of_bonus(part.0, part.1) / 100;
    Modifier { key, step, effects: vec![(at_revs, v)] }
}

/// The parts a one-off can be. Not the dirt tires: grip is all they have, with nothing that acts on dirt to lose for it. Not the
/// second displacement: no car is sold it.
fn can_be((kind, stage): At<'_>) -> bool {
    !matches!((kind, stage), ("tires", table::DIRT_STAGE) | ("displacement", 2))
}

/// The makers of a one-off of `kind` in `period`: the engine vendors that are in stock with it, so the lower stages one of
/// them asks for can be had too, and the other families' Tuned and Works ones.
fn makers(period: u32, kind: &str, draw: &dyn Fn(&str) -> u64) -> Vec<&'static Brand> {
    if table::family(kind) == Some(Family::Engine) {
        let all = vendors_in(period, kind, draw);
        return all.into_iter().filter(|b| matches!(b.grade, Grade::Tuned | Grade::Works)).collect();
    }
    [Grade::Tuned, Grade::Works].into_iter().flat_map(|g| table::brands_of(kind, g, false)).collect()
}

fn some<T: Copy>(from: &[T], draw: u64) -> Option<T> {
    from.get((draw % from.len().max(1) as u64) as usize).copied()
}

/// The one-off of `period` (None: none this time). `draw`: the career's draw for some words; no other part of the stock asks for
/// the same ones.
pub fn of_period(period: u32, draw: &dyn Fn(&str) -> u64) -> Option<Stocked> {
    let at = |w: &str| draw(&format!("one-off {period} {w}"));
    if at("in") % 100 >= CHANCE {
        return None;
    }
    let number = names::number(period, draw)?;
    let mut kinds: Vec<(&'static str, Vec<u8>)> = Vec::new();
    for (k, s) in table::rolling().filter(|p| can_be(*p)) {
        match kinds.iter_mut().find(|(x, _)| *x == k) {
            Some((_, v)) => v.push(s),
            None => kinds.push((k, vec![s])),
        }
    }
    let (kind, stages) = kinds.get((at("kind") % kinds.len().max(1) as u64) as usize)?;
    let stage = some(stages, at("stage"))?;
    let b = some(&makers(period, kind, draw), at("maker"))?;
    Some(Stocked { kind, stage, make: roll(b, (kind, stage), number, &at)? })
}

/// Rolls a one-off of maker `b`.
fn roll(b: &Brand, part: At<'_>, number: u16, draw: &dyn Fn(&str) -> u64) -> Option<Make> {
    let (lent, strongs) = (borrowed(b, part), strongs(b, part));
    let mixes = [(Mix::Borrowed, !lent.is_empty()), (Mix::TwoWhens, two_whens(b, part)), (Mix::Strong, !strongs.is_empty())];
    let mixes: Vec<Mix> = mixes.into_iter().filter(|m| m.1).map(|m| m.0).collect();
    let works = b.grade == Grade::Works;
    let n = |w: &str| step(draw(&format!("step {w}")));
    let (mut mods, more) = match some(&mixes, draw("mix"))? {
        Mix::Borrowed => {
            let d = pick(&lent, draw("special"))?;
            let m = plain(d, b, part, BORROWED_FROM + n("special") / 2);
            (vec![m], if works { 2 + (draw("count") % 2) as usize } else { 1 })
        }
        Mix::TwoWhens => {
            let revs = some(&[Effect::MiddleRevs, Effect::HighRevs], draw("revs"))?;
            (vec![when(0, part, n("special"), revs), when(1, part, n("second"), Effect::LowRevs)], 0)
        }
        Mix::Strong => {
            let x = strongs.get((draw("special") % strongs.len() as u64) as usize)?;
            (vec![strong(x, b, part, n("special"))?], if works { 2 } else { 1 })
        }
    };
    let mut open = own(b, part);
    for k in 0..more {
        open.retain(|d| goes_with(d, b, part, &mods));
        let Some(d) = pick(&open, draw(&format!("mod {k}"))) else { break };
        mods.push(plain(d, b, part, n(&k.to_string())));
    }
    make(b, part, mods, number)
}

/// The maker's own bonus `d` goes with `mods`: it changes nothing one of them does, so no drawback is taken back.
fn goes_with(d: &ModDef, b: &Brand, part: At<'_>, mods: &[Modifier]) -> bool {
    let lines: Vec<Effect> = mods.iter().flat_map(|m| &m.effects).map(|e| line(e.0)).collect();
    plain(d, b, part, 0).effects.iter().all(|e| !lines.contains(&line(e.0)))
        && mods.iter().filter_map(|m| table::mod_def(m.key, b.family)).all(|x| !clash(x, d))
}

fn make(b: &Brand, (kind, stage): At<'_>, mut mods: Vec<Modifier>, number: u16) -> Option<Make> {
    mods.extend(vendor::style(b, kind, stage).filter(|_| b.family == Family::Engine));
    let one_off = OneOff { number, name: names::name(number)? };
    Some(Make { brand: b.key.into(), generation: GENERATION, mods, kit: None, one_off: Some(one_off) })
}

/// A one-off's bonuses and its name's number, as its serial has them.
pub(super) fn write(kind: &str, stage: u8, m: &Make) -> Option<String> {
    let b = table::brand(&m.brand)?;
    let own = own(b, (kind, stage));
    let mut s = String::new();
    for x in m.mods.iter().filter(|x| x.key != HOUSE) {
        let how = match x.effects.first()?.0 {
            Effect::LowRevs => 'B',
            Effect::MiddleRevs => 'M',
            Effect::HighRevs => 'H',
            _ if x.effects.len() > 1 => 'S',
            _ if own.iter().any(|d| d.key == x.key) => '0',
            _ => 'N',
        };
        s.extend([x.key, digit(x.step), how]);
    }
    let n = m.one_off.as_ref()?.number;
    s.push('-');
    s.extend([n >> 10, n >> 5, n].map(|v| digit((v & 31) as u8)));
    Some(s)
}

/// The one-off of maker `b` whose serial has the bonuses `mods` and the number `number`.
pub(super) fn read(b: &Brand, kind: &str, stage: u8, mods: &str, number: &str) -> Result<Make, String> {
    let part = (kind, stage);
    if !matches!(b.grade, Grade::Tuned | Grade::Works) || table::family_of(kind, stage) != Some(b.family) || !can_be(part) {
        return Err(format!("{} makes no such one-off", b.name));
    }
    let digits: Vec<u16> = number.chars().filter_map(value).map(u16::from).collect();
    let n = match (digits[..].as_ref(), number.len()) {
        ([a, b, c], 3) => a << 10 | b << 5 | c,
        _ => return Err(format!("number {number:?}")),
    };
    let bad = || format!("modifiers {mods:?}");
    let cs: Vec<char> = mods.chars().collect();
    if cs.is_empty() || !cs.len().is_multiple_of(3) || cs.len() / 3 > if b.grade == Grade::Works { 4 } else { 2 } {
        return Err(bad());
    }
    let (lent, strongs, whens) = (borrowed(b, part), strongs(b, part), two_whens(b, part));
    let mut out: Vec<Modifier> = Vec::new();
    for (i, c) in cs.chunks_exact(3).enumerate() {
        let step = value(c[1]).ok_or_else(|| format!("step {:?}", c[1]))?;
        let m = match (i, c[2]) {
            (0, 'N') => lent.iter().find(|d| d.key == c[0]).map(|d| plain(d, b, part, step)),
            (0, 'S') => strongs.iter().find(|x| x.key == c[0]).and_then(|x| strong(x, b, part, step)),
            (0, 'M') if whens && c[0] == 'P' => Some(when(0, part, step, Effect::MiddleRevs)),
            (0, 'H') if whens && c[0] == 'P' => Some(when(0, part, step, Effect::HighRevs)),
            (1, 'B') if cs[2] != 'N' && cs[2] != 'S' && c[0] == 'Q' => Some(when(1, part, step, Effect::LowRevs)),
            (1.., '0') if matches!(cs[2], 'N' | 'S') => {
                own(b, part).into_iter().find(|d| d.key == c[0] && goes_with(d, b, part, &out)).map(|d| plain(d, b, part, step))
            }
            _ => None,
        };
        out.push(m.ok_or_else(bad)?);
    }
    // (the two bonuses at some revs come together)
    if matches!(cs[2], 'M' | 'H') && out.len() != 2 {
        return Err(bad());
    }
    make(b, part, out, n).ok_or_else(|| format!("number {number:?}"))
}

#[cfg(test)]
mod tests;
