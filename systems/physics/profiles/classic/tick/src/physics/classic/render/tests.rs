use super::*;

#[test]
fn apply_lv_is_the_matrix_product_for_small_vectors() {
    // a rotation about y by 90 degrees with a translation: the split product equals the plain one
    let mut m = Transform::<Q12, CourseLen>::default();
    m.rotation = [
        [Q12(0), Q12(0), Q12(4096)],
        [Q12(0), Q12(4096), Q12(0)],
        [Q12(-4096), Q12(0), Q12(0)],
    ];
    m.translation = Vec3 {
        x: CourseLen(1000),
        y: CourseLen(-20),
        z: CourseLen(7),
    };
    for v in [[16, -32, 4800], [-12345, 6789, -42], [0x7FF0, -0x7FF0, 3]] {
        let got = apply_lv(&m, v);
        let want = [1000 + v[2], -20 + v[1], 7 - v[0]];
        assert_eq!(got, want, "{v:?}");
    }
}

#[test]
fn render_matrix_maps_the_axes() {
    let b = Basis {
        forward: Vec3 {
            x: Q12(1),
            y: Q12(2),
            z: Q12(3),
        },
        lateral: Vec3 {
            x: Q12(4),
            y: Q12(5),
            z: Q12(6),
        },
        up: Vec3 {
            x: Q12(7),
            y: Q12(8),
            z: Q12(9),
        },
    };
    let m = render_matrix(1, 2, 3, &b);
    assert_eq!(
        m.translation,
        Vec3 {
            x: CourseLen(16),
            y: CourseLen(48),
            z: CourseLen(-32)
        }
    );
    assert_eq!(m.rotation[0].map(|q| q.0), [4, 7, -1]);
    assert_eq!(m.rotation[1].map(|q| q.0), [6, 9, -3]);
    assert_eq!(m.rotation[2].map(|q| q.0), [-5, -8, 2]);
}

#[test]
fn smoke_pool_cycle() {
    let mut p = SmokePool::<Classic>::default();
    p.reset();
    let cycle = [4096i16; 16];
    assert_eq!(p.allocate(0, 1, &cycle), None, "no puffs below 2 fields a frame");
    let a = p.allocate(0, 2, &cycle).unwrap();
    let b = p.allocate(0, 2, &cycle).unwrap();
    assert_eq!((a, b, p.live, p.free), (0, 1, 1, 2));
    p.puffs[a].life = 0x90 * 2;
    p.puffs[b].life = 0x50;
    p.age();
    // b died (0x50 - 0x90 < 0), a lives on
    assert_eq!(
        (p.live, p.free, p.puffs[a].scale, p.puffs[a].position.y.0),
        (0, 1, 8, 0x444)
    );
    assert_eq!(p.puffs[b].next, 2);
}
