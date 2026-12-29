use super::*;

#[test]
fn switches_are_read_by_name_and_a_wrong_one_is_an_error() {
    let mut t = Tests::default();
    t.parse("corner=0.95,out,idle,level=amateur").unwrap();
    assert!(t.out && t.idle && !t.two && !t.straight && t.level == Some(Level::Amateur));
    assert_eq!((t.corner, t.brake), (0.95, 0.0));
    assert!(Tests::default().parse("corner=fast").is_err() && Tests::default().parse("fly").is_err());
}

/// Without a switch a race has the physics the game gives it.
#[test]
fn no_switch_leaves_the_physics_alone() {
    let mut c = physics::PhysicsChoice::modern();
    Tests::default().physics(&mut c);
    assert_eq!(c, physics::PhysicsChoice::modern());
}

/// The knife edge: the faster a car rolls back, the wider the window, so a car that slows while it
/// is told "forward" falls out of it.
#[test]
fn the_forward_window_closes_as_the_car_slows() {
    assert_eq!((forward_window(0), forward_window(4096), forward_window(-40_000)), (113, 113, 682));
    assert!(forward_window(-4096) > forward_window(-2048) && forward_window(-2048) > forward_window(0));
}

#[test]
fn a_stand_is_five_seconds_and_a_dead_engine_is_counted() {
    let at = |k: usize, speed: f64, rpm: f64| At { t: 10.0 + k as f64 / RATE, speed, rpm, lap: 1, ..At::default() };
    let mut v: Vec<At> = (0..600).map(|k| if (100..300).contains(&k) { at(k, 0.0, 0.0) } else { at(k, 20.0, 5000.0) }).collect();
    assert_eq!(moments(&v, 1).iter().map(|m| (m.0, m.1)).collect::<Vec<_>>(), [(false, 100)]);
    assert!(counts(&[v.clone()]).ends_with("\t1"));
    v.iter_mut().for_each(|a| a.speed = 20.0);
    assert!(moments(&v, 1).is_empty());
}
