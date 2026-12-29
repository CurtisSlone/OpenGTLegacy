use super::*;
use classic_core::units::CourseDistanceQ;

fn car(lap: i16, d: i32, fin: FinishState) -> (LapProgress, CourseProgress<Classic>) {
    (
        LapProgress {
            lap,
            finish: fin,
            ..Default::default()
        },
        CourseProgress {
            distance: CourseDistanceQ(d),
        },
    )
}

#[test]
fn sorts_by_lap_then_distance_and_freezes_finished() {
    let cars = [
        car(1, 100, FinishState::Racing),
        car(1, 300, FinishState::Racing),
        car(2, 50, FinishState::Racing),
    ];
    let (mut laps, prog): (Vec<_>, Vec<_>) = cars.into_iter().unzip();
    let mut o = RunningOrder::start(3);
    o.sort(&mut laps, &prog);
    assert_eq!(o.order, [CarIndex(2), CarIndex(1), CarIndex(0)]);
    assert_eq!(o.place(CarIndex(0)).0.get(), 3);
    // car 1 finishes and is ranked; car 0 then has more laps but cannot pass the ranked car
    laps[1].finish = FinishState::JustFinished;
    o.sort(&mut laps, &prog);
    assert_eq!(laps[1].finish, FinishState::Ranked);
    laps[0].lap = 5;
    o.sort(&mut laps, &prog);
    assert_eq!(o.order, [CarIndex(2), CarIndex(1), CarIndex(0)]);
    // backward over the line counts one lap less
    laps[2].backward_over_line = true;
    assert_eq!(rank_lap(&laps[2]), 1);
}

#[test]
fn an_unranked_car_reads_place_zero_until_sorted() {
    let cars = [car(1, 100, FinishState::Racing)];
    let (mut laps, prog): (Vec<_>, Vec<_>) = cars.into_iter().unzip();
    let mut o = RunningOrder::start(1);
    o.unranked = vec![true];
    assert_eq!(o.place_byte(0), 0);
    o.sort(&mut laps, &prog);
    assert_eq!(o.place_byte(0), 1);
    assert_eq!(o.unranked, [false]);
}
