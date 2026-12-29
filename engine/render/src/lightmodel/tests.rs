use super::*;
use crate::scene::DirLight;

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)
}

/// The fixed-function light, written out from its formula (stored units, no exposure).
#[allow(clippy::too_many_arguments)]
fn fixed_light(
    ma: [f32; 3],
    md: [f32; 3],
    ms: [f32; 3],
    me: [f32; 3],
    p: f32,
    n: [f32; 3],
    amb: [f32; 3],
    lights: &[([f32; 3], [f32; 3], [f32; 3])],
    back: [f32; 3],
) -> [f32; 3] {
    let mut c: [f32; 3] = std::array::from_fn(|k| me[k] + ma[k] * amb[k]);
    for (t, d, s) in lights {
        let nl = dot(n, *t).max(0.0);
        let h = unit([t[0] + back[0], t[1] + back[1], t[2] + back[2]]);
        let nh = dot(n, h).max(0.0).powf(p);
        for k in 0..3 {
            c[k] += md[k] * d[k] * nl + ms[k] * s[k] * nh;
        }
    }
    c.map(|x| x.clamp(0.0, 255.0 / 128.0))
}

#[test]
fn the_specular_model_with_terms_is_the_fixed_function_light() {
    // GT4 Route 5's four lights (diffuse 0.23, 0.30, 0.28, 0.19), a GT3-like paint
    let dirs = [[0.3, 0.8, 0.52], [-0.6, 0.5, 0.62], [0.0, 1.0, 0.0], [0.7, 0.2, -0.68]].map(unit);
    let dif = [0.23, 0.30, 0.28, 0.19];
    let sp = [0.9, 0.76, 1.0, 0.8];
    let lights: Vec<_> = (0..4).map(|k| (dirs[k], [dif[k]; 3], [sp[k]; 3])).collect();
    let (ma, md, ms, me) = ([0.5, 0.4, 0.3], [0.8, 0.1, 0.1], [0.6; 3], [0.02, 0.0, 0.0]);
    let amb = [0.12, 0.13, 0.15];
    let back = unit([0.2, 0.3, 1.0]);
    let s = Shading::specular_terms(ma, md, ms, me, 8.0);
    for n in [
        [0.0, 1.0, 0.0],
        unit([0.3, 0.6, 0.7]),
        unit([-0.9, 0.1, 0.2]),
        [0.0, -1.0, 0.0],
    ] {
        let want = fixed_light(ma, md, ms, me, 8.0, n, amb, &lights, back);
        // stored units (exposure 1)
        let mut l = Light::new(dirs[0], [dif[0]; 3], amb);
        l.specular = [sp[0]; 3];
        for k in 1..4 {
            l.more[k - 1] = Some(DirLight {
                toward: dirs[k],
                color: [dif[k]; 3],
                specular: [sp[k]; 3],
            });
        }
        let got = specular_sum(&s, &l, n, back, 1.0);
        assert!(near(got, want), "{n:?}: {got:?} against {want:?}");
        // GT4's frame at x 2: the light divided by it, the sum times it after is the same light
        let got2 = specular_sum(&s, &l.scaled(0.5), n, back, 2.0).map(|x| x * 2.0);
        assert!(near(got2, want), "{n:?} at x 2: {got2:?} against {want:?}");
    }
    // the clamp at 255 / 128, under the exposure too
    let hot = Light::new([0.0, 1.0, 0.0], [3.0; 3], [1.0; 3]);
    let up = [0.0, 1.0, 0.0];
    // (red: 0.02 + 0.5 + 0.8 x 3 = 2.92, over the top; green: 0.4 + 0.1 x 3 = 0.7)
    let a = specular_sum(&s, &hot, up, back, 1.0);
    assert!((a[0] - SPECULAR_TOP).abs() < 1e-6 && (a[1] - 0.7).abs() < 1e-5, "{a:?}");
    let b = specular_sum(&s, &hot.scaled(0.5), up, back, 2.0).map(|x| x * 2.0);
    assert!((b[0] - SPECULAR_TOP).abs() < 1e-5 && (b[1] - 0.7).abs() < 1e-5, "{b:?}");
}

