//! The sweep: every installed car (every `Car` record in the GT1, GT2, GT3 and GT4 OVols) on three courses of each
//! title, on classic and on modern physics, with the free drive set-up the game's Arcade uses (GT2 cars: the stock
//! tune; other titles' cars: `vehicle::Presenter`, then `free_drive_presented`; other titles' courses: presented with
//! the default options, wide math from the presentation).
//!
//! Each drive runs [`TICKS`] ticks of full throttle and a left and right steering sweep (+-40 steps, 6 s a period).
//! Every tick: no NaN in the car's state (modern's own state too) and the road is under the car (the course's probe
//! finds a face) unless a wall holds it or road lies within 2 m (a crack between faces, see `presented_drive.rs`).
//! A car more than [`FALL_M`] from the probed road height for a whole second counts as a fall. A panic is caught and
//! counted. A drive fails on NaN, a fall, a panic or a stop before [`TICKS`] (a race that ends, as on a test line,
//! is fine). Ticks off the road (no face under the car, no wall, no road within 2 m) mark the drive `off`: counted
//! and listed, not a failure (GT2's probe keeps the last height there, so the car does not fall). Cars or courses the presentation refuses are listed apart, with the reason.
//!
//! `cargo test --release -p physics --test sweep -- --ignored --nocapture`. `GTL_OVOL_ROOT`: the folder holding
//! the `gt1` to `gt4` OVols (default `~/.cache/gt-legacy/ovol`, read only). `SWEEP_LIMIT`: only the first N cars of
//! each title (a quick run). `SWEEP_THREADS`: worker threads (default 2). `SWEEP_OUT`: a TSV of every drive.
//! `SWEEP_FITTED=1`: GT1, GT3 and GT4 cars drive with the highest sold stage of every part kind fitted
//! (`Presenter::present_fitted`); `SWEEP_TITLES=gt1,gt3`: only those titles' cars.

use physics::RaceParts;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use course::course::Course;
use course::present::{PresentOptions, present};
use course::track::{Gt2Exact, Track, WholeCourse};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::Car;
use ovol::models::records::course::Physics;
use ovol::models::records::tuning::{Offered, PartOption};
use modern_core::state::ModernPhysics;
use profile_classic::input::PadCommand;
use profile_classic::load::{self, ClassicData, RaceBuild, RaceOptions};
use profile_classic::session::{FrameRecord, Runner};

mod common;
use common::{gt2_stock, ids, var};

const TICKS: u32 = 450;
const FALL_M: f64 = 8.0;
const TITLES: [&str; 4] = ["gt1", "gt2", "gt3", "gt4"];
const COURSES: [&str; 12] = [
    "gt1-highway",
    "gt1-mountain",
    "gt1-testline",
    "gt2-seattle",
    "gt2-laguna",
    "gt2-roma_night",
    "gt3-laguna",
    "gt3-seattle",
    "gt3-tahitidirt",
    "gt4-nurburgring",
    "gt4-hongkong",
    "gt4-tsukuba",
];

struct Lane {
    id: String,
    stem: String,
    course: Arc<Course>,
    track: Box<dyn Track>,
    wide: bool,
}

fn lanes(root: &std::path::Path, gt2: &Ovol) -> (Vec<Lane>, Vec<String>) {
    let (mut out, mut refused) = (Vec::new(), Vec::new());
    for id in COURSES {
        let (title, stem) = id.split_once('-').unwrap_or(("", id));
        if title == "gt2" {
            match load::read_course(gt2, stem) {
                Ok(c) => {
                    let c = Arc::new(c);
                    out.push(Lane {
                        id: id.into(),
                        stem: stem.into(),
                        course: c.clone(),
                        track: Box::new(Gt2Exact::new(c)),
                        wide: false,
                    });
                }
                Err(e) => refused.push(format!("{id}: {}", e.0)),
            }
            continue;
        }
        let got = Ovol::open(&root.join(title)).map_err(|e| e.to_string()).and_then(|o| {
            let key = Key {
                id: id.into(),
                kind: Kind::Physics.tag(),
                sub: 0,
            };
            let p: Physics = o
                .read_record(&key)
                .ok_or_else(|| "no Physics record".to_string())?
                .map_err(|e| e.to_string())?;
            present(&p, &PresentOptions::default())
        });
        match got {
            Ok(pr) => out.push(Lane {
                id: id.into(),
                stem: id.into(),
                course: Arc::new(pr.course.clone()),
                track: Box::new(WholeCourse::new(&pr)),
                wide: pr.wide,
            }),
            Err(e) => refused.push(format!("{id}: {e}")),
        }
    }
    (out, refused)
}

