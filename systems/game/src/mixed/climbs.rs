//! The cars that cannot climb a course: no opponents there. Both figures are measured and shipped in
//! `data/climbs.tsv` (`tools/mixed-cars climbs` writes it; tab separated):
//!
//! ```text
//! version 1             of this format
//! tool mixed-cars 2     what measured it
//! car ID C M            how hard the car pulls away on the flat, m/s2, classic and modern (its weakest level); the weak ones only
//! course ID S           how steep the steepest 100 m of the course's main line are, percent; a nearly flat course is left out
//! ```
//!
//! A car or a course without a line is never a reason to leave a car out.

use std::collections::HashMap;

use ovol::models::records::event::Event;

use super::data::{Pool, Profile};
use super::{Drawn, Rival};

/// The shipped figures.
const FILE: &str = include_str!("../../data/climbs.tsv");

/// The format this build reads.
pub const VERSION: u32 = 1;

/// A car needs this much of what holds it back on the climb. (Under 1: it has its way into the climb, and the pull is measured with the
/// clutch slipping. Of 180 races with a weak car every one it got stuck in with the game's driver was under this)
const NEEDS: f64 = 0.75;

/// The figures, read.
#[derive(Clone, Debug, Default)]
pub struct Climbs {
    cars: HashMap<String, [f64; 2]>,
    courses: HashMap<String, f64>,
}

impl Climbs {
    /// The shipped file's (a build's own file always reads: a test holds it).
    pub fn shipped() -> Climbs {
        Climbs::parse(FILE).unwrap_or_else(|e| {
            crate::race::log(&format!("mixed fields: the climbs file: {e}"));
            Climbs::default()
        })
    }

    pub fn parse(text: &str) -> Result<Climbs, String> {
        let mut c = Climbs::default();
        let mut version = None;
        for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
            let bad = || format!("line {}: {line:?}", n + 1);
            let num = |x: &str| x.parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(bad);
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["version", v] => version = v.parse::<u32>().ok(),
                ["tool", ..] => {}
                ["car", id, classic, modern] => drop(c.cars.insert(id.into(), [num(classic)?, num(modern)?])),
                ["course", id, s] => drop(c.courses.insert(id.into(), num(s)?)),
                _ => return Err(bad()),
            }
        }
        match version {
            Some(VERSION) => Ok(c),
            v => Err(format!("version {v:?}: this build reads {VERSION}")),
        }
    }

    /// The course with the steepest climb of all.
    pub fn steepest(&self) -> &str {
        self.courses.iter().max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0))).map_or("", |c| c.0)
    }

    /// Whether car `id` gets up the steepest of `courses`.
    pub fn gets_up(&self, id: &str, courses: &[&str], p: Profile) -> bool {
        let Some(pull) = self.cars.get(id).map(|c| c[p as usize]) else { return true };
        // (a mod's course `<id>~<tag>` with no line of its own climbs as the course it was made from)
        let of = |c: &&str| self.courses.get(*c).or_else(|| self.courses.get(c.split('~').next().unwrap_or(c)));
        let steepest = courses.iter().filter_map(of).copied().fold(0.0, f64::max);
        pull >= NEEDS * computer_driver::grip::G * steepest / 100.0
    }
}

/// Every course a race of `e` may be on (a championship keeps its field).
pub fn courses_of(e: &Event) -> Vec<&str> {
    e.races.iter().flat_map(|r| r.course.iter().chain(&r.courses)).map(String::as_str).collect()
}

/// The pool without the cars that do not get up `courses` (with no pace they are no opponents, and the others keep their places).
pub fn without(pool: &Pool, courses: &[&str], p: Profile) -> Pool {
    let mut pool = pool.clone();
    for k in 0..pool.cars.len() {
        if !pool.climbs.gets_up(&pool.cars[k].id, courses, p) {
            pool.cars[k].pace[p as usize] = None;
        }
    }
    pool
}

/// `draw`'s field; where it has a car that does not get up `courses`, the one it draws from the pool without those (where that gives none,
/// the first). So a field without such a car is the one it always was.
pub fn drawn(pool: &Pool, courses: &[&str], p: Profile, mut draw: impl FnMut(&Pool) -> Result<Drawn, String>) -> Result<Drawn, String> {
    let first = draw(pool)?;
    if first.field.iter().all(|r| if let Rival::Car { id, .. } = r { pool.climbs.gets_up(id, courses, p) } else { true }) {
        return Ok(first);
    }
    match draw(&without(pool, courses, p)) {
        Ok(d) if d.field.len() >= first.field.len() => Ok(d),
        _ => Ok(first),
    }
}

#[cfg(test)]
mod tests;
