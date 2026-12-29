//! Races of more than six cars and rolling starts, driven by the AI: what they cost, and what goes wrong in them.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use game::race::{DriveRequest, RaceMode, RaceSession};
use classic_core::units::Classic;
use physics::PhysicsModel;
use profile_classic::world::World;

use crate::drivers::profile;
use crate::limits::{car_request, named};
use crate::titles::controls;
use crate::{Ctx, Res};

/// Two cars in touch again after this many seconds is another contact.
const APART_S: f64 = 1.0;

fn m(v: i32) -> f64 {
    f64::from(v) / 4096.0
}

fn speed(w: &World<Classic>, i: usize) -> f64 {
    m(w.cars.body.rows[i].speed.0)
}

/// How far car `i` has come, m, from the line on its first lap.
fn far(w: &World<Classic>, i: usize) -> f64 {
    let length = f64::from(w.race.timing.length.0) / 65536.0;
    let l = &w.cars.laps.rows[i];
    let d = f64::from(w.cars.progress.rows[i].distance.0) / 65536.0;
    if l.lap <= 0 && d < length / 2.0 { d } else { f64::from(l.lap - i16::from(l.backward_over_line) - 1) * length + d }
}

/// What the start was like.
#[derive(Default)]
struct Start {
    /// A rolling start's speed, the least and the most a held car had, m/s.
    kmh: i32,
    held: [f64; 2],
    /// Cars that passed another before the line.
    passed: u32,
    /// Ticks a held car touched a wall or another car.
    touches: u32,
    /// The closest two cars came before the line, m.
    near: f64,
    /// The most a driven wheel ran ahead of its car in the second after the line, and the hardest speed change in a tick, m/s2.
    spin: f64,
    jolt: f64,
    /// When the last was over the line, race clock, s.
    over: f64,
    /// Where the spin and the jolt were.
    spun: String,
    jolted: String,
}

/// Race `s` to its end, at most `minutes`; its line of the table.
fn drive(s: &mut RaceSession, minutes: f64) -> String {
    s.model.set_autopilot(true);
    let own = s.model.world().race.drivers.is_some();
    let n = s.model.cars().len();
    let mut st = Start { held: [f64::MAX, 0.0], near: f64::MAX, ..Start::default() };
    st.kmh = s.model.world().race.rolling.as_ref().map_or(0, |r| r.file.kmh);
    let mut touched: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let (mut contacts, mut ticks, mut spent, mut since, mut still) = (0u32, 0u32, 0.0f64, vec![None::<f64>; n], vec![0.0f64; n]);
    let mut stood_at = vec![0.0f64; n];
    let mut was: Vec<f64> = (0..n).map(|i| speed(s.model.world(), i)).collect();
    let (mut first, mut wait, mut last) = (0.0f64, 0u32, 0.0f64);
    let mut far_was: Vec<f64> = (0..n).map(|i| far(s.model.world(), i)).collect();
    while s.model.race().clock < minutes * 60.0 && wait < 30 * 120 {
        let from = std::time::Instant::now();
        s.model.tick(&[physics::DriverInput::default()]);
        let t = from.elapsed().as_secs_f64();
        let clock = s.model.race().clock;
        let dt = clock - last;
        last = clock;
        if clock == 0.0 {
            wait += 1;
        } else {
            (spent, ticks, first) = (spent + t, ticks + 1, if ticks == 0 { t } else { first });
        }
        let w = s.model.world();
        let now: Vec<f64> = (0..n).map(|i| speed(w, i)).collect();
        let at: Vec<f64> = (0..n).map(|i| far(w, i)).collect();
        for i in 0..n {
            let place = |after: f64| {
                let (gear, c) = (w.cars.powertrain.rows[i].gear, &w.cars.contacts.rows[i]);
                format!("car {i} {after:.2} s after the line, {:.0} km/h, gear {gear}, car {} wall {}", now[i] * 3.6, c.car, c.wall)
            };
            if w.race.rolling.as_ref().is_some_and(|r| r.holds(i)) && w.cars.laps.rows[i].lap < 1 {
                st.held = [st.held[0].min(now[i]), st.held[1].max(now[i])];
                for j in (0..n).filter(|j| *j != i) {
                    st.passed += u32::from((at[i] > at[j]) && (far_was[i] < far_was[j]));
                    let (a, b) = (&w.cars.body.rows[i].position, &w.cars.body.rows[j].position);
                    st.near = st.near.min(m(a.x.0 - b.x.0).hypot(m(a.y.0 - b.y.0)));
                }
                let c = &w.cars.contacts.rows[i];
                st.touches += u32::from(c.wall || c.car);
                let jolt = (now[i] - was[i]).abs() * 30.0;
                if jolt > st.jolt {
                    (st.jolt, st.jolted) = (jolt, place(-1.0));
                }
            } else if st.kmh > 0 {
                let from = *since[i].get_or_insert(clock);
                st.over = st.over.max(from);
                if clock - from < 1.0 {
                    let fast = w.cars.wheel_spin.rows[i].spin_speed.0.iter().map(|v| m(v.0)).fold(0.0, f64::max);
                    if fast - now[i] > st.spin {
                        (st.spin, st.spun) = (fast - now[i], place(clock - from));
                    }
                    let jolt = (now[i] - was[i]).abs() * 30.0;
                    if jolt > st.jolt {
                        (st.jolt, st.jolted) = (jolt, place(clock - from));
                    }
                }
            }
            if st.kmh == 0 && w.cars.laps.rows[i].lap <= 1 && clock < 12.0 && (20.0..28.0).contains(&now[i]) {
                // (a standing race's, at the speeds of a rolling start: what the cars' power does by itself)
                let fast = w.cars.wheel_spin.rows[i].spin_speed.0.iter().map(|v| m(v.0)).fold(0.0, f64::max);
                if fast - now[i] > st.spin {
                    (st.spin, st.spun) = (fast - now[i], place(0.0));
                }
            }
            if now[i] < 1.5 && clock > 12.0 && w.cars.laps.rows[i].finish_time.is_none() {
                still[i] += dt;
                stood_at[i] = at[i];
            }
            for j in i + 1..n {
                let (a, b) = (&w.cars.body.rows[i].position, &w.cars.body.rows[j].position);
                if w.cars.contacts.rows[i].car && w.cars.contacts.rows[j].car && m(a.x.0 - b.x.0).hypot(m(a.y.0 - b.y.0)) < 6.0 {
                    let before = touched.insert((i, j), clock).unwrap_or(-9.0);
                    contacts += u32::from(clock - before > APART_S);
                }
            }
        }
        (was, far_was) = (now, at);
        let laps = &w.cars.laps.rows;
        let best = laps.iter().filter_map(|l| l.finish_time).map(|t| t.0).min();
        if laps.iter().all(|l| l.finish_time.is_some()) || best.is_some_and(|f| clock > f64::from(f) * 1.3e-3 + 30.0) {
            break;
        }
    }
    let w = s.model.world();
    let times: Vec<f64> = w.cars.laps.rows.iter().filter_map(|l| l.finish_time).map(|t| f64::from(t.0) / 1000.0).collect();
    let resets = s.model.ai_resets();
    let stood: Vec<String> = (0..n).filter(|i| still[*i] > 3.0).map(|i| {
        let (r, c, b) = (&w.cars.race_state.rows[i], &w.cars.contacts.rows[i], &w.cars.body.rows[i]);
        format!("car {i} {:.0} s at {:.0} m ({:?}, pit timer {}, pit lane {}, wall {}, x {:.1} z {:.1})", still[i], stood_at[i], r.state, r.pit_timer, w.cars.ground.rows[i].in_pit_lane, c.wall, m(b.position.x.0), m(b.position.y.0))
    }).collect();
    format!(
        "{n}\t{own}\t{}\t{contacts}\t{resets}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{}\t{:.1}\t{:.1}\t{}\t{}\t{:.1}\t{:.1}\t{:.0}\t{:.1}\t{}\t{}\t{}",
        times.len(),
        still.iter().filter(|s| **s > 3.0).count(),
        times.iter().copied().fold(f64::MAX, f64::min).min(9999.0),
        times.iter().copied().fold(0.0, f64::max),
        spent / f64::from(ticks.max(1)) * 1e6,
        first * 1e6,
        st.kmh,
        st.held[0].min(999.0) * 3.6,
        st.held[1] * 3.6,
        st.passed,
        st.touches,
        st.near.min(999.0),
        st.spin,
        st.jolt,
        st.over,
        st.spun,
        st.jolted,
        stood.join(", "),
    )
}

