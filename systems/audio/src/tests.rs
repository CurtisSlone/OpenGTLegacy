use super::*;

fn car(rpm: f32, throttle: f32) -> CarInput {
    CarInput {
        rpm,
        load: 0.5,
        throttle,
        ..CarInput::default()
    }
}

#[test]
fn a_race_starts_then_updates_then_stops_the_engine() {
    let mut s = RaceSound::new();
    let a = s.frame(Some(&car(3000.0, 0.25)));
    assert!(matches!(
        a.as_slice(),
        [Command::Start {
            voice: ENGINE_VOICE,
            source: Source::EngineTone,
            ..
        }]
    ));
    assert!(
        s.frame(Some(&car(3000.0, 0.25))).is_empty(),
        "nothing changed, nothing sent"
    );
    let b = s.frame(Some(&car(6000.0, 1.0)));
    assert!(matches!(b.as_slice(), [Command::Set { .. }]));
    let c = s.frame(None);
    assert_eq!(c, vec![Command::Stop { voice: ENGINE_VOICE }]);
    assert!(s.frame(None).is_empty());
}

#[test]
fn pause_silences_and_continue_starts_again() {
    let mut s = RaceSound::new();
    s.frame(Some(&car(3000.0, 0.5)));
    let p = CarInput {
        paused: true,
        ..car(3000.0, 0.5)
    };
    assert_eq!(s.frame(Some(&p)), vec![Command::Stop { voice: ENGINE_VOICE }]);
    assert!(matches!(
        s.frame(Some(&car(3000.0, 0.5))).as_slice(),
        [Command::Start { .. }]
    ));
}

#[test]
fn pitch_is_linear_in_rpm_and_idles_at_the_floor() {
    let (p3, _) = engine_tone(&car(3000.0, 0.0));
    let (p6, _) = engine_tone(&car(6000.0, 0.0));
    assert!((p6 / p3 - 2.0).abs() < 1e-6);
    assert_eq!(engine_tone(&car(0.0, 0.0)).0, engine_tone(&car(IDLE_RPM, 0.0)).0);
    assert_eq!(engine_tone(&car(f32::NAN, 0.0)).0, IDLE_RPM / 60.0 * FIRINGS_PER_REV);
}

#[test]
fn level_rises_with_throttle_and_stays_in_range() {
    let (_, lo) = engine_tone(&car(3000.0, 0.0));
    let (_, hi) = engine_tone(&car(3000.0, 1.0));
    assert!(lo > 0.0 && hi > lo && hi <= ENGINE_LEVEL);
    let (_, over) = engine_tone(&CarInput {
        rpm: 3000.0,
        load: 9.0,
        throttle: 9.0,
        ..CarInput::default()
    });
    assert!(over <= ENGINE_LEVEL);
}