/// A car's set-up, made per course (the race build carries the course stem).
enum Build {
    Gt2(u32, cardb::tune::Tune),
    Presented(Box<vehicle::Presented>),
}

fn car_build(data: &ClassicData, presenter: &vehicle::Presenter, o: &Ovol, id: &str) -> Result<Build, String> {
    if let Some(code) = id.strip_prefix("gt2-") {
        let (code, tune) = gt2_stock(data, code)?;
        return Ok(Build::Gt2(code, tune));
    }
    let key = Key {
        id: id.into(),
        kind: Kind::Car.tag(),
        sub: 0,
    };
    let rec: Car = o
        .read_record(&key)
        .ok_or_else(|| "no car record".to_string())?
        .map_err(|e| e.to_string())?;
    // `SWEEP_FITTED=1`: with the highest sold stage of each part kind fitted (tires: the highest of stages 1 to 5)
    let fitted = match (std::env::var_os("SWEEP_FITTED"), rec.tuning.as_ref()) {
        (Some(_), Some(t)) => top_stages(&t.parts),
        _ => Vec::new(),
    };
    presenter
        .present_fitted(&rec, &fitted)
        .map(|p| Build::Presented(Box::new(p)))
}

/// The highest sold stage of each kind (tires: the highest road stage, 1 to 5).
fn top_stages(parts: &[PartOption]) -> Vec<PartOption> {
    let mut best: std::collections::BTreeMap<&str, &PartOption> = std::collections::BTreeMap::new();
    for o in parts {
        if o.offered != Offered::Sold || (o.kind == "tires" && o.stage > 5) {
            continue;
        }
        let e = best.entry(o.kind.as_str()).or_insert(o);
        if o.stage > e.stage {
            *e = o;
        }
    }
    best.into_values().cloned().collect()
}

#[derive(Default)]
struct Drive {
    ticks: u32,
    done: bool,
    nan: u32,
    off_road: u32,
    crack: u32,
    wall: u32,
    falls: u32,
    max_gap_m: f64,
    top_kmh: f64,
    travel_m: f64,
}

fn race_build(data: &ClassicData, b: &Build, lane: &Lane) -> Result<RaceBuild, String> {
    let mut rb = match b {
        Build::Gt2(code, tune) => data.free_drive_tuned(*code, *code, tune, &lane.stem, RaceOptions::default(), 0),
        Build::Presented(p) => data.free_drive_presented(p, &lane.stem, RaceOptions::default(), 0),
    }
    .map_err(|e| e.0)?;
    rb.wide_math = lane.wide;
    Ok(rb)
}

