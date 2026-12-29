use super::*;

#[test]
fn a_song_is_told_for_a_few_seconds_once_it_begins() {
    let now = |begun| Some(Now { begun, ..Now::default() });
    let mut s = Strip::default();
    assert!(s.at(None, 1.0).is_none());
    assert!(s.at(now(1), 2.0).is_some() && s.at(now(1), 6.9).is_some());
    assert!(s.at(now(1), 7.1).is_none() && s.at(now(1), 90.0).is_none());
    // the next one, and the same one from its start again
    assert!(s.at(now(2), 91.0).is_some() && s.at(now(2), 97.0).is_none());
    assert!(s.at(now(3), 98.0).is_some());
    // (another career starts the clock again)
    assert!(s.at(now(3), 0.5).is_some());
}

#[test]
fn the_time_as_far_as_it_is_known() {
    let song = |seconds| {
        let mut s = Song::default();
        s.seconds = seconds;
        s
    };
    let now = Now { played: 61.9, ..Now::default() };
    assert_eq!(time(now, &song(225.4)), "1:01 / 3:45");
    assert_eq!(time(now, &song(61.0)), "1:01 / 1:01");
    // (as the Music page has it)
    assert_eq!(time(now, &song(282.7)), "1:01 / 4:43");
    assert_eq!(time(now, &song(0.0)), "1:01");
}

/// Clear of what the race draws at the bottom (the HUD's map and tachometer, the lines after the finish, the pause menu's).
#[test]
fn the_line_is_clear_of_the_hud() {
    for players in 1..=4 {
        for paused in [false, true] {
            let Place::Line { x, y, w, h } = line(players, paused) else { panic!() };
            assert!(y + h <= 1080.0 && x - w * 0.5 >= 0.0 && x + w * 0.5 <= 1920.0);
            // the prompts end at 0.86 of the height and 52 more, the pause menu's line begins at 1000
            assert!(if paused { y + h <= 1000.0 } else { y >= 981.0 });
        }
    }
}
