//! GT4's row source on the player's own SpecDB folder (game data, outside the repository; skipped with a note when
//! absent). GT4_SPECDB: the folder holding the `.dbt` tables.

use std::path::PathBuf;

use title_gt4::rows::{database, gtdb};

fn folder() -> Option<Vec<(String, Vec<u8>)>> {
    let dir = std::env::var("GT4_SPECDB").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("HOME").unwrap_or_default())
            .join(".cache/gt-legacy/decode/gt4/dec/GT4.VOL/specdb/GT4_US2560")
    });
    let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension()? == "dbt").then(|| Some((p.file_stem()?.to_str()?.to_string(), std::fs::read(&p).ok()?)))?
        })
        .collect();
    out.sort();
    Some(out)
}

#[test]
fn every_table_reads() {
    let Some(files) = folder() else {
        eprintln!("no SpecDB folder on this machine: skipped");
        return;
    };
    let mut rows = 0;
    for (t, d) in &files {
        rows += gtdb(d).unwrap_or_else(|e| panic!("{t}: {}", e.0)).len();
    }
    assert!(files.len() >= 50, "{} tables", files.len());
    let db = database(files.iter().map(|(t, d)| (t.clone(), d.as_slice()))).expect("database");
    eprintln!(
        "{} tables, {rows} rows; tables no layout names: {}",
        files.len(),
        db.unnamed.len()
    );
    assert!(
        db.rows.repeated.is_empty(),
        "row ids repeat: {:?}",
        &db.rows.repeated[..db.rows.repeated.len().min(5)]
    );
}

