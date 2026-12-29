//! GT2's row source on the player's own car database (game data, outside the repository; a machine without it
//! skips with a note).

use ovol::models::records::car::Description;
use ovol::models::records::spec::CarSpec;
use ovol::models::records::value::Value;
use title_gt2::rows::{car_key, database, fill_car};

fn db_bytes() -> Option<Vec<u8>> {
    let p = std::env::var_os("GT2_CARDB")?;
    std::fs::read(p).ok()
}

#[test]
fn car_key_packs_codes() {
    assert_eq!(car_key("-----"), Some(0));
    assert_eq!(car_key("00000"), Some(0x0104_1041));
    assert!(
        car_key("zz01n").unwrap() > car_key("x2wsr").unwrap(),
        "new codes sort after the disc's"
    );
    assert_eq!(car_key("toolong"), None);
    assert_eq!(car_key("AB-cd"), None);
}

#[test]
fn database_reads() {
    let Some(d) = db_bytes() else {
        eprintln!("no car database on this machine: skipped");
        return;
    };
    let db = database(&d).expect("database");
    assert_eq!(db.cars.len(), 618, "GT mode car rows");
    eprintln!("repeated keys: {}", db.rows.repeated.len());
}

/// Every car fills with no error (run with --ignored; passes once every GT2 layout path is a record path).
#[test]
#[ignore]
fn every_car_fills() {
    let Some(d) = db_bytes() else {
        eprintln!("no car database on this machine: skipped");
        return;
    };
    let db = database(&d).expect("database");
    let mut errors = std::collections::BTreeMap::<String, usize>::new();
    let mut checked = 0;
    for id in db.cars.keys() {
        let code: String = (0..5)
            .map(|i| b"-0123456789abcdefghijklmnopqrstuvwxyz"[((id >> (24 - 6 * i)) & 63) as usize] as char)
            .collect();
        let (mut spec, mut desc) = (CarSpec::default(), Description::default());
        match fill_car(&db, &code, &mut spec, &mut desc) {
            Err(e) => {
                let kind = e.0.split_once(": ").map(|x| x.1).unwrap_or(&e.0).to_string();
                *errors.entry(kind).or_default() += 1;
            }
            Ok(title) => {
                // the lists are trimmed by `when` on the counts
                let count = |p: &str| match title.get(p) {
                    Some(Value::Int(v)) => Some(*v as usize),
                    Some(Value::Number(v)) => Some(*v as usize),
                    _ => None,
                };
                let gears = count("cardb.db_gear.n_gears").expect("n_gears filled");
                let points = count("cardb.db_engine.n_points").expect("n_points filled");
                let ratios = spec.gearbox.ratios.as_ref().map_or(0, Vec::len);
                let curve = spec.engine.torque_curve.as_ref().map_or(0, Vec::len);
                assert_eq!(ratios, gears, "{code}: ratios vs n_gears");
                assert_eq!(curve, points, "{code}: torque curve vs n_points");
                checked += 1;
            }
        }
    }
    for (k, n) in &errors {
        eprintln!("{n:5} {k}");
    }
    assert!(errors.is_empty(), "{} kinds of fill error", errors.len());
    assert_eq!(checked, db.cars.len(), "every car checked for list lengths");
}
