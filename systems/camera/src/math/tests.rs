use super::*;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-12
}

#[test]
fn look_along_is_a_right_handed_frame_looking_at_the_target() {
    let d = [3.0, -1.0, 7.0];
    let m = look_along(d);
    let col = |j: usize| [m[0][j], m[1][j], m[2][j]];
    let (right, up, back) = (col(0), col(1), col(2));
    let r = length(d);
    for k in 0..3 {
        assert!(near(back[k], -d[k] / r));
    }
    // unit, orthogonal, right x up = back, up points up
    let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    assert!(near(dot(right, right), 1.0) && near(dot(up, up), 1.0) && near(dot(right, up), 0.0));
    let cross = [right[1] * up[2] - right[2] * up[1], right[2] * up[0] - right[0] * up[2], right[0] * up[1] - right[1] * up[0]];
    for k in 0..3 {
        assert!(near(cross[k], back[k]));
    }
    assert!(up[1] > 0.0 && near(right[1], 0.0));
}

#[test]
fn euler_and_yaw_pitch_agree() {
    let m = euler(0.7, -0.2, 0.0);
    let (y, p) = yaw_pitch(&m);
    assert!(near(y, 0.7) && near(p, -0.2));
    // euler with no roll is the look-along matrix of minus its back axis
    let l = look_along([-m[0][2], -m[1][2], -m[2][2]]);
    for i in 0..3 {
        for j in 0..3 {
            assert!(near(m[i][j], l[i][j]), "{i} {j}");
        }
    }
    assert_eq!(mul(&IDENTITY, &m), m);
}

#[test]
fn angle_diff_takes_the_short_way() {
    assert!(near(angle_diff(0.1, 6.2), 0.1 - 6.2 + core::f64::consts::TAU));
    assert!(near(angle_diff(-3.0, 3.0), core::f64::consts::TAU - 6.0));
}

#[test]
fn look_along_straight_down_and_nowhere() {
    let m = look_along([0.0, -5.0, 0.0]);
    assert_eq!([m[0][2], m[1][2], m[2][2]], [-0.0, 1.0, -0.0]);
    assert_eq!(m[0][0], -1.0);
    let z = look_along([0.0; 3]);
    assert_eq!([z[0][0], z[1][1], z[2][2]], [-1.0, 1.0, -1.0]);
}

fn turned(r: f64) -> M3 {
    let (s, c) = r.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn close(a: &M3, b: &M3) -> bool {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .all(|(x, y)| (x - y).abs() < 1e-9)
}

#[test]
fn a_rotation_slerps_halfway() {
    let m = slerp_columns(&turned(0.0), &turned(1.0), 0.5);
    assert!(close(&m, &turned(0.5)));
    // the ends are taken as they are
    assert_eq!(slerp_columns(&turned(0.2), &turned(1.0), 0.0), turned(0.2));
    assert_eq!(slerp_columns(&turned(0.2), &turned(1.0), 1.0), turned(1.0));
}

#[test]
fn a_scaled_mirrored_frame_keeps_its_scale_and_mirror() {
    let s = |m: M3, k: f64| -> M3 {
        let mut m = m;
        for r in &mut m {
            r[0] *= k;
            r[2] = -r[2];
        }
        m
    };
    let m = slerp_columns(&s(turned(0.0), 2.0), &s(turned(0.6), 2.0), 0.5);
    assert!(close(&m, &s(turned(0.3), 2.0)));
}

#[test]
fn angles_go_the_short_way() {
    use std::f64::consts::TAU;
    let a = lerp_angle(TAU - 0.1, 0.1, 0.5);
    assert!(a.abs() < 1e-12 || (a - TAU).abs() < 1e-12);
}
