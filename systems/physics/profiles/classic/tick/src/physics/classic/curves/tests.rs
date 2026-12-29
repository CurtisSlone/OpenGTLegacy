use super::*;
use classic_core::units::{Ang4096, Q12};

#[test]
fn lookup32_clamps_and_interpolates() {
    let xs = [0, 100, 200, 300, 400, 500, 600];
    let ys = [10, 20, 40, 80, 160, 320, 640];
    let f = |v| lookup32(xs.len(), |i| xs[i], |i| ys[i], v);
    assert_eq!(f(-5), 10);
    assert_eq!(f(700), 640);
    assert_eq!(f(150), 30);
    assert_eq!(f(300), 80); // an exact hit of the binary search
    assert_eq!(f(450), 240);
    // truncating toward zero on a falling segment
    let ys2 = [0, -3, -3, -3, -3, -3, -3];
    assert_eq!(lookup32(7, |i| xs[i], |i| ys2[i], 50), -1);
}

#[test]
fn lookup16_takes_the_argument_as_s16() {
    let c = Curve {
        points: vec![(Ang4096(0), Q12(0)), (Ang4096(1024), Q12(4096))],
    };
    assert_eq!(curve16(&c, 512), 2048);
    assert_eq!(curve16(&c, 65536 + 512), 2048);
    assert_eq!(curve16(&c, 2000), 4096);
}

#[test]
fn slip_pair_reads_both_outputs_on_one_axis() {
    let p = |s, f, c| SlipPoint::<Classic> {
        slip: Q12(s),
        force: Q12(f),
        lateral_cap: Q12(c),
    };
    let t = [p(-4096, -100, 0), p(0, 0, 4096), p(4096, 100, 0)];
    assert_eq!(slip_pair(&t, 2048), (50, 2048));
    assert_eq!(slip_pair(&t, -8000), (-100, 0));
}
