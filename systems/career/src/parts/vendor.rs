//! The engine's vendors: the second generation of the part tables. Fourteen makers in four
//! tiers, Budget and Club beside Tuned and Works, each with a house style: a fixed plus (and on Budget and Club a minus)
//! that comes from its key. A rolled bonus on power or torque may work at low, middle or high revs only, and is then half
//! as strong again. Two and three parts of one vendor on a car add a little more of its plus.
//!
//! The first generation's parts keep their own tables: they have no house style and do not count for the bonus.

use super::Effect::{self, *};
use super::roll::{clash, pick, step};
use super::serial::{digit, value};
use super::table::{self, BRANDS, Brand, Family, ModDef, VENDORS};
use super::{Grade, Make, Modifier, kinds, makers};

/// The key of the modifier that is the vendor's house style. It is kept with the part (as every amount is), and no
/// serial has it.
pub const HOUSE: char = '*';

/// When a bonus works, as the third character of its serial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Always,
    Low,
    Middle,
    High,
}

impl When {
    const ALL: [When; 4] = [When::Always, When::Low, When::Middle, When::High];

    /// (A serial has no `L`: `B` is the bottom of the revs.)
    fn key(self) -> char {
        match self {
            When::Always => '0',
            When::Low => 'B',
            When::Middle => 'M',
            When::High => 'H',
        }
    }

    fn effect(self) -> Option<Effect> {
        match self {
            When::Always => None,
            When::Low => Some(LowRevs),
            When::Middle => Some(MiddleRevs),
            When::High => Some(HighRevs),
        }
    }
}

/// A vendor's house style, its amounts for an NA tune or a turbo (the smaller parts have a third).
#[derive(Debug)]
pub struct House {
    pub key: &'static str,
    /// What it is known for, in a few words.
    pub word: &'static str,
    pub plus: &'static [(Effect, i32)],
    /// The kinds that have something else in its place (the engine's: a turbo or an intercooler), and that.
    pub(super) on: &'static [&'static str],
    pub(super) special: &'static [(Effect, i32)],
    pub(super) minus: &'static [(Effect, i32)],
}

const fn h(
    key: &'static str,
    word: &'static str,
    plus: &'static [(Effect, i32)],
    boost: &'static [(Effect, i32)],
    minus: &'static [(Effect, i32)],
) -> House {
    House { key, word, plus, on: if boost.is_empty() { &[] } else { &["turbo", "intercooler"] }, special: boost, minus }
}

/// Percent in hundredths, weight in grams. Budget parts lose [`less`] beside their minus.
pub const HOUSES: [House; 14] = [
    h("DH", "low end", &[(LowTorque, 500)], &[], &[(PeakPower, -100)]),
    h("KZ", "revs", &[(RevLimit, 300)], &[], &[(LowTorque, -200)]),
    h("TV", "middle revs", &[(MiddleRevs, 400)], &[], &[(Weight, 3000)]),
    h("DR", "quick response", &[(RevResponse, 600)], &[(Lag, -800)], &[(PeakPower, -100)]),
    h("QZ", "strong middle", &[(MiddleRevs, 300)], &[(Spool, -300)], &[(LowTorque, -200)]),
    h("CM", "big torque", &[(AllTorque, 150)], &[], &[(RevResponse, -500)]),
    h("WB", "wide band", &[(LowTorque, 250), (MiddleRevs, 150)], &[], &[(Weight, 2000)]),
    h("SH", "all-rounder", &[(AllTorque, 100)], &[], &[]),
    h("RH", "pulls in the middle", &[(MiddleRevs, 250)], &[], &[]),
    h("AV", "light parts", &[(Weight, -3000)], &[], &[]),
    h("FS", "sharp top end", &[(PeakPower, 250)], &[], &[]),
    h("CV", "all-rounder", &[(AllTorque, 150)], &[], &[]),
    h("PM", "big top end", &[(PeakPower, 400)], &[(Boost, 400)], &[]),
    h("KR", "very high revs", &[(RevLimit, 400)], &[], &[]),
];

/// The house style of the brand `key`.
pub fn house(key: &str) -> Option<&'static House> {
    HOUSES.iter().find(|h| h.key == key).or_else(|| makers::house(key))
}

