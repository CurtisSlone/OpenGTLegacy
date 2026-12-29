//! A race in the middle written down, and the same race built again taken up from there.
//! What is kept is named field by field at each type (`keep!`, [`engine_storage::keep`]). The course, the cars'
//! specs, the lines and the tables are built again as at a start, and the saved race says whether they are still
//! the ones it was driven on.

mod down;

use crate::RaceParts;
use engine_storage::keep::{In, Keep, Out, Shape, Why, get_each};

use profile_classic::ai::lines::AiLines;
use profile_classic::components::race::AiState;
use profile_classic::course::Course;
use profile_classic::session::Runner;
use profile_classic::world::{Cars, Race, World};
use crate::model::Physics;
use classic_core::units::Classic;

/// Raised by hand when a kept field keeps its name and type but comes to mean something else: a unit, a counter's range.
pub const STATE: u16 = 1;

/// Why a saved race is not taken up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum No {
    /// The bytes cannot be read.
    Broken(String),
    /// They can, and are of another race than the one built: what of it has changed.
    Other(String),
}

impl std::fmt::Display for No {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            No::Broken(why) => write!(f, "it cannot be read ({why})"),
            No::Other(why) => write!(f, "it is of another version ({why})"),
        }
    }
}

/// What the saved race and this build did not have in common, for the log: the race is exact all the same.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    /// Kept by this build and not in the save: as a race begins with them.
    pub lacks: Vec<String>,
    /// In the save and not known to this build.
    pub unknown: Vec<String>,
}

const TOP: &[&str] = &["course", "length", "specs", "modern_physics", "own_drivers", "state"];
const PARTS: &[&str] = &["cars", "race", "tick", "runner", "modern", "drivers", "seen"];

/// A race's world and frame runner, held apart from the model while a save is read into them.
#[derive(Clone)]
struct Held {
    world: World<Classic>,
    runner: Runner,
}

impl Held {
    fn of(p: &Physics) -> Held {
        Held { world: p.world().clone(), runner: p.runner().clone() }
    }

    /// Puts the world and the runner into `p`.
    fn into(self, p: &mut Physics) {
        let (world, runner) = p.parts_mut();
        (*world, *runner) = (self.world, self.runner);
    }
}

/// The state's fields, in the order of [`PARTS`].
struct State<'a>(&'a World<Classic>, &'a Runner);

impl State<'_> {
    fn put(&self, o: &mut Out) {
        let (w, r) = (self.0, &self.0.race);
        o.fields(4 + u16::from(r.modern.is_some()) + 2 * u16::from(r.drivers.is_some()));
        o.field(PARTS[0], &w.cars);
        o.field(PARTS[1], r);
        o.field(PARTS[2], &w.tick);
        o.field(PARTS[3], self.1);
        if let Some(m) = r.modern() {
            o.field(PARTS[4], m);
        }
        if let Some(d) = r.drivers.as_deref() {
            d.keep(PARTS[5], PARTS[6], o);
        }
    }
}

fn get_state(m: &mut Held, i: &mut In<'_>) -> Result<(), Why> {
    let w = &mut m.world;
    i.fields(PARTS, &mut |k, i| match k {
        0 => w.cars.get(i),
        1 => w.race.get(i),
        2 => w.tick.get(i),
        3 => m.runner.get(i),
        4 => match w.race.modern_mut() {
            Some(p) => p.get(i),
            None => Err(i.other_kind()),
        },
        _ => {
            let Some(d) = w.race.drivers.as_deref_mut() else { return Err(i.other_kind()) };
            d.take_up(k == 6, i)
        }
    })
}

/// What a car is driven over, as one number: another one says that a saved place or distance means something else now. A fixed
/// list, so that a new field of the course does not change it.
pub fn course_mark(c: &Course, lines: &AiLines) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut n = |v: i64| {
        for b in v.to_le_bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    };
    n(c.length.into());
    n(c.sections.len() as i64);
    c.splits.iter().for_each(|s| n((*s).into()));
    for s in &c.sections {
        s.plane_point.iter().chain(&s.centre).for_each(|v| n((*v).into()));
        s.plane_normal.iter().for_each(|v| n((*v).into()));
        n(s.distance.into());
        n(s.vertices.len() as i64);
        s.vertices.iter().for_each(|v| [v.x, v.y, v.z].into_iter().for_each(|v| n(v.into())));
        n(s.walls.len() as i64);
        s.walls.iter().for_each(|w| [w.a.into(), w.b.into(), w.normal[0].into(), w.normal[1].into()].into_iter().for_each(&mut n));
    }
    for (k, l) in lines.lines.iter().enumerate() {
        for a in l.iter().flat_map(|l| &l.nodes) {
            [k as i64, a.kind.code().into(), a.x.0.into(), a.z.0.into(), a.distance.0.into(), a.section.into()].into_iter().for_each(&mut n);
        }
    }
    if let Some(p) = &c.pit_nodes {
        p.at.iter().flatten().for_each(|(s, d)| [i64::from(*s), (*d).into()].into_iter().for_each(&mut n));
        p.slower.iter().for_each(|v| n((*v).into()));
    }
    h
}

fn mark_of(w: &World<Classic>) -> u64 {
    w.race.course.as_deref().map_or(0, |c| course_mark(c, &w.race.ai_lines))
}

