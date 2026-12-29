use super::*;

#[test]
fn a_one_speed_box_asks_for_its_clutch_as_gt2_has_it() {
    use ClutchPhase::{Declutched, Engaged};
    // a car that stands is let go by the brake alone, whatever its engine does
    assert_eq!((one_speed_clutch(Declutched, 0, 0), one_speed_clutch(Declutched, 1, 0)), (4096, 0));
    // one that moves keeps it under the brakes down to 1 km/h, forward or backward
    assert_eq!((one_speed_clutch(Engaged, 4096, 0x472), one_speed_clutch(Engaged, 4096, 0x471)), (4096, 0));
    assert_eq!((one_speed_clutch(Engaged, 4096, -0x472), one_speed_clutch(Engaged, 4096, -0x471)), (4096, 0));
    assert_eq!(one_speed_clutch(Engaged, 0, 0), 4096);
}

#[test]
fn digital_record() {
    // left + throttle + reverse + shift up
    let c = PadCommand {
        flags: 0,
        buttons: 0x01 | 0x04 | 0x20 | 0x40,
        steer: 0,
        throttle_step: 0,
        brake_step: 0,
    };
    let r = c.record(&[0; 16]);
    assert_eq!(
        (r.steer, r.throttle, r.brake, r.shift, r.reverse, r.handbrake),
        (2, 1, 0, 1, true, false)
    );
}

#[test]
fn analog_record_and_pad() {
    let steps: [i16; 16] = core::array::from_fn(|i| (i * 273) as i16);
    let p = LogicalPad {
        held: 0x400,
        analog: 1 | 4 | 8,
        channels: [96, 0, 0xF0, 0x20],
    };
    let c = PadCommand::from_pad(&p);
    assert_eq!(
        (c.flags, c.steer, c.throttle_step, c.brake_step),
        (1 | 2 | 4 | 8, 96, 15, 2)
    );
    let r = c.record(&steps);
    assert_eq!((r.steer, r.throttle, r.brake), ((128 - 96) << 5, 15 * 273, 2 * 273));
}

#[test]
fn display_step() {
    let mut st = SteeringState::<Classic>::default();
    st.full_throttle = true;
    steer_display(
        &InputRecord {
            steer: -2,
            throttle: 1,
            ..Default::default()
        },
        &mut st,
    );
    assert_eq!((st.target, st.full_throttle), (-100, true));
    steer_display(
        &InputRecord {
            flags: 3,
            steer: 4096,
            throttle: 2000,
            ..Default::default()
        },
        &mut st,
    );
    assert_eq!((st.target, st.full_throttle), (100, false));
}
