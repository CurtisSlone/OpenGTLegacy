//! A mod can never stop the game: every line of a car's `specs.txt`
//! taken to both ends of the range its comment prints, one car of each game, and a race loaded and driven a few
//! seconds with it. Needs the four games installed (`GTL_INSTALLED`).

use std::panic::{AssertUnwindSafe, catch_unwind};

use modfile::specs;
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::Car;
use cardb::build;
use profile_classic::load::{self, ClassicData, RaceBuild, RaceOptions};
use profile_classic::session::{FrameRecord, Runner};

use crate::tests::support::roots;

const COURSE: &str = "laguna";

/// The lines of an exported `specs.txt` that print a range: (name, low, high as written).
fn ranged(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for l in text.lines() {
        let (Some((name, _)), Some((_, comment))) = (l.split_once(" = "), l.split_once('#')) else { continue };
        let last = comment.split([' ', ',']).rfind(|w| w.contains(".."));
        let Some((lo, hi)) = last.and_then(|w| w.split_once("..")) else { continue };
        if lo.parse::<f64>().is_ok() && hi.parse::<f64>().is_ok() {
            out.push((name.trim().to_string(), lo.to_string(), hi.to_string()));
        }
    }
    out
}

/// `text` with the line `name` set to `value`.
fn with(text: &str, name: &str, value: &str) -> String {
    let head = format!("{name} = ");
    text.lines().map(|l| if l.starts_with(&head) { format!("{head}{value}") } else { l.to_string() }).collect::<Vec<_>>().join("\n")
}

/// How a built car that is no car is marked: a failure of the test, not a refusal.
const WRONG: &str = "WRONG CAR";

/// The race loaded and driven four seconds at full throttle: an error is a refusal, which is fine; what is not
/// fine is a stop of the program (caught by the caller) or a car at no place.
fn driven(data: &ClassicData, o: &Ovol, b: Result<RaceBuild, load::LoadError>) -> Result<u32, String> {
    let b = b.map_err(|e| format!("refused at the load: {}", e.0))?;
    let course = load::read_course(o, COURSE).map_err(|e| e.0)?;
    let mut w = load::build_world(&data.tables, &course, &b).map_err(|e| format!("refused at the world: {}", e.0))?;
    // What the race reads as signed numbers must have come out positive: a car of no mass, or with a gear that
    // pushes it backward, is not a car the limits may let through.
    let spec = &w.cars.spec.rows[0];
    let (g, dt) = (&spec.geometry, &spec.drivetrain);
    let gears = &dt.gear_ratios[1..=usize::from(dt.gear_count).clamp(1, 7)];
    let positive = [
        ("mass", spec.mass.mass.0),
        ("weight", spec.mass.weight.0),
        ("wheelbase", g.wheelbase.0),
        ("front weight share", g.front_weight_fraction.0),
        ("rear weight share", g.rear_weight_fraction.0),
        ("lowest gear ratio", gears.iter().map(|r| r.0).min().unwrap_or(0)),
    ];
    if let Some((what, v)) = positive.iter().find(|p| p.1 <= 0) {
        return Err(format!("{WRONG}: the built car's {what} is {v}"));
    }
    w.cars.entrant.rows[0].autopilot = true;
    let mut r = Runner::new();
    let mut ticked = 0;
    for _ in 0..240 {
        ticked += u32::from(r.frame(&mut w, FrameRecord::default()).outcome.ticked);
    }
    Ok(ticked)
}

fn car_of(opened: &[std::sync::Arc<Ovol>], id: &str) -> Car {
    let key = Key { id: id.into(), kind: Kind::Car.tag(), sub: 0 };
    opened.iter().find_map(|o| o.read_record::<Car>(&key)).unwrap_or_else(|| panic!("{id}: not installed")).unwrap()
}

