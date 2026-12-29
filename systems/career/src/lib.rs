//! The career's rules over the generic career records (`ovol`'s `Event`, `License`, `Rewards`, `Prize`), pure and
//! title-neutral (the Rules strategy).
//!
//! * [`payout`]: what a result pays: money by place, series points, the series bonus, the prize candidates and the
//!   pick among them, a license's prizes, championship standings, the credit add.
//! * [`entry`]: who may enter an event and who may take a license's tests.
//! * [`award`]: the prize car of a set of races.
//! * [`days`]: which starts cost a day.
//! * [`license`]: the grade of a license test's run and what is kept of it.
//! * [`parts`]: graded parts: brands, modifiers, serial numbers and rolls.
//!
//! Nothing here holds state, reads a file or draws a random number. A pick takes its draw as an argument
//! ([`payout::pick`]): the caller owns the generator (the career's seed and counter, kept in the save and in a
//! recording's start file), so the same career and the same recording always give the same prize.
//!
//! The records hold each title's values raw. What this crate reads of them is listed on each function; the
//! parameter names are these (`scale`, `power_max`, `drivetrain`,
//! `aspiration`, `tuning`, `tires`, `cars`, `requires_place`). A title whose rules need more adds names there and
//! a branch here; an unknown name is never guessed at ([`entry::unknown_rules`]).
#![forbid(unsafe_code)]

pub mod award;
pub mod days;
pub mod entry;
pub mod license;
pub mod parts;
pub mod payout;

use ovol::models::records::event::Param;
use ovol::models::records::value::Value;

/// The value of the parameter `name`, if the list has it.
pub fn param<'a>(params: &'a [Param], name: &str) -> Option<&'a Value> {
    params.iter().find(|p| p.name == name).map(|p| &p.value)
}

/// A whole-number parameter.
pub fn param_int(params: &[Param], name: &str) -> Option<i64> {
    match param(params, name)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

/// A text parameter.
pub fn param_text<'a>(params: &'a [Param], name: &str) -> Option<&'a str> {
    match param(params, name)? {
        Value::Text(v) => Some(v),
        _ => None,
    }
}
