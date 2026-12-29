//! The tire measurements: one GT2 car driven lap after lap by GT2's own AI driver (the player's
//! car on autopilot, alone on the course) on classic or modern physics, with a tire stage, the three per-car tire
//! scales and a tire wear rule set. Every lap prints its time, the wear counters and the grip factors.
//!
//! `TIRES_PLAN=<file> cargo test --release -p physics --test tires -- --ignored --nocapture`. Each plan line is one
//! drive, as `key=value` words (all optional but `car`):
//!
//! ```text
//! car=CODE course=STEM stage=N|stock model=classic|modern rate=120 grip=1.0 wear=1.0 cold=1.0
//! rules=event|off|endurance|battle1|battle2|b0,b1,b2,b3,b4,b5,b6 laps=8 tag=WORD
//! low=1.0 high=1.0 all=1.0 band=RPM revs=RPM inertia=1.0 boost=1.0 spool=RPM lag=1.0 shift=1.0 lock=1.0 roll=1.0
//! unsprung=1.0 cg=MM kg=KG    (the graded parts' modifiers)
//! ```
//!
//! `TIRES_OUT`: a TSV of every lap (default: stdout only). `TIRES_THREADS`: worker threads (default 2).
//! `TIRES_LIST=cars|events|courses`: instead of driving, list the installed cars (code, drive, mass, power per
//! tonne, tire stages), the events whose bytes turn tire wear on, or the events' courses (length, dirt). `GT2_INSTALLED`: the installed OVol (default
//! `~/.cache/gt-legacy/ovol/gt2`, read only).

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ovol::io::Ovol;
use cardb::{PartScales, TireScales};
use cardb::build;
use cardb::ids::CarId;
use cardb::tune::PartKind;
use profile_classic::course::Course;
use profile_classic::input::PadCommand;
use profile_classic::load::{self, ClassicData, RaceOptions};
use profile_classic::resources::TireWear;
use profile_classic::session::{FrameRecord, Runner};
use modern_core::state::ModernPhysics;

mod common;
use common::var;

#[derive(Clone, Debug)]
struct Plan {
    line: String,
    tag: String,
    car: String,
    course: String,
    stage: Option<u8>,
    modern: bool,
    rate: u32,
    scales: [f64; 3],
    /// The graded parts' modifiers and the weight they take off or add, kg.
    parts: PartScales,
    kg: i32,
    rules: TireWear,
    rules_word: String,
    laps: u32,
}

fn q12(v: f64) -> i32 {
    (v * 4096.0).round() as i32
}

fn parse_plan(line: &str) -> Result<Plan, String> {
    let mut p = Plan {
        line: line.to_string(),
        tag: String::new(),
        car: String::new(),
        course: "laguna".into(),
        stage: None,
        modern: false,
        rate: 120,
        scales: [1.0; 3],
        parts: PartScales::NEUTRAL,
        kg: 0,
        rules: TireWear::On(TireWear::ENDURANCE),
        rules_word: "endurance".into(),
        laps: 8,
    };
    for w in line.split_whitespace() {
        let (k, v) = w.split_once('=').ok_or_else(|| format!("{w}: not key=value"))?;
        let num = |v: &str| v.parse::<f64>().map_err(|_| format!("{w}: not a number"));
        match k {
            "tag" => p.tag = v.into(),
            "car" => p.car = v.into(),
            "course" => p.course = v.into(),
            "stage" => {
                p.stage = match v {
                    "stock" => None,
                    n => Some(n.parse().map_err(|_| format!("{w}: a stage number or stock"))?),
                }
            }
            "model" => {
                p.modern = match v {
                    "classic" => false,
                    "modern" => true,
                    _ => return Err(format!("{w}: classic or modern")),
                }
            }
            "rate" => p.rate = num(v)? as u32,
            "low" => p.parts.torque_low = q12(num(v)?),
            "high" => p.parts.torque_high = q12(num(v)?),
            "all" => p.parts.torque_all = q12(num(v)?),
            "band" => p.parts.band_rpm = num(v)? as i32,
            "revs" => p.parts.rev_limit_rpm = num(v)? as i32,
            "inertia" => p.parts.engine_inertia = q12(num(v)?),
            "boost" => p.parts.boost = q12(num(v)?),
            "spool" => p.parts.spool_rpm = num(v)? as i32,
            "lag" => p.parts.boost_rate = q12(num(v)?),
            "shift" => p.parts.shift_time = q12(num(v)?),
            "lock" => p.parts.lsd_lock = q12(num(v)?),
            "roll" => p.parts.roll_stiffness = q12(num(v)?),
            "unsprung" => p.parts.unsprung = q12(num(v)?),
            "cg" => p.parts.cg_drop_um = (num(v)? * 1000.0) as i32,
            "kg" => p.kg = num(v)? as i32,
            "grip" => p.scales[0] = num(v)?,
            "wear" => p.scales[1] = num(v)?,
            "cold" => p.scales[2] = num(v)?,
            "laps" => p.laps = num(v)? as u32,
            "rules" => {
                p.rules_word = v.into();
                p.rules = match v {
                    "event" => TireWear::Event,
                    "off" => TireWear::Off,
                    "endurance" => TireWear::On(TireWear::ENDURANCE),
                    "battle1" => TireWear::On(TireWear::BATTLE_1),
                    "battle2" => TireWear::On(TireWear::BATTLE_2),
                    bytes => {
                        let b: Vec<u8> = bytes.split(',').filter_map(|x| x.parse().ok()).collect();
                        let b: [u8; 7] = b.try_into().map_err(|_| format!("{w}: seven bytes"))?;
                        TireWear::On(b)
                    }
                }
            }
            _ => return Err(format!("{w}: unknown key")),
        }
    }
    if p.car.is_empty() {
        return Err("no car".into());
    }
    Ok(p)
}

