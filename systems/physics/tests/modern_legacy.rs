//! The modern physics against the earlier port's on the same starts and inputs, from that port's reference files
//! (license demos and a scorecard).
//!
//! * `the_license_demos_on_modern_equal_legacy`: the 60 license demos on modern, every frame's row (car 0's modern
//!   state as f64 bits, its body and powertrain words, the license status) for the first 9,000 frames, the last
//!   frame's modern car, body and powertrain as text, and the result, time, frames and ticks: all equal.
//! * `the_scorecard_equals_legacy`: a scripted straight line (Machine Test 1000 m course) and two AI
//!   laps on grindel, laguna and speed for its seven cars, classic and modern, on the game's free drive set-up:
//!   every number equal to the bit.
//!
//! `cargo test --release -p physics --test modern_legacy -- --ignored --nocapture`. `GT2_INSTALLED`: the installed
//! OVol (default `~/.cache/gt-legacy/ovol/gt2`); `GT2_MODERN_REF`: the reference files (default
//! `~/.cache/gt-legacy/g4/legacy`, with `demos/` and `score/`).

use physics::RaceParts;
use std::fmt::Write as _;

use classic_core::units::Classic;
use ovol::io::Ovol;
use profile_classic::World;
use profile_classic::input::PadCommand;
use profile_classic::load::{self, ClassicData, RaceOptions};
use profile_classic::session::{self, FrameRecord, Runner};
use modern_core::state::ModernPhysics;

mod common;
use common::{car_code, var};

const RATE: u32 = 120;
const ROW_FRAMES: u32 = 9000;
const TICK: f64 = 2184.0 / 65536.0;

