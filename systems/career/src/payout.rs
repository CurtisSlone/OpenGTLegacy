//! What a result pays (GT2).
//!
//! * A single race pays `credits_by_place[place - 1]`; the conditions `win` (place 1) and `place_<n>` are met.
//! * A series round pays the same table and gives `points_by_place[place - 1]`; no prize condition is met.
//! * A series' end at standing 1 pays `bonus`; the condition `series_win` is met. Other standings pay nothing.
//! * Amounts are the record's raw values times `Rewards.params` `scale` (1 when the record has none), each at most the
//!   rules' [`Rules::payment_cap`]. The game's own is GT2's own highest payment, so no GT2 amount changes (checked over
//!   every GT2 event); it is there for GT4's few larger ones.
//! * A championship's points are its record's table. One with none (GT1's, whose points are not known) uses GT2's
//!   ([`POINTS`]).
//! * The prizes whose condition is met are the candidates. Those with pick `all` are all given; those with pick
//!   `random_one` share one draw per condition: `candidates[draw % count]` ([`pick`]).
//! * A license gives the prizes whose condition (`all_gold`, `all_silver`, `all_bronze`, `pass`) became true with
//!   the result ([`license_prizes`]).

use ovol::models::records::event::{Event, EventKind, License, Prize, Rewards};

use crate::param_int;

/// The points by place of a championship whose record has no table: GT2's (the race overlay's `8002F478`).
pub const POINTS: [u32; 6] = [8, 6, 4, 3, 2, 1];

/// How the player finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// A single race, at this place (1 = won).
    Race {
        /// The place, 1-based.
        place: u32,
    },
    /// One round of a series, at this place.
    Round {
        /// The place, 1-based.
        place: u32,
    },
    /// The series' end, at this standing (1 = the title).
    Series {
        /// The standing, 1-based.
        standing: u32,
    },
}

/// The places titles differ in what a payout does to the career's figures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// The most credits a career holds (None: no limit).
    pub credit_cap: Option<i64>,
    /// Whether a series bonus counts in the total prize money (GT2: no, its quirk CS4).
    pub bonus_in_prize_total: bool,
    /// The most one payment (a race's prize, a championship's bonus) pays (None: no limit).
    pub payment_cap: Option<i64>,
}

impl Rules {
    /// GT2's: 99,999,999 Cr. at most, the bonus outside the total.
    pub const GT2: Rules = Rules {
        credit_cap: Some(99_999_999),
        bonus_in_prize_total: false,
        payment_cap: None,
    };
    /// The game's own (no limit; the bonus counted, legacy's remaster fix; no single payment above 500,000 Cr.).
    pub const OURS: Rules = Rules {
        credit_cap: None,
        bonus_in_prize_total: true,
        payment_cap: Some(500_000),
    };

    /// What a payment of `amount` pays.
    pub fn paid(&self, amount: i64) -> i64 {
        self.payment_cap.map_or(amount, |cap| amount.min(cap))
    }
}

/// What a result pays.
#[derive(Clone, Debug, PartialEq)]
pub struct Payout<'a> {
    /// Credits to add.
    pub credits: i64,
    /// The part of `credits` that counts in the total prize money.
    pub prize_total: i64,
    /// Series points for the round.
    pub points: u32,
    /// The prizes whose condition is met, in the record's order: the candidates of [`pick`].
    pub candidates: Vec<&'a Prize>,
}

/// Credits per stored unit (`scale`; 1 when absent or not positive).
pub fn scale(r: &Rewards) -> i64 {
    param_int(&r.params, "scale").filter(|&s| s > 0).unwrap_or(1)
}

fn at(table: &[u32], place: u32) -> u32 {
    (place as usize)
        .checked_sub(1)
        .and_then(|i| table.get(i))
        .copied()
        .unwrap_or(0)
}

/// The credits of a place as the record has them (0 for place 0 or a place past the table); [`Rules::paid`] gives what
/// is paid of them.
pub fn place_credits(r: &Rewards, place: u32) -> i64 {
    i64::from(at(&r.credits_by_place, place)) * scale(r)
}

/// The series points of a place (0 past the table); a record with no table uses [`POINTS`].
pub fn place_points(r: &Rewards, place: u32) -> u32 {
    let own = &r.points_by_place;
    at(if own.is_empty() { &POINTS } else { own }, place)
}

/// The series bonus in credits as the record has it (0 when there is none).
pub fn bonus(r: &Rewards) -> i64 {
    i64::from(r.bonus.unwrap_or(0)) * scale(r)
}

/// The prizes whose condition is one of `met`, in the record's order.
pub fn candidates<'a>(r: &'a Rewards, met: &[&str]) -> Vec<&'a Prize> {
    r.prizes.iter().filter(|p| met.contains(&p.condition.as_str())).collect()
}

