//! Which computer driver a race's opponents have, and which style each. The driver itself is
//! [`computer_driver`].

use menu::events::Hall;
use race::field::Level;
use computer_driver::style::Push;
use computer_driver::{Drivers, Style, Styles};
use physics::Level as Physics;

use crate::difficulty::Difficulty;
use crate::race::{DriveRequest, RaceMode};

/// How many of each style five opponents have: cautious, balanced, assertive, aggressive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mix(pub [u8; 4]);

impl Mix {
    /// The mix of a league's events (None: no league).
    pub fn of(h: Hall) -> Option<Mix> {
        Some(Mix(match h {
            Hall::Open => [2, 2, 1, 0],
            Hall::Amateur | Hall::LongRaces => [1, 2, 2, 0],
            Hall::Professional => [0, 2, 2, 1],
            Hall::Master => [0, 1, 2, 2],
            Hall::League | Hall::Special | Hall::Endurance | Hall::Rally | Hall::License => return None,
        }))
    }

    /// Arcade's, by its level.
    pub fn arcade(l: Level) -> Mix {
        Mix(match l {
            Level::Easy => [2, 2, 1, 0],
            Level::Normal => [1, 2, 2, 0],
            Level::Difficult => [0, 2, 2, 1],
        })
    }

    /// An event's in no league: by the physics it runs on.
    pub fn on(l: Option<Physics>) -> Mix {
        Mix(match l {
            Some(Physics::Classic) => [2, 2, 1, 0],
            Some(Physics::Amateur) => [1, 2, 2, 0],
            Some(Physics::Master) => [0, 1, 2, 2],
            _ => [0, 2, 2, 1],
        })
    }

    /// `n` opponents' styles, dealt out by the race's seed.
    pub fn deal(self, n: usize, seed: u32) -> Vec<Style> {
        let five: Vec<Style> = Style::ALL.into_iter().zip(self.0).flat_map(|(s, n)| std::iter::repeat_n(s, usize::from(n))).collect();
        let mut x = u64::from(seed) ^ 0x7374_796C_6573;
        let mut next = move || engine_core::splitmix::next(&mut x);
        let mut all = Vec::new();
        while all.len() < n && !five.is_empty() {
            let mut hand = five.clone();
            for k in (1..hand.len()).rev() {
                hand.swap(k, (next() % (k as u64 + 1)) as usize);
            }
            all.extend(hand);
        }
        all.truncate(n);
        all
    }
}

/// What a race's request says of its opponents' driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// GT2's.
    Gt2,
    /// The game's own, the styles to be dealt.
    Mix(Mix),
    /// The game's own with these styles, an opponent each: dealt before, or a recording's.
    Styles(Dealt),
}

/// A race's styles as they were dealt, and how near the limit the opponents drive (the difficulty setting's: [`crate::difficulty`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dealt {
    pub styles: Vec<Style>,
    pub push: Push,
}

/// The styles as one word of a recording (`cbbsa`), and how near the limit where it is not the styles' own (`cbbsa@70,92`: the
/// share of the margin left in bends, and of the best braking counted on).
pub fn word(d: &Dealt) -> String {
    let styles: String = d.styles.iter().map(|s| s.letter()).collect();
    if d.push == Push::default() { styles } else { format!("{styles}@{},{}", d.push.bend, d.push.brake) }
}

pub fn parse(w: &str) -> Result<Dealt, String> {
    let (letters, push) = match w.split_once('@') {
        None => (w, Push::default()),
        Some((l, p)) => {
            let num = |n: &str| n.parse::<u8>().ok().filter(|n| *n <= 100).ok_or_else(|| format!("{w:?}: @BEND,BRAKE in percent"));
            let (bend, brake) = p.split_once(',').ok_or_else(|| format!("{w:?}: @BEND,BRAKE"))?;
            (l, Push { bend: num(bend)?, brake: num(brake)? })
        }
    };
    let styles = letters.chars().map(|c| Style::from_letter(c).ok_or_else(|| format!("{w:?}: no style {c:?}"))).collect::<Result<_, _>>()?;
    Ok(Dealt { styles, push })
}

/// Puts the game's own driver into a race just built, as `req` and `version`
/// ([`crate::pad::Controls::computer_driver`]) ask: the styles
/// its opponents have (None: GT2's driver has it). `level`: the race's physics. The first `people` cars are the players'. `hard`: the
/// difficulty setting (None: a recording from before it); Arcade and split screen have their own ([`Difficulty::arcade`]).
pub fn put_in(
    w: &mut profile_classic::world::World<classic_core::units::Classic>,
    req: &DriveRequest,
    version: u8,
    level: Option<Physics>,
    people: usize,
    hard: Option<Difficulty>,
) -> Option<Dealt> {
    if version == 0 || req.drivers == Some(Choice::Gt2) {
        return None;
    }
    let (seed, mix) = match req.mode {
        RaceMode::Single { level, seed, .. } => (seed, Mix::arcade(level)),
        RaceMode::Split(r) => (r.seed, Mix::arcade(r.level)),
        RaceMode::Event { seed, .. } => (seed, Mix::on(level)),
        RaceMode::Free | RaceMode::TimeTrial | RaceMode::Rally | RaceMode::License { .. } | RaceMode::Machine(_) => return None,
    };
    let n = w.car_count().checked_sub(people)?;
    let new = |m: Mix| Dealt { styles: m.deal(n, seed), push: of_race(&req.mode, hard).and_then(|d| d.field(level)).map_or_else(Push::default, |f| f.push) };
    let Dealt { mut styles, push } = match &req.drivers {
        Some(Choice::Styles(s)) => s.clone(),
        Some(Choice::Mix(m)) => new(*m),
        Some(Choice::Gt2) | None => new(mix),
    };
    styles.resize(n, Style::Balanced);
    let mut cars = vec![Style::Balanced; people];
    cars.extend(&styles);
    // (a set of knobs of one's own is no Classic and no Amateur)
    let rubs = req.kept.as_ref().map_or(!matches!(level, Some(Physics::Classic | Physics::Amateur)), |k| k.rubs);
    w.race.drivers = Some(Box::new(Drivers::of(w, &Styles { cars, seed, version, push, people }, rubs)?));
    Some(Dealt { styles, push })
}

/// The difficulty race `mode` has with the setting at `hard`: Arcade's and split screen's is their own level's.
pub fn of_race(mode: &RaceMode, hard: Option<Difficulty>) -> Option<Difficulty> {
    match mode {
        RaceMode::Single { level, .. } => hard.map(|_| Difficulty::arcade(*level)),
        RaceMode::Split(r) => hard.map(|_| Difficulty::arcade(r.level)),
        _ => hard,
    }
}

#[cfg(test)]
mod tests;
