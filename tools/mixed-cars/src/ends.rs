//! Every installed course's dead ends: a race loaded on it with the AI driving, and cars put past
//! its two ends and far beside it, on both physics. What is looked for is a race that stops the game: a panic, a loop that
//! does not end, a place that is no number.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use game::events::book::Book;
use game::events::programs::Programs;
use game::mixed::data::Profile;
use game::race::{DriveRequest, RaceMode, RaceSession};
use classic_core::units::{CourseDistanceQ, PhysLen};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use ovol::models::records::event::EventKind;
use physics::{DriverInput, PhysicsModel};

use crate::titles::controls;
use crate::{Ctx, Res};

/// What one run does with the course.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Plan {
    /// A Single Race of six cars, the player's driven by the AI too.
    Race,
    /// A time trial, the player on the throttle with hands off the wheel.
    Solo,
    /// A free drive, the car put past each end and beside the road, on the throttle.
    SoloOut,
    /// As `SoloOut` with all the cars of a race, the AI driving.
    RaceOut,
    /// An opponent put back on its line every few meters round the course, as one that stands for 15 s is.
    Back,
}

const PLANS: [Plan; 5] = [Plan::Race, Plan::Solo, Plan::SoloOut, Plan::RaceOut, Plan::Back];
/// How many places round the course `Back` tries, and the most the car may stand from its spot, meters.
const SPOTS: i64 = 200;
const OFF_M: f64 = 30.0;
/// The longest a run may take before it counts as hung, seconds of the clock on the wall.
const HUNG_S: u64 = 30;
const CAR: &str = "gt2-dvpgn";
/// Physics lengths to the meter.
const PL: f64 = 4096.0;

/// The installed courses' IDs, all of them or those with one of `words`.
pub fn ids(c: &Ctx, words: &str) -> Res<Vec<String>> {
    let mut ids: Vec<String> = Vec::new();
    for r in &c.roots {
        let o = Ovol::open(r).map_err(|e| format!("{}: {e}", r.display()))?;
        let key = Key { id: CATALOG_ID.into(), kind: Kind::Catalog.tag(), sub: 0 };
        for (_, cat) in o.read_each::<Catalog>(&key) {
            ids.extend(cat.map_err(|e| e.to_string())?.courses.into_iter().map(|l| l.id));
        }
    }
    ids.sort();
    ids.dedup();
    ids.retain(|id| words == "all" || words.split(',').any(|w| id.contains(w)));
    Ok(ids)
}

/// Where the game itself offers each course: Arcade's list, the events and leagues, the license tests, GT Auto's
/// Machine Test.
fn offered(c: &Ctx) -> Res<BTreeMap<String, BTreeSet<&'static str>>> {
    let mut m: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    let mut add = |id: &str, w| {
        let id = if id.starts_with("gt") { id.to_string() } else { format!("gt2-{}", id.to_ascii_lowercase()) };
        m.entry(id).or_default().insert(w);
    };
    for k in &game::arcade::Arcade::read(&c.roots).courses {
        add(&k.id, "Arcade");
    }
    let book = Book::with(&c.roots, &Programs::default());
    for e in &book.events {
        let w = match e.id.to_ascii_lowercase() {
            id if id.starts_with("gtl-") => "leagues",
            id if ["-g400", "-g1000", "-gmax"].iter().any(|t| id.ends_with(t)) => "Machine Test",
            _ if e.kind == EventKind::LicenseTest => "licenses",
            _ => "events",
        };
        e.races.iter().flat_map(|r| r.course.iter().chain(&r.courses)).for_each(|id| add(id, w));
    }
    for d in &c.data.demos {
        add(&c.data.demo_race(d).map_err(|e| e.0)?.course_stem, "licenses");
    }
    Ok(m)
}