/// Every place in a list that the state names is there.
fn sound(w: &World<Classic>) -> bool {
    let (n, r) = (w.car_count(), &w.race);
    let sections = r.course.as_deref().map_or(0, |c| c.sections.len());
    let pairs = [r.pairs.boxes.len(), r.pairs.fraction.len(), r.pairs.corner.len(), r.pairs.side.len()];
    let each = n * n.saturating_sub(1);
    let order = &r.order;
    order.order.len() == n
        && order.place.len() == n
        && order.order.iter().all(|c| usize::from(c.0) < n)
        && order.place.iter().all(|p| usize::from(p.0.get()) <= n)
        && [0, n].contains(&order.unranked.len())
        && (r.pairs.cars == n && pairs.iter().all(|k| *k == each) || r.pairs.cars == 0 && pairs.iter().all(|k| *k == 0))
        && r.modern().is_none_or(|m| m.has_cars(n))
        && r.drivers.as_deref().is_none_or(|d| d.sound())
        && w.cars.ground.rows.iter().all(|g| usize::try_from(g.section_hint).is_ok_and(|s| s < sections.max(1)))
}

impl Physics {
    /// The race as it is between two ticks. None: one that cannot be taken up again, with a ghost or with several players.
    pub fn keep(&self) -> Option<Vec<u8>> {
        let w = self.world();
        let ghosts = w.cars.entrant.rows.iter().any(|e| e.ghost);
        // (modern takes the cars over on its first tick)
        let begun = w.race.modern().is_none_or(|m| m.has_cars(w.car_count()));
        if ghosts || w.race.split.players > 1 || !w.race.sub.first() || !begun {
            return None;
        }
        let mut o = Out::default();
        o.fields(TOP.len() as u16);
        o.field(TOP[0], &mark_of(w));
        o.field(TOP[1], &w.race.course.as_deref().map_or(0, |c| c.length));
        o.each(TOP[2], &w.cars.spec.rows);
        o.field(TOP[3], &w.race.modern.is_some());
        o.field(TOP[4], &w.race.drivers.is_some());
        o.begin(TOP[5]);
        State(w, self.runner()).put(&mut o);
        let mut b = STATE.to_le_bytes().to_vec();
        b.extend(o.bytes());
        Some(b)
    }

    /// Takes the race up where `b` ([`Physics::keep`]) left it: this is the same race, just built. On a `No` it is as it was.
    pub fn take_up(&mut self, b: &[u8]) -> Result<Notes, No> {
        let broken = |w: Why| match w {
            Why::Kind(at) => No::Other(format!("{at} was of another kind")),
            w => No::Broken(w.to_string()),
        };
        let (state, b) = b.split_first_chunk::<2>().ok_or(No::Broken("it is empty".into()))?;
        if u16::from_le_bytes(*state) != STATE {
            return Err(No::Other(format!("its state is version {}, this build's is {STATE}", u16::from_le_bytes(*state))));
        }
        let mut m = Held::of(self);
        let n = m.world.car_count();
        if m.world.race.modern().is_some_and(|p| p.cars.len() != n) {
            modern_core::setup::init(&mut m.world);
        }
        let built = m.world.cars.spec.rows.clone();
        let (mut specs, mut mark, mut length) = (built.clone(), 0u64, 0i32);
        let (mut modern, mut drivers) = (false, false);
        let mut i = In::new(b).map_err(broken)?;
        // (the parts that say whether it is this race come before the state)
        let mut other = None;
        let read = i.fields(TOP, &mut |k, i| match k {
            0 => mark.get(i),
            1 => length.get(i),
            2 => get_each(&mut specs, i),
            3 => modern.get(i),
            4 => drivers.get(i),
            _ => {
                let r = &m.world.race;
                other = if mark != mark_of(&m.world) {
                    Some("the course has changed")
                } else if specs != built {
                    Some("a car has changed")
                } else if modern != r.modern.is_some() || drivers != r.drivers.is_some() {
                    Some("its physics or its drivers have changed")
                } else {
                    None
                };
                match other {
                    Some(_) => Err(i.other_kind()),
                    None => get_state(&mut m, i),
                }
            }
        });
        if let Some(why) = other {
            return Err(No::Other(why.into()));
        }
        read.and_then(|()| i.end()).map_err(broken)?;
        // (GT2's physics has no modern part, and its driver no hands)
        let (no_modern, no_drivers) = (m.world.race.modern.is_none(), m.world.race.drivers.is_none());
        i.lacks.retain(|l| !(no_modern && l == "state.modern" || no_drivers && (l == "state.drivers" || l == "state.seen")));
        if !sound(&m.world) {
            return Err(No::Broken("its parts do not fit".into()));
        }
        m.world.race.rolling = None;
        m.world.events = Default::default();
        m.into(self);
        Ok(Notes { lacks: i.lacks, unknown: i.unknown })
    }
}

/// Every kept type's fields and their kinds, a line each, sorted by type: what a save of this build is made of.
/// The game's own drivers list theirs themselves (the `computer-driver` crate).
pub fn shape() -> Vec<String> {
    let mut s = Shape::default();
    Cars::<Classic>::shape(&mut s);
    Race::<Classic>::shape(&mut s);
    AiState::<Classic>::shape(&mut s);
    Runner::shape(&mut s);
    modern_core::state::ModernPhysics::shape(&mut s);
    profile_classic::components::spec::CarSpec::<Classic>::shape(&mut s);
    let names = TOP.iter().map(|n| format!("Save.{n}")).chain(PARTS.iter().map(|n| format!("State.{n}")));
    names.chain(s.lines.into_values().flatten()).collect()
}

#[cfg(test)]
mod tests;
