use super::*;
use crate::pad::players::{PLAYERS, PlayerInput};
use crate::pad::Controls as GameControls;
use crate::race::{self, DriveRequest, RaceMode};

#[test]
fn shot_kinds_have_codes_of_their_own() {
    let kinds = [
        ShotKind::Free,
        ShotKind::Chase(0),
        ShotKind::Chase(1),
        ShotKind::OnBoard(0),
        ShotKind::Course(3),
        ShotKind::FlyBy,
    ];
    let codes: Vec<_> = kinds.iter().map(|&k| kind_code(k)).collect();
    for (i, a) in codes.iter().enumerate() {
        assert!(codes[i + 1..].iter().all(|b| b != a), "{codes:?}");
    }
}

/// The course's height the chase floor reads is the road under the cars as they are drawn: on the first license
/// test's demonstration, each car's drawn place is a little over the course's height there.
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn the_ground_is_under_the_cars_as_drawn() {
    let root = crate::tests::support::installed_gt2();
    let o = ovol::io::Ovol::shared(&root).expect("the installed OVol");
    let data = profile_classic::load::ClassicData::read(&o).expect("GT2's classic records");
    let code = race::EventCode::new(&data.demos[0].event_id).expect("a license test");
    let req = DriveRequest {
        mode: RaceMode::License { code, demo: true },
        ..DriveRequest::default()
    };
    let mut s = race::build(std::slice::from_ref(&root), &req, &GameControls::default()).expect("the race");
    let inputs = [PlayerInput::default(); PLAYERS];
    let mut seen = 0;
    for t in 0u32..600 {
        if race::tick(&mut s, &inputs).is_none() {
            break;
        }
        if t % 30 != 0 {
            continue;
        }
        for (k, c) in s.model.cars().iter().enumerate() {
            let p = c.draw_position;
            let y = race_world::ground_m(s.model.world(), k, p).expect("a course under the car");
            let over = p[1] - y;
            assert!(
                (-0.2..1.0).contains(&over),
                "tick {t} car {k}: {over} m over the course at {p:?}"
            );
            seen += 1;
        }
    }
    assert!(seen > 10, "{seen}");
}
