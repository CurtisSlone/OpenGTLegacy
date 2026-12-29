use super::*;

/// GT2's whine byte: the square of the throttle past 3/4, less for an engine under 588 N m.
#[test]
fn the_whine_is_gt2s() {
    // (the R34's delivered throttle at full boost, and what its engine gives)
    let over = 8858;
    let at = |newton_meters: i32| whine(over, newton_meters * 4);
    assert_eq!([200, 300, 500, 588, 900].map(at)[3..], [255, 255]);
    let some = [200, 300, 392, 500].map(at);
    assert!(
        at(200) < at(300) && at(300) < at(392) && at(392) < at(500) && at(392) < 130,
        "{some:?}"
    );
    assert_eq!((whine(3072, 2352), whine(9000, 0), whine(9000, -40)), (0, 0, 0));
    assert_eq!(whine(3072 + 2048, 2352), 32);
}

/// Traction control cuts the engine with the pedal down: the blow-off goes by the pedal. In a shift it goes by the
/// engine's throttle (its cut).
#[test]
fn the_blow_off_goes_by_the_pedal_while_the_clutch_holds() {
    let asked = |clutch, pedal, engine| {
        let mut pt = Powertrain::<Classic> {
            clutch,
            ..Default::default()
        };
        pt.engine_throttle.0 = engine;
        asked_throttle(&pt, pedal)
    };
    assert_eq!(asked(ClutchPhase::Engaged, Some(4096), 1000), 4096, "traction control");
    assert_eq!(asked(ClutchPhase::ShiftSlip, Some(4096), 0), 0, "a shift");
    assert_eq!(asked(ClutchPhase::Engaged, Some(0), 0), 0, "a lift");
    assert_eq!(asked(ClutchPhase::Engaged, None, 2000), 2000, "no controls row");
}
