use super::*;

fn row(min: i32, max: i32) -> Row {
    Row { at: 0, value: min, min, max }
}

#[test]
fn a_range_opens_on_both_ends() {
    let ends = |r: Row| (r.min, r.max);
    assert_eq!(ends(wider(row(40, 140), 1000, 17, 255)), (35, 145));
    // nothing without a modifier, at least one step with one, and never past the bounds
    assert_eq!(ends(wider(row(40, 140), 0, 17, 255)), (40, 140));
    assert_eq!(ends(wider(row(1, 5), 400, 0, 100)), (0, 6));
    assert_eq!(ends(wider(row(18, 250), 2000, 17, 255)), (17, 255));
    // a setting the part does not open stays shut, and a row past the bounds is not pulled in
    assert_eq!(ends(wider(row(7, 7), 2000, 0, 100)), (7, 7));
    assert_eq!(ends(wider(row(10, 110), 1000, 17, 100)), (10, 110));
}

#[test]
fn a_brake_step_past_the_last_still_fits_its_byte() {
    for (lo, hi, steps) in [(80, 160, 24), (100, 250, 24), (0, 255, 10), (50, 50, 24)] {
        let top = last_step(lo, hi, steps);
        assert!((steps..256).contains(&top));
        let v = |s: i32| i32::from(vehicle::fit::interp(lo, hi, steps as u8, s as u8));
        assert!((steps..=top).all(|s| v(s) >= i32::from(hi)), "{lo} {hi} {top}");
    }
}
