use game::race::FieldCar as Drawn;

use super::*;

/// The music begins with the start signal, also after a pause on the grid, and the menus' own loads do not end theirs.
#[test]
fn the_music_knows_a_race_under_way_from_one_that_waits() {
    use game::{GameState, LoadJob, RaceStep};
    let at = |step, to_go| scene_of(GameState::Race(step), Some(("gt3-tokyo", to_go)), true);
    let race = |paused| Scene::Race { title: Title::of("gt3-tokyo").unwrap(), paused };
    assert_eq!([at(RaceStep::Holding, 90), at(RaceStep::Paused, 90)], [Scene::Quiet; 2]);
    assert_eq!([at(RaceStep::Racing, 0), at(RaceStep::Paused, 0)], [race(false), race(true)]);
    let loads = [LoadJob::Arcade, LoadJob::Catalog, LoadJob::UsedCars, LoadJob::PreRace, LoadJob::Race];
    let quiet = loads.map(|j| scene_of(GameState::Loading(j), None, true) == Scene::Quiet);
    assert_eq!(quiet, [false, false, false, false, true]);
}

#[test]
fn each_car_loads_its_own_sound_and_one_with_nothing_to_draw_loads_none() {
    let mut r = RaceShot::default();
    r.heard.cars = vec![CarHeard::default(); 4];
    r.heard.cars[0].player = true;
    r.heard.cars[2].ghost = true;
    r.key.draw.car_id = Some("gt2-a".into());
    let drawn = |id: &str| Drawn { id: id.into(), sound_variant: 5, turbo: true, ..Drawn::default() };
    // (the last one has nothing to draw, so nothing to load a sound by)
    r.key.draw.field = vec![drawn("gt2-b"), drawn("gt2-c"), drawn("")];
    let t = tick(&r);
    let keys: Vec<_> = t.cars.iter().map(|c| c.key.clone().map(|(k, turbo)| (k.0, k.2, turbo))).collect();
    let key = |id: &str, variant, turbo| Some((id.to_string(), variant, turbo));
    assert_eq!(keys, [key("gt2-a", 0, false), key("gt2-b", 5, true), key("gt2-c", 5, true), None]);
    assert_eq!(t.cars.iter().map(|c| (c.car.player, c.ghost)).collect::<Vec<_>>()[..3], [
        (true, false),
        (false, false),
        (false, true)
    ]);
    // one player: his car alone has a row of its own
    assert_eq!(t.players.each_ref().map(Option::is_some), [true, false, false, false]);
    assert_eq!(t.players[0].as_ref().and_then(|p| p.key.clone()).map(|k| k.0), Some("gt2-a".into()));
}

#[test]
fn the_starts_cues_are_three_beeps_a_second_apart_and_the_start() {
    assert_eq!(tick(&RaceShot::default()).cues, [180, 120, 60, 0]);
}

#[test]
fn a_cars_last_blow_off_and_hit_are_in_its_inputs_with_their_counts() {
    let mut s = SoundShot { blow_offs: 2, blow_off: 2048, ..SoundShot::default() };
    s.hit.count = 3;
    s.hit.impact = 4096;
    let c = car_input(&s);
    assert_eq!((c.blow_off, c.hit.map(|h| h.impact), c.paused), (Some(0.5), Some(1.0), false));
    assert_eq!(shots(&s), Shots { blow_offs: 2, hits: 3 });
}