/// What `finish` in `event` pays. The prizes are candidates only: [`pick`] chooses.
pub fn payout<'a>(event: &'a Event, finish: Finish, rules: &Rules) -> Payout<'a> {
    let r = &event.rewards;
    match finish {
        Finish::Race { place } => {
            let credits = rules.paid(place_credits(r, place));
            let nth = format!("place_{place}");
            let mut met = vec![nth.as_str()];
            if place == 1 {
                met.push("win");
            }
            Payout {
                credits,
                prize_total: credits,
                points: 0,
                candidates: candidates(r, &met),
            }
        }
        Finish::Round { place } => {
            let credits = rules.paid(place_credits(r, place));
            Payout {
                credits,
                prize_total: credits,
                points: place_points(r, place),
                candidates: Vec::new(),
            }
        }
        Finish::Series { standing } => {
            let won = standing == 1;
            let credits = if won { rules.paid(bonus(r)) } else { 0 };
            Payout {
                credits,
                prize_total: if rules.bonus_in_prize_total { credits } else { 0 },
                points: 0,
                candidates: if won { candidates(r, &["series_win"]) } else { Vec::new() },
            }
        }
    }
}

/// The finish a race result is: a series' races are rounds, anything else a single race.
pub fn finish_of(event: &Event, place: u32) -> Finish {
    if event.kind == EventKind::Series {
        Finish::Round { place }
    } else {
        Finish::Race { place }
    }
}

/// The prizes given from the candidates. Pick `all`: every one. Pick `random_one`: one per condition, the
/// `draw % count`-th of that condition's candidates (GT2's rule, `80059734`; the same `draw` serves every
/// condition, and GT2 never has two). `draw` is the caller's: one value of its own seeded generator, so the pick
/// can be replayed. Another pick label is an error, never a guess.
pub fn pick<'a>(candidates: &[&'a Prize], draw: u32) -> Result<Vec<&'a Prize>, String> {
    let mut out = Vec::new();
    let mut drawn: Vec<&str> = Vec::new();
    for p in candidates {
        match p.pick.as_str() {
            "all" => out.push(*p),
            "random_one" => {
                if drawn.contains(&p.condition.as_str()) {
                    continue;
                }
                drawn.push(&p.condition);
                let group: Vec<&'a Prize> = candidates
                    .iter()
                    .filter(|c| c.pick == "random_one" && c.condition == p.condition)
                    .copied()
                    .collect();
                out.push(group[draw as usize % group.len()]);
            }
            other => return Err(format!("prize {}: pick {other:?} is not known", p.car)),
        }
    }
    Ok(out)
}

/// Credits after adding `add`: never below 0, never above the cap.
pub fn add_credits(have: i64, add: i64, rules: &Rules) -> i64 {
    let v = have.saturating_add(add).max(0);
    rules.credit_cap.map_or(v, |cap| v.min(cap))
}

/// A series' standings: car indices by points total, highest first; equal totals keep the car order, so car 0
/// (the player) wins ties (GT2's `8005E5C0`).
pub fn standings(totals: &[i64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..totals.len()).collect();
    order.sort_by(|&a, &b| totals[b].cmp(&totals[a]));
    order
}

/// Car `car`'s standing, 1-based (0: not in the totals).
pub fn standing_of(totals: &[i64], car: usize) -> u32 {
    standings(totals).iter().position(|&c| c == car).map_or(0, |p| p as u32 + 1)
}

/// Whether a license is held: every test has a grade (GT2's rule, the `held_rule` `all_passed`). A grade is its
/// index, best first (0 gold); `None` is no result.
pub fn license_held(grades: &[Option<u32>]) -> bool {
    !grades.is_empty() && grades.iter().all(Option::is_some)
}

fn condition_met(condition: &str, grades: &[Option<u32>]) -> bool {
    let all_within = |worst: u32| !grades.is_empty() && grades.iter().all(|g| g.is_some_and(|g| g <= worst));
    match condition {
        "all_gold" => all_within(0),
        "all_silver" => all_within(1),
        "all_bronze" => all_within(2),
        "pass" => license_held(grades),
        _ => false,
    }
}

/// The prizes a license gives for a result: those whose condition is true of `after` and was not of `before`
/// (the tests' best grades, in the license's test order, before and after the result). A grade list that is not
/// one grade per test gives nothing.
pub fn license_prizes<'a>(license: &'a License, before: &[Option<u32>], after: &[Option<u32>]) -> Vec<&'a Prize> {
    if before.len() != license.tests.len() || after.len() != license.tests.len() {
        return Vec::new();
    }
    license
        .rewards
        .prizes
        .iter()
        .filter(|p| condition_met(&p.condition, after) && !condition_met(&p.condition, before))
        .collect()
}

#[cfg(test)]
mod tests;
