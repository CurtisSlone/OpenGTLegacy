use super::*;

/// A mod's row can name more gears than the race's 8 slots (no GT2 car does): the refill fills the slots there
/// are and does not stop the game. A box that fits is filled as before.
#[test]
fn a_box_of_more_gears_than_slots_fills_the_slots_there_are() {
    let table: GearFillTable = [[10, 12, 14, 16, 18, 20]; 8];
    let of = |gears: u8| {
        let mut spec = RaceSpec::default();
        spec.gearbox.gear_count = gears;
        spec.gearbox.adjustable = true;
        spec.gearbox.auto_level = 25;
        spec.gearbox.final_drive.0 = 4000;
        spec.engine.rev_limit.0 = 80;
        for t in &mut spec.tires {
            (t.size.rim_inches, t.size.width_code, t.size.profile.0) = (16, 22, 10);
        }
        assert!(race_init_refill(&mut spec, &table));
        spec.gearbox.ratios
    };
    let (seven, nine) = (of(7), of(9));
    assert!(seven.iter().all(|r| r.0 != 0xFFFF) && nine.iter().all(|r| r.0 != 0xFFFF), "{seven:?} {nine:?}");
    // (index 0 is reverse: 7 forward gears are all the slots)
    assert_eq!(of(7), seven);
}
