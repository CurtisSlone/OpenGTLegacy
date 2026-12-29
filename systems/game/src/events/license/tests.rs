use super::*;
use crate::pad::Controls;
use crate::race;
use physics::PhysicsModel;
use profile_classic::load::{ClassicData, RaceOptions};

/// Every test starts as the player drives it, and every demonstration passes: the run from the disc earns the gold
/// or a medal. On modern the demonstration is the same (it is always driven on classic).
#[test]
#[ignore = "needs the installed GT2 OVol"]
fn every_demonstration_passes_its_test() {
    let root = crate::tests::support::installed_gt2();
    let o = ovol::io::Ovol::shared(&root).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    let book = Book::read(std::slice::from_ref(&root));
    let tests: Vec<&Event> = book.ladder().flat_map(|l| &l.tests).filter_map(|id| book.event(id)).collect();
    assert_eq!(tests.len(), 60);
    let mut bad = Vec::new();
    for e in tests {
        let name = book.test_name(&e.id);
        let code = EventCode::new(param_text(&e.params, "native_id").unwrap()).unwrap();
        let d = data.demos.iter().find(|d| d.event_id == code.as_str()).expect("its demo");
        let own = data.licence_race(d, RaceOptions::default()).expect("the player's race");
        let was = data.demo_race(d).expect("the demo's race");
        let tires = own.entries[0].spec.tires != was.entries[0].spec.tires;
        let mut modern = Controls::default();
        modern.physics.model = physics::ModelKind::Modern;
        let run = |controls: &Controls| {
            let req = DriveRequest { mode: RaceMode::License { code, demo: true }, ..DriveRequest::default() };
            let mut r = race::build(std::slice::from_ref(&root), &req, controls).expect(&name);
            for _ in 0..d.ticks + 300 {
                r.model.tick(&[]);
                if let LicenceStatus::Passed { time } = r.model.world().cars.licence.rows[0] {
                    return Some(time.0);
                }
            }
            None
        };
        let time = run(&Controls::default());
        let medal = time.and_then(|t| Targets::of(e)?.medal(t));
        println!(
            "{name} {} {}: {time:?} medal {medal:?}, stored {}, own tires {tires}; {}; {}",
            code.as_str(), own.course_stem, d.stored_ms, goal(e), start(e, Units::Us)
        );
        if time.is_none() || time != run(&modern) {
            bad.push(name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Ten golds: the license held, the one above open, its prize car given once; a failed run keeps nothing.
#[test]
#[ignore = "needs the installed GT2 OVol"]
fn ten_golds_hold_the_license_and_give_its_car_once() {
    let root = crate::tests::support::installed_gt2();
    let book = Book::read(std::slice::from_ref(&root));
    let ladder: Vec<&License> = book.ladder().collect();
    let names: Vec<&str> = ladder.iter().map(|l| l.level.as_str()).collect();
    assert_eq!(names, ["B", "A", "IC", "IB", "IA", "S"]);
    let mut g = Garage::default();
    for (k, l) in ladder.iter().enumerate() {
        assert!(book.may_take(l, &g).is_ok(), "{}", l.level);
        assert!(ladder.get(k + 1).is_none_or(|next| book.may_take(next, &g).is_err()));
        assert!(!holds(l, &g));
        for id in &l.tests {
            let e = book.event(id).expect("the test");
            let gold = Targets::of(e).expect("its targets").ms[0];
            let failed = grade(&book, &mut g, e, (LicenceStatus::Failed(LicenceFail::Crash), 9_000), None);
            assert_eq!((failed.car, g.events.test(id)), (None, TestResult::default()));
            let time = classic_core::units::RaceTimeMs(gold - 1);
            let won = grade(&book, &mut g, e, (LicenceStatus::Passed { time }, 9_000), Some(ToWin { offers: &[], today: career::parts::roll::Today { vendors: true, makers: true } }));
            println!("{}: {:?}", book.test_name(id), won.lines);
            assert_eq!(g.events.test(id).grade, Some(0));
        }
        assert!(holds(l, &g));
        assert_eq!(g.cars.len(), k + 1, "{}'s prize car", l.level);
        // the last test again: no second car
        let e = book.event(&l.tests[9]).expect("the test");
        let time = classic_core::units::RaceTimeMs(1_000);
        let again = grade(&book, &mut g, e, (LicenceStatus::Passed { time }, 9_000), Some(ToWin { offers: &[], today: career::parts::roll::Today { vendors: true, makers: true } }));
        assert_eq!((again.car, again.parts.len(), g.loose.len()), (None, 0, 2 * (k + 1)), "a part for holding it, one for silver");
    }
    assert_eq!(crate::garage::file::decode(&crate::garage::file::encode(&g)).expect("the save"), g);
}