/// What a Budget part gives less than GT2's, at every engine speed (hundredths of a percent). An NA tune or a turbo 3 to
/// 5%; the smaller parts give only 1 to 8% in all, so they lose about a third of that and are still worth having.
fn less(kind: &str, stage: u8) -> i32 {
    match (kind, stage) {
        ("na_tune" | "turbo", 1) => 300,
        ("na_tune" | "turbo", 2) => 400,
        ("na_tune" | "turbo", _) => 500,
        ("muffler", 1) => 90,
        ("computer", _) => 80,
        ("muffler", 2) | ("intercooler", 2) => 170,
        ("muffler", _) => 240,
        ("engine_balance", _) => 60,
        ("displacement", _) => 30,
        _ => 70,
    }
}

/// The house style on a part, as a modifier.
pub(super) fn style(b: &Brand, kind: &str, stage: u8) -> Option<Modifier> {
    if let Some(base) = kinds::base(kind, stage, b.grade) {
        return Some(makers::style_of_kind(b, kind, base.clone()).unwrap_or_else(|| style_of_kind(b, base)));
    }
    if b.family != Family::Engine {
        return makers::style(b, kind, stage);
    }
    let h = house(b.key)?;
    let part = if matches!(kind, "na_tune" | "turbo") { 1 } else { 3 };
    let plus = if h.on.contains(&kind) { h.special } else { h.plus };
    let mut effects: Vec<(Effect, i32)> = plus.iter().chain(h.minus).map(|&(e, v)| (e, v / part)).collect();
    if b.grade == Grade::Budget {
        effects.push((AllTorque, -less(kind, stage)));
    }
    Some(Modifier { key: HOUSE, step: 0, effects })
}

/// What a kind GT2 never sold does (`base`), with a third of an engine vendor's house style; the makers there were outside the
/// engine have none on these ([`makers`]).
fn style_of_kind(b: &Brand, mut effects: Vec<(Effect, i32)>) -> Modifier {
    let engine = house(b.key).filter(|_| b.family == Family::Engine);
    let more = engine.into_iter().flat_map(|h| h.plus.iter().chain(h.minus).copied());
    for (e, v) in more.map(|(e, v)| (e, v / 3)) {
        match effects.iter_mut().find(|x| x.0 == e) {
            Some(x) => x.1 += v,
            None => effects.push((e, v)),
        }
    }
    effects.retain(|e| e.1 != 0);
    Modifier { key: HOUSE, step: 0, effects }
}

/// When the bonus `d` can work.
fn whens(d: &ModDef) -> &'static [When] {
    match d.key {
        'P' | 'H' => &[When::Always, When::Middle, When::High],
        'Q' => &[When::Always, When::Low],
        _ => &[When::Always],
    }
}

/// The most bonuses of a grade, and the most of them that do not always work.
fn most(g: Grade) -> (usize, usize) {
    match g {
        Grade::Works => (4, 2),
        Grade::Tuned => (2, 1),
        _ => (1, 1),
    }
}

/// The bonuses that give power: torque, boost, and the band, which moves the torque to where the power is.
pub(super) const GIVES_POWER: [char; 7] = ['P', 'Q', 'B', 'A', 'G', 'D', 'H'];

/// How much of a bonus that gives power a part of this kind and stage has, in percent, so that on the middle car the best
/// roll at one stage stays under the same vendor's next stage with no bonus (measured over GT2's cars).
/// The smaller parts have at most a third, as of the house style. The other bonuses (response,
/// weight, rev limit, spool) are whole at every stage.
pub(super) fn part_of_bonus(kind: &str, stage: u8) -> i32 {
    match (kind, stage) {
        ("na_tune", 1) => 40,
        ("na_tune", 2) => 55,
        ("turbo", 1) => 40,
        ("turbo", 2) => 50,
        ("turbo", 3) => 60,
        ("na_tune" | "turbo", _) => 100,
        ("muffler", 1 | 2) => 10,
        ("intercooler", 1) => 14,
        _ => 33,
    }
}

/// How often a bonus that can works at some revs only, in percent.
const SOMETIMES: u64 = 40;

