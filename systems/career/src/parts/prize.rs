//! Parts as race prizes: what a win gives beside its money and its car, by the
//! event's tier, the kit pieces at their home events, and the parts for a license. Nothing here keeps anything: the
//! caller hands in what the career gave and owns, and the draws.

use ovol::models::records::event::{Event, EventKind, License};

use super::kit::{self, Home, PieceId};
use super::roll::{Today, roll_now};
use super::{Family, Grade, Make, makers, table};
use crate::entry::gate;
use crate::{param, param_int};

/// How hard an event is, by the license it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// No license, or the first.
    One,
    Two,
    Three,
    Four,
    /// The endurance races and the titles with cars to win: a Works part every time.
    Feature,
}

impl Tier {
    pub fn of(event: &Event, licenses: &[License]) -> Tier {
        // (an event of the game's own says it: it asks for no license)
        if let Some(n) = param_int(&event.params, "part_tier").and_then(|n| u32::try_from(n).ok()) {
            return Tier::of_license(n);
        }
        if event.kind == EventKind::Endurance || (event.kind == EventKind::Series && !event.rewards.prizes.is_empty()) {
            return Tier::Feature;
        }
        // (another title's event: by GT2's license that opens it)
        let asked = event.license.as_ref().and_then(|l| gate(l, licenses));
        let needs = licenses.iter().find(|l| Some(l.id.as_str()) == asked);
        needs.map_or(Tier::One, |l| Tier::of_license(l.order))
    }

    /// The tier of a license by its place in the ladder, the first 0.
    pub fn of_license(order: u32) -> Tier {
        match order {
            0 => Tier::One,
            1 | 2 => Tier::Two,
            3 => Tier::Three,
            _ => Tier::Four,
        }
    }

    /// How often a later win gives a part, in percent.
    fn chance(self) -> u64 {
        match self {
            Tier::One => 10,
            Tier::Two => 15,
            Tier::Three => 20,
            Tier::Four => 25,
            Tier::Feature => 100,
        }
    }

    /// How many of its parts are Works ones, in percent.
    fn works(self) -> u64 {
        match self {
            Tier::One => 0,
            Tier::Two => 15,
            Tier::Three => 40,
            Tier::Four => 70,
            Tier::Feature => 100,
        }
    }

    /// The highest stage it gives.
    fn top_stage(self) -> u8 {
        match self {
            Tier::One => 1,
            Tier::Two => 2,
            Tier::Three => 3,
            Tier::Four | Tier::Feature => u8::MAX,
        }
    }
}

/// What an event's parts lean to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Any,
    /// A power limit, or only cars with or without a turbo.
    Engine,
    /// Only cars of one drivetrain.
    Drivetrain,
    Rally,
}

impl Theme {
    pub fn of(event: &Event) -> Theme {
        let rule = |n| param(&event.rules, n).is_some();
        // (a rally on a paved course, as GT4's in the towns, has no use for dirt tires)
        if event.kind == EventKind::Rally && rule("tires") {
            Theme::Rally
        } else if rule("drivetrain") {
            Theme::Drivetrain
        } else if rule("aspiration") || rule("power_max") {
            Theme::Engine
        } else {
            Theme::Any
        }
    }

    fn leans_to(self, kind: &str) -> bool {
        match self {
            Theme::Any => false,
            Theme::Engine => table::family(kind) == Some(Family::Engine),
            Theme::Drivetrain => table::family(kind) == Some(Family::Drivetrain),
            Theme::Rally => matches!(kind, "suspension" | "lsd" | "tires"),
        }
    }
}

/// How many times as likely a kind the theme leans to is.
const LEAN: usize = 3;

/// Every this many wins of one event, a part is sure.
const SURE_EVERY: u32 = 5;

/// How often a later win at a kit piece's home gives a kit piece, in percent.
const KIT_AGAIN: u64 = 25;

