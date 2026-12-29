use super::{START, pause_mask};

/// RACEFIX: a Start held from the pause stays out of GT2's word until let go; the other buttons come back at once.
#[test]
fn a_start_held_from_the_pause_is_not_a_new_press() {
    const CROSS: u32 = 0x0800;
    // a race-word bit outside the pause menu's
    const OTHER: u32 = 0x8000;
    let mut kept = 0;
    // paused: the pause-menu buttons stay out (Start, Cross), the rest pass
    assert_eq!(pause_mask(&mut kept, START | CROSS | OTHER, true), OTHER);
    assert_eq!(kept, START);
    // out of the pause with Start and Cross still held: Start stays out, Cross (the throttle) is back
    assert_eq!(pause_mask(&mut kept, START | CROSS, false), CROSS);
    assert_eq!(pause_mask(&mut kept, START, false), 0);
    // let go, then pressed again: a new press
    assert_eq!(pause_mask(&mut kept, 0, false), 0);
    assert_eq!(kept, 0);
    assert_eq!(pause_mask(&mut kept, START, false), START);
    // a pause left with nothing held keeps nothing
    let mut kept = 0;
    pause_mask(&mut kept, 0, true);
    assert_eq!(pause_mask(&mut kept, START, false), START);
}