#[test]
#[ignore = "needs GT1 to GT4 installed (GTL_INSTALLED); long"]
fn every_spec_line_at_both_ends_of_its_range_loads_a_race() {
    let opened: Vec<std::sync::Arc<Ovol>> = roots().iter().map(|r| Ovol::shared(r).unwrap()).collect();
    let gt2 = &opened[0];
    let data = ClassicData::read(gt2).unwrap();
    let pr = vehicle::Presenter::new(gt2).unwrap();
    let mut stops = Vec::new();
    let mut said = Vec::new();
    // GT1, GT3, GT4: the record's lines, and the two lists at the ends of their rules.
    for id in ["gt1-car-159", "gt3-ni0026", "gt4-niss0034"] {
        let car = car_of(&opened, id);
        let text = specs::export(&car);
        let mut cases: Vec<(String, String)> = Vec::new();
        for (name, lo, hi) in ranged(&text) {
            cases.extend([(name.clone(), lo), (name, hi)]);
        }
        let curve = |n: usize, nm: &str| (1..=n).map(|k| format!("{}:{nm}", k * 500)).collect::<Vec<_>>().join(" ");
        for c in [curve(2, "0"), curve(2, "1311"), curve(16, "0"), curve(16, "1311"), "0:1311 25500:1311".into()] {
            cases.push(("car.spec.engine.torque_curve".into(), c));
        }
        for g in ["0.2", "8", "0.2 0.2 0.2 0.2 0.2 0.2 0.2", "8 8 8 8 8 8 8", "8 0.2", "0.2 8"] {
            cases.push(("car.spec.gearbox.ratios".into(), g.into()));
        }
        let (mut n, mut refused, mut changed, mut ticks) = (0, 0, 0, 0);
        for (name, value) in cases {
            if !text.contains(&format!("\n{name} = ")) {
                continue;
            }
            n += 1;
            let what = format!("{id}: {name} = {value}");
            let mut f = modfile::Faults::default();
            let edits = specs::diff(&car, &with(&text, &name, &value), "specs.txt", &mut f);
            changed += usize::from(!edits.is_empty());
            if f.errors() > 0 {
                // a printed end that Check refuses is a wrong comment
                stops.push(format!("{what}: refused by Check: {f:?}"));
                continue;
            }
            let run = catch_unwind(AssertUnwindSafe(|| {
                let mut c = car.clone();
                specs::apply(&mut c, &edits)?;
                let p = pr.present(&c).map_err(|e| format!("refused by the presenter: {e}"))?;
                driven(&data, gt2, data.free_drive_presented(&p, COURSE, RaceOptions::default(), 0))
            }));
            match run {
                Ok(Ok(t)) => ticks += t,
                Ok(Err(why)) => {
                    refused += 1;
                    if why.starts_with(WRONG) {
                        stops.push(format!("{what}: {why}"));
                    }
                    said.push(format!("{what}: {why}"));
                }
                Err(_) => stops.push(format!("{what}: THE GAME STOPPED")),
            }
        }
        println!("{id}: {n} values at an end of their range ({changed} are a change), {refused} refused with a line, the rest loaded and drove {ticks} ticks");
        assert!(changed * 10 > n * 9 && ticks > 100 * (n - refused) as u32, "{id}: the cases did not run");
    }
    // GT2: the car's rows.
    {
        let id = "gt2-nr34n";
        let car = car_of(&opened, id);
        let code = vehicle::base::car_code(id.trim_start_matches("gt2-")).unwrap();
        let row = data.cars.cars.iter().position(|c| c.id == code).expect("the car's row");
        let slots = specs::gt2_slots(&data.cars, row).unwrap();
        let text = specs::rows_export(&car, &slots);
        let (mut n, mut refused, mut checked, mut changed, mut ticks) = (0, 0, 0, 0, 0);
        for (name, lo, hi) in ranged(&text) {
            for value in [lo, hi] {
                n += 1;
                let what = format!("{id}: {name} = {value}");
                let mut f = modfile::Faults::default();
                let (_, rows) = specs::rows_diff(&car, &slots, &with(&text, &name, &value), "specs.txt", &mut f);
                changed += usize::from(!rows.is_empty());
                if f.errors() > 0 {
                    // (a count that brings filler rows into use is refused with the row to set)
                    checked += 1;
                    if !f.0.iter().all(|x| x.text.contains("into use")) {
                        stops.push(format!("{what}: refused by Check: {f:?}"));
                    }
                    continue;
                }
                let run = catch_unwind(AssertUnwindSafe(|| {
                    let mut d = data.clone();
                    specs::gt2_apply(&mut d.cars, row, &rows)?;
                    let r = build::car_row(&d.cars, code).map_err(|e| e.to_string())?;
                    let tune = build::stock_setup(&d.cars, r).map_err(|e| format!("refused at the set-up: {e}"))?;
                    driven(&d, gt2, d.free_drive_tuned(code, code, &tune, COURSE, RaceOptions::default(), 0))
                }));
                match run {
                    Ok(Ok(t)) => ticks += t,
                    Ok(Err(why)) => {
                        refused += 1;
                        if why.starts_with(WRONG) {
                            stops.push(format!("{what}: {why}"));
                        }
                        said.push(format!("{what}: {why}"));
                    }
                    Err(_) => stops.push(format!("{what}: THE GAME STOPPED")),
                }
            }
        }
        println!("{id}: {n} values at an end of their range ({changed} are a change), {checked} refused by Check, {refused} refused with a line, the rest loaded and drove {ticks} ticks");
        assert!(changed * 10 > n * 8 && ticks > 100 * (n - refused - checked) as u32, "{id}: the cases did not run");
        // Past Check (a file from before the limits, a shared file made by hand): rows no GT2 car has do not stop
        // the game either. A box of 9 gears filled at race init, and a two-speed box with a first gear of 0.
        let edit = |slot: &str, field: &str, value: i64| specs::RowEdit { slot: slot.into(), field: field.into(), value };
        let past: [&[specs::RowEdit]; 2] = [
            &[edit("gear", "n_gears", 9), edit("gear", "adjustable", 1), edit("gear", "auto_level", 25)],
            &[edit("gear", "n_gears", 2), edit("gear", "ratio1", 0)],
        ];
        for rows in past {
            let run = catch_unwind(AssertUnwindSafe(|| {
                let mut d = data.clone();
                specs::gt2_apply(&mut d.cars, row, rows)?;
                let r = build::car_row(&d.cars, code).map_err(|e| e.to_string())?;
                let tune = build::stock_setup(&d.cars, r).map_err(|e| format!("refused at the set-up: {e}"))?;
                driven(&d, gt2, d.free_drive_tuned(code, code, &tune, COURSE, RaceOptions::default(), 0))
            }));
            match run {
                // (past Check a car may come out wrong: only a stop of the program fails here)
                Ok(r) => println!("{id}: past Check, {rows:?}: {r:?}"),
                Err(_) => stops.push(format!("{id}: past Check, {rows:?}: THE GAME STOPPED")),
            }
        }
    }
    for s in &said {
        println!("  {s}");
    }
    assert!(stops.is_empty(), "{stops:#?}");
}