fn drive(data: &ClassicData, rb: &RaceBuild, lane: &Lane, modern_on: bool) -> Result<Drive, String> {
    let mut w = load::build_world(&data.tables, &lane.course, rb).map_err(|e| e.0)?;
    if modern_on {
        modern_core::state::select(&mut w, Some(ModernPhysics::new(120, 0)));
    }
    let mut r = Runner::new();
    let mut d = Drive::default();
    let trace = std::env::var_os("SWEEP_TRACE").is_some();
    let (mut hint, mut start, mut gap_run) = (0u16, None, 0u32);
    for _ in 0..TICKS * 8 {
        let s = (f64::from(d.ticks) * std::f64::consts::TAU / 180.0).sin();
        let st = r.frame(
            &mut w,
            FrameRecord {
                command: PadCommand {
                    flags: 1,
                    buttons: 0x04,
                    steer: (128.0 + 40.0 * s).round() as u8,
                    ..Default::default()
                },
                race_held: 0,
            },
        );
        if !st.outcome.ticked || w.race.hold.holding() {
            continue;
        }
        d.ticks += 1;
        let body = &w.cars.body.rows[0];
        let pos = [body.position.x, body.position.y, body.position.z].map(|v| f64::from(v.0) / 4096.0);
        let speed = f64::from(body.speed.0) / 4096.0;
        let modern_ok = w
            .race
            .modern()
            .and_then(|m| m.cars.first())
            .is_none_or(|c| c.pos.iter().chain(&c.vel).all(|v| v.is_finite()));
        if !modern_ok || !speed.is_finite() || pos.iter().any(|v| !v.is_finite()) {
            d.nan += 1;
        }
        d.top_kmh = d.top_kmh.max(speed * 3.6);
        let at_wall = w.cars.contacts.rows[0].wall;
        let s0 = *start.get_or_insert(pos);
        d.travel_m = d
            .travel_m
            .max(((pos[0] - s0[0]).powi(2) + (pos[1] - s0[1]).powi(2)).sqrt());
        // the car's own section (the wheel probes' hint) when it has one, else a walk from the last one
        hint = u16::try_from(w.cars.ground.rows[0].section_hint).unwrap_or_else(|_| lane.track.locate(hint, pos));
        if trace {
            let g = lane.track.probe(hint, pos);
            eprintln!(
                "trace {} t{} pos [{:.2}, {:.2}, {:.2}] kmh {:.0} section {hint} wall {at_wall} ground {:?}",
                lane.id,
                d.ticks,
                pos[0],
                pos[1],
                pos[2],
                speed * 3.6,
                g.map(|g| (g.height_m, g.section))
            );
        }
        match lane.track.probe(hint, pos) {
            Some(g) => {
                hint = g.section;
                let gap = (pos[2] - g.height_m).abs();
                d.max_gap_m = d.max_gap_m.max(gap);
                gap_run = if gap > FALL_M { gap_run + 1 } else { 0 };
                if gap_run == 30 {
                    d.falls += 1;
                }
            }
            None if at_wall => d.wall += 1,
            None => {
                let near = (0..8).any(|k| {
                    let a = f64::from(k) * std::f64::consts::FRAC_PI_4;
                    lane.track
                        .probe(hint, [pos[0] + 2.0 * a.cos(), pos[1] + 2.0 * a.sin(), pos[2]])
                        .is_some()
                });
                if near {
                    d.crack += 1;
                } else {
                    d.off_road += 1;
                }
            }
        }
        if st.done {
            d.done = true;
            break;
        }
        if d.ticks == TICKS {
            break;
        }
    }
    Ok(d)
}

