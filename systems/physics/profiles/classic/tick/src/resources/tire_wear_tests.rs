use super::*;

const ENDURANCE: TireWearRules = TireWearRules {
    max_wear: 800_000,
    loss_at_max: 983,
    low_grip_threshold: 3727,
    new_tire_start: -20000,
    cold_loss: 409,
    knee: 700_000,
    loss_at_knee: 491,
};

#[test]
fn a_neutral_cold_start_leaves_the_events_rules() {
    assert_eq!(ENDURANCE.for_car(4096), ENDURANCE);
}

#[test]
fn the_cold_start_scales_the_new_tire_start_only() {
    let half = ENDURANCE.for_car(2048);
    assert_eq!(half.new_tire_start, -10000);
    assert_eq!(
        TireWearRules {
            new_tire_start: ENDURANCE.new_tire_start,
            ..half
        },
        ENDURANCE
    );
    assert_eq!(ENDURANCE.for_car(6144).new_tire_start, -30000);
    // 0 (and anything below): a new tire is warm at once
    assert_eq!(ENDURANCE.for_car(0).new_tire_start, 0);
    assert_eq!(ENDURANCE.for_car(-5).new_tire_start, 0);
}