#[test]
fn the_floor_and_the_model_without_terms() {
    // without terms: ambient + sum diffuse max(N . L, 0), clamped to 0..2, the floor
    let mut l = Light::new([0.0, 1.0, 0.0], [0.4; 3], [0.1; 3]);
    l.floor = 0.3;
    let s = Shading::specular();
    let side = [1.0, 0.0, 0.0];
    assert!(near(specular_sum(&s, &l, side, [0.0, 0.0, 1.0], 1.0), [0.3; 3]), "floored");
    assert!(near(specular_sum(&s, &l, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 1.0), [0.5; 3]));
    let hot = Light::new([0.0, 1.0, 0.0], [3.0; 3], [0.0; 3]);
    assert!(near(specular_sum(&s, &hot, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 1.0), [2.0; 3]));
    // no specular without terms
    let mut sp = Light::new([0.0, 0.0, 1.0], [0.0; 3], [0.0; 3]);
    sp.specular = [1.0; 3];
    assert!(near(specular_sum(&s, &sp, [0.0, 0.0, 1.0], [0.0, 0.0, 1.0], 1.0), [0.0; 3]));
    // with terms: the floor only when an ambient term is above 0
    let lamp = Shading::specular_terms([0.0; 3], [1.0; 3], [0.0; 3], [0.0; 3], 4.0);
    assert!(!lamp.floor());
    assert!(near(specular_sum(&lamp, &l, side, [0.0, 0.0, 1.0], 1.0), [0.0; 3]));
    assert!(Shading::specular_terms([0.2; 3], [1.0; 3], [0.0; 3], [0.0; 3], 4.0).floor());
}

#[test]
fn baked_vertex_colors_are_not_lit_again() {
    // wv = clamp((min(rgb) - 0.98) / 0.02, 0, 1); c x mix(1, lsum, wv)
    let sum = [0.5, 0.6, 0.7];
    assert!(near(specular_factor(sum, [1.0; 3], 1.0), sum));
    assert!(near(specular_factor(sum, [0.5, 0.9, 1.0], 1.0), [1.0; 3]));
    assert!(near(specular_factor(sum, [0.99; 3], 1.0), [0.75, 0.8, 0.85]));
    // under GT4's x 2: the baked color at 1 / 2 (times 2 after: as stored)
    assert!(near(specular_factor(sum, [0.5; 3], 2.0), [0.5; 3]));
}

#[test]
fn the_reflection_weight_and_the_knee() {
    // head on: f = f0 under f_m = f0 + (1 - f0) / 32: the weight's floor 1
    assert_eq!(reflection_weight(0.06, 1.0), 1.0);
    // at 60 degrees: f = 0.06 + 0.94 x 0.5^5 = 0.089375; f_m = 0.089375: exactly 1
    assert!((reflection_weight(0.06, 0.5) - 1.0).abs() < 1e-5);
    // at grazing: (0.06 + 0.94) / 0.089375 = 11.2: clamped to 1.6
    assert_eq!(reflection_weight(0.06, 0.0), 1.6);
    // 0.3: f = 0.06 + 0.94 x 0.7^5 = 0.21799; / 0.089375 = 2.44: 1.6
    assert_eq!(reflection_weight(0.06, 0.3), 1.6);
    // 0.45: 0.06 + 0.94 x 0.55^5 = 0.107302; / 0.089375 = 1.2006
    assert!((reflection_weight(0.06, 0.45) - 1.2006).abs() < 1e-3);
    // dark paint: no knee (luma under 0.5), the sum as is
    let kn = Knee {
        ramp: (0.50, 0.66),
        shoulder: 0.58,
        ceiling: 0.93,
        cut: 0.4,
    };
    assert!(near(knee(&kn, [0.2, 0.1, 0.1], [0.5; 3]), [0.7, 0.6, 0.6]));
    // white paint: the reflection cut by 0.4 and the sum eased under 0.93
    let k = knee(&kn, [0.9; 3], [0.75; 3]);
    let s = 0.9 + 0.75 * 0.6;
    let want = 0.58 + 0.35 * (1.0 - (-(s - 0.58) / 0.35f32).exp());
    assert!(near(k, [want; 3]), "{k:?}");
    assert!(k[0] < 0.93);
}

#[test]
fn the_highlight_limit_eases_bright_paint_under_the_ceiling() {
    // dark paint passes, white is held under the ceiling, the order kept
    assert!(near(highlight([0.3, 0.2, 0.1]), [0.3, 0.2, 0.1]));
    let w = highlight([1.5; 3]);
    assert!(w[0] < LIMIT.ceiling && w[0] > LIMIT.shoulder, "{w:?}");
    // a dark paint under a bright coat is held too
    let d = limit([0.2; 3], [1.5; 3]);
    assert!(d[0] < LIMIT.ceiling, "{d:?}");
    // over white paint the coat adds less (the cut)
    assert!(limit([0.9; 3], [0.3; 3])[0] - highlight([0.9; 3])[0] < limit([0.2; 3], [0.3; 3])[0] - 0.2);
    assert!(highlight([1.0; 3])[0] < w[0]);
    // the specular at most SPEC_SHARE of the rest
    let c = spec_capped([1.0, 0.1, 0.0], [0.8, 0.8, -0.2]);
    assert!(near(c, [0.8 * crate::SPEC_SHARE, 0.1, 0.0]), "{c:?}");
}
