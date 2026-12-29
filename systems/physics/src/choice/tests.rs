use super::*;
use modern_core::settings::{BrakeSize, CarModel, DamperRange, StabModel};

#[test]
fn the_default_knobs_are_the_newest_generation() {
    let g = ModernKnobs::default().globals().unwrap();
    assert_eq!(g, ModernGlobals::default());
    assert_eq!(g, ModernGlobals::generation(DEFAULTS_GENERATION));
    // the standing decisions: linear bar, load split on, wide damper range, real-size brakes with a 5 % balance
    assert_eq!(g.stab_model, StabModel::Linear);
    assert!(g.stab_load_split);
    assert_eq!(g.damper_range, DamperRange::Wide);
    assert_eq!(g.brake_size, BrakeSize::Real);
    assert_eq!(g.brake_balance_step, 0.05);
}

#[test]
fn knobs_are_set_by_name_and_bad_ones_are_errors() {
    let k = ModernKnobs {
        set: "damper_scale=0.5,car_model=impulse".into(),
        ..ModernKnobs::default()
    };
    let g = k.globals().unwrap();
    assert_eq!(g.damper_scale, 0.5);
    assert_eq!(g.car_model, CarModel::Impulse);
    let bad = ModernKnobs {
        set: "no_such_knob=1".into(),
        ..ModernKnobs::default()
    };
    assert!(bad.globals().is_err());
    let rates = [(60, true), (120, true), (360, true), (90, false), (150, true), (300, true), (600, true)];
    for (rate, ok) in rates.into_iter().chain([(100, false), (750, false), (1500, false)]) {
        let k = ModernKnobs {
            rate,
            ..ModernKnobs::default()
        };
        assert_eq!(k.check().is_ok(), ok, "{rate}");
    }
    assert!(ModernKnobs::default().check().is_ok());
}

#[test]
fn knobs_out_of_range_are_refused() {
    let with = |set: &str| {
        let k = ModernKnobs {
            set: set.into(),
            ..ModernKnobs::default()
        };
        k.globals()
    };
    for bad in [
        "damper_speed_limit=-1",
        "attitude_rate_limit=NaN",
        "yaw_rate_limit=-0.5",
        "stick_speed=0",
        "stick_saturation=0",
        "wall_reach=1000000000",
        "wall_reach=1.5",
        "blend_speed=inf",
        "asc=perhaps",
        "asc=",
        "asc",
        "brake_axle=5",
    ] {
        let e = with(bad).unwrap_err();
        assert!(e.contains(bad.split('=').next().unwrap_or("")), "{bad}: {e}");
    }
    // spaces around the name and the value are not part of them
    assert!(!with("asc = off").unwrap().asc);
    assert!(with("asc= on , wall_reach = 8").is_ok_and(|g| g.asc && g.wall_reach == 8));
    // a knob set to its own default changes nothing
    assert_eq!(with("damper_speed_limit=1,wall_reach=6,asc=on").unwrap(), ModernGlobals::default());
}