/// The course's loose ends: the link of its section chain whose planes lie furthest apart for the distance between them, as
/// (the last section before the gap, the first after it), and that gap in meters.
fn loose_ends(co: &course::Course) -> (usize, usize, f64) {
    let gap = |k: usize| {
        let (a, b) = (&co.sections[k], &co.sections[usize::from(co.sections[k].next) % co.sections.len()]);
        (0..3).map(|i| ((f64::from(a.plane_point[i]) - f64::from(b.plane_point[i])) / 65536.0).powi(2)).sum::<f64>().sqrt()
    };
    let k = (0..co.sections.len()).max_by(|&a, &b| gap(a).total_cmp(&gap(b))).unwrap_or(0);
    (k, usize::from(co.sections[k].next), gap(k))
}

/// The places a car is put: past the end, past the start and beside the road, near and far. The place (meters along the way
/// out, meters aside), the section it is from and which way it faces.
fn places(co: &course::Course) -> Vec<(usize, f64, f64)> {
    let (last, first, _) = loose_ends(co);
    let mut v = Vec::new();
    for far in [5.0, 60.0, 400.0, 1500.0, 6000.0] {
        v.push((last, far, 0.0));
        v.push((first, -far, 0.0));
    }
    for aside in [40.0, 700.0] {
        v.extend([(first, 0.0, aside), (first, 0.0, -aside)]);
    }
    v
}

/// Car `i` put `along` and `aside` meters from section `k`'s start plane, facing away from it at 50 m/s.
fn put(s: &mut RaceSession, i: usize, (k, along, aside): (usize, f64, f64)) {
    let w = s.model.world_mut();
    let Some(co) = w.race.course.clone() else { return };
    let sec = &co.sections[k];
    // (the physics frame: the course's x, its z turned round)
    let n = [f64::from(sec.plane_normal[0]) / 4096.0, -f64::from(sec.plane_normal[2]) / 4096.0];
    let l = n[0].hypot(n[1]).max(1e-9);
    let n = [n[0] / l, n[1] / l];
    let at = [f64::from(sec.plane_point[0]) / 65536.0, -f64::from(sec.plane_point[2]) / 65536.0];
    let side = i as f64 * 5.0 + aside;
    let p = [at[0] + n[0] * along + n[1] * side, at[1] + n[1] * along - n[0] * side];
    let out = if along < 0.0 { -1.0 } else { 1.0 };
    let b = &mut w.cars.body.rows[i];
    (b.position.x, b.position.y) = (PhysLen((p[0] * PL) as i32), PhysLen((p[1] * PL) as i32));
    b.position.z = PhysLen(sec.plane_point[1] / 16 + 4096);
    b.previous_position_xz = [b.position.x, b.position.y];
    // (the car faces (-sin h, cos h))
    b.heading.0 = ((-n[0] * out).atan2(n[1] * out) / std::f64::consts::TAU * 4096.0).round() as i16 & 4095;
    b.velocity.x.0 = (n[0] * out * 50.0 * PL) as i32;
    b.velocity.y.0 = (n[1] * out * 50.0 * PL) as i32;
    b.speed.0 = (50.0 * PL) as i32;
}

/// Runs `seconds` of the race; the fastest car 0 went, m/s.
fn ticks(s: &mut RaceSession, seconds: u32, input: DriverInput) -> Res<f64> {
    let mut fast = 0f64;
    for _ in 0..seconds * 30 {
        s.model.tick(&[input]);
        if let Some(k) = s.model.cars().iter().position(|c| !c.speed.is_finite() || c.position.iter().any(|x| !x.is_finite())) {
            return Err(format!("car {k} is nowhere"));
        }
        fast = fast.max(s.model.cars()[0].speed);
    }
    Ok(fast)
}

/// Opponent 1 put back from [`SPOTS`] places round the course, by what was wrong with it then.
pub struct Backs {
    pub times: u64,
    /// The places (Q16 m) where its course distance is then not the spot's, and that distance.
    pub elsewhere: Vec<(i32, i32)>,
    /// The places where there is no road under it.
    pub no_road: Vec<i32>,
}

