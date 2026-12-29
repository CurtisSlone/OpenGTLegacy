use super::*;

#[test]
fn div60_is_c_division() {
    for x in [0, 59, 60, 61, -59, -60, -61, i32::MAX, i32::MIN, (8000 + 500) << 12] {
        assert_eq!(div60(x), x.wrapping_div(60), "{x}");
    }
}

#[test]
fn damage_class_per_car() {
    assert_eq!(car_damage_class(true, RaceState::Racing, 2), 0);
    assert_eq!(car_damage_class(false, RaceState::CoolDown, 2), 0);
    assert_eq!(car_damage_class(false, RaceState::Racing, 2), 2);
}

#[test]
fn brake_sum_reads_wheel_0_for_every_wheel() {
    let mut t = TireState::<Classic>::default();
    t.lateral_force.0 = [ForceQ4(7), ForceQ4(11), ForceQ4(13), ForceQ4(17)];
    for w in 0..4 {
        assert_eq!(brake_sum_lateral_force(&t, w), 7);
    }
}

#[test]
fn gear_for_speed_finds_the_lowest_gear() {
    let mut spec = CarSpec::<Classic>::default();
    spec.drivetrain.gear_count = 5;
    spec.drivetrain.shift_rpm = Rpm(7000);
    // revs per meter per gear: the speed at shift rpm + 500 is (rpm << 12) / 60 << 12 / revs
    spec.drivetrain.revs_per_metre = [0, 40000, 30000, 20000, 15000, 0, 0, 0];
    let top = |g: usize| ((div60(7500 << 12) as i64) << 12) / spec.drivetrain.revs_per_metre[g] as i64;
    assert_eq!(gear_for_speed(&spec, top(1) as i32 - 1), 1);
    assert_eq!(gear_for_speed(&spec, top(1) as i32), 2);
    assert_eq!(gear_for_speed(&spec, i32::MAX), 5);
    assert_eq!(gear_for_speed(&spec, -1), 0);
}

#[test]
fn shift_target_through_the_gear() {
    let mut spec = CarSpec::<Classic>::default();
    spec.drivetrain.drive = DriveCode::Rear;
    spec.drivetrain.gear_ratios[2] = Q12(4096 * 2);
    let mut pt = Powertrain::<Classic> {
        gear: 2,
        ..Default::default()
    };
    pt.axle_spin[1] = classic_core::units::AxleSpinQ12(4096 * 10);
    assert_eq!(shift_target(&spec, &pt), mul12_floor(652, 4096 * 20));
    pt.gear = 0;
    assert_eq!(shift_target(&spec, &pt), 0);
}