/// One lap of a drive, at its lap line.
#[derive(Clone, Debug)]
struct Lap {
    lap: u32,
    ms: u32,
    /// The wear counters (front mean, rear mean) and the worst grip factor (Q12) at the line.
    wear: [f64; 2],
    grip_min: i32,
    pits: u32,
    /// Ticks this lap with any wheel off tarmac, and in the pit lane.
    off_tarmac: u32,
    pit_lane: u32,
    /// The wear the counters gained this lap on wheels off tarmac and with the car in the pit lane (GT2: none).
    wear_off_tarmac: i64,
    wear_in_lane: i64,
}

struct Drive {
    laps: Vec<Lap>,
    max_wear: i32,
    new_tire: i32,
    wear_on: bool,
    compound: [u8; 2],
    /// The race clock (ms) when every counter had reached zero from a cold start (None: not cold, or not reached).
    warm_ms: Option<u32>,
    stopped: Option<String>,
}

fn drive(data: &ClassicData, course: &Course, p: &Plan) -> Result<Drive, String> {
    let code = CarId::from_code(&p.car).ok_or("not a GT2 car code")?.0;
    let row = build::car_row(&data.cars, code).map_err(|e| e.to_string())?;
    let mut tune = build::stock_setup(&data.cars, row).map_err(|e| e.to_string())?;
    if let Some(s) = p.stage {
        let f = data
            .cars
            .tires_front
            .iter()
            .position(|t| t.owner == code && t.stage == s)
            .ok_or_else(|| format!("no front tire stage {s}"))?;
        let r = data
            .cars
            .tires_rear
            .iter()
            .position(|t| t.owner == code && t.stage == s)
            .ok_or_else(|| format!("no rear tire stage {s}"))?;
        tune.parts.set(PartKind::TiresFront, f as u16);
        tune.parts.set(PartKind::TiresRear, r as u16);
    }
    let mut rb = data
        .free_drive_tuned(code, code, &tune, &p.course, RaceOptions::default(), 0)
        .map_err(|e| e.0)?;
    rb.tire_wear = p.rules;
    let e = &mut rb.entries[0];
    e.spec.tire_scales = TireScales::from_factors(p.scales[0], p.scales[1], p.scales[2]);
    e.spec.fit_parts(p.parts, p.kg);
    let compound = [e.spec.tires[0].compound_grip, e.spec.tires[1].compound_grip];
    let mut w = load::build_world(&data.tables, course, &rb).map_err(|e| e.0)?;
    w.cars.entrant.rows[0].autopilot = true;
    if p.modern {
        let g = physics::ModernKnobs::default().globals()?;
        modern_core::state::select(&mut w, Some(ModernPhysics::with_globals(p.rate, 0, g)));
    }
    let rules = w
        .race
        .constants
        .tire_wear
        .map(|r| r.for_car(w.cars.spec.rows[0].tire_wear.cold_start));
    let mut d = Drive {
        laps: Vec::new(),
        max_wear: rules.map_or(0, |r| r.max_wear),
        new_tire: rules.map_or(0, |r| r.new_tire_start),
        wear_on: rules.is_some(),
        compound,
        warm_ms: None,
        stopped: None,
    };
    let mut r = Runner::new();
    let (mut lap, mut line, mut pits, mut in_pit) = (0i16, 0u32, 0u32, false);
    let (mut off, mut lane) = (0u32, 0u32);
    let (mut gain_off, mut gain_lane) = (0i64, 0i64);
    let mut prev_wear = w.cars.tires.rows[0].wear.0;
    let mut prev_surface = w.cars.wheel_ground.rows[0].surface.0.map(|s| s.0);
    let mut prev_lane = w.cars.ground.rows[0].in_pit_lane;
    let limit = (p.laps + 1) * 30 * 400;
    for _ in 0..limit {
        let st = r.frame(
            &mut w,
            FrameRecord {
                command: PadCommand::default(),
                race_held: 0,
            },
        );
        if st.done {
            d.stopped = Some(format!("the race ended at frame {}", r.frames));
            break;
        }
        if !st.outcome.ticked {
            continue;
        }
        let rs = &w.cars.race_state.rows[0];
        if rs.pit_timer != 0 && !in_pit {
            pits += 1;
        }
        in_pit = rs.pit_timer != 0;
        if w.cars.wheel_ground.rows[0].surface.0.iter().any(|s| s.0 != 0) {
            off += 1;
        }
        if w.cars.ground.rows[0].in_pit_lane {
            lane += 1;
        }
        // wear gained where GT2 has none: a wheel off tarmac, or the car in the pit lane, before and after the tick
        // (the accumulator reads the last tick's surface and flag; the pit service's new tires are a loss, not a gain)
        let now_wear = w.cars.tires.rows[0].wear.0;
        let now_surface = w.cars.wheel_ground.rows[0].surface.0.map(|s| s.0);
        let now_lane = w.cars.ground.rows[0].in_pit_lane;
        for k in 0..4 {
            let gain = i64::from(now_wear[k]) - i64::from(prev_wear[k]);
            if gain > 0 && prev_surface[k] != 0 && now_surface[k] != 0 {
                gain_off += gain;
            }
            if gain > 0 && prev_lane && now_lane {
                gain_lane += gain;
            }
        }
        (prev_wear, prev_surface, prev_lane) = (now_wear, now_surface, now_lane);
        if d.warm_ms.is_none() && d.new_tire < 0 && now_wear.iter().all(|&v| v >= 0) {
            d.warm_ms = Some((w.race.clock.units.0 / 3) as u32);
        }
        let lp = &w.cars.laps.rows[0];
        if lp.lap != lap {
            let t = lp.line_time.0;
            if lap >= 1 {
                let tr = &w.cars.tires.rows[0];
                let wr = tr.wear.0.map(f64::from);
                d.laps.push(Lap {
                    lap: lap as u32,
                    ms: t.saturating_sub(line),
                    wear: [(wr[0] + wr[1]) / 2.0, (wr[2] + wr[3]) / 2.0],
                    grip_min: tr
                        .wear_grip
                        .0
                        .iter()
                        .map(|g| i32::from(g.0 as i16))
                        .min()
                        .unwrap_or(4096),
                    pits,
                    off_tarmac: off,
                    pit_lane: lane,
                    wear_off_tarmac: gain_off,
                    wear_in_lane: gain_lane,
                });
            }
            (off, lane) = (0, 0);
            (gain_off, gain_lane) = (0, 0);
            lap = lp.lap;
            line = t;
            if d.laps.len() as u32 >= p.laps {
                break;
            }
        }
        let b = &w.cars.body.rows[0];
        if ![b.position.x.0, b.position.y.0, b.position.z.0]
            .iter()
            .all(|v| v.abs() < i32::MAX / 2)
        {
            d.stopped = Some("the car left the world".into());
            break;
        }
    }
    if d.stopped.is_none() && (d.laps.len() as u32) < p.laps {
        d.stopped = Some(format!("{} laps in the frame limit", d.laps.len()));
    }
    Ok(d)
}