fn hx(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

/// One frame's row, in the reference files' form.
fn row(frame: u32, ticked: bool, w: &World<Classic>) -> String {
    let mut s = format!("{frame} {}", u8::from(ticked));
    if let Some(m) = w.race.modern()
        && let Some(c) = m.cars.first()
    {
        for v in c.pos.iter().chain(&c.vel) {
            let _ = write!(s, " {}", hx(*v));
        }
        for v in [
            c.heading,
            c.yaw_rate,
            c.pitch,
            c.roll,
            c.ground_pitch,
            c.ground_roll,
            c.engine_omega,
        ] {
            let _ = write!(s, " {}", hx(v));
        }
        for v in c.omega.iter().chain(&c.load) {
            let _ = write!(s, " {}", hx(*v));
        }
        let _ = write!(s, " g{} s{}", c.gear, m.steps);
    }
    let b = &w.cars.body.rows[0];
    let p = &w.cars.powertrain.rows[0];
    let _ = write!(
        s,
        " | {} {} {} {} {} {} {} {} {} {} | {:?}",
        b.position.x.0,
        b.position.y.0,
        b.position.z.0,
        b.heading.0,
        b.pitch.0,
        b.roll.0,
        b.speed.0,
        p.engine_speed.0,
        p.gear,
        w.cars.laps.rows[0].lap,
        w.cars.licence.rows[0],
    );
    s
}

fn end_text(w: &World<Classic>) -> String {
    let m = w.race.modern();
    format!(
        "modern car {:?}\nbody {:?}\npowertrain {:?}\nsteps {:?}\n",
        m.and_then(|m| m.cars.first()),
        w.cars.body.rows[0],
        w.cars.powertrain.rows[0],
        m.map(|m| m.steps)
    )
}

/// The defaults generation the reference files are made on. Later generations change the car on purpose, and a
/// recording keeps the generation it is made on.
const LEGACY_GENERATION: u8 = 10;

/// The modern car's fields the earlier port does not have, as they print when they do nothing (`shift_press`: one
/// press, one gear, generation 15; `heat`: the tires' heat, Master only).
const NEWER_FIELDS: [&str; 2] = [", shift_press: None", ", heat: None"];

fn select_modern(w: &mut World<Classic>) {
    let globals = modern_core::settings::ModernGlobals::generation(LEGACY_GENERATION);
    modern_core::state::select(w, Some(ModernPhysics::with_globals(RATE, 0, globals)));
}

#[test]
#[ignore = "needs the installed GT2 OVol and legacy-ref's modern output"]
fn the_license_demos_on_modern_equal_legacy() {
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    let refs = var("GT2_MODERN_REF", ".cache/gt-legacy/g4/legacy").join("demos");
    let summary = std::fs::read_to_string(refs.join("summary.tsv")).expect("legacy-ref's summary.tsv");
    let mut bad = Vec::new();
    let (mut n, mut rows_checked, mut passed) = (0, 0u64, 0);
    for d in &data.demos {
        let stem = d.file.trim_start_matches("license/").trim_end_matches(".lgf");
        let b = data.demo_race(d).expect("the demo's race");
        let course = load::read_course(&o, &b.course_stem).expect("the course");
        let mut w = load::build_world(&data.tables, &course, &b).expect("the world");
        select_modern(&mut w);
        let records: Vec<_> = d.inputs.iter().map(PadCommand::from).collect();
        let stream = session::demo_stream(&records);
        let mut r = Runner::new();
        let mut rows = String::new();
        let mut next = 0;
        loop {
            let rec = match stream.get(next) {
                Some(f) => {
                    next += 1;
                    *f
                }
                None => r.idle(&w),
            };
            let st = r.frame(&mut w, rec);
            if r.frames <= ROW_FRAMES {
                rows.push_str(&row(r.frames, st.outcome.ticked, &w));
                rows.push('\n');
            }
            if st.done {
                break;
            }
        }
        let res = &w.race.result;
        let line = format!(
            "{stem}\t{}\t{}\t{}\t{}",
            res.licence_result,
            res.licence_time.map_or(-1, |t| i64::from(t.0)),
            r.frames,
            r.ticks
        );
        if !summary.lines().any(|l| l == line) {
            bad.push(format!("{stem}: ours {line:?}, not in legacy's summary"));
        }
        if res.licence_result == 1 {
            passed += 1;
        }
        let want = std::fs::read_to_string(refs.join(format!("{stem}.rows"))).expect("legacy's rows");
        rows_checked += rows.lines().count() as u64;
        if let Some((k, (a, b))) = rows.lines().zip(want.lines()).enumerate().find(|(_, (a, b))| a != b) {
            bad.push(format!("{stem}: row {} differs:\n  ours   {a}\n  legacy {b}", k + 1));
        } else if rows.lines().count() != want.lines().count() {
            bad.push(format!(
                "{stem}: {} rows, legacy {}",
                rows.lines().count(),
                want.lines().count()
            ));
        }
        let end = std::fs::read_to_string(refs.join(format!("{stem}.end"))).expect("legacy's end");
        // (fields the earlier port does not have, at rest: its text has none of them)
        let ours = NEWER_FIELDS.iter().fold(end_text(&w), |t, f| t.replace(f, ""));
        if end != ours {
            bad.push(format!("{stem}: the last frame's modern car differs: {}", first_difference(&ours, &end)));
        }
        n += 1;
    }
    println!(
        "{n} license demos on modern: {rows_checked} frame rows compared, {passed} pass the test on modern, {} differ from legacy",
        bad.len()
    );
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Where two texts part: the line, and the text from a little before the first character that differs.
fn first_difference(ours: &str, legacy: &str) -> String {
    let Some((k, (a, b))) = ours.lines().zip(legacy.lines()).enumerate().find(|(_, (a, b))| a != b) else {
        return format!("{} lines, legacy {}", ours.lines().count(), legacy.lines().count());
    };
    let at = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    let from = a[..at].char_indices().rev().nth(40).map_or(0, |(i, _)| i);
    let cut = |t: &str| t.get(from..).unwrap_or("").chars().take(120).collect::<String>();
    format!("line {}:\n  ours   ...{}\n  legacy ...{}", k + 1, cut(a), cut(b))
}

/// The game's free drive with a car's stock set-up (`ClassicData::free_drive_tuned`).
fn free_drive_world(
    o: &Ovol,
    data: &ClassicData,
    code: &str,
    stem: &str,
    modern: bool,
    autopilot: bool,
) -> World<Classic> {
    let id = car_code(code);
    let car = cardb::build::car_row(&data.cars, id).expect("a GT mode car");
    let tune = cardb::build::stock_setup(&data.cars, car).expect("a stock tune");
    let b = data
        .free_drive_tuned(id, id, &tune, stem, RaceOptions::default(), 0)
        .expect("the free drive");
    let course = load::read_course(o, stem).expect("the course");
    let mut w = load::build_world(&data.tables, &course, &b).expect("the world");
    w.cars.entrant.rows[0].autopilot = autopilot;
    if modern {
        select_modern(&mut w);
    }
    w
}

fn pad(buttons: u8) -> FrameRecord {
    FrameRecord {
        command: PadCommand {
            buttons,
            ..Default::default()
        },
        race_held: 0,
    }
}

/// The scorecard's straight line on the free drive.
fn straight(o: &Ovol, data: &ClassicData, code: &str, stem: &str, modern: bool) -> [Option<f64>; 7] {
    let (mut t100, mut t400, mut v400, mut t1000, mut vmax, mut d100, mut tb) =
        (None, None, None, None, 0.0f64, None, None);
    let mut w = free_drive_world(o, data, code, stem, modern, false);
    let mut r = Runner::new();
    let (mut t, mut dist) = (0.0f64, 0.0f64);
    for _ in 0..30 * 120 {
        let st = r.frame(&mut w, pad(0x04));
        if w.race.hold.holding() || !st.outcome.ticked {
            continue;
        }
        let v = w.cars.body.rows[0].speed.0 as f64 / 4096.0;
        t += TICK;
        dist += v.abs() * TICK;
        let kmh = v * 3.6;
        vmax = vmax.max(kmh);
        if t100.is_none() && kmh >= 100.0 {
            t100 = Some(t);
        }
        if t400.is_none() && dist >= 400.0 {
            t400 = Some(t);
            v400 = Some(kmh);
        }
        if dist >= 1000.0 {
            t1000 = Some(t);
            break;
        }
        if st.done || w.cars.contacts.rows[0].wall {
            break;
        }
    }
    let mut w = free_drive_world(o, data, code, stem, modern, false);
    let mut r = Runner::new();
    let (mut braking, mut dd, mut tt, mut from) = (false, 0.0f64, 0.0f64, None);
    for _ in 0..30 * 120 {
        let b = if braking { 0x08 } else { 0x04 };
        let st = r.frame(&mut w, pad(b));
        if w.race.hold.holding() || !st.outcome.ticked {
            continue;
        }
        let kmh = w.cars.body.rows[0].speed.0 as f64 / 4096.0 * 3.6;
        if !braking && kmh >= 120.0 {
            braking = true;
            continue;
        }
        if braking {
            if from.is_none() && kmh <= 100.0 {
                from = Some(kmh);
            }
            if from.is_some() {
                dd += kmh / 3.6 * TICK;
                tt += TICK;
            }
            if kmh <= 0.01 {
                d100 = Some(dd);
                tb = Some(tt);
                break;
            }
        }
        if st.done {
            break;
        }
    }
    [t100, t400, v400, t1000, Some(vmax), d100, tb]
}

/// The scorecard's laps (the classic AI driving the player's car) on the free drive.
fn laps(
    o: &Ovol,
    data: &ClassicData,
    code: &str,
    stem: &str,
    modern: bool,
    want: usize,
) -> (Vec<f64>, Option<f64>, u32) {
    let mut w = free_drive_world(o, data, code, stem, modern, true);
    let mut r = Runner::new();
    let mut window: Vec<f64> = Vec::new();
    let mut prev: Option<(f64, f64)> = None;
    let mut best: Option<f64> = None;
    let (mut walls, mut was_wall) = (0u32, false);
    for _ in 0..30 * 60 * 4 * want as u32 {
        let st = r.frame(&mut w, FrameRecord::default());
        if !st.outcome.ticked {
            continue;
        }
        let b = &w.cars.body.rows[0];
        let v = (b.velocity.x.0 as f64 / 4096.0, b.velocity.y.0 as f64 / 4096.0);
        let speed = (v.0 * v.0 + v.1 * v.1).sqrt();
        let wall = w.cars.contacts.rows[0].wall;
        if wall && !was_wall {
            walls += 1;
        }
        was_wall = wall;
        if let Some(pv) = prev {
            let cross = pv.0 * v.1 - pv.1 * v.0;
            let ps = (pv.0 * pv.0 + pv.1 * pv.1).sqrt();
            let a = if ps > 0.1 && speed > 0.1 {
                cross / ps / speed * speed / TICK
            } else {
                0.0
            };
            let ok = speed > 40.0 / 3.6
                && !wall
                && !w.cars.contacts.rows[0].car
                && w.cars.wheel_ground.rows[0].surface.0.iter().all(|s| s.0 <= 1);
            if ok {
                window.push(a.abs() / 9.8);
                if window.len() > 30 {
                    window.remove(0);
                }
                if window.len() == 30 {
                    let m = window.iter().sum::<f64>() / 30.0;
                    best = Some(best.map_or(m, |b: f64| b.max(m)));
                }
            } else {
                window.clear();
            }
        }
        prev = Some(v);
        let tab = w.race.result.lap_tables.first();
        if tab.is_some_and(|t| t.laps_recorded as usize >= want) || st.done {
            break;
        }
    }
    let laps = w
        .race
        .result
        .lap_tables
        .first()
        .map(|t| {
            t.entries
                .iter()
                .filter_map(|e| e.time.map(|x| f64::from(x.0) / 1000.0))
                .collect()
        })
        .unwrap_or_default();
    (laps, best, walls)
}

fn opt(v: Option<f64>) -> String {
    v.map_or("-".into(), hx)
}

fn num(h: &str) -> String {
    if h == "-" {
        return "-".into();
    }
    format!("{:.2}", f64::from_bits(u64::from_str_radix(h, 16).unwrap_or(0)))
}

#[test]
#[ignore = "needs the installed GT2 OVol and legacy-ref's modern output"]
fn the_scorecard_equals_legacy() {
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    let refs = var("GT2_MODERN_REF", ".cache/gt-legacy/g4/legacy").join("score");
    let want = std::fs::read_to_string(refs.join("score.tsv")).expect("legacy-ref's score.tsv");
    let head = want.lines().next().unwrap_or("");
    let stem = head
        .strip_prefix("# straight ")
        .expect("the straight line's course")
        .to_string();
    let mut ours = format!("# straight {stem}\n");
    let mut table = String::new();
    for code in ["q2mon", "t2t1n", "vst6n", "t2mgn", "m2g6n", "a2gcn", "h2cnr"] {
        for (name, modern) in [("classic", false), ("modern", true)] {
            let v = straight(&o, &data, code, &stem, modern);
            let line = format!(
                "straight\t{code}\t{name}\t{}",
                v.iter().map(|x| opt(*x)).collect::<Vec<_>>().join("\t")
            );
            let _ = writeln!(
                table,
                "{code} {name:<7} 0-100 {} s, 0-400 m {} s at {} km/h, 0-1000 m {} s, top {} km/h, 100-0 {} m",
                num(&opt(v[0])),
                num(&opt(v[1])),
                num(&opt(v[2])),
                num(&opt(v[3])),
                num(&opt(v[4])),
                num(&opt(v[5]))
            );
            let _ = writeln!(ours, "{line}");
            for c in ["grindel", "laguna", "speed"] {
                let (l, g, walls) = laps(&o, &data, code, c, modern, 2);
                let line = format!(
                    "laps\t{code}\t{name}\t{c}\t{}\t{}\t{walls}",
                    l.iter().map(|x| hx(*x)).collect::<Vec<_>>().join(","),
                    opt(g)
                );
                let _ = writeln!(
                    table,
                    "{code} {name:<7} {c:<8} laps {:?} best 1 s {} g, wall hits {walls}",
                    l.iter().map(|x| format!("{x:.2}")).collect::<Vec<_>>(),
                    num(&opt(g))
                );
                let _ = writeln!(ours, "{line}");
            }
        }
    }
    println!("{table}");
    let diff: Vec<_> = ours
        .lines()
        .zip(want.lines())
        .filter(|(a, b)| a != b)
        .map(|(a, b)| format!("ours   {a}\nlegacy {b}"))
        .collect();
    println!(
        "scorecard: {} lines, {} differ from legacy",
        ours.lines().count(),
        diff.len()
    );
    assert_eq!(ours.lines().count(), want.lines().count());
    assert!(diff.is_empty(), "{diff:#?}");
}
