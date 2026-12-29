//! G6: which of the Arcade's courses can run a Single Race (a racing line the rivals can drive) and a time trial,
//! by building each race as the game does. The roots: `GTL_ROOTS` (colon-separated), else the shared install
//! (`~/.cache/gt-legacy/ovol/gt1..gt4`) with GT2 from `GTL_OVOL_GT2` when it is set (a GT2 install with the field's
//! records, Gt2Classic version 4).
//!
//! `cargo test --release -p game --test g6_courses -- --ignored --nocapture`.

use std::path::PathBuf;

use game::race::{Level, RaceMode};

fn roots() -> Vec<PathBuf> {
    if let Some(r) = std::env::var_os("GTL_ROOTS") {
        return std::env::split_paths(&r).collect();
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let shared = home.join(".cache/gt-legacy/ovol");
    ["gt1", "gt2", "gt3", "gt4"]
        .iter()
        .map(|t| match (*t, std::env::var_os("GTL_OVOL_GT2")) {
            ("gt2", Some(p)) => PathBuf::from(p),
            _ => shared.join(t),
        })
        .collect()
}

#[test]
#[ignore]
fn g6_courses_for_single_race() {
    let roots = roots();
    if roots.iter().any(|r| !r.exists()) {
        eprintln!("SKIP: a root is missing: {roots:?}");
        return;
    }
    let a = game::arcade::Arcade::read(&roots);
    let car = match std::env::var("GTL_G6_CAR") {
        Ok(c) => c,
        Err(_) => a
            .cars
            .iter()
            .find(|c| c.title == "gt2")
            .map(|c| c.id.clone())
            .expect("a GT2 car"),
    };
    eprintln!("car {car}");
    let controls = game::pad::Controls::default();
    let (mut single, mut solo, mut broken) = (Vec::new(), Vec::new(), Vec::new());
    for c in &a.courses {
        let req = |mode| game::DriveRequest {
            course: Some(c.id.clone()),
            car: Some(car.clone()),
            mode,
            ..Default::default()
        };
        let race = game::race::build(
            &roots,
            &req(RaceMode::Single {
                laps: 2,
                level: Level::Normal,
                seed: game::arcade::FIRST_SEED,
            }),
            &controls,
        );
        match race {
            Ok(r) => {
                let ids: Vec<String> = r.field.iter().skip(1).filter_map(|e| e.id.clone()).collect();
                eprintln!("SINGLE {} ({}): rivals {}", c.id, c.label, ids.join(" "));
                single.push(c.id.clone());
            }
            Err(e) if e.contains(game::race::SOLO_ONLY) => {
                let tt = game::race::build(&roots, &req(RaceMode::TimeTrial), &controls);
                eprintln!(
                    "SOLO {} ({}): time trial {}",
                    c.id,
                    c.label,
                    if tt.is_ok() { "builds" } else { "fails" }
                );
                solo.push(c.id.clone());
            }
            Err(e) => {
                eprintln!("FAIL {} ({}): {e}", c.id, c.label);
                broken.push(c.id.clone());
            }
        }
    }
    eprintln!(
        "courses {}: Single Race {}, Time Trial only {}, failing {}",
        a.courses.len(),
        single.len(),
        solo.len(),
        broken.len()
    );
    eprintln!("solo only: {}", solo.join(" "));
    eprintln!("failing: {}", broken.join(" "));
}

/// A course whose racing line has no node (six of GT2's developer courses; no menu offers them) is refused for a race in
/// words, and a time trial on it is built.
#[test]
#[ignore]
fn a_course_without_a_line_is_for_one_car() {
    let roots = roots();
    if roots.iter().any(|r| !r.exists()) {
        eprintln!("SKIP: a root is missing: {roots:?}");
        return;
    }
    let req = |mode| game::DriveRequest {
        course: Some("l_20".into()),
        car: Some("gt2-dvpgn".into()),
        mode,
        ..Default::default()
    };
    let controls = game::pad::Controls::default();
    let race = game::race::build(&roots, &req(RaceMode::Single { laps: 2, level: Level::Normal, seed: 1 }), &controls);
    assert!(race.is_err_and(|e| e.contains(game::race::SOLO_ONLY)));
    assert!(game::race::build(&roots, &req(RaceMode::TimeTrial), &controls).is_ok());
}
