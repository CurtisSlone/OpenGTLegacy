//! The leagues: every title's events in one ladder, Open to Master by the license an event asks for, with the
//! endurance races beside it. Which league a disc's event is in, and the physics level a league runs on, are data:
//! the `League` records of the `game` volume ([`super::shipped`]). The titles' own pages (`super::pages`) stay as
//! they are, behind the menu's Legacy Races.

use career::payout::{self, Rules};
use menu::events::Hall;
use ovol::models::records::event::{Event, EventKind};
use ovol::models::records::league::League;

use physics::{Level, PhysicsChoice};

use super::pages::Page;
use super::title;
use crate::pad::{Controls, LeaguePhysics};

/// What decides that a disc's event is in a league.
#[derive(Clone, Debug, PartialEq, Eq)]
enum About {
    /// The license level it asks for (`none`: no license).
    License(String),
    /// Its kind is endurance.
    Endurance,
    /// Its content ID, with at most one `*` for any text.
    Event(String),
}

/// Where the discs' events go: what decides, and the league.
#[derive(Clone, Debug, Default)]
pub struct Leagues(Vec<(About, Hall)>);

/// The page of a league an event is on, in the order of the tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sort {
    Championship,
    Race,
    Makers,
    Rally,
    Endurance,
}

impl Sort {
    pub const ALL: [Sort; 5] = [Sort::Championship, Sort::Race, Sort::Makers, Sort::Rally, Sort::Endurance];

    pub fn word(self) -> &'static str {
        match self {
            Sort::Championship => "Championships",
            Sort::Race => "Races",
            Sort::Makers => "One-Make",
            Sort::Rally => "Rally",
            Sort::Endurance => "Endurance",
        }
    }
}

/// A league by its word in the records.
pub(super) fn league(word: &str) -> Option<Hall> {
    Some(match word {
        "open" => Hall::Open,
        "amateur" => Hall::Amateur,
        "professional" => Hall::Professional,
        "master" => Hall::Master,
        "endurance" => Hall::LongRaces,
        _ => return None,
    })
}

/// A physics level by its word in the records.
fn level_of(word: &str) -> Option<Level> {
    Some(match word {
        "classic" => Level::Classic,
        "amateur" => Level::Amateur,
        "professional" => Level::Professional,
        "master" => Level::Master,
        _ => return None,
    })
}

/// The physics level of hall `h` in `leagues` (None: no record is for `h`, or its level is not one of the game's).
fn level_in(leagues: &[League], h: Hall) -> Option<Level> {
    leagues.iter().find(|l| league(&l.id) == Some(h)).and_then(|l| level_of(&l.physics))
}

/// The physics of league `h`'s events (None: `h` is no league).
pub fn level(h: Hall) -> Option<Level> {
    level_in(&super::shipped::program().leagues, h)
}

/// The physics a league gives an event entered from its page, from the entry to the last round.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetPhysics {
    pub league: Hall,
    pub level: Level,
    pub choice: PhysicsChoice,
}

/// The knob the Endurance League adds to its level's: its tires wear at this share of GT2's speed (from level
/// set 7 on, [`profiles::LEVEL_SET`]; Master's own is a fifth).
const LONG_WEAR: &str = ",wear_scale=0.5";

impl SetPhysics {
    /// What hall `h` sets with the options `c` (None: nothing, the player's own physics run).
    pub fn of(h: Hall, c: &Controls) -> Option<SetPhysics> {
        let level = level(h).filter(|_| c.league_physics == LeaguePhysics::ByLeague)?;
        let mut choice = profiles::choice_in(level, c.level_set);
        if h == Hall::LongRaces && c.level_set >= 7 {
            choice.modern.set += LONG_WEAR;
        }
        Some(SetPhysics { league: h, level, choice })
    }
}

/// What the events of hall `h` run on, for its page.
pub fn physics_name(h: Hall, c: &Controls) -> &'static str {
    SetPhysics::of(h, c).map_or(profiles::name(&c.physics), |s| s.level.name())
}

/// `pattern` with at most one `*`, any text.
fn fits(pattern: &str, id: &str) -> bool {
    match pattern.split_once('*') {
        Some((a, b)) => id.len() >= a.len() + b.len() && id.starts_with(a) && id.ends_with(b),
        None => pattern == id,
    }
}

impl Leagues {
    /// The shipped records' ([`super::shipped`]).
    pub fn shipped() -> Leagues {
        Leagues::of(&super::shipped::program().leagues)
    }

    /// From the league records. The last entry that fits an event decides: the license levels come first, then
    /// the event IDs, then the kinds, each league by league in the order given. A record of a league the game
    /// does not have is skipped.
    pub fn of(leagues: &[League]) -> Leagues {
        let known = || leagues.iter().filter_map(|l| Some((league(&l.id)?, l)));
        let mut all = Vec::new();
        for (h, l) in known() {
            all.extend(l.licenses.iter().map(|level| (About::License(level.clone()), h)));
        }
        for (h, l) in known() {
            all.extend(l.events.iter().map(|p| (About::Event(p.pattern.clone()), h)));
        }
        for (h, l) in known() {
            all.extend(l.kinds.iter().filter(|k| *k == "endurance").map(|_| (About::Endurance, h)));
        }
        Leagues(all)
    }

    /// The league of `e` and its page there (None: in no league, as the license tests and GT4's missions).
    pub fn of_event(&self, e: &Event) -> Option<(Hall, Sort)> {
        let page = Page::of(e)?;
        let sort = match e.kind {
            EventKind::Endurance => Sort::Endurance,
            EventKind::Challenge => return None,
            _ if page.hall == Hall::Rally => Sort::Rally,
            _ if page.makers => Sort::Makers,
            EventKind::Series => Sort::Championship,
            _ => Sort::Race,
        };
        let level = e.license.as_deref().map_or("none", |l| l.rsplit('-').next().unwrap_or(l));
        let on = |a: &About| match a {
            About::License(l) => l == level,
            About::Endurance => e.kind == EventKind::Endurance,
            About::Event(p) => fits(p, &e.id),
        };
        let (_, hall) = self.0.iter().rev().find(|(a, _)| on(a))?;
        Some((*hall, sort))
    }
}

/// The set or cup `e` is one race of (its own ID: of none).
pub fn cup(e: &Event) -> &str {
    let set = if title::is_title(&e.id) { title::set(e) } else { e.group.as_deref() };
    set.unwrap_or(&e.id)
}

/// What winning `e` pays, a championship's bonus too.
pub fn pays(e: &Event) -> i64 {
    let rounds = if e.kind == EventKind::Series { e.races.len() as i64 } else { 1 };
    Rules::OURS.paid(payout::place_credits(&e.rewards, 1)) * rounds + Rules::OURS.paid(payout::bonus(&e.rewards))
}

#[cfg(test)]
mod tests;
