use super::*;

#[test]
fn gt2_rule() {
    for k in [EventKind::Race, EventKind::Series, EventKind::Rally, EventKind::Endurance, EventKind::FreeRun, EventKind::LicenseTest] {
        assert_eq!(days_for(&k, Start::Entered), 1, "{k:?}");
        for s in [Start::LaterRound, Start::Retry, Start::TestRun] {
            assert_eq!(days_for(&k, s), 0, "{k:?} {s:?}");
        }
    }
    for k in [EventKind::MachineTest, EventKind::ArcadeRace, EventKind::ArcadeTimeTrial, EventKind::Other("arcade".into())] {
        assert_eq!(days_for(&k, Start::Entered), 0, "{k:?}");
    }
}
