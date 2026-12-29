use super::*;
use classic_core::units::CourseDistanceQ;

fn params() -> RubberBandParams {
    // speed-up e[26..28] = 10, 15, 4 (10 % from 15 m to 40 m), slow-down 25 / 10 / 3
    RubberBandParams {
        enabled: true,
        slow_strength: Q12((25 << 12) / 100),
        slow_start: CourseDistanceQ(10 << 16),
        slow_full: CourseDistanceQ((3 * 5) << 17),
        speed_strength: Q12((10 << 12) / 100),
        speed_start: CourseDistanceQ(15 << 16),
        speed_full: CourseDistanceQ((4 * 5) << 17),
        scale: Q12(4096),
        reference: BandReference::Player,
    }
}

#[test]
fn behind_speeds_up_ahead_slows_down() {
    let p = params();
    let r = BandCar {
        lap: 1,
        distance: 100 << 16,
        ..Default::default()
    };
    // 50 m behind: full speed-up 4096 + 409
    assert_eq!(
        time_scale(
            &p,
            &r,
            &BandCar {
                lap: 1,
                distance: 50 << 16,
                ..Default::default()
            },
            1 << 30
        ),
        Some(4505)
    );
    // 5 m behind: inside the start
    assert_eq!(
        time_scale(
            &p,
            &r,
            &BandCar {
                lap: 1,
                distance: 95 << 16,
                ..Default::default()
            },
            1 << 30
        ),
        Some(4096)
    );
    // 50 m ahead: full slow-down 4096 - 1024
    assert_eq!(
        time_scale(
            &p,
            &r,
            &BandCar {
                lap: 1,
                distance: 150 << 16,
                ..Default::default()
            },
            1 << 30
        ),
        Some(3072)
    );
    // finished: untouched
    assert_eq!(
        time_scale(
            &p,
            &r,
            &BandCar {
                finished: true,
                ..Default::default()
            },
            1 << 30
        ),
        None
    );
}

#[test]
fn lap_line_wrap() {
    // the reference just crossed the line (lap 2, 1 m) and the car is 1 m before it (lap 1): 2 m behind
    let (l, d) = gap(
        &BandCar {
            lap: 2,
            distance: 1 << 16,
            ..Default::default()
        },
        &BandCar {
            lap: 1,
            distance: 999 << 16,
            ..Default::default()
        },
        1000 << 16,
    );
    assert_eq!((l, d), (0, 2 << 16));
}

#[test]
fn neighbor_pairs() {
    let p = RubberBandParams {
        reference: BandReference::Neighbor,
        ..params()
    };
    let order: Vec<CarIndex> = [3, 1, 0, 2, 4].map(CarIndex).to_vec();
    // the player is 3rd: car 3 against car 1, car 1 against the player; car 2 against the player, 4 against 2
    assert_eq!(
        pairs(&p, RaceKind::Race, &order, 3, 5, 1),
        vec![(1, 3), (0, 1), (0, 2), (2, 4)]
    );
}
