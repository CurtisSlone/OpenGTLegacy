use super::*;

/// A straight road 12 m wide and 1000 m round, a place each 2.5 m, its wall `wall` m to each side from 200 m back
/// on.
struct Road {
    wall: f64,
}

fn road(wall: f64) -> Road {
    Road { wall }
}

impl GridRoad for Road {
    fn closed(&self) -> bool {
        true
    }

    fn length(&self) -> f64 {
        1000.0
    }

    fn point_at(&self, s: f64) -> RoadPoint {
        let s = (s.rem_euclid(1000.0) / 2.5).floor().min(399.0) * 2.5;
        let side = if s < 800.0 { self.wall } else { 8.0 };
        RoadPoint { p: [0.0, s], way: [0.0, 1.0], s, edge: [6.0_f64.min(side); 2], wall: [side; 2], distance: s }
    }

    fn place_of(&self, p: [f64; 2], _distance: f64) -> (f64, f64) {
        (p[1], -p[0])
    }
}

/// The pattern alone, the probe left out.
fn fits(road: &Road, s: f64, n: f64) -> bool {
    let a = road.point_at(s);
    let room = |side: usize, n: f64| a.edge[side] - FROM_EDGE_M >= n && a.wall[side] - FROM_WALL_M >= n;
    room(0, n) && room(1, -n)
}

#[test]
fn the_rows_go_on_as_the_course_has_them() {
    let r = road(8.0);
    let own: Vec<At> = (0..6).map(|k| (980.0 - 8.0 * f64::from(k), if k % 2 == 0 { 2.5 } else { -2.5 })).collect();
    let more = behind_with(&r, &own, 16, &|s, n| fits(&r, s, n));
    assert_eq!(more.len(), 10);
    for (k, p) in more.iter().enumerate() {
        let k = k + 6;
        assert!((p.0 - (980.0 - 8.0 * k as f64)).abs() < 1e-9 && p.1 == if k % 2 == 0 { 2.5 } else { -2.5 }, "{k}: {p:?}");
    }
}

#[test]
fn places_in_one_another_are_found() {
    let m = |x: f64| (x * 65536.0) as i32;
    // (heading 0: the cars face -z, so along is z and across x)
    let course = |g: &[[f64; 2]]| Course { grid_slots: g.iter().map(|p| [m(p[0]), 0, m(p[1])]).collect(), ..Course::default() };
    let rows: Vec<[f64; 2]> = (0..6).map(|k| [if k % 2 == 0 { 2.0 } else { -2.0 }, 4.0 * f64::from(k)]).collect();
    assert_eq!(clear_places(&course(&rows), 6), 6);
    assert_eq!(clear_places(&course(&[&rows[..4], &rows[..2]].concat()), 6), 4);
    assert_eq!(clear_places(&course(&[[0.0, 0.0], [0.2, 3.6], [3.0, 0.0]]), 6), 1);
    assert_eq!(clear_places(&course(&[&rows[..4], &rows[..2]].concat()), 3), 3);
}

#[test]
fn no_room_no_place() {
    let r = road(1.0);
    let own: Vec<At> = (0..6).map(|k| (880.0 - 8.0 * f64::from(k), if k % 2 == 0 { 2.5 } else { -2.5 })).collect();
    let more = behind_with(&r, &own, 16, &|s, n| fits(&r, s, n));
    assert!(!more.is_empty() && more.len() < 10 && more.iter().all(|p| p.0 > 798.0), "{more:?}");
}
