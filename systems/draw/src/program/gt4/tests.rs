use super::*;
use ovol::models::records::draw::{GsTex, GsVertex, TexelAlpha, TexelMeaning};

fn state(alpha: u8, prim: Option<u16>, ate: bool, atst: (u8, u8), afail: Option<u8>, fbmsk: u32) -> GsState {
    GsState {
        prim,
        alpha,
        fix: 0,
        test: GsTest {
            ate,
            atst: atst.0,
            aref: atst.1,
            afail,
            date: None,
            datm: None,
            zte: None,
            ztst: None,
        },
        fbmsk,
        zmsk: false,
        tex: Some(GsTex { tcc: true, tfx: 0 }),
        kind: None,
        light_program: None,
        vertex: GsVertex::Normals,
        texel_alpha: TexelMeaning::Unknown,
    }
}

fn range(part: TexelPart) -> RangeFacts {
    RangeFacts {
        runs: vec![StateRun {
            triangles: 1,
            state: 0,
            model: 0,
            draw: 0,
            batch: 0,
            texels: part,
        }],
    }
}

fn mat(min: u8) -> MaterialFacts {
    MaterialFacts {
        when: None,
        texels: Some(TexelAlpha {
            min,
            max: 255,
            clear: u32::from(min < 0x80),
            partial: 1,
        }),
    }
}

#[test]
fn the_alpha_comes_from_the_test() {
    let st = |s: GsState| vec![NativeState::Gs(s)];
    // the body paint: GREATER 0 keeps alpha 1 and up: cut where the picture has alpha 0
    let paint = st(state(0x44, Some(0x14), true, (6, 0), None, 0));
    assert_eq!(
        range_alpha(&paint, &mat(0), &range(TexelPart::Whole)),
        Ok(Some(Alpha::Clip { cutoff: 0.5 / 255.0 }))
    );
    // a picture with nothing under the test: opaque
    assert_eq!(
        range_alpha(&paint, &mat(0x10), &range(TexelPart::Whole)),
        Ok(Some(Alpha::Opaque))
    );
    // the entry test GREATER 0x20 keeps 0x41 and up
    let e = st(state(0x44, Some(0x14), true, (6, 0x20), None, 0));
    assert_eq!(
        range_alpha(&e, &mat(0x10), &range(TexelPart::Whole)),
        Ok(Some(Alpha::Clip {
            cutoff: (65.0 - 0.5) / 255.0
        }))
    );
    // a blend, an add
    let b = st(state(0x44, Some(0x54), true, (6, 0x20), None, 0));
    assert_eq!(
        range_alpha(&b, &mat(0), &range(TexelPart::Whole)),
        Ok(Some(Alpha::Blend {
            mode: Blend::Alpha,
            stp: false
        }))
    );
    let a = st(state(0x48, Some(0x54), true, (6, 0x20), None, 0));
    assert_eq!(
        range_alpha(&a, &mat(0), &range(TexelPart::Whole)),
        Ok(Some(Alpha::Blend {
            mode: Blend::Add,
            stp: false
        }))
    );
    // the full-alpha split: the passing side opaque at 0xFF, the failing side blended
    let f = st(state(0x44, Some(0x54), true, (6, 0x7F), Some(3), 0));
    assert_eq!(
        range_alpha(&f, &mat(0), &range(TexelPart::Passing)),
        Ok(Some(Alpha::Clip { cutoff: 254.5 / 255.0 }))
    );
    assert_eq!(
        range_alpha(&f, &mat(0), &range(TexelPart::Failing)),
        Ok(Some(Alpha::Blend {
            mode: Blend::Alpha,
            stp: false
        }))
    );
    // a sheen (C = Ad) and an alpha-only mask: left out
    let sheen = st(state(0x58, Some(0x54), true, (6, 0x20), None, 0));
    assert_eq!(range_alpha(&sheen, &mat(0), &range(TexelPart::Whole)), Ok(None));
    let mask = st(state(0x44, Some(0x14), true, (6, 0x20), None, 0x00FF_FFFF));
    assert_eq!(range_alpha(&mask, &mat(0), &range(TexelPart::Whole)), Ok(None));
    // a brake-state material: cut even with no texel under the test
    let mut when = mat(0x10);
    when.when = Some(ovol::models::records::draw::SwitchCase { var: 0, case: 1 });
    assert_eq!(
        range_alpha(&e, &when, &range(TexelPart::Whole)),
        Ok(Some(Alpha::Clip { cutoff: 64.5 / 255.0 }))
    );
}

#[test]
fn the_hull_is_sheared_away_from_the_light() {
    // a light 45 degrees up toward +x: a point 1 m up lands 1 m toward -x, 2 cm over the ground
    let s = shear([1.0, 1.0, 0.0]).expect("shear");
    let p = engine_render::mat4_transform_point(&s, [0.0, 1.0, 0.0]);
    assert!(
        (p[0] + 1.0).abs() < 1e-6 && (p[1] - 0.021).abs() < 1e-6 && p[2].abs() < 1e-6,
        "{p:?}"
    );
    assert!(shear([1.0, 0.01, 0.0]).is_none());
    // a car turned a quarter about y sees the light from its side
    let turn: Mat4 = [
        [0.0, 0.0, -1.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
        [5.0, 0.0, 0.0, 1.0],
    ];
    let l = into_item(&turn, [1.0, 1.0, 0.0]).expect("invertible");
    assert!(
        (l[0]).abs() < 1e-6 && (l[1] - 1.0).abs() < 1e-6 && (l[2] - 1.0).abs() < 1e-6,
        "{l:?}"
    );
    assert_eq!(hull_tint([0.2, 0.4, 1.0, 1.7], Some(2.0)), [0.1, 0.2, 0.5, 1.7]);
}

#[test]
fn brake_glow_left_out_as_legacy() {
    // legacy gt4-ovol RENDER-PASS-GT4: the brake discs' glow not drawn; the discs and calipers are
    assert!(!draws_role(PartRole::BrakeGlow));
    assert!(draws_role(PartRole::Brake));
    assert!(draws_role(PartRole::Rim) && draws_role(PartRole::LampGlow));
}
