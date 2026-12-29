//! The generated part options on every GT1, GT3 and GT4 car: each of the 50 options
//! fitted alone and the highest sold stage of every kind fitted together, through the call the career makes
//! (`vehicle::Presenter::present_fitted`, then the race spec GT2 races: `presented_spec` and `race_init_spec`).
//!
//! For every car with part options:
//!
//! * nothing fitted: `present_fitted(car, &[])` equals `present(car)` (rows, model box, axles, notes, spec);
//! * each option alone: no error; every measured race spec value finite; no value capped at a row's range; every
//!   operation's value moves the way the operation says (power up, weight down, grip up; the simulation tire's
//!   grip down, as GT2's); nothing else moves but the values that follow from those;
//! * everything fitted: no error, values finite, power not below stock, weight not above, grip not below.
//!
//! A failure is an error, a value that is not finite or a value that moves the wrong way. An option with
//! operations that changes nothing, an operation that changes nothing, a capped value and an unexpected change are
//! listed and counted, not failures.
//!
//! `cargo test --release -p part-rules --test fitted_sweep -- --ignored --nocapture`. `GENPARTS_OVOLS`: the
//! folder holding the `gt1`, `gt3` and `gt4` OVols with part options (default `~/.cache/gt-legacy/genparts/ovol`);
//! `GT2_INSTALLED`: GT2's OVol (default `~/.cache/gt-legacy/ovol/gt2`). Read only. `GENPARTS_OUT`: a folder for
//! `fitted-sweep.tsv` (one line a car and option) and `fitted-sweep.md` (the summary).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::Car;
use ovol::models::records::tuning::{How, Offered, Op, PartOption};
use ovol::models::records::value::Value;
use part_rules::metrics::{METRICS, values};
use profile_classic::load::{ClassicData, presented_spec, race_init_spec};
use vehicle::Presented;

fn var(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(default))
}

