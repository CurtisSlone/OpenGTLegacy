use super::*;
use classic_core::units::CourseDistanceQ;

#[test]
fn the_lap_from_the_start_distance() {
    let t = CourseTiming::<Classic> {
        length: CourseDistanceQ(1000 << 16),
        sector_lines: vec![CourseDistanceQ(300 << 16), CourseDistanceQ(600 << 16)],
        point_to_point: false,
        dirt: false,
    };
    // behind the start line (the end of the lap): lap 0, line 0; past it: lap 1, the next line
    assert_eq!(start_lap(&t, 990 << 16), (0, 0));
    assert_eq!(start_lap(&t, 10 << 16), (1, 0));
    assert_eq!(start_lap(&t, 400 << 16), (1, 1));
}

#[test]
fn slots_and_the_front_first() {
    assert_eq!(slot(Some(4), 0), 4);
    assert_eq!(slot(None, 2), 2);
    // GT Mode: slot 0 the player's at grid 5, the picks at 4, 3, ...; a free drive's one car on its index
    assert_eq!(front_first([Some(5), Some(4), Some(3)]), vec![2, 1, 0]);
    assert_eq!(front_first([None, Some(0)]), vec![0, 1]);
}

#[test]
fn stalls_six_apart_are_shared() {
    let mut rs: Vec<CarRaceState> = (0..8)
        .map(|k| CarRaceState {
            pit_box_node: 8 - k as u8,
            ..Default::default()
        })
        .collect();
    share_pit_stalls(&mut rs);
    assert_eq!(rs[6].pit_box_node, rs[0].pit_box_node);
    assert_eq!(rs[7].pit_box_node, rs[1].pit_box_node);
}