/// [`Backs`] of a race under way. None: nobody is put back here. Not past an open course's finish, where nobody
/// is put back.
pub fn back(s: &mut RaceSession) -> Res<Option<Backs>> {
    let w = s.model.world();
    if w.race.modern.is_none() && w.race.own_ai.is_none() {
        return Ok(None);
    }
    let (len, n) = (i64::from(w.race.timing.length.0), w.race.course.as_deref().map_or(0, |c| c.sections.len()));
    let (round, lines) = (!w.race.timing.point_to_point, &w.race.timing.sector_lines);
    // (an open course's cars start behind its line, at the end of its length)
    let finish = if round { len } else { lines.last().map_or(len, |l| i64::from(l.0)) };
    let first = s.model.ai_resets();
    let mut b = Backs { times: 0, elsewhere: Vec::new(), no_road: Vec::new() };
    for k in 0..SPOTS {
        let d = (len * (2 * k + 1) / (2 * SPOTS)) as i32;
        if (finish..len - (100 << 16)).contains(&i64::from(d)) {
            continue;
        }
        s.model.world_mut().cars.progress.rows[1].distance = CourseDistanceQ(d);
        crate::rescue::run_out(s.model.world_mut(), 1);
        let was = s.model.ai_resets();
        s.model.tick(&[DriverInput::default()]);
        if s.model.ai_resets() == was {
            continue;
        }
        let w = s.model.world();
        let (at, hint) = (w.cars.progress.rows[1].distance.0, w.cars.ground.rows[1].section_hint as u16);
        if usize::from(hint) >= n {
            return Err(format!("put back from {:.0} m on section {hint} of {n}", f64::from(d) / 65536.0));
        }
        // (15 m behind, up to 60 more where a car is near, and not behind the line; round the photo stages' loops, less
        // than 150 m, that is more than half of the way, and what is left of it)
        let by = i64::from(d) - i64::from(at);
        let by = if round { (by + (30 << 16)).rem_euclid(len) - (30 << 16) } else { by } as f64 / 65536.0;
        if !(-OFF_M..=75.0 + OFF_M).contains(&by) {
            b.elsewhere.push((d, at));
        }
        if on_no_road(w, 1) {
            b.no_road.push(d);
        }
    }
    b.times = s.model.ai_resets() - first;
    Ok(Some(b))
}

/// Whether car `i` was put on GT2's "no road" height, 524 km under the course.
pub fn on_no_road(w: &profile_classic::world::World<classic_core::units::Classic>, i: usize) -> bool {
    (f64::from(w.cars.body.rows[i].position.z.0) / PL).abs() > 1e5
}

/// One run: what it has to say.
fn run(c: &Ctx, id: &str, p: Profile, plan: Plan) -> Res<String> {
    let raced = !matches!(plan, Plan::Solo | Plan::SoloOut);
    let req = DriveRequest {
        course: Some(id.trim_start_matches("gt2-").to_string()),
        car: Some(CAR.into()),
        mode: match raced {
            true => RaceMode::Single { laps: 2, level: race::field::Level::Normal, seed: 1 },
            false if plan == Plan::Solo => RaceMode::TimeTrial,
            false => RaceMode::Free,
        },
        ..DriveRequest::default()
    };
    let mut s = match c.race(&req, &controls(p, false)) {
        Ok(s) => s,
        Err(e) => return Ok(format!("not offered: {e}")),
    };
    let go = DriverInput { throttle: 1.0, ..Default::default() };
    s.model.set_autopilot(raced);
    let mut fast = 0f64;
    match plan {
        Plan::Back => {}
        Plan::Race | Plan::Solo => fast = ticks(&mut s, 30, go)?,
        Plan::SoloOut | Plan::RaceOut => {
            // (past the start's hold)
            ticks(&mut s, 5, go)?;
            let co = s.model.world().race.course.clone().ok_or("no course")?;
            let cars = if raced { s.model.cars().len() } else { 1 };
            for at in places(&co) {
                (0..cars).for_each(|i| put(&mut s, i, at));
                fast = fast.max(ticks(&mut s, 3, go).map_err(|e| format!("{at:?}: {e}"))?);
            }
        }
    }
    let mut backs = String::new();
    if plan == Plan::Back {
        ticks(&mut s, 12, go)?;
        backs = match back(&mut s)? {
            Some(b) => {
                let m = |d: i32| f64::from(d) / 65536.0;
                let off: String = b.elsewhere.iter().map(|&(d, at)| format!("; {:.0} m: {:.0} m", m(d), m(at))).collect();
                let none: String = b.no_road.iter().map(|&d| format!("; {:.0} m: no road", m(d))).collect();
                let (n, o) = (b.elsewhere.len(), b.no_road.len());
                format!(", {} put back, {n} of them with another place's distance, {o} on no road{off}{none}", b.times)
            }
            None => ", nobody is put back".into(),
        };
    }
    let w = s.model.world();
    let d = w.cars.progress.rows[0].distance.0;
    let co = w.race.course.as_deref().ok_or("no course")?;
    let nodes: Vec<String> = w.race.ai_lines.lines.iter().map(|l| l.as_ref().map_or("-".into(), |l| l.count.to_string())).collect();
    Ok(format!(
        "ok, at {:.0} of {:.0} m, {:.0} km/h at most, {} sections, loose by {:.0} m, {}, line nodes {}{}",
        f64::from(d) / 65536.0,
        f64::from(co.length) / 65536.0,
        fast * 3.6,
        co.sections.len(),
        loose_ends(co).2,
        if co.point_to_point { "open" } else { "round" },
        nodes.join(" "),
        backs
    ))
}

