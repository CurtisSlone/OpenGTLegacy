//! What the awards give: the prize car of a set of races entered one at a time (GT4's and GT3's cups, a league, a
//! group of missions), when every race of the set is won.
//!
//! * A set is won as many times as its least won race. An award gives a car per time, each car once: a set with one
//!   car gives it the first time, a set with a pool one not given yet each time until none is left, as GT2's events
//!   that share a list do.
//! * An award for a share of a title's game (`share_pct`) is not given: that share has no meaning in a career of four
//!   titles ([`Bad::Share`]).

use ovol::models::records::event::{Award, Prize};
use ovol::models::records::value::Value;

use crate::param;

/// Why an award cannot be worked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bad {
    /// It is for a share of the title's game, which the career does not count.
    Share,
    /// A condition this crate cannot read (its name): the award gives nothing.
    Condition(String),
}

/// The events of the award's set.
pub fn events(award: &Award) -> Result<Vec<&str>, Bad> {
    let bad = |name: &str| Bad::Condition(name.into());
    for c in &award.condition {
        match (c.name.as_str(), &c.value) {
            ("events", Value::List(_)) | ("requires_place", Value::Int(1)) => {}
            ("share_pct", _) => return Err(Bad::Share),
            (name, _) => return Err(bad(name)),
        }
    }
    let (Some(Value::List(l)), Some(_)) = (param(&award.condition, "events"), param(&award.condition, "requires_place"))
    else {
        return Err(bad("events"));
    };
    l.iter().map(|v| if let Value::Text(t) = v { Ok(t.as_str()) } else { Err(bad("events")) }).collect()
}

/// The prizes the award owes now: `wins` says how many times an event is won, `given` the cars this award gave so far.
/// They are candidates: [`crate::payout::pick`] draws one of a pool.
pub fn due<'a>(award: &'a Award, wins: &dyn Fn(&str) -> u32, given: &[String]) -> Result<Vec<&'a Prize>, Bad> {
    let times = events(award)?.into_iter().map(wins).min().unwrap_or(0);
    let pool = |p: &&Prize| p.pick == "random_one";
    let prizes = || award.rewards.prizes.iter().filter(|p| p.condition == "complete");
    let drawn = given.iter().filter(|g| prizes().filter(pool).any(|p| p.car == **g)).count();
    Ok(prizes()
        .filter(|p| !given.contains(&p.car) && if pool(p) { times as usize > drawn } else { times > 0 })
        .collect())
}

#[cfg(test)]
mod tests;
