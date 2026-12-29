use super::*;

#[test]
fn interpolates_and_clamps() {
    let c = Curve::new(vec![(0.0, 0.0), (1.0, 2.0), (3.0, 2.0)]);
    assert_eq!(c.at(-1.0), 0.0);
    assert_eq!(c.at(0.5), 1.0);
    assert_eq!(c.at(2.0), 2.0);
    assert_eq!(c.at(9.0), 2.0);
    assert_eq!(c.argmax(), 1.0);
}
