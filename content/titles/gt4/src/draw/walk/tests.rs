use super::*;

fn op(code: u8, f: &[f32]) -> Vec<u8> {
    let mut v = vec![code];
    for x in f {
        v.extend_from_slice(&x.to_le_bytes());
    }
    v
}

#[test]
fn translate_then_turn_apply_locally() {
    let mut m = IDENTITY;
    place_op(&op(0x11, &[1.0, 2.0, 3.0]), 0, &mut m);
    place_op(&op(0x14, &[90.0]), 0, &mut m);
    let p = place_point(&m, [0.0, 1.0, 0.0]);
    assert!(
        (p[0] - 1.0).abs() < 1e-5 && (p[1] - 2.0).abs() < 1e-5 && (p[2] - 4.0).abs() < 1e-5,
        "{p:?}"
    );
    assert!(!place_mirrors(&m));
}

#[test]
fn a_negative_scale_mirrors() {
    let mut m = IDENTITY;
    place_op(&op(0x12, &[-1.0, 1.0, 1.0]), 0, &mut m);
    assert!(place_mirrors(&m));
    assert_eq!(place_point(&m, [0.5, 0.25, 0.0]), [-0.5, 0.25, 0.0]);
    assert_eq!(place_dir(&m, [1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0]);
}

#[test]
fn the_alpha_test_gives_the_lowest_kept_picture_alpha() {
    let st = |ate, atst, atest| GsState {
        ate,
        atst,
        atest,
        ..GsState::default()
    };
    // the entry state: GREATER 0x20 keeps GS alpha 0x21 and up, the picture's 0x42 (x 2)
    assert_eq!(GsState::default().keep_min(), 0x41);
    // the body paint's GREATER 0: only alpha 0 is cut
    assert_eq!(st(true, (6, 0), None).keep_min(), 1);
    assert_eq!(st(true, (5, 0x10), None).keep_min(), 0x20);
    // off, ALWAYS, or a fail mode that still writes color: every texel
    assert_eq!(st(false, (6, 0x20), None).keep_min(), 0);
    assert_eq!(st(true, (1, 0x20), None).keep_min(), 0);
    assert_eq!(st(true, (6, 0x7F), Some(3)).keep_min(), 0);
    assert_eq!(st(true, (6, 0x7F), Some(0)).keep_min(), 0xFF);
    // the test itself, whatever the fail mode
    assert_eq!(st(true, (6, 0x7F), Some(3)).pass_min(), 0xFF);
    assert_eq!(st(false, (6, 0x7F), Some(3)).pass_min(), 0);
}

#[test]
fn a_blend_that_passes_only_full_alpha_and_writes_depth_splits() {
    let b = |atst: (u8, u8), atest, zwrite, va: u8| Batch {
        verts: vec![Vertex {
            p: [0.0; 3],
            n: None,
            c: Some([0x80, 0x80, 0x80, va]),
            uv: [0.0; 2],
        }],
        tris: Vec::new(),
        tex: 1,
        prim: Some(PRIM_ABE | 0x14),
        gs: GsState {
            zwrite,
            atest,
            atst,
            ..GsState::default()
        },
    };
    // gt4-ford0013's body: GREATER 0x7F, RGB_ONLY on failing texels, depth written
    assert_eq!(
        b((6, 0x7F), Some(3), true, 0x80).full_split(),
        Some(Split {
            keep: 0xFF,
            fail_blends: true
        })
    );
    assert_eq!(
        b((5, 0x80), Some(0), true, 0x80).full_split(),
        Some(Split {
            keep: 0xFF,
            fail_blends: false
        })
    );
    // no depth write, a lower test, or a vertex alpha that fails every texel: an ordinary blend
    assert_eq!(b((6, 0x7F), Some(3), false, 0x80).full_split(), None);
    assert_eq!(b((6, 0x20), Some(3), true, 0x80).full_split(), None);
    assert_eq!(b((6, 0x7F), Some(3), true, 0x40).full_split(), None);
}

#[test]
fn the_black_see_through_hull_is_the_light_shadow() {
    let b = |rgb: u8, a: u8, tex: u16| Batch {
        verts: vec![
            Vertex {
                p: [0.0; 3],
                n: None,
                c: Some([rgb, rgb, rgb, a]),
                uv: [0.0; 2],
            };
            3
        ],
        tris: vec![[0, 1, 2]],
        tex,
        prim: Some(PRIM_ABE | 0x04),
        gs: GsState {
            zwrite: false,
            fbmask: 0xFF00_0000,
            ate: false,
            ..GsState::default()
        },
    };
    assert!(b(0, 0x4D, 0).is_light_shadow());
    // a tint card with color, an opaque black, a textured one: kept
    assert!(!b(0x10, 0x4D, 0).is_light_shadow());
    assert!(!b(0, 0x80, 0).is_light_shadow());
    assert!(!b(0, 0x4D, 1).is_light_shadow());
}
