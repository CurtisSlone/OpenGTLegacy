use super::*;

#[test]
fn gravity_is_40141_per_second() {
    // one 30 Hz tick (dt 2184): 40141 x 2184 >> 16
    assert_eq!(gravity(2184), (40141 * 2184) >> 16);
    assert_eq!(half(-3), -1);
}

#[test]
fn pit_jack_modes() {
    // 30 ticks a second: rising for the last half second of 5 s, held from 0.5 s, down below
    assert_eq!(pit_jack_height(10, 30), (0, 0));
    assert_eq!(pit_jack_height(60, 30), (1228, 2));
    assert_eq!(pit_jack_height(150, 30).1, 1);
    assert_eq!(pit_jack_height(150, 30).0, 0);
}
