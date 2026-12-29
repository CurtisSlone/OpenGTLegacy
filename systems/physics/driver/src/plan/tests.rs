use super::*;

pub fn car() -> Grip {
    Grip {
        side: [14.0, 14.5, 15.0, 16.0],
        front: [[0.03, 0.06, 0.1, 0.14]; 2],
        brake: 12.0,
        pedal: 1.0,
        pull: vec![6.0; 24],
        top: 70.0,
        launch: 6.0,
        surface: 0,
    }
}

#[test]
fn a_ring_is_driven_at_the_grip() {
    let r = super::super::road::tests::ring(100.0, 5.0);
    let p = Plan::of(&r, &car(), &[1.0; 8], 0.0);
    // (15.2 m/s2 on 96.3 m)
    assert!((p.speed[20] - 38.4).abs() < 0.7, "{}", p.speed[20]);
    let slow = Plan::of(&r, &car(), &[1.0; 8], 0.05);
    assert!((slow.speed[20] / p.speed[20] - 0.95).abs() < 0.01);
}
