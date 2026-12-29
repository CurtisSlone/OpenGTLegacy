use super::*;

fn row(laps: (u16, u16), from_m: f64, to_m: f64) -> CameraRow {
    CameraRow { lap_first: laps.0, lap_last: laps.1, from_m, to_m, shot: Shot::Hold }
}

#[test]
fn select_takes_the_first_match_folds_laps_and_wraps() {
    let l = 1000.0;
    let t = CourseCameras {
        lap_fold: 3,
        rows: vec![row((0, 1), 900.0, 100.0), row((1, 1), 100.0, 500.0), row((1, 1), 100.0, 900.0), row((2, 3), 0.0, 1000.0)],
    };
    assert_eq!(t.select(0, 950.0, l), Some(0));
    assert_eq!(t.select(1, 50.0, l), Some(0));
    assert_eq!(t.select(1, 300.0, l), Some(1));
    assert_eq!(t.select(5, 10.0, l), Some(3));
    assert_eq!(t.select(1, 950.0, l), None);
    let no_fold = CourseCameras { lap_fold: 0, rows: vec![row((1, 1), 0.0, 10.0)] };
    assert_eq!(no_fold.select(2, 5.0, l), None);
}

#[test]
fn progress_unwraps_and_guards_an_empty_row() {
    let l = 1000.0;
    assert_eq!(row((1, 1), 100.0, 500.0).progress(300.0, l), 0.5);
    assert_eq!(row((1, 1), 900.0, 100.0).progress(50.0, l), 0.75);
    assert_eq!(row((1, 1), 100.0, 100.0).progress(100.0, l), 0.0);
}

#[test]
fn linear_path_walks_the_part_lengths() {
    let p = Path::Linear(vec![
        PathPoint { length: 0.0, point: [0.0, 0.0, 0.0] },
        PathPoint { length: 100.0, point: [100.0, 0.0, 100.0] },
        PathPoint { length: 300.0, point: [100.0, 300.0, 100.0] },
    ]);
    assert_eq!(p.point(0.0), [0.0, 0.0, 0.0]);
    assert_eq!(p.point(0.25), [100.0, 0.0, 100.0]);
    let half = p.point(0.5);
    assert!((half[1] - 100.0).abs() < 1e-9 && half[0] == 100.0 && half[2] == 100.0);
    assert_eq!(p.point(1.0), [100.0, 300.0, 100.0]);
    assert_eq!(p.first(), Some([0.0, 0.0, 0.0]));
    assert_eq!(Path::Linear(Vec::new()).point(0.5), [0.0; 3]);
}

#[test]
fn cubic_path_parts() {
    let s = PathCubic { length: 100.0, point: [10.0, 20.0, 30.0], coef: [[0.0, 0.0, 8.0]; 3] };
    // one part: its point, whatever the progress
    assert_eq!(Path::Cubic(vec![s]).point(0.7), [10.0, 20.0, 30.0]);
    let p = Path::Cubic(vec![s, PathCubic { point: [0.0; 3], coef: [[1.0, 2.0, 3.0]; 3], ..s }]);
    assert_eq!(p.point(0.0), [10.0, 20.0, 30.0]);
    // a quarter of the way: half of part 0
    assert_eq!(p.point(0.25), [14.0, 24.0, 34.0]);
    // three quarters: half of part 1: 1/8 + 2/4 + 3/2
    assert_eq!(p.point(0.75), [2.125; 3]);
}