fn list_cars(data: &ClassicData) {
    println!("code\tdrive\tkg\tps_per_t\tstock_compound\tstages");
    for c in &data.cars.cars {
        let Some(code) = CarId(c.id).code() else { continue };
        let Ok(tune) = build::stock_setup(&data.cars, c) else {
            continue;
        };
        let Ok((spec, _)) = build::race_spec(&data.cars, &tune) else {
            continue;
        };
        let stages: Vec<String> = data
            .cars
            .tires_front
            .iter()
            .filter(|t| t.owner == c.id)
            .map(|t| {
                let g = data
                    .cars
                    .tire_compound
                    .get(usize::from(t.compound))
                    .map_or(0, |k| k.grip);
                format!("{}:{g}", t.stage)
            })
            .collect();
        println!(
            "{code}\t{:?}\t{}\t{:.0}\t{}/{}\t{}",
            spec.drivetrain.layout,
            spec.body.weight.0,
            profile_classic::field::power_per_tonne(&spec).unwrap_or(0.0),
            spec.tires[0].compound_grip,
            spec.tires[1].compound_grip,
            stages.join(" ")
        );
    }
}

fn list_events(data: &ClassicData) {
    let mut sets: std::collections::BTreeMap<[u8; 7], Vec<String>> = Default::default();
    for e in &data.events {
        let b = e.rules.tire_wear;
        if b[0] != 0 {
            sets.entry(b).or_default().push(format!(
                "{:?}:{}:{} laps {}",
                e.source, e.event_id, e.course, e.rules.laps
            ));
        }
    }
    println!(
        "{} events; {} byte sets turn tire wear on",
        data.events.len(),
        sets.len()
    );
    for (b, ev) in &sets {
        println!("{b:?}: {} events: {}", ev.len(), ev.join(", "));
    }
}

