use super::*;
use Proximity::{Empty, Near, Occupied};

#[test]
fn heading_wraps_to_plus_minus_a_turn() {
    assert_eq!(wrap_heading(4096), 0);
    assert_eq!(wrap_heading(-4096), 0);
    assert_eq!(wrap_heading(4095), 4095);
}

#[test]
fn proximity_zones() {
    let mut p = [Empty; 8];
    zones(&mut p, 10_000, 100, 5_000, 5_000, 4_000); // ahead, slightly right
    assert_eq!((p[0], p[2]), (Occupied, Near));
    let mut p = [Empty; 8];
    zones(&mut p, 0, -3_000, 5_000, 5_000, 4_000); // alongside on the left
    assert_eq!((p[3], p[5]), (Occupied, Near));
    let mut p = [Empty; 8];
    zones(&mut p, -10_000, 9_000, 5_000, 5_000, 4_000); // behind, right of the box
    assert_eq!(p[6], Occupied);
}

#[test]
fn pair_state_shape() {
    let p = PairState::new(6);
    assert_eq!((p.boxes.len(), p.at(5, 4)), (30, 29));
    assert!(p.fraction.iter().all(|&f| f == 0x1000));
}
