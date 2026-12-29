use super::*;

#[test]
fn a_figure_the_others_do_not_back_is_held_near_them() {
    // the middle car, and one at each end of what is usual: as they were measured
    for side in [[13.5, 14.1, 15.3, 15.8], [12.3, 12.7, 13.6, 14.9], [6.1, 6.4, 6.9, 8.4]] {
        assert_eq!(agreed(side), side);
    }
    // GT4's Formula car hops on the plane at 12 and at 50 m/s
    let a = agreed([34.6, 14.7, 16.5, 57.0]);
    assert_eq!((a[1], a[2]), (14.7, 16.5));
    assert!(a[0] < 19.0 && a[3] < 23.0, "{a:?}");
    // on another course at all four
    let a = agreed([27.7, 33.6, 30.2, 35.1]);
    assert!(a.iter().all(|x| (13.0..23.0).contains(x)), "{a:?}");
    // and a weak one does not keep its speed
    let a = agreed([0.2, 2.0, 7.7, 11.5]);
    assert!(a[3] == 11.5 && a[0] > 6.0 && a[1] > 6.0, "{a:?}");
}
