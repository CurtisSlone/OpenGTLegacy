use super::*;

#[test]
fn dead_zone_and_internal_bits() {
    assert_eq!(stick_dead_zone(0), 0);
    assert_eq!(stick_dead_zone(90), 126);
    assert_eq!(stick_dead_zone(91), 128);
    assert_eq!(stick_dead_zone(164), 128);
    assert_eq!(stick_dead_zone(165), 128);
    assert_eq!(stick_dead_zone(166), 129);
    assert_eq!(stick_dead_zone(255), 254);
    assert_eq!(internal(wire::START), 0x10000);
    assert_eq!(internal(wire::CROSS | wire::CIRCLE), 0x0A00);
    assert_eq!(internal(wire::UP | wire::DOWN), 3);
}

#[test]
fn r1_is_the_view_change_on_every_default_row() {
    let s = ControllerSetup::default();
    for kind in [ReportKind::Digital, ReportKind::Sticks, ReportKind::Negcon] {
        let r = |w| PadReport {
            kind,
            wire: w,
            bytes: [0x80; 4],
        };
        assert!(view_change_held(&r(wire::R1), &s), "{kind:?}");
        assert!(!view_change_held(&r(wire::L1 | wire::CROSS), &s), "{kind:?}");
        assert!(look_back_held(&r(wire::L1), &s) && !look_back_held(&r(wire::R1), &s), "{kind:?}");
    }
}

#[test]
fn default_rows_give_gt2s_records() {
    let s = ControllerSetup::default();
    // digital: Cross throttle, Square brake, Left steers, R2 shift up
    let r = frame_record(
        &PadReport {
            kind: ReportKind::Digital,
            wire: wire::CROSS | wire::LEFT | wire::R2,
            bytes: [128; 4],
        },
        &s,
    );
    assert_eq!(
        r.command,
        PadCommand {
            flags: 0,
            buttons: 0x45,
            steer: 0,
            throttle_step: 0,
            brake_step: 0
        }
    );
    // analog: LX steers through the dead zone; the pedals stay buttons
    let r = frame_record(
        &PadReport {
            kind: ReportKind::Sticks,
            wire: wire::SQUARE,
            bytes: [128, 128, 0, 128],
        },
        &s,
    );
    assert_eq!(
        r.command,
        PadCommand {
            flags: 1,
            buttons: 0x08,
            steer: 0,
            throttle_step: 0,
            brake_step: 0
        }
    );
    // neGcon: twist full right, I full, L past 80h is L1
    let r = frame_record(
        &PadReport {
            kind: ReportKind::Negcon,
            wire: 0,
            bytes: [0xC0, 0xF0, 0, 0xFF],
        },
        &s,
    );
    assert_eq!(
        r.command,
        PadCommand {
            flags: 7,
            buttons: 0,
            steer: 255,
            throttle_step: 15,
            brake_step: 0
        }
    );
    assert_eq!(r.race_held, 1 << 4);
}
