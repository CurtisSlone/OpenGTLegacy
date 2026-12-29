use super::{Datum, RACE, System};

#[test]
fn the_race_plan_holds() {
    assert_eq!(RACE.errors(), vec![]);
}

#[test]
fn each_datum_is_written_by_the_system_whose_group_holds_it() {
    for d in Datum::ALL {
        assert_eq!(RACE.writer(d), Some(d.owner()), "{d:?}");
    }
}

#[test]
fn each_datum_is_read_by_a_system_other_than_its_writer() {
    // the rule for what is shared: anything only its writer reads stays inside that system
    for d in Datum::ALL {
        let others = RACE
            .start
            .iter()
            .chain(RACE.tick)
            .any(|s| s.system != d.owner() && s.reads.iter().any(|(r, _)| *r == d));
        assert!(others, "{d:?} is read only by {:?}", d.owner());
    }
}

#[test]
fn the_camera_runs_after_physics_and_the_order() {
    let at = |sys: System| RACE.tick.iter().position(|s| s.system == sys);
    assert!(at(System::Physics) < at(System::Race));
    assert!(at(System::Race) < at(System::Camera));
    assert!(at(System::Camera) < at(System::Draw));
}