fn list_courses(o: &Ovol, data: &ClassicData) {
    let stems: std::collections::BTreeSet<&str> = data.events.iter().map(|e| e.course.as_str()).collect();
    println!("stem\tlength_m\tdirt\tpoint_to_point");
    for s in stems {
        match load::read_course(o, s) {
            Ok(c) => println!(
                "{s}\t{:.0}\t{}\t{}",
                f64::from(c.length) / 65536.0,
                c.dirt,
                c.point_to_point
            ),
            Err(e) => println!("{s}\t-\t{}", e.0),
        }
    }
}

#[test]
#[ignore = "needs the installed GT2 OVol and a plan (TIRES_PLAN)"]
fn tire_laps() {
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    match std::env::var("TIRES_LIST").as_deref() {
        Ok("cars") => return list_cars(&data),
        Ok("events") => return list_events(&data),
        Ok("courses") => return list_courses(&o, &data),
        _ => {}
    }
    let Some(file) = std::env::var_os("TIRES_PLAN") else {
        println!("SKIP: no TIRES_PLAN");
        return;
    };
    let text = std::fs::read_to_string(&file).expect("the plan file");
    let plans: Vec<Plan> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| parse_plan(l).unwrap_or_else(|e| panic!("{l}: {e}")))
        .collect();
    let mut courses: std::collections::BTreeMap<String, Course> = Default::default();
    for p in &plans {
        if !courses.contains_key(&p.course) {
            let c = load::read_course(&o, &p.course).unwrap_or_else(|e| panic!("{}: {}", p.course, e.0));
            courses.insert(p.course.clone(), c);
        }
    }
    let threads: usize = std::env::var("TIRES_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2);
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<(usize, Vec<String>)>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(p) = plans.get(k) else { break };
                    let head = format!(
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        p.tag,
                        p.car,
                        p.course,
                        p.stage.map_or("stock".to_string(), |s| s.to_string()),
                        if p.modern { "modern" } else { "classic" },
                        if p.modern { p.rate } else { 30 },
                        p.scales[0],
                        p.scales[1],
                        p.scales[2],
                        p.rules_word
                    );
                    let mut rows = Vec::new();
                    match drive(&data, &courses[&p.course], p) {
                        Ok(d) => {
                            for l in &d.laps {
                                rows.push(format!(
                                    "{head}\t{}/{}\t{}\t{}\t{:.0}\t{:.0}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                                    d.compound[0],
                                    d.compound[1],
                                    l.lap,
                                    l.ms,
                                    l.wear[0],
                                    l.wear[1],
                                    l.grip_min,
                                    l.pits,
                                    l.off_tarmac,
                                    l.pit_lane,
                                    d.max_wear,
                                    d.new_tire,
                                    d.wear_on,
                                    l.wear_off_tarmac,
                                    l.wear_in_lane,
                                    d.warm_ms.map_or(-1, i64::from)
                                ));
                            }
                            if let Some(why) = d.stopped {
                                rows.push(format!("{head}\tSTOPPED\t{why}"));
                            }
                        }
                        Err(e) => rows.push(format!("{head}\tERROR\t{e}\t({})", p.line)),
                    }
                    out.lock().expect("rows").push((k, rows));
                }
            });
        }
    });
    let mut all = out.into_inner().expect("rows");
    all.sort_by_key(|r| r.0);
    let head = "tag\tcar\tcourse\tstage\tmodel\trate\tgrip\twear\tcold\trules\tcompound\tlap\tlap_ms\twear_front\twear_rear\tgrip_min_q12\tpits\toff_tarmac_ticks\tpit_lane_ticks\tmax_wear\tnew_tire\twear_on\twear_gain_off_tarmac\twear_gain_in_lane\twarm_ms";
    let mut text = String::from(head);
    text.push('\n');
    for (_, rows) in &all {
        for r in rows {
            text.push_str(r);
            text.push('\n');
        }
    }
    print!("{text}");
    if let Some(f) = std::env::var_os("TIRES_OUT") {
        std::fs::write(&f, &text).expect("the TSV");
    }
    let bad = text.lines().filter(|l| l.contains("\tERROR\t")).count();
    assert_eq!(bad, 0, "{bad} drives could not be built");
}