/// Every car (GENERIC_CAR row) fills with no error (run with --ignored).
#[test]
#[ignore]
fn every_car_fills() {
    use ovol::models::records::car::Description;
    use ovol::models::records::spec::CarSpec;
    use title_gt4::rows::fill_car;
    let Some(files) = folder() else {
        eprintln!("no SpecDB folder on this machine: skipped");
        return;
    };
    let db = database(files.iter().map(|(t, d)| (t.clone(), d.as_slice()))).expect("database");
    let cars = files.iter().find(|(t, _)| t == "GENERIC_CAR").expect("GENERIC_CAR.dbt");
    let ids: Vec<u32> = gtdb(&cars.1)
        .expect("GENERIC_CAR")
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert!(ids.len() >= 700, "{} cars", ids.len());
    let mut errors = std::collections::BTreeMap::<String, usize>::new();
    let mut filled = 0;
    let mut short = std::collections::BTreeMap::<&str, Vec<u32>>::new();
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for id in &ids {
        let (mut spec, mut desc) = (CarSpec::default(), Description::default());
        let r = fill_car(&db, *id, &mut spec, &mut desc);
        if spec.body.mass_kg.is_some() && spec.brakes.torque_nm[0].is_some() && spec.tires[1].size.width_m.is_some() {
            filled += 1;
        }
        if *id == ids[0] {
            eprintln!(
                "car {id}: mass {:?} kg, wheelbase {:?} m, brake {:?} N.m, rear tire {:?}",
                spec.body.mass_kg, spec.body.wheelbase_m, spec.brakes.torque_nm, spec.tires[1].size
            );
            eprintln!(
                "car {id}: ratios {:?}, torque curve {:?}, inertia {:?}, shift {:?} rpm, clutch {:?} rpm, springs {:?} / {:?} N/m",
                spec.gearbox.ratios,
                spec.engine.torque_curve,
                spec.body.inertia,
                spec.engine.shift_rpm,
                spec.gearbox.clutch.engage_rpm,
                spec.axles[0].spring_npm,
                spec.axles[1].spring_npm
            );
        }
        // Pass 6: lists trimmed by their count fields, one byte to several paths, springs.
        let title = r.as_ref().ok();
        let count = |name: &str| -> Option<usize> {
            match title?.get(&format!("gt4.specdb.{name}"))? {
                ovol::models::records::value::Value::Number(n) => Some(*n as usize),
                ovol::models::records::value::Value::Int(n) => Some(*n as usize),
                _ => None,
            }
        };
        // An adjustable box (GEAR +37 = 1) stores no ratios: the garage builds them from the top speed. Car 767
        // (Bluebird HT 1800SSS '79, GEAR row 4251) is the one stock row with a 0 ratio below its count (5 gears,
        // 4 ratios stored); the record keeps the 4 real ratios.
        let gears_ok = match (spec.gearbox.adjustable, count("specdb_gear.forward_gears")) {
            (Some(true), _) => spec.gearbox.ratios.is_none(),
            (_, Some(n)) => spec.gearbox.ratios.as_ref().map(Vec::len) == Some(if *id == 767 { n - 1 } else { n }),
            _ => false,
        };
        let checks = [
            ("ratios = gear count", gears_ok),
            (
                "torque curve = point count",
                count("specdb_engine.curve_points").is_some()
                    && spec.engine.torque_curve.as_ref().map(Vec::len) == count("specdb_engine.curve_points"),
            ),
            ("pitch", spec.body.inertia.pitch_kgm2.is_some()),
            ("roll", spec.body.inertia.roll_kgm2.is_some()),
            ("shift_rpm", spec.engine.shift_rpm.is_some()),
            (
                "springs",
                spec.axles[0].spring_npm.is_some() && spec.axles[1].spring_npm.is_some(),
            ),
        ];
        let a = &spec.axles;
        let c0 = spec.tires[0].compound.as_ref();
        let have = [
            ("gearbox.ratios", spec.gearbox.ratios.is_some()),
            ("engine.torque_curve", spec.engine.torque_curve.is_some()),
            ("engine.power_multiplier", spec.engine.power_multiplier.is_some()),
            ("body.inertia.pitch/roll", spec.body.inertia.roll_kgm2.is_some()),
            (
                "body.chassis_grip",
                spec.body.chassis_grip[0].is_some() && spec.body.chassis_grip[1].is_some(),
            ),
            ("drivetrain.awd_mode_raw", spec.drivetrain.awd_mode_raw.is_some()),
            ("drivetrain.center_split", spec.drivetrain.center_split.is_some()),
            ("gearbox.clutch.engage_rpm", spec.gearbox.clutch.engage_rpm.is_some()),
            (
                "axles.N.stabilizer_step",
                a[0].stabilizer_step.is_some() && a[1].stabilizer_step.is_some(),
            ),
            (
                "axles.N.bump_rubber_step",
                a[0].bump_rubber_step.is_some() && a[1].bump_rubber_step.is_some(),
            ),
            (
                "axles.N.bound/rebound",
                a.iter().all(|x| x.bound.is_some() && x.rebound.is_some()),
            ),
            (
                "tires.N.compound.grip/load",
                spec.tires.iter().all(|t| {
                    t.compound
                        .as_ref()
                        .is_some_and(|c| c.grip.is_some() && c.load.as_ref().is_some_and(|l| l.points.len() == 4))
                }),
            ),
        ];
        for (k, ok) in have {
            if ok {
                *counts.entry(k).or_default() += 1;
            }
        }
        if *id == ids[0] {
            eprintln!(
                "car {id}: chassis grip {:?}, front axle {:?}, front compound {:?}",
                spec.body.chassis_grip, a[0], c0
            );
        }
        for (k, ok) in checks {
            if !ok {
                short.entry(k).or_default().push(*id);
            }
        }
        if let Err(e) = r {
            let kind = e.0.split_once(": ").map(|x| x.1).unwrap_or(&e.0).to_string();
            let kind = kind.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
            *errors.entry(kind).or_default() += 1;
        }
    }
    for (k, n) in &errors {
        eprintln!("{n:5} {k}");
    }
    eprintln!(
        "{} cars, {filled} with mass, front brake and rear tire width",
        ids.len()
    );
    for (k, n) in &counts {
        eprintln!("{n:5} cars fill {k}");
    }
    for (k, v) in &short {
        eprintln!("{:5} cars fail {k}: {:?}", v.len(), &v[..v.len().min(8)]);
    }
    assert_eq!(filled, ids.len(), "cars missing a joined value");
    assert!(
        short.is_empty(),
        "cars failing the pass-6 list / inertia / shift / spring checks"
    );
    assert!(errors.is_empty(), "{} kinds of fill error", errors.len());
}
