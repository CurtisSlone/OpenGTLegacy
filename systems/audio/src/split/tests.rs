use super::*;

#[test]
fn no_two_cars_share_a_voice_and_one_player_is_unchanged() {
    let mut seen = std::collections::BTreeSet::new();
    for k in 0..field::CARS {
        for v in 0..BLOCK {
            assert!(voice(v, k) < END);
            assert_eq!(of(voice(v, k)), Some((v, k)));
            assert!(seen.insert(voice(v, k)), "voice {v} of car {k}");
        }
    }
    let free = [menu::FIRST_VOICE, menu::FIRST_VOICE + 1, START_VOICES[0], START_VOICES[1], END];
    assert!(free.iter().all(|v| !seen.contains(v) && of(*v).is_none()), "the menus' and the start's are free");
    let set = |voice, left| Command::Set { voice, pitch: 1.0, left, right: left };
    assert_eq!(for_player(vec![set(3, 0.5)], 0, level(1)), vec![set(3, 0.5)]);
    assert_eq!(for_player(vec![Command::Stop { voice: 3 }], 1, 1.0), vec![Command::Stop { voice: OTHERS + 3 }]);
    assert_eq!((level(1), level(2)), (1.0, 1.0));
    assert!((level(4) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
}