/// The bonus `d` of vendor `b` at `step`: a Budget one has half of a Tuned one's amounts, a Club one three quarters, and one
/// that does not always work half as much again; of one that gives power, the stage's part ([`part_of_bonus`]).
pub(super) fn bonus(d: &ModDef, b: &Brand, (kind, stage): (&str, u8), step: u8, when: When) -> Modifier {
    let share = match b.grade {
        Grade::Budget => 50,
        Grade::Club => 75,
        _ => 100,
    };
    let mut effects = d.effects(b, step);
    for (e, v) in &mut effects {
        *v = *v * share / 100;
        let part = kinds::part_of_bonus(kind, stage, d.key);
        if let Some(part) = part.or_else(|| GIVES_POWER.contains(&d.key).then(|| part_of_bonus(kind, stage))) {
            *v = *v * part / 100;
        }
        if let Some(at) = when.effect() {
            (*e, *v) = (at, *v * 3 / 2);
        }
    }
    Modifier { key: d.key, step, effects }
}

/// When the bonus `m` works.
fn when_of(m: &Modifier) -> When {
    let at = m.effects.first().map(|e| e.0);
    When::ALL.into_iter().find(|w| w.effect().is_some() && w.effect() == at).unwrap_or(When::Always)
}

fn make(b: &Brand, (kind, stage): (&str, u8), mut mods: Vec<Modifier>, style: Modifier) -> Make {
    // (last: what tells two parts of one vendor apart comes first)
    mods.push(style);
    makers::in_class(kind, stage, &mut mods);
    Make { brand: b.key.into(), generation: VENDORS, mods, kit: None, one_off: None }
}

/// The bonuses `b`'s part draws from: those its grade has, without one that pulls the brakes against the house style.
fn pool(b: &Brand, kind: &str, stage: u8, style: &Modifier) -> Vec<&'static ModDef> {
    let bias = style.effects.iter().find(|e| e.0 == BrakeBias).map_or(0, |e| e.1);
    let against = |d: &ModDef| d.gain.0 == BrakeBias && d.gain.2.0.signum() * bias.signum() < 0;
    table::mods_of(kind, stage, b.grade).into_iter().filter(|d| !against(d)).collect()
}

/// Rolls vendor `b`'s engine part, another maker's of its family ([`makers`]), or any maker's part of the kinds GT2 never sold: 0 or 1 bonus on Budget, 1 on Club, 1 or 2 on Tuned, 3 or 4 on Works (as many as the part has
/// to give), with the first generation's rules for what goes together. None: the second generation has no such part.
pub fn roll(b: &Brand, kind: &str, stage: u8, draw: &dyn Fn(&str) -> u64) -> Option<Make> {
    if table::family_of(kind, stage) != Some(b.family) || table::part_key(kind, stage).is_none() {
        return None;
    }
    let style = style(b, kind, stage)?;
    let one = (draw("count") % 2) as usize;
    let count = match b.grade {
        Grade::Budget => one,
        Grade::Club => 1,
        Grade::Tuned => 1 + one,
        Grade::Works => 3 + one,
        Grade::Standard | Grade::Kit | Grade::Exclusive | Grade::OneOff => return None,
    };
    let pool = pool(b, kind, stage, &style);
    let mut picked: Vec<&ModDef> = Vec::new();
    if count == 4 {
        let trades: Vec<&ModDef> = pool.iter().copied().filter(|d| d.trade_off()).collect();
        picked.extend(pick(&trades, draw("trade")));
    }
    while picked.len() < count {
        let open: Vec<&ModDef> = pool.iter().copied().filter(|d| !picked.iter().any(|p| clash(p, d))).collect();
        match pick(&open, draw(&format!("mod {}", picked.len()))) {
            Some(d) => picked.push(d),
            None => break,
        }
    }
    picked.sort_by_key(|d| pool.iter().position(|p| p.key == d.key));
    let mut left = most(b.grade).1;
    let mods = picked.into_iter().map(|d| {
        let some = &whens(d)[1..];
        let v = draw(&format!("when {}", d.key));
        let when = match some.get((v / 100 % some.len().max(1) as u64) as usize) {
            Some(w) if left > 0 && v % 100 < SOMETIMES => {
                left -= 1;
                *w
            }
            _ => When::Always,
        };
        bonus(d, b, (kind, stage), step(draw(&format!("step {}", d.key))), when)
    });
    Some(make(b, (kind, stage), mods.collect(), style))
}