#[test]
#[ignore = "needs GT_Legacy's installed OVols; minutes to hours"]
fn every_car_drives_every_title() {
    let root = var("GTL_OVOL_ROOT", ".cache/gt-legacy/ovol");
    let limit: usize = std::env::var("SWEEP_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(usize::MAX);
    let threads: usize = std::env::var("SWEEP_THREADS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2);
    let mut cars: Vec<(usize, String)> = Vec::new();
    let titles = std::env::var("SWEEP_TITLES").ok();
    for (t, title) in TITLES.iter().enumerate() {
        if titles.as_deref().is_some_and(|l| !l.split(',').any(|x| x == *title)) {
            continue;
        }
        let o = Ovol::open(&root.join(title)).expect("a title's OVol");
        let only = std::env::var("SWEEP_CAR").ok();
        cars.extend(
            ids(&o, Kind::Car)
                .into_iter()
                .filter(|id| only.as_deref().is_none_or(|c| c == id))
                .take(limit)
                .map(|id| (t, id)),
        );
    }
    {
        let gt2 = Ovol::open(&root.join("gt2")).expect("GT2's OVol");
        let (ls, refused) = lanes(&root, &gt2);
        println!("courses: {} ready, refused {:?}", ls.len(), refused);
        assert!(refused.is_empty(), "courses refused: {refused:#?}");
    }
    println!("cars: {}", cars.len());
    let next = AtomicUsize::new(0);
    let results: Vec<Vec<String>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let opened: Vec<Ovol> = TITLES
                        .iter()
                        .map(|t| Ovol::open(&root.join(t)).expect("a title's OVol"))
                        .collect();
                    let data = ClassicData::read(&opened[1]).expect("GT2's classic data");
                    let presenter = vehicle::Presenter::new(&opened[1]).expect("the presenter");
                    let (ls, _) = lanes(&root, &opened[1]);
                    let mut rows = Vec::new();
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        let Some((t, id)) = cars.get(k) else { break };
                        if k.is_multiple_of(100) {
                            eprintln!("sweep: car {k} of {}", cars.len());
                        }
                        let b = match catch_unwind(AssertUnwindSafe(|| car_build(&data, &presenter, &opened[*t], id))) {
                            Ok(Ok(b)) => b,
                            Ok(Err(e)) => {
                                rows.push(format!("{id}\t-\t-\trefused\t{e}"));
                                continue;
                            }
                            Err(_) => {
                                rows.push(format!("{id}\t-\t-\tpanic\tpresenting"));
                                continue;
                            }
                        };
                        let lane_only = std::env::var("SWEEP_COURSE").ok();
                        for lane in ls.iter().filter(|l| lane_only.as_deref().is_none_or(|c| c == l.id)) {
                            let rb = match race_build(&data, &b, lane) {
                                Ok(rb) => rb,
                                Err(e) => {
                                    rows.push(format!("{id}\t{}\t-\trefused\t{e}", lane.id));
                                    continue;
                                }
                            };
                            for m in [false, true] {
                                let phys = if m { "modern" } else { "classic" };
                                let row = match catch_unwind(AssertUnwindSafe(|| drive(&data, &rb, lane, m))) {
                                    Ok(Ok(d)) => {
                                        let fail = (d.ticks < TICKS && !d.done) || d.nan > 0 || d.falls > 0;
                                        format!(
                                            "{id}\t{}\t{phys}\t{}\tticks {}{} nan {} off {} crack {} wall {} falls {} gap {:.2} top {:.0} travel {:.0}",
                                            lane.id,
                                            if fail {
                                                "FAIL"
                                            } else if d.off_road > 0 {
                                                "off"
                                            } else {
                                                "ok"
                                            },
                                            d.ticks,
                                            if d.done { " (race over)" } else { "" },
                                            d.nan,
                                            d.off_road,
                                            d.crack,
                                            d.wall,
                                            d.falls,
                                            d.max_gap_m,
                                            d.top_kmh,
                                            d.travel_m
                                        )
                                    }
                                    Ok(Err(e)) => format!("{id}\t{}\t{phys}\trefused\t{e}", lane.id),
                                    Err(_) => format!("{id}\t{}\t{phys}\tpanic\t-", lane.id),
                                };
                                rows.push(row);
                            }
                        }
                    }
                    rows
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("a sweep thread")).collect()
    });
    let mut rows: Vec<String> = results.into_iter().flatten().collect();
    rows.sort();
    if let Some(p) = std::env::var_os("SWEEP_OUT") {
        std::fs::write(&p, rows.join("\n") + "\n").expect("the sweep TSV");
    }
    let count = |w: &str| rows.iter().filter(|r| r.split('\t').nth(3) == Some(w)).count();
    let (ok, off, fail, refused, panic) = (
        count("ok"),
        count("off"),
        count("FAIL"),
        count("refused"),
        count("panic"),
    );
    println!("drives ok {ok}, off the road a while {off}, failed {fail}, refused {refused}, panics {panic}");
    for r in rows.iter().filter(|r| !r.contains("\tok\t")).take(60) {
        println!("  {r}");
    }
    assert_eq!(fail + panic, 0, "failed drives or panics (see above)");
}