/// The word an event keeps when its first win's part was given (a kit piece's is its own, [`PieceId::word`]), and a
/// license's for its two.
pub const FIRST: &str = "part:first";
pub const PASSED: &str = "part:passed";
pub const SILVER: &str = "part:silver";

/// The stage of the dirt tires: only a rally gives them, and it gives no others.
const DIRT: u8 = 7;

/// A part won.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Won {
    pub kind: &'static str,
    pub stage: u8,
    pub make: Make,
    /// What to keep of it with the event, so that it is not given again.
    pub keep: Option<String>,
}

/// What the career has when a part is drawn.
#[derive(Clone, Copy)]
pub struct Career<'a> {
    /// The parts the car that won is offered and can have on now, as (kind, stage); empty: any part.
    pub offers: &'a [(&'static str, u8)],
    /// The graded parts owned, as (kind, stage, make).
    pub owned: &'a [(&'a str, u8, &'a Make)],
    /// Whose parts they are: today's makers', or the first generation's.
    pub today: Today,
    /// The career's draw for some words.
    pub draw: &'a dyn Fn(&str) -> u64,
}

impl Career<'_> {
    fn has_piece(&self, id: PieceId) -> bool {
        self.owned.iter().any(|(.., m)| m.kit == Some(id))
    }
}

/// A win of an event.
#[derive(Clone, Copy)]
pub struct Win<'a> {
    pub event: &'a Event,
    pub tier: Tier,
    /// Which win of it this is, from 1.
    pub number: u32,
    /// What the event has given ([`Won::keep`]'s words among its prize cars).
    pub given: &'a [String],
    /// This win gave its prize car.
    pub car: bool,
}

/// The kit piece a 0-400 m run of `ms` gives. `given`: the words of all that was given so far; the piece is given once.
pub fn of_run400(ms: u32, given: &dyn Fn(&str) -> bool) -> Option<Won> {
    let (id, within) = kit::of_run400()?;
    let word = id.word();
    if ms > within || given(&word) { None } else { piece(id, Some(word)) }
}

fn piece(id: PieceId, keep: Option<String>) -> Option<Won> {
    let p = id.piece()?;
    Some(Won { kind: p.kind, stage: p.stage, make: id.make()?, keep })
}

/// The part a win gives, if any. `tier_of`: the tier of another event (None: it is not installed).
pub fn of_win(w: &Win<'_>, tier_of: &dyn Fn(&str) -> Option<Tier>, c: &Career<'_>) -> Option<Won> {
    let has = |word: &str| w.given.iter().any(|g| g == word);
    let home = kit::at_home(&w.event.id);
    if let Some(id) = home {
        if !has(&id.word()) {
            return piece(id, Some(id.word()));
        }
        if (c.draw)("kit") % 100 < KIT_AGAIN {
            return piece(again(id, w.tier, tier_of, c), None);
        }
    }
    let feature = w.tier == Tier::Feature;
    if w.car && !feature {
        return None;
    }
    let first = w.event.rewards.prizes.is_empty() && home.is_none() && !feature && !has(FIRST);
    if !first && !w.number.is_multiple_of(SURE_EVERY) && (c.draw)("in") % 100 >= w.tier.chance() {
        return None;
    }
    let grade = match w.tier {
        Tier::One | Tier::Two if first => Grade::Tuned,
        Tier::Four if first => Grade::Works,
        t if (c.draw)("grade") % 100 < t.works() => Grade::Works,
        _ => Grade::Tuned,
    };
    let won = part(grade, w.tier, Theme::of(w.event), c)?;
    Some(Won { keep: first.then(|| FIRST.to_string()), ..won })
}

