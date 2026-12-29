use super::*;

fn car(x: f64, y: f64, vy: f64) -> Now {
    Now { p: [x, y], v: [0.0, vy], f: [0.0, 1.0], ..Now::default() }
}

#[test]
fn a_contact_is_named_by_where_the_other_car_was() {
    let half = [2.0, 2.0];
    let a = car(0.0, 0.0, 30.0);
    let (what, into, _) = kind(&a, &car(0.2, 4.1, 25.0), half);
    assert_eq!((what, into), ("rear", 5.0));
    assert_eq!(kind(&a, &car(1.5, 2.0, 28.0), half).0, "quarter");
    assert_eq!(kind(&a, &car(1.8, 0.3, 30.0), half).0, "side");
    assert_eq!(kind(&a, &car(0.0, 4.1, 1.0), half).0, "stopped");
    assert_eq!(kind(&a, &Now { f: [1.0, 0.0], ..car(0.0, 4.1, 20.0) }, half).0, "turned");
    // a car beside it moving over into it closes sideways
    let over = Now { v: [-2.0, 30.0], ..car(1.8, 0.0, 30.0) };
    let (_, into, left) = kind(&a, &over, half);
    assert!((into - 2.0).abs() < 1e-9 && !left);
}