/// `mixed-cars ends OUT.tsv WORDS`: the courses with one of WORDS (with commas; `all`) in their ID.
pub fn ends(c: Ctx, out: &Path, words: &str) -> Res<()> {
    // (a run that hangs cannot be stopped: it keeps its thread, and the context, until the tool ends)
    let c: &'static Ctx = Box::leak(Box::new(c));
    let mut work = Vec::new();
    for id in ids(c, words)? {
        work.extend(PLANS.iter().flat_map(|plan| Profile::ALL.map(|p| (id.clone(), p, *plan))));
    }
    std::panic::set_hook(Box::new(|i| {
        let at = i.location().map_or(String::new(), |l| format!("{}:{}", l.file(), l.line()));
        LAST.with(|l| *l.borrow_mut() = at);
    }));
    let hung = Mutex::new(BTreeSet::new());
    let rows = c.each(&work, |_, (id, p, plan)| -> String {
        // (one thread lost to a course is enough)
        if hung.lock().is_ok_and(|h| h.contains(id)) {
            return "not run: it hung before".into();
        }
        let key = id.clone();
        let (tx, rx) = mpsc::channel();
        let (id, p, plan) = (id.clone(), *p, *plan);
        std::thread::spawn(move || {
            let r = catch_unwind(AssertUnwindSafe(|| run(c, &id, p, plan)));
            let _ = tx.send(match r {
                Ok(Ok(t)) => t,
                Ok(Err(e)) => format!("WRONG: {e}"),
                Err(e) => {
                    let m = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
                    format!("PANIC at {}: {}", LAST.with(|l| l.borrow().clone()), m.unwrap_or_default())
                }
            });
        });
        rx.recv_timeout(Duration::from_secs(HUNG_S)).unwrap_or_else(|_| {
            if let Ok(mut h) = hung.lock() {
                h.insert(key);
            }
            "HUNG".into()
        })
    })?;
    let mut t = String::from("course\toffered_in\tplan\tphysics\tresult\n");
    let shown = offered(c)?;
    let mut sum: BTreeMap<_, u32> = BTreeMap::new();
    let at = |id: &String| shown.get(id).map_or("-".into(), |w| w.iter().copied().collect::<Vec<_>>().join(", "));
    for ((id, p, plan), r) in work.iter().zip(rows) {
        let word = r.split([',', ':']).next().unwrap_or_default().split(" at ").next().unwrap_or_default().to_string();
        if !matches!(word.as_str(), "ok" | "not offered") {
            println!("{id} {plan:?} {}: {r}", p.name());
        }
        *sum.entry((id[..3].to_string(), format!("{plan:?}"), p.name(), word)).or_insert(0) += 1;
        let _ = writeln!(t, "{id}\t{}\t{plan:?}\t{}\t{r}", at(id), p.name());
    }
    for ((title, plan, p, word), n) in sum {
        println!("{title} {plan} {p}: {n} {word}");
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

thread_local! {
    /// Where this thread's last panic was.
    static LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

