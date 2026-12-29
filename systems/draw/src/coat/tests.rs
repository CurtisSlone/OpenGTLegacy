use super::*;

#[test]
fn coat_skips_wheels_shadow_and_interior_by_name() {
    for n in ["wheel_fl", "Tyre", "rims", "lod0 tire", "brake-r", "shadow", "Interior"] {
        assert!(coat_skipped(n), "{n}");
    }
    for n in ["body", "trim", "rimless", "lod0", "glass"] {
        assert!(!coat_skipped(n), "{n}");
    }
}

#[test]
fn the_studio_probe_is_neutral_and_lit_from_above() {
    let p = studio_probe();
    let n = p.size as usize;
    let px = |f: usize| {
        let o = ((n / 2) * 6 * n + f * n + n / 2) * 4;
        [p.image.rgba[o], p.image.rgba[o + 1], p.image.rgba[o + 2]]
    };
    let (up, side, down) = (px(2), px(4), px(3));
    assert!(up[0] == up[1] && up[1] == up[2], "{up:?}");
    assert!(up[0] > side[0] && side[0] > down[0], "{up:?} {side:?} {down:?}");
    assert_eq!(studio_probe().image.rgba, p.image.rgba);
}
