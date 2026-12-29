use super::*;
use crate::race::{self, DriveRequest, RaceMode};
use crate::pad::Controls;
use physics::PhysicsModel;

/// Every rally's ghost drives its recorded run to the finish, on both physics models to the same time.
#[test]
#[ignore = "needs the installed GT2 OVol"]
fn every_ghost_finishes_its_run() {
    let root = std::env::var_os("GT2_INSTALLED").map(std::path::PathBuf::from).unwrap_or_else(|| {
        std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol/gt2")
    });
    let o = Ovol::shared(&root).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    assert_eq!(data.rally.len(), 27);
    let mut bad = Vec::new();
    for d in &data.rally {
        let mode = RaceMode::Event { code: EventCode::new(&d.event_id).unwrap(), seed: 0, round: 0 };
        let req = DriveRequest { car: Some("gt2-ufm9n".into()), mode, ..DriveRequest::default() };
        let run = |controls: &Controls| {
            let mut r = race::build(std::slice::from_ref(&root), &req, controls).expect(&d.event_id);
            let mut ticks = 0;
            while ticks < d.ticks + 300 {
                r.model.tick(&[]);
                ticks += 1;
                if let Some(t) = r.model.world().cars.laps.rows[1].finish_time {
                    return Some((ticks, t.0));
                }
            }
            None
        };
        let classic = run(&Controls::default());
        let mut modern = Controls::default();
        modern.physics.model = physics::choice::ModelKind::Modern;
        let modern = run(&modern);
        println!("{} {} of {} ticks: {classic:?} modern {modern:?}, stored {}", d.event_id, d.file, d.ticks, d.stored_ms);
        if classic.is_none() || classic != modern {
            bad.push(d.event_id.clone());
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// The ghost of `DO20001` against GT2's own: the same place and
/// engine speed at every tick of its lap. `RALLY_REF`: a line a tick, GT2's x, -z and rpm.
#[test]
#[ignore = "needs the installed GT2 OVol and legacy's capture"]
fn a_ghost_equals_gt2s() {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let var = |n: &str, d: &str| std::env::var_os(n).map_or_else(|| home.join(d), std::path::PathBuf::from);
    let root = var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2");
    let text = std::fs::read_to_string(var("RALLY_REF", ".cache/gt-legacy/rally/do20001.txt")).expect("RALLY_REF");
    let want: Vec<Vec<i32>> =
        text.lines().map(|l| l.split_whitespace().filter_map(|w| w.parse().ok()).collect()).collect();
    let mode = RaceMode::Event { code: EventCode::new("DO20001").unwrap(), seed: 0, round: 0 };
    let req = DriveRequest { car: Some("gt2-ufm9n".into()), mode, ..DriveRequest::default() };
    let mut r = race::build(std::slice::from_ref(&root), &req, &Controls::default()).expect("DO20001");
    for (t, w) in want.iter().enumerate() {
        r.model.tick(&[]);
        let c = &r.model.world().cars;
        let b = &c.body.rows[1].position;
        let got = vec![b.x.0, b.y.0, c.powertrain.rows[1].rpm.0];
        assert_eq!(&got, w, "tick {t}");
        if let Some(ms) = c.laps.rows[1].finish_time {
            println!("equal for {} ticks, finished in {} ms", t + 1, ms.0);
            return;
        }
    }
    panic!("the ghost did not finish");
}