fn ids(o: &Ovol, kind: Kind) -> Vec<String> {
    let mut v = Vec::new();
    for (_, vol) in &o.volumes {
        for i in 0..vol.index.len() {
            let r = vol.index.row(i);
            if r.kind == kind.tag() {
                v.push(vol.index.id(r.id).to_string());
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

/// The measured value an operation's path moves, and the way a positive change of the path moves it.
fn metric_of(path: &str) -> Option<&'static str> {
    Some(match path {
        "engine.torque_curve" => "power_kw",
        "engine.rev_limit_rpm" => "rev_limit_rpm",
        "engine.redline_rpm" => "redline_rpm",
        "body.mass_kg" => "weight_kg",
        "body.inertia.yaw_kgm2" => "yaw_inertia",
        "body.inertia.roll_kgm2" => "roll_inertia",
        "aero.cl.0" => "downforce_f",
        "aero.cl.1" => "downforce_r",
        "engine.drag_nm" => "engine_drag",
        "gearbox.clutch.inertia_kgm2" => "clutch_inertia",
        "brakes.torque_nm.0" => "brake_f",
        "brakes.torque_nm.1" => "brake_r",
        "axles.0.camber_rad" => "camber_f",
        "axles.1.camber_rad" => "camber_r",
        "body.ride_height_m.0" => "ride_f",
        "body.ride_height_m.1" => "ride_r",
        "tires.0.compound.grip" => "tire_grip_f",
        "tires.1.compound.grip" => "tire_grip_r",
        "gearbox.ratios" => "gear_spread",
        _ => return None,
    })
}

/// Values that follow from a mapped change (the shown torque and curve with the power, the gears with the
/// spread, the track and box with the ride height through the fitted model).
const FOLLOW: &[&str] = &[
    "torque_nm",
    "power_rpm",
    "torque_curve",
    "torque_low",
    "torque_high",
    "gear1",
    "gear_top",
    "gear_count",
];

fn ix(name: &str) -> usize {
    METRICS.iter().position(|m| m.name == name).expect("a metric")
}

/// The way an operation should move its value: 1 up, -1 down, 0 either (a `Set`).
fn way(op: &Op) -> i32 {
    let v = match &op.value {
        Value::Number(x) => *x,
        _ => return 0,
    };
    match op.how {
        How::Scale => (v > 1.0) as i32 - (v < 1.0) as i32,
        How::Add => (v > 0.0) as i32 - (v < 0.0) as i32,
        How::Set => 0,
    }
}

fn race_values(data: &ClassicData, p: &Presented) -> Option<Vec<f64>> {
    let (spec, _) = presented_spec(p);
    values(&race_init_spec(spec, &data.gear_fill, &p.model))
}

#[derive(Default)]
struct Tally {
    cars: usize,
    no_options: usize,
    no_options_drives: Vec<String>,
    refused: Vec<String>,
    stock_differs: Vec<String>,
    errors: Vec<String>,
    not_finite: Vec<String>,
    wrong_way: Vec<String>,
    /// (item, what) -> cars
    nothing: BTreeMap<(usize, String), Vec<String>>,
    op_nothing: BTreeMap<(usize, String), Vec<String>>,
    capped: BTreeMap<(usize, String), Vec<String>>,
    skipped: BTreeMap<(usize, String), Vec<String>>,
    unexpected: BTreeMap<(usize, String), Vec<String>>,
    all_fitted: usize,
    all_errors: Vec<String>,
    all_odd: Vec<String>,
    /// stock and all-fitted power, weight and grip sums (for the summary's averages)
    sums: [f64; 6],
}

fn label(i: usize, o: &PartOption) -> String {
    format!("{i} {} {}", o.kind, o.stage)
}

/// The highest sold stage of each kind (tires: the highest road stage, 1 to 5; the simulation and dirt tires
/// are swept alone).
fn everything(parts: &[PartOption]) -> Vec<PartOption> {
    let mut best: BTreeMap<&str, &PartOption> = BTreeMap::new();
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

#[test]
#[ignore = "needs GT2's installed OVol and the GT1, GT3 and GT4 installs with part options; minutes"]
fn every_option_on_every_car() {
    let root = var("GENPARTS_OVOLS", ".cache/gt-legacy/genparts/ovol");
    let gt2 = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("GT2's installed OVol");
    let data = ClassicData::read(&gt2).expect("GT2's classic data");
    let presenter = vehicle::Presenter::new(&gt2).expect("the presenter");
    let out = std::env::var_os("GENPARTS_OUT").map(PathBuf::from);
    let mut tsv = String::from("car\toption\toffered\tresult\tchanges\tnotes\n");
    let mut t = Tally::default();
    let (pw, wt, gr) = (ix("power_kw"), ix("weight_kg"), ix("tire_grip_f"));
    for title in ["gt1", "gt3", "gt4"] {
        let o = Ovol::open(&root.join(title)).unwrap_or_else(|e| panic!("{title}'s OVol in {}: {e}", root.display()));
        let cars = ids(&o, Kind::Car);
        eprintln!("fitted sweep: {title}, {} cars", cars.len());
        for id in &cars {
            let car: Car = o
                .read_record(&Key {
                    id: id.clone(),
                    kind: Kind::Car.tag(),
                    sub: 0,
                })
                .expect("a car record")
                .expect("a car record that decodes");
            t.cars += 1;
            let Some(tuning) = car.tuning.as_ref() else {
                t.no_options += 1;
                // a car with no options that still presents would drive stock-only: listed
                let drives = presenter.present(&car).is_ok();
                if drives {
                    t.no_options_drives.push(id.clone());
                }
                let _ = writeln!(
                    tsv,
                    "{id}\t-\t-\tno options\t\t{}",
                    if drives { "presents" } else { "the presenter refuses it" }
                );
                continue;
            };
            assert_eq!(tuning.parts.len(), 50, "{id}: 50 options");
            assert!(tuning.stock.is_empty(), "{id}: no stock list");
            let stock = match presenter.present(&car) {
                Ok(p) => p,
                Err(e) => {
                    t.refused.push(format!("{id}: {e}"));
                    let _ = writeln!(tsv, "{id}\t-\t-\trefused\t\t{e}");
                    continue;
                }
            };
            // nothing fitted: today's presentation, byte for byte
            let none = presenter.present_fitted(&car, &[]).expect("nothing fitted presents");
            if format!("{stock:?}") != format!("{none:?}") {
                t.stock_differs.push(id.clone());
            }
            let Some(v0) = race_values(&data, &stock) else {
                t.refused
                    .push(format!("{id}: no shown power (an empty engine curve in the race spec)"));
                continue;
            };
            for (i, opt) in tuning.parts.iter().enumerate() {
                let offered = if opt.offered == Offered::Sold { "sold" } else { "locked" };
                let one = vehicle::fitted::options_of(tuning, &[i as u8]).expect("the option");
                let p = match presenter.present_fitted(&car, &one) {
                    Ok(p) => p,
                    Err(e) => {
                        t.errors.push(format!("{id} {}: {e}", label(i, opt)));
                        let _ = writeln!(tsv, "{id}\t{}\t{offered}\terror\t\t{e}", label(i, opt));
                        continue;
                    }
                };
                let Some(v) = race_values(&data, &p).filter(|v| v.iter().all(|x| x.is_finite())) else {
                    t.not_finite.push(format!("{id} {}", label(i, opt)));
                    let _ = writeln!(tsv, "{id}\t{}\t{offered}\tnot finite\t\t", label(i, opt));
                    continue;
                };
                let moved: Vec<usize> = (0..v.len()).filter(|&k| v[k] != v0[k]).collect();
                let mut expected: Vec<&str> = Vec::new();
                for op in &opt.effect {
                    let Some(name) = metric_of(&op.path) else {
                        t.unexpected
                            .entry((i, format!("{}: an operation the sweep has no value for", op.path)))
                            .or_default()
                            .push(id.clone());
                        continue;
                    };
                    expected.push(name);
                    let k = ix(name);
                    let d = v[k] - v0[k];
                    let w = way(op);
                    if d == 0.0 {
                        t.op_nothing.entry((i, op.path.clone())).or_default().push(id.clone());
                    } else if w != 0 && (d > 0.0) != (w > 0) {
                        t.wrong_way
                            .push(format!("{id} {}: {} {} -> {}", label(i, opt), name, v0[k], v[k]));
                    }
                }
                if !opt.effect.is_empty() && moved.is_empty() {
                    t.nothing.entry((i, label(i, opt))).or_default().push(id.clone());
                }
                for &k in &moved {
                    let name = METRICS[k].name;
                    if !expected.contains(&name) && !FOLLOW.contains(&name) {
                        t.unexpected
                            .entry((i, format!("{name} changed")))
                            .or_default()
                            .push(id.clone());
                    }
                }
                let fitted_notes: Vec<&String> = p.notes.iter().filter(|n| n.starts_with("fitted: ")).collect();
                for n in &fitted_notes {
                    let what = n.trim_start_matches("fitted: ");
                    // the path and the reason, without the car's own numbers
                    let key = match what.split_once(": ") {
                        Some((path, rest)) if rest.contains("capped") => format!("{path}: capped"),
                        _ => what.to_string(),
                    };
                    let list = if n.contains("capped") {
                        &mut t.capped
                    } else {
                        &mut t.skipped
                    };
                    list.entry((i, key)).or_default().push(id.clone());
                }
                let changes: Vec<String> = moved
                    .iter()
                    .map(|&k| format!("{} {} -> {}", METRICS[k].name, v0[k], v[k]))
                    .collect();
                let _ = writeln!(
                    tsv,
                    "{id}\t{}\t{offered}\t{}\t{}\t{}",
                    label(i, opt),
                    if moved.is_empty() { "no change" } else { "ok" },
                    changes.join("; "),
                    fitted_notes.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("; ")
                );
            }
            // everything fitted
            let all = everything(&tuning.parts);
            match presenter.present_fitted(&car, &all) {
                Err(e) => t.all_errors.push(format!("{id}: {e}")),
                Ok(p) => match race_values(&data, &p).filter(|v| v.iter().all(|x| x.is_finite())) {
                    None => t.all_errors.push(format!("{id}: values not finite")),
                    Some(v) => {
                        t.all_fitted += 1;
                        for (k, x) in [v0[pw], v0[wt], v0[gr], v[pw], v[wt], v[gr]].into_iter().enumerate() {
                            t.sums[k] += x;
                        }
                        if v[pw] < v0[pw] || v[wt] > v0[wt] || v[gr] < v0[gr] {
                            t.all_odd.push(format!(
                                "{id}: power {} -> {} kW, weight {} -> {} kg, grip {} -> {}",
                                v0[pw], v[pw], v0[wt], v[wt], v0[gr], v[gr]
                            ));
                        }
                        let capped: Vec<&String> = p.notes.iter().filter(|n| n.contains("capped")).collect();
                        if !capped.is_empty() {
                            t.all_odd.push(format!(
                                "{id}: {}",
                                capped.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("; ")
                            ));
                        }
                        let _ = writeln!(
                            tsv,
                            "{id}\tall ({} options)\tsold\tok\tpower_kw {} -> {}; weight_kg {} -> {}; tire_grip_f {} -> {}\t",
                            all.len(),
                            v0[pw],
                            v[pw],
                            v0[wt],
                            v[wt],
                            v0[gr],
                            v[gr]
                        );
                    }
                },
            }
        }
    }

    // the summary
    let mut md = String::new();
    let _ = writeln!(
        md,
        "Cars: {} ({} with no part options, {} refused by the presenter). Swept: {} cars, 50 options each alone and the highest sold stage of every kind together.\n",
        t.cars,
        t.no_options,
        t.refused.len(),
        t.cars - t.no_options - t.refused.len()
    );
    let n = t.all_fitted.max(1) as f64;
    let _ = writeln!(
        md,
        "Everything fitted, {} cars, averages: shown power {:.1} -> {:.1} kW, weight {:.0} -> {:.0} kg, front compound grip byte {:.1} -> {:.1}.\n",
        t.all_fitted,
        t.sums[0] / n,
        t.sums[3] / n,
        t.sums[1] / n,
        t.sums[4] / n,
        t.sums[2] / n,
        t.sums[5] / n
    );
    let list = |md: &mut String, title: &str, v: &[String]| {
        let _ = writeln!(md, "{title}: {}", v.len());
        for l in v.iter().take(40) {
            let _ = writeln!(md, "* {l}");
        }
        if v.len() > 40 {
            let _ = writeln!(md, "* ... {} more (the TSV has all)", v.len() - 40);
        }
        md.push('\n');
    };
    list(
        &mut md,
        "Cars with no part options that the presenter still presents",
        &t.no_options_drives,
    );
    list(
        &mut md,
        "Nothing fitted differs from the stock presentation",
        &t.stock_differs,
    );
    list(&mut md, "Errors (one option)", &t.errors);
    list(&mut md, "Values not finite", &t.not_finite);
    list(&mut md, "Values that moved the wrong way", &t.wrong_way);
    list(&mut md, "Errors (everything fitted)", &t.all_errors);
    list(&mut md, "Odd results (everything fitted)", &t.all_odd);
    list(&mut md, "Refused by the presenter (stock)", &t.refused);
    let table = |md: &mut String, title: &str, m: &BTreeMap<(usize, String), Vec<String>>| {
        let _ = writeln!(md, "{title}: {} rows\n", m.len());
        if m.is_empty() {
            return;
        }
        let _ = writeln!(md, "| Item | What | Cars | Examples |\n|---|---|---|---|");
        for ((i, what), cars) in m {
            let ex: Vec<&str> = cars.iter().take(4).map(String::as_str).collect();
            let _ = writeln!(md, "| {i} | {what} | {} | {} |", cars.len(), ex.join(", "));
        }
        md.push('\n');
    };
    table(&mut md, "Options with operations that change nothing", &t.nothing);
    table(
        &mut md,
        "Operations that change nothing (the option may still change other values)",
        &t.op_nothing,
    );
    table(&mut md, "Values capped at a row's range", &t.capped);
    table(&mut md, "Operations skipped", &t.skipped);
    table(&mut md, "Unexpected changes", &t.unexpected);
    println!("{md}");
    if let Some(dir) = out {
        std::fs::create_dir_all(&dir).expect("the out folder");
        std::fs::write(dir.join("fitted-sweep.tsv"), tsv).expect("the TSV");
        std::fs::write(dir.join("fitted-sweep.md"), &md).expect("the summary");
    }
    assert!(
        t.cars - t.no_options > 0,
        "no car has part options: are these the installs with tuning?"
    );
    assert!(
        t.stock_differs.is_empty(),
        "nothing fitted differs from stock: {:?}",
        t.stock_differs
    );
    assert!(t.errors.is_empty(), "errors: {:#?}", t.errors);
    assert!(t.not_finite.is_empty(), "not finite: {:#?}", t.not_finite);
    assert!(t.wrong_way.is_empty(), "wrong way: {:#?}", t.wrong_way);
    assert!(t.all_errors.is_empty(), "everything fitted: {:#?}", t.all_errors);
}
