use super::*;

fn touch(impact: i16) -> Option<Touch> {
    Some(Touch { car: false, impact, push: 0.0 })
}

#[test]
fn a_hit_is_heard_once_and_a_harder_one_again() {
    let mut h = HitShot::default().after(touch(40));
    assert_eq!(h.count, 0, "a graze");
    h = h.after(touch(300));
    assert_eq!((h.count, h.impact), (1, 300));
    // along the wall for five seconds
    for k in 0..150 {
        h = h.after(touch(200 + (k * 37 % 100) as i16));
    }
    assert_eq!(h.count, 1);
    h = h.after(touch(900));
    assert_eq!((h.count, h.impact), (2, 900));
    // the same again: not within 0.6 s, but after a second
    let wait = |n: usize| (0..n).fold(h, |h, _| h.after(None)).after(touch(900)).count;
    assert_eq!((wait(1), wait(18), wait(30)), (2, 2, 3));
}
