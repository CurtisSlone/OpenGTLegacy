use super::*;
use modern_core::settings::ModernGlobals;
use modern_core::settings::generations::DEFAULTS_GENERATION;

/// Every level's recorded choice in every level set: the step rate, the defaults generation and the knob text.
/// Recordings and start files hold these, so none may change.
#[test]
fn each_level_sets_recorded_choice_is_as_recorded() {
    const AMATEUR_5: &str =
        "wall_model=gt2,car_model=rigid,yaw_inertia_gt3=1,grip_scale=1.06,wear_races=off,wear_scale=1,wear_cold=1";
    const MASTER_5: &str = "tire_heat=on,wear_cold=0,yaw_inertia_gt3=0.5,wall_friction=0.4";
    // (set, generation, Amateur's text, Master's text; Professional's is empty)
    let sets = [
        (0, 10, "aids=1", "tire_heat=on"),
        (1, 10, "aids=1", "tire_heat=on"),
        (2, 10, "aids=1", "tire_heat=on,wear_scale=0.2"),
        (3, 11, "aids=1,wall_model=gt2,car_model=rigid", "tire_heat=on,wear_scale=0.2"),
        (
            4,
            12,
            "aids=1,wall_model=gt2,car_model=rigid,yaw_inertia_gt3=1",
            "tire_heat=on,wear_scale=0.2,aids=0,yaw_inertia_gt3=0.5",
        ),
        (5, 13, AMATEUR_5, MASTER_5),
        (6, 14, AMATEUR_5, MASTER_5),
        (7, 14, AMATEUR_5, MASTER_5),
        (8, 15, AMATEUR_5, MASTER_5),
        (9, 15, AMATEUR_5, MASTER_5),
        (255, 15, AMATEUR_5, MASTER_5),
    ];
    for (set, generation, amateur, master) in sets {
        let modern = |rate: u32, text: &str| PhysicsChoice {
            model: ModelKind::Modern,
            modern: ModernKnobs { rate, generation, set: text.into() },
        };
        assert_eq!(choice_in(Level::Classic, set), PhysicsChoice::classic(), "set {set}");
        assert_eq!(choice_in(Level::Amateur, set), modern(60, amateur), "set {set}");
        assert_eq!(choice_in(Level::Professional, set), modern(120, ""), "set {set}");
        assert_eq!(choice_in(Level::Master, set), modern(360, master), "set {set}");
    }
}

#[test]
fn older_level_sets_keep_their_knobs() {
    let m = |l: Level, set: u8| choice_in(l, set).modern;
    assert_eq!(choice(Level::Professional), PhysicsChoice::modern());
    assert_eq!(m(Level::Amateur, LEVEL_SET).generation, DEFAULTS_GENERATION);
    // each set's levels are its own and found again
    for set in 1..=LEVEL_SET {
        for l in Level::ALL {
            assert_eq!(level_of_in(&choice_in(l, set), set), Some(l));
            m(l, set).globals().unwrap();
        }
    }
    assert_eq!(level_of_in(&choice_in(Level::Master, 1), LEVEL_SET), None);
}

/// A level's choice, in any set, is one of its profile's versions, and the typed settings of that version are what
/// the recorded text reads as.
#[test]
fn a_levels_choice_runs_its_profiles_typed_settings() {
    type Typed = fn(u8) -> Option<ModernGlobals>;
    let typed: [(Level, Typed); 3] = [
        (Level::Amateur, profile_amateur::settings),
        (Level::Professional, profile_professional::settings),
        (Level::Master, profile_master::settings),
    ];
    for set in 0..=LEVEL_SET + 1 {
        for (level, settings) in typed {
            let knobs = choice_in(level, set).modern;
            let (is, v) = version_of(&knobs).unwrap_or_else(|| panic!("{level:?} in set {set} is no version"));
            assert_eq!((is, v), (level, version_in(level, set)), "{level:?} in set {set}");
            assert_eq!(settings(v), Some(knobs.globals().unwrap()), "{level:?} in set {set}");
        }
    }
    // (knobs of one's own are no level's)
    let mut own = PhysicsChoice::modern();
    own.modern.set = "blend_floor=0.5".into();
    assert_eq!(version_of(&own.modern), None);
    // the newest set runs each profile's newest version
    let newest = [profile_amateur::VERSION, profile_professional::VERSION, profile_master::VERSION];
    assert_eq!(typed.map(|(l, _)| version_in(l, LEVEL_SET)), newest);
}

/// GT3's handling is whole on Amateur and less of it on each level above; no level adds aids to a car.
#[test]
fn the_levels_step_from_gt3_toward_a_real_car() {
    let levels = [Level::Amateur, Level::Professional, Level::Master];
    let g = levels.map(|l| choice(l).modern.globals().unwrap());
    assert!(g[0].yaw_inertia_gt3 == 1.0 && g.iter().all(|g| g.transfer_gt3));
    let k = g.each_ref().map(|g| g.yaw_inertia_gt3);
    assert!(k[0] > k[1] && k[1] > k[2], "{k:?}");
    assert!(g.iter().all(|g| g.aids == 0.0));
    assert_eq!(g.each_ref().map(|g| g.wear_races), [false, true, true]);
    assert!(g[0].grip_scale > 1.0 && g[1].grip_scale == 1.0 && g[2].grip_scale == 1.0);
    assert!(g[2].wall_friction > g[1].wall_friction);
    // (set 4 has aids, and a session begun on it keeps them)
    let old = levels.map(|l| choice_in(l, 4).modern.globals().unwrap().aids);
    assert_eq!(old, [1.0, 0.25, 0.0]);
}

#[test]
fn every_level_is_a_choice_that_runs_and_is_known_again() {
    for l in Level::ALL {
        let c = choice(l);
        assert!(c.modern.check().is_ok(), "{l:?}");
        assert_eq!(level_of(&c), Some(l));
        assert_eq!((name(&c), key(&c)), (l.name(), l.key()));
        assert_eq!(Level::parse(l.key()), Some(l));
    }
    assert_eq!(choice(Level::Professional), PhysicsChoice::modern());
    let mut own = PhysicsChoice::modern();
    own.modern.set = "blend_floor=0.5".into();
    assert_eq!(level_of(&own), None);
    assert_eq!((name(&own), key(&own)), ("Modern", "modern"));
}