/// A part's bonuses as its serial has them.
pub(super) fn write(m: &Make) -> String {
    let mut s: String =
        m.mods.iter().filter(|m| m.key != HOUSE).flat_map(|m| [m.key, digit(m.step), when_of(m).key()]).collect();
    if s.is_empty() {
        s.push('0');
    }
    s
}

/// The part whose serial has the bonuses `mods`.
pub(super) fn read(b: &Brand, kind: &str, stage: u8, mods: &str) -> Result<Make, String> {
    let style = Some(b).filter(|b| table::family_of(kind, stage) == Some(b.family)).and_then(|b| style(b, kind, stage));
    let style = style.ok_or_else(|| format!("{} has no parts of generation {VENDORS}", b.name))?;
    let cs: Vec<char> = if mods == "0" && b.grade == Grade::Budget { Vec::new() } else { mods.chars().collect() };
    let (many, sometimes) = most(b.grade);
    let bad = || format!("modifiers {mods:?}");
    if (cs.is_empty() && mods != "0") || !cs.len().is_multiple_of(3) || cs.len() / 3 > many {
        return Err(bad());
    }
    let defs = pool(b, kind, stage, &style);
    let mut out: Vec<(&ModDef, Modifier)> = Vec::new();
    for c in cs.chunks_exact(3) {
        let d = defs.iter().copied().find(|d| d.key == c[0] && !out.iter().any(|(o, _)| clash(o, d)));
        let d = d.ok_or_else(|| format!("modifier {:?}", c[0]))?;
        let step = value(c[1]).ok_or_else(|| format!("step {:?}", c[1]))?;
        let when = whens(d).iter().find(|w| w.key() == c[2]).ok_or_else(|| format!("when {:?}", c[2]))?;
        out.push((d, bonus(d, b, (kind, stage), step, *when)));
    }
    let mods: Vec<Modifier> = out.into_iter().map(|(_, m)| m).collect();
    if mods.iter().filter(|m| when_of(m) != When::Always).count() > sometimes {
        return Err(bad());
    }
    Ok(make(b, (kind, stage), mods, style))
}

/// Vendor `b`'s part with `bonuses` as a serial has them, and with none for "" (a part only a Budget vendor makes: what the
/// house style alone gives). None: no part can have them.
pub fn of_bonuses(b: &Brand, kind: &str, stage: u8, bonuses: &str) -> Option<Make> {
    if bonuses.is_empty() {
        return Some(make(b, (kind, stage), Vec::new(), style(b, kind, stage)?));
    }
    read(b, kind, stage, bonuses).ok()
}

/// The kinds of `parts` (kind, make) that are maker `key`'s and count for its bonus: not the first generation's, nor the
/// kinds GT2 never sold of the makers that have no house style there ([`makers::is_part`]).
pub fn of_one<'a>(key: &str, parts: impl Iterator<Item = (&'a str, &'a Make)>) -> Vec<&'a str> {
    let counts = |kind: &str, m: &Make| {
        m.generation >= VENDORS && m.brand == key && (HOUSES.iter().any(|h| h.key == key) || makers::is_part(kind, m))
    };
    parts.filter(|(k, m)| counts(k, m)).map(|(k, _)| k).collect()
}

/// What the second, and again the third part of vendor `h` on one car adds, for the kinds `on` of its parts there: half of
/// its plus.
pub fn step_bonus<'a>(h: &'a House, on: &'a [&'a str]) -> impl Iterator<Item = (Effect, i32)> + 'a {
    makers::step_bonus(h, on)
}

/// What `parts` (kind, make) of one vendor together add, over all vendors.
pub fn matching<'a>(parts: impl Iterator<Item = (&'a str, &'a Make)> + Clone) -> Vec<(Effect, i32)> {
    let mut v = Vec::new();
    for h in HOUSES.iter().chain(&makers::HOUSES) {
        let on = of_one(h.key, parts.clone());
        for _ in 1..on.len().min(3) {
            v.extend(step_bonus(h, &on));
        }
    }
    v
}

/// The engine's vendors, cheapest tier first.
pub fn vendors() -> impl Iterator<Item = &'static Brand> {
    let of = |g: Grade| BRANDS.iter().filter(move |b| b.family == Family::Engine && b.grade == g);
    [Grade::Budget, Grade::Club, Grade::Tuned, Grade::Works].into_iter().flat_map(of)
}

#[cfg(test)]
mod tests;
