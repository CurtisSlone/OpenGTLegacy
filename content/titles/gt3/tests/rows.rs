//! GT3's row source on the player's own paramdb (game data, outside the repository; skipped with a note when
//! absent). GT3_DB: the folder holding paramdb_eu.db and the label tables.

use std::path::PathBuf;

use ovol::models::records::car::Description;
use ovol::models::records::spec::CarSpec;
use title_gt3::layouts::{Gt3Engine, Gt3Gearbox};
use title_gt3::rows::{Database, database, fill_car};

fn db() -> Option<Database> {
    let dir = std::env::var("GT3_DB").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/gt3/extract/database")
    });
    let read = |n: &str| std::fs::read(dir.join(n)).ok();
    let (p, i, s) = (
        read("paramdb_eu.db")?,
        read(".id_db_idx_eu.db")?,
        read(".id_db_str_eu.db")?,
    );
    Some(database(&p, &i, &s).expect("paramdb"))
}

#[test]
fn database_reads() {
    let Some(db) = db() else {
        eprintln!("no paramdb on this machine: skipped");
        return;
    };
    assert_eq!(db.cars.len(), 244, "car rows");
    assert!(db.cars.keys().all(|k| !k.is_empty()));
    eprintln!("repeated keys: {}", db.rows.repeated.len());
    eprintln!("first labels: {:?}", db.cars.keys().take(5).collect::<Vec<_>>());
}

/// Every car fills with no error (run with --include-ignored; passes once the GT3 layouts' links and paths are done).
#[test]
#[ignore]
fn every_car_fills() {
    let Some(db) = db() else {
        eprintln!("no paramdb on this machine: skipped");
        return;
    };
    let mut errors = std::collections::BTreeMap::<String, usize>::new();
    let mut slider = 0;
    for (label, row) in &db.cars {
        let (mut spec, mut desc) = (CarSpec::default(), Description::default());
        if let Err(e) = fill_car(&db, label, &mut spec, &mut desc) {
            let kind = e.0.split_once(": ").map(|x| x.1).unwrap_or(&e.0).to_string();
            *errors.entry(kind).or_default() += 1;
            continue;
        }
        // the stock part rows the fill used (Gt3Car +56 engine, +152 gearbox)
        let part = |at: usize| u64::from_le_bytes(row[at..at + 8].try_into().unwrap()) as i64;
        let gearbox = Gt3Gearbox::read(db.rows.get("t17", part(152)).expect("gearbox row")).expect("gearbox");
        let engine = Gt3Engine::read(db.rows.get("t06", part(56)).expect("engine row")).expect("engine");
        // ratios: one per real gear; a box set by the slider (-999 ratios) has none
        let ratios = spec.gearbox.ratios.as_ref().map_or(0, Vec::len);
        if gearbox.gear_1 < 0.0 {
            slider += 1;
            assert_eq!(ratios, 0, "{label}: slider gearbox filled ratios");
        } else {
            assert_eq!(ratios, usize::from(gearbox.gears), "{label}: ratios vs gear count");
            assert!(
                spec.gearbox.ratios.iter().flatten().all(|r| *r > 0.0),
                "{label}: a ratio <= 0"
            );
        }
        let curve = spec.engine.torque_curve.as_ref().map_or(0, Vec::len);
        assert_eq!(
            curve,
            usize::from(engine.points),
            "{label}: torque curve vs point count"
        );
        assert!(
            spec.engine
                .torque_curve
                .iter()
                .flatten()
                .all(|p| p[0] > 0.0 && p[1] > 0.0),
            "{label}: torque point <= 0"
        );
        assert!(
            spec.body.inertia.pitch_kgm2.is_some() && spec.body.inertia.roll_kgm2.is_some(),
            "{label}: pitch / roll"
        );
        assert!(desc.kind.is_some(), "{label}: kind");
    }
    for (k, n) in &errors {
        eprintln!("{n:5} {k}");
    }
    eprintln!("slider gearboxes (no ratios): {slider}");
    assert!(errors.is_empty(), "{} kinds of fill error", errors.len());
}
