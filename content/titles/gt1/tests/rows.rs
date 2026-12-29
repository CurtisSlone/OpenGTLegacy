//! GT1's row source on the player's own disc files (game data, outside the repository; skipped with a note when
//! absent). GT1_DISC: the folder holding CARINF.DAT and SYSTEM.DAT.

use std::path::PathBuf;

use ovol::models::records::car::Description;
use ovol::models::records::paths::Sink;
use ovol::models::records::spec::CarSpec;
use ovol::models::records::value::Value;
use title_gt1::layouts::{self, Ctx};
use title_gt1::rows::{Database, carinf_size, database, fill_car};

fn disc() -> Option<(Vec<u8>, Vec<u8>)> {
    let dir = std::env::var("GT1_DISC")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/gt1/disc/files"));
    Some((
        std::fs::read(dir.join("CARINF.DAT")).ok()?,
        std::fs::read(dir.join("SYSTEM.DAT")).ok()?,
    ))
}

#[test]
fn carinf_reads() {
    let Some((c, s)) = disc() else {
        eprintln!("no GT1 disc files on this machine: skipped");
        return;
    };
    assert_eq!(carinf_size(&s).unwrap(), 483_784);
    let db = database(&c, &s).expect("CARINF");
    eprintln!(
        "{} car codes; blocks no layout names: {}",
        db.cars.len(),
        db.unnamed.len()
    );
    assert!(db.cars.len() > 100);
}

fn u16_at(r: &[u8], o: usize) -> i64 {
    i64::from(u16::from_le_bytes([r[o], r[o + 1]]))
}

/// The car's SPEC record number (1-based, the key rows.rs gives it) by its code.
fn spec_record(db: &Database, code: &str) -> Option<i64> {
    (1..)
        .map_while(|k| db.rows.get("SPEC", k).map(|r| (k, r)))
        .find(|(_, r)| r.get(..5) == Some(code.as_bytes()))
        .map(|x| x.0)
}

/// An EQUIP row of the car with a tire fitted (EQUIP +0x00 = SPEC record, masked 0xFFF as GTMAIN 8006BAB4 does;
/// +0x2A = the TIRE record). Blocks 1 and 2 (opponents with parts) hold every car but one; the rest are searched
/// after them. Which block is a garage car's stock set is not traced.
fn equip_row(db: &Database, k: i64) -> Option<&[u8]> {
    [1, 2, 0, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12].iter().find_map(|b| {
        let t = format!("EQUIP{b:02}");
        (1..)
            .map_while(|i| db.rows.get(&t, i))
            .find(|r| u16_at(r, 0) & 0xFFF == k && u16_at(r, 0x2A) != 0)
    })
}

/// What the SPEC fill left wrong among the pass-5 paths, against the SPEC row's own bytes: list lengths equal their
/// count bytes (gears +0x2A, torque points +0x56, side-slide points +0xFC / +0x109, slip points per side), and each
/// new field is set (springs, ride heights, load-transfer height, steering rate limit, clutch speed); the AWD
/// split and mode are set exactly on AWD cars (layout byte +0x8A = 2).
fn spec_pass5_missing(spec: &CarSpec, row: &[u8]) -> Vec<&'static str> {
    let mut out = Vec::new();
    let len = |v: &Option<Vec<f64>>| v.as_ref().map_or(0, Vec::len);
    if len(&spec.gearbox.ratios) != usize::from(row[0x2A]) {
        out.push("ratios length != gear count");
    }
    if spec.engine.torque_curve.as_ref().map_or(0, Vec::len) != usize::from(row[0x56]) {
        out.push("torque curve length != point count");
    }
    for (ax, (n_side, n_drive, n_brake)) in [(0xFC, 0xB0, 0xC3), (0x109, 0xD6, 0xE9)].into_iter().enumerate() {
        let c = spec.tires[ax].compound.as_ref();
        let side = c.and_then(|c| c.side_slide.as_ref()).map_or(0, |k| k.points.len());
        if side != usize::from(row[n_side]) {
            out.push("side_slide length != count");
        }
        let factor = c
            .and_then(|c| c.side_slide_factor.as_ref())
            .map_or(0, |k| k.points.len());
        if factor != usize::from(row[n_drive]) + usize::from(row[n_brake]) {
            out.push("side_slide_factor length != drive + brake counts");
        }
        if c.and_then(|c| c.slip.as_ref()).is_none_or(|s| {
            s[0].points.len() != usize::from(row[n_drive]) || s[1].points.len() != usize::from(row[n_brake])
        }) {
            out.push("slip curve lengths != counts");
        }
        if spec.axles[ax].spring_npm.is_none_or(|v| v <= 0.0) {
            out.push("spring_npm");
        }
        if spec.body.ride_height_m[ax].is_none_or(|v| v <= 0.0) {
            out.push("ride_height_m");
        }
    }
    if spec.body.cg_height_m.is_none_or(|v| v <= 0.0) {
        out.push("cg_height_m");
    }
    if spec.steering.rate_limit_radps.is_none_or(|v| v <= 0.0) {
        out.push("rate_limit_radps");
    }
    if spec.gearbox.clutch.release_rpm.is_none_or(|v| v <= 0.0) {
        out.push("clutch release_rpm");
    }
    let awd = row[0x8A] == 2;
    if spec.drivetrain.center_split.is_some() != awd || spec.drivetrain.awd_mode_raw.is_some() != awd {
        out.push("AWD split / mode set off AWD or missing on AWD");
    }
    out
}