/// The piece a later win at `home` gives: its own, a stock one, or one whose home is no harder; those not owned first.
fn again(home: PieceId, tier: Tier, tier_of: &dyn Fn(&str) -> Option<Tier>, c: &Career<'_>) -> PieceId {
    let open: Vec<PieceId> = kit::pieces()
        .filter(|(id, _, p)| match p.home {
            Home::Stock => true,
            Home::Event(e) => *id == home || tier_of(e).is_some_and(|t| t <= tier),
            Home::Run400(_) => tier >= Tier::Two,
        })
        .map(|(id, ..)| id)
        .collect();
    let new: Vec<PieceId> = open.iter().copied().filter(|id| !c.has_piece(*id)).collect();
    let from = if new.is_empty() { &open } else { &new };
    at(from, (c.draw)("which")).unwrap_or(home)
}

/// The parts of a license (its place in the ladder `order`): a Tuned one for holding it (`held`), a Works one for
/// silver or better in every test (`silver`), each once (`given`).
pub fn of_license(order: u32, held: bool, silver: bool, given: &[String], c: &Career<'_>) -> Vec<Won> {
    let ask = [(held, PASSED, Grade::Tuned), (silver, SILVER, Grade::Works)];
    let open = ask.into_iter().filter(|(got, word, _)| *got && !given.iter().any(|g| g == word));
    open.filter_map(|(_, word, grade)| {
        let c = Career { draw: &|w| (c.draw)(&format!("{word} {w}")), ..*c };
        let won = part(grade, Tier::of_license(order), Theme::Any, &c)?;
        Some(Won { keep: Some(word.to_string()), ..won })
    })
    .collect()
}

fn at<T: Copy>(v: &[T], draw: u64) -> Option<T> {
    v.get((draw % v.len().max(1) as u64) as usize).copied()
}

/// A rolled part of `grade`: a kind the car is offered (leaning to `theme`), a stage the tier gives (the higher of two
/// draws), a brand, its modifiers. The same kind, stage and brand as an owned part is drawn once more.
fn part(grade: Grade, tier: Tier, theme: Theme, c: &Career<'_>) -> Option<Won> {
    let all: Vec<(&'static str, u8)> = if c.offers.is_empty() { table::rolling().collect() } else { c.offers.to_vec() };
    let open = |kind: &str, stage: u8| {
        // (before they had makers no win gave an electronic part)
        (if c.today.makers { table::part_key(kind, stage).is_some() } else { table::rolling().any(|p| p == (kind, stage)) })
            && match (kind, theme) {
                ("tires", Theme::Rally) => stage == DIRT,
                ("tires", _) => stage < DIRT && stage <= tier.top_stage(),
                _ => stage <= tier.top_stage(),
            }
    };
    let pool: Vec<(&'static str, u8)> = all.into_iter().filter(|(k, s)| open(k, *s)).collect();
    let mut kinds: Vec<&'static str> = Vec::new();
    for (k, _) in &pool {
        if !kinds.contains(k) {
            let n = if theme.leans_to(k) { LEAN } else { 1 };
            kinds.extend(std::iter::repeat_n(*k, n));
        }
    }
    let one = |go: &str| {
        let draw = |w: &str| (c.draw)(&format!("{go}{w}"));
        let kind = at(&kinds, draw("kind"))?;
        let mut stages: Vec<u8> = pool.iter().filter(|(k, _)| *k == kind).map(|(_, s)| *s).collect();
        stages.sort_unstable();
        let stage = at(&stages, draw("stage"))?.max(at(&stages, draw("stage 2"))?);
        let others = c.today.makers && table::family_of(kind, stage) != Some(Family::Engine);
        let makers: Vec<&table::Brand> = if others {
            makers::makers(kind, stage).into_iter().filter(|b| b.grade == grade).collect()
        } else {
            table::brands_of(kind, grade, c.today.vendors).collect()
        };
        let make = roll_now(at(&makers, draw("brand"))?, kind, stage, c.today, &draw)?;
        Some(Won { kind, stage, make, keep: None })
    };
    let first = one("")?;
    let same = |(k, s, m): &(&str, u8, &Make)| *k == first.kind && *s == first.stage && m.brand == first.make.brand;
    if c.owned.iter().any(same) { one("again ").or(Some(first)) } else { Some(first) }
}

#[cfg(test)]
mod tests;
