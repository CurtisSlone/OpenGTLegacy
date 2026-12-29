use super::*;
use engine_render::{Range, Vertex};

fn v(uv: [f32; 2]) -> Vertex {
    Vertex {
        position: [0.0; 3],
        normal: [0.0; 3],
        uv,
        color: [255; 4],
    }
}

/// A 2x1 texture: the left texel clear, the right opaque; one face on each half.
#[test]
fn faces_on_clear_texels_are_see_through_under_clip_and_blend_only() {
    for (alpha, want) in [
        (AlphaMode::Opaque, 0),
        (AlphaMode::Clip(0.5), 1),
        (
            AlphaMode::Blend {
                mode: engine_render::BlendMode::Alpha,
                stp: true,
            },
            1,
        ),
    ] {
        let mut p = Probe::default();
        let t = p
            .create_texture(
                &Image {
                    width: 2,
                    height: 1,
                    rgba: vec![0, 0, 0, 0, 9, 9, 9, 255],
                },
                false,
            )
            .unwrap();
        let m = p
            .create_material(&MaterialDesc {
                texture: Some(t),
                alpha,
                wrap: [Wrap::Clamp; 2],
                ..MaterialDesc::default()
            })
            .unwrap();
        let id = p
            .create_mesh(&MeshData {
                vertices: vec![
                    v([0.0, 0.0]),
                    v([0.4, 0.0]),
                    v([0.0, 1.0]),
                    v([0.6, 0.0]),
                    v([1.0, 0.0]),
                    v([1.0, 1.0]),
                ],
                indices: vec![0, 1, 2, 3, 4, 5],
                ranges: vec![Range {
                    first: 0,
                    count: 6,
                    material: m,
                }],
            })
            .unwrap();
        let r = &p.mesh(id).unwrap().ranges[0];
        assert!(r.textured && !r.clear_texture);
        assert_eq!(r.see_through, want, "{alpha:?}");
    }
}

#[test]
fn wraps_follow_the_material() {
    let img = Image {
        width: 4,
        height: 1,
        rgba: (0..4u8).flat_map(|k| [0, 0, 0, k * 10]).collect(),
    };
    assert_eq!(Probe::texel(&img, [1.1, 0.0], [Wrap::Repeat; 2]), 0);
    assert_eq!(Probe::texel(&img, [1.1, 0.0], [Wrap::Clamp; 2]), 30);
    assert_eq!(Probe::texel(&img, [1.1, 0.0], [Wrap::Mirror; 2]), 30);
    assert_eq!(Probe::texel(&img, [-0.1, 0.0], [Wrap::Mirror; 2]), 0);
}