/// Every car (each SPEC code) fills with no error, and the spec is actually filled (mass, wheelbase, torque curve).
/// Then one EQUIP row of the car fills after the SPEC root row (as the race build applies parts after copying SPEC):
/// its part links reach the part rows, and the fitted tire's TIRESIZ rim lands in the spec.
#[test]
#[ignore]
fn every_car_fills() {
    let Some((c, s)) = disc() else {
        eprintln!("no GT1 disc files on this machine: skipped");
        return;
    };
    let db = database(&c, &s).expect("CARINF");
    let mut errors = std::collections::BTreeMap::<String, usize>::new();
    let mut empty = 0usize;
    let (mut equipped, mut linked_missing) = (0usize, 0usize);
    for code in db.cars.keys() {
        let (mut spec, mut desc) = (CarSpec::default(), Description::default());
        match fill_car(&db, code, &mut spec, &mut desc) {
            Err(e) => {
                let kind = e.0.split_once(": ").map(|x| x.1).unwrap_or(&e.0).to_string();
                *errors.entry(kind).or_default() += 1;
            }
            Ok(_) => {
                if spec.body.mass_kg.is_none_or(|v| v <= 0.0)
                    || spec.body.wheelbase_m.is_none_or(|v| v <= 0.0)
                    || spec.engine.torque_curve.as_ref().is_none_or(|t| t.is_empty())
                {
                    empty += 1;
                }
            }
        }
        let Some(k) = spec_record(&db, code) else {
            *errors.entry("no SPEC record number".into()).or_default() += 1;
            continue;
        };
        // Pass 5: lists hold only their real items (`when` on the count byte), and the
        // record fields the lead added are set from SPEC.
        let row = db.rows.get("SPEC", k).expect("SPEC row");
        let missing = spec_pass5_missing(&spec, row);
        if !missing.is_empty() {
            *errors.entry(format!("pass 5: {}", missing.join(", "))).or_default() += 1;
        }
        // The car's EQUIP row, after the SPEC root row.
        let Some(equip) = equip_row(&db, k) else {
            *errors.entry("no EQUIP row with a tire".into()).or_default() += 1;
            continue;
        };
        let filled = {
            let mut sink = Sink::car(&mut spec, &mut desc);
            let mut ctx = Ctx {
                rows: &db.rows,
                sink: &mut sink,
            };
            let r = layouts::fill("Equip", equip, "", &mut ctx).expect("an Equip layout");
            r.map(|()| std::mem::take(&mut sink.title))
        };
        let title = match filled {
            Ok(t) => t,
            Err(e) => {
                let kind = e.0.split_once(": ").map(|x| x.1).unwrap_or(&e.0).to_string();
                *errors.entry(format!("Equip: {kind}")).or_default() += 1;
                continue;
            }
        };
        // A value only the linked TIRE row writes (the sink keeps title values without the `title.` prefix).
        if !matches!(title.get("part_tire.head.price_cr"), Some(Value::Number(_))) {
            linked_missing += 1;
        }
        // The fitted tire's TIRESIZ row (TIRE +0x02, 1-based) and its front rim byte (+1, inches).
        let tire = db.rows.get("TIRE", u16_at(equip, 0x2A)).expect("TIRE row");
        let size = db.rows.get("TIRESIZ", u16_at(tire, 2)).expect("TIRESIZ row");
        let want = f64::from(size[1]) * 0.0254;
        if spec.tires[0].size.rim_m.is_none_or(|v| (v - want).abs() > 1e-9) {
            linked_missing += 1;
        }
        equipped += 1;
    }
    for (k, n) in &errors {
        eprintln!("{n:5} {k}");
    }
    assert!(errors.is_empty(), "{} kinds of fill error", errors.len());
    assert_eq!(empty, 0, "cars whose spec stayed empty");
    eprintln!("{equipped} cars filled through an EQUIP row");
    assert_eq!(equipped, db.cars.len(), "cars filled through an EQUIP row");
    assert_eq!(linked_missing, 0, "linked part values that did not land");
}