const HEAD: &str = "course\tlevel\tasked\tcars\town driver\tfinished\tcontacts\tput back\tstood over 3 s\tfirst s\tlast s\ttick us\tfirst tick us\trolls km/h\tleast km/h\tmost km/h\tpassed\ttouches\tnearest m\twheelspin m/s\tjolt m/s2\tlast over s\tspun\tjolted\tstood\tnotes\n";

/// Arcade races of `laps` laps on `courses` with `car`, for each of `sizes` (cars; 0: the standard grid) and `levels`.
#[allow(clippy::too_many_arguments)]
pub fn big(c: &Ctx, out: &Path, courses: &str, sizes: &str, levels: &str, laps: u8, car: &str, rolling: bool) -> Res<()> {
    let mut runs = Vec::new();
    for course in courses.split(',') {
        for l in named(levels)? {
            for n in sizes.split(',') {
                runs.push((course.to_string(), l, n.parse::<usize>().map_err(|e| format!("{n}: {e}"))?));
            }
        }
    }
    let rows = c.each(&runs, |_, (course, l, n)| {
        let run = || -> Res<String> {
            let mut k = controls(profile(*l), true);
            k.physics = profiles::choice(*l);
            let set = |k: &mut game::pad::Controls, key: &str, v: &str| k.testing.set(key, v).unwrap_or_else(|| Err(format!("no {key}")));
            if *n > 0 {
                set(&mut k, "debug-grid", &n.to_string())?;
            }
            if rolling {
                set(&mut k, "debug-start", "rolling")?;
            }
            let mode = RaceMode::Single { laps, level: race::field::Level::Normal, seed: 7 };
            let mut s = c.race(&DriveRequest { mode, ..car_request(c, car, course, false)? }, &k)?;
            let notes: Vec<String> = s.notes.iter().filter(|n| ["grid", "start", "room"].iter().any(|w| n.contains(w))).cloned().collect();
            Ok(format!("{}\t{}", drive(&mut s, 40.0), notes.join("; ")))
        };
        let row = run().unwrap_or_else(|e| format!("error: {e}"));
        println!("{course}\t{}\t{n}\t{row}", l.key());
        row
    })?;
    let mut text = HEAD.to_string();
    for ((course, l, n), row) in runs.iter().zip(rows) {
        let _ = writeln!(text, "{course}\t{}\t{n}\t{row}", l.key());
    }
    std::fs::write(out, text).map_err(|e| format!("{}: {e}", out.display()))
}
