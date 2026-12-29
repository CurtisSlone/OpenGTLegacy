//! GT2's car builder on OVol's car rows (`cardb::build`) against the earlier port's builder on the same cars and
//! tunes: the stock set-up, the race spec, then race init's gearbox refill and model fix-ups. The reference files
//! are `builder/<stem>.{tune,spec,init}` for the 60 license demos' cars and `garage/<name>.{tune,spec,init}` for
//! garage files, compared as `Debug` text.
//!
//! `cargo test --release -p physics --test builder -- --ignored --nocapture`. `GT2_INSTALLED` (default
//! `~/.cache/gt-legacy/ovol/gt2`), `GT2_BUILDER_REF` (the reference files' folder, default
//! `~/.cache/gt-legacy/g2b/legacy-ref`), `GT2_GARAGE_FILES` (the `.garage` files the reference is made from, default
//! `~/.cache/gt-legacy/g2b/garages`: u32 car, u32 body, the 132-byte set-up).

use std::path::{Path, PathBuf};

use cardb::{build, setup};
use ovol::io::Ovol;
use profile_classic::load::ClassicData;

mod common;
use common::var;

fn differ(what: &str, got: &str, want: &str) -> Option<String> {
    if got == want {
        return None;
    }
    let at = got.bytes().zip(want.bytes()).take_while(|(a, b)| a == b).count();
    Some(format!(
        "{what}: differs at byte {at}: ours ..{}.. legacy ..{}..",
        &got[at.saturating_sub(60)..(at + 40).min(got.len())],
        &want[at.saturating_sub(60)..(at + 40).min(want.len())]
    ))
}

/// The game's own against the earlier port's three texts for one tune.
fn compare(data: &ClassicData, refs: &Path, stem: &str, body: u32, tune: &cardb::tune::Tune) -> Vec<String> {
    let read = |ext: &str| std::fs::read_to_string(refs.join(format!("{stem}.{ext}"))).expect("legacy-ref's text");
    let mut bad = Vec::new();
    bad.extend(differ(&format!("{stem} tune"), &format!("{tune:?}\n"), &read("tune")));
    match build::race_spec(&data.cars, tune) {
        Ok((spec, _)) => bad.extend(differ(&format!("{stem} spec"), &format!("{spec:?}\n"), &read("spec"))),
        Err(e) => bad.push(format!("{stem}: {e}")),
    }
    match data.tuned_spec(body, tune) {
        Ok(init) => bad.extend(differ(
            &format!("{stem} race init"),
            &format!("{init:?}\n"),
            &read("init"),
        )),
        Err(e) => bad.push(format!("{stem}: {}", e.0)),
    }
    bad
}

#[test]
#[ignore = "needs the installed GT2 OVol and legacy-ref's output"]
fn demo_cars_and_garage_cars_equal_legacy() {
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    let refs = var("GT2_BUILDER_REF", ".cache/gt-legacy/g2b/legacy-ref");
    let mut bad = Vec::new();
    let (mut built, mut absent) = (0, 0);
    for d in &data.demos {
        let stem = d.file.trim_start_matches("license/").trim_end_matches(".lgf");
        let have_ref = refs.join("builder").join(format!("{stem}.tune")).exists();
        match build::car_row(&data.cars, d.car) {
            Ok(car) => {
                assert!(
                    have_ref,
                    "{stem}: legacy built no spec for car {:#x}, ours found it",
                    d.car
                );
                let tune = build::stock_setup(&data.cars, car).expect("a stock tune");
                bad.extend(compare(&data, &refs.join("builder"), stem, d.car, &tune));
                built += 1;
            }
            Err(e) => {
                assert!(!have_ref, "{stem}: {e}, but legacy built it");
                absent += 1;
            }
        }
    }
    println!(
        "license demo cars: {built} built equal to legacy's builder, {absent} not in the GT mode database (legacy refuses them too)"
    );
    let gdir = var("GT2_GARAGE_FILES", ".cache/gt-legacy/g2b/garages");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&gdir)
        .map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|x| x == "garage"));
    files.sort();
    for f in &files {
        let b = std::fs::read(f).expect("a garage file");
        let body = u32::from_le_bytes(b[4..8].try_into().expect("4 bytes"));
        let set: &[u8; setup::SETUP_SIZE] = b[8..].try_into().expect("a 132-byte set-up");
        let tune = setup::decode(set);
        let stem = f.file_stem().and_then(|s| s.to_str()).expect("a name");
        bad.extend(compare(&data, &refs.join("garage"), stem, body, &tune));
    }
    println!("garage cars: {} compared", files.len());
    assert!(bad.is_empty(), "{bad:#?}");
}
