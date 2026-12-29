use super::*;
use crate::grip::Grip;
use crate::plan::Plan;
use crate::road::{Place, tests::ring};
use crate::style::Style;

/// A wide ring so large that it is nearly straight, and a driver for it.
fn road() -> Road {
    ring(2000.0, 8.0)
}

fn driver(road: &Road, s: Style) -> Driver {
    let grip = Grip {
        side: [10.0; 4],
        front: [[0.02, 0.04, 0.07, 0.1]; 2],
        brake: 10.0,
        pedal: 1.0,
        pull: vec![4.0; 20],
        top: 70.0,
        launch: 4.0,
        surface: 0,
    };
    let row = s.row();
    Driver {
        plan: Plan::of(road, &grip, &[1.0; 8], row.margin),
        grip,
        row,
        on: [1.0; 8],
        me: Default::default(),
        acts: None,
    }
}

fn car(road: &Road, s: f64, n: f64, on: f64) -> Seen {
    let k = road.station(s);
    Seen { place: Place { k, s: road.at[k].s, n }, on, half: [2.2, 0.9], there: true, ..Seen::default() }
}

fn one(road: &Road, d: &mut Driver, seen: &[Seen], race: Race) -> Wish {
    wish(road, d, seen, 0, 1.0, 0.01, race)
}

#[test]
fn alone_it_drives_the_line_as_fast_as_it_can() {
    let r = road();
    let w = one(&r, &mut driver(&r, Style::Balanced), &[car(&r, 100.0, 0.0, 40.0)], Race::default());
    assert_eq!((w.to, w.cap, w.lift), (0.0, f64::MAX, 1.0));
}

#[test]
fn a_slow_car_is_passed_with_the_gap_of_the_style() {
    let r = road();
    for s in Style::ALL {
        let w = one(&r, &mut driver(&r, s), &[car(&r, 100.0, 0.0, 45.0), car(&r, 140.0, 0.0, 30.0)], Race::default());
        assert!((w.to.abs() - 1.8 - s.row().gap).abs() < 0.05, "{s:?}: {}", w.to);
    }
}

#[test]
fn the_second_version_starts_no_pass_in_a_bend() {
    // where it goes behind a slower car 12 m ahead
    let goes = |r: &Road, race: Race| {
        let seen = [car(r, 100.0, 0.0, 30.0), car(r, 112.0, 0.0, 25.0)];
        one(r, &mut driver(r, Style::Aggressive), &seen, race).to.abs()
    };
    let (bend, straight, waits) = (ring(150.0, 8.0), road(), Race { waits: true, ..Race::default() });
    assert!(goes(&bend, Race::default()) > 1.0 && goes(&bend, waits) < 0.5);
    assert!(goes(&straight, Race::default()) > 1.0 && goes(&straight, waits) > 1.0);
}

#[test]
fn without_a_way_round_it_can_stop_behind() {
    let r = ring(2000.0, 2.2);
    for person in [false, true] {
        let ahead = Seen { person, ..car(&r, 130.0, 0.0, 10.0) };
        let w = one(&r, &mut driver(&r, Style::Aggressive), &[car(&r, 100.0, 0.0, 40.0), ahead], Race::default());
        // 25.6 m to it, 10 m/s2 for both: no more than sqrt(10^2 + 2 * 10 * 25.6)
        assert!(w.cap < 25.0 && w.cap > 10.0, "{}", w.cap);
    }
}

#[test]
fn a_car_beside_it_keeps_its_room() {
    let r = road();
    // (the ring's line runs on its inside: the room is to the right)
    // the other on the line, it 3 m right of it and wishing back
    let seen = [car(&r, 100.0, -3.0, 40.0), car(&r, 100.0, 0.0, 40.0)];
    let w = one(&r, &mut driver(&r, Style::Balanced), &seen, Race::default());
    assert!(w.to < -2.9, "{}", w.to);
}

#[test]
fn it_leans_on_a_car_only_where_the_race_allows_it_and_not_twice() {
    let r = ring(150.0, 8.0);
    let seen = [car(&r, 100.0, -2.6, 30.0), car(&r, 100.0, 0.0, 30.0)];
    let apart = |w: Wish| -w.to - 1.8;
    assert!(apart(one(&r, &mut driver(&r, Style::Aggressive), &seen, Race::default())) > 0.5);
    assert!(apart(one(&r, &mut driver(&r, Style::Assertive), &seen, Race { rubs: true, ..Race::default() })) > 0.5);
    let mut d = driver(&r, Style::Aggressive);
    let w = one(&r, &mut d, &seen, Race { rubs: true, ..Race::default() });
    assert!(apart(w) < 0.0 && w.side_speed <= RUB_SPEED, "{w:?}");
    for _ in 0..(RUB_S / 0.01) as usize + 2 {
        one(&r, &mut d, &seen, Race { rubs: true, ..Race::default() });
    }
    assert!(apart(one(&r, &mut d, &seen, Race { rubs: true, ..Race::default() })) > 0.5 && d.me.traffic.rub < -15.0);
}
