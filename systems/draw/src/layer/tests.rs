use super::*;
use ovol::models::records::material as m;
use ovol::models::records::material::LayerKind;

pub(crate) fn material() -> Material {
    Material {
        name: "m".into(),
        base_color: [1.0; 4],
        texture: None,
        variants: Vec::new(),
        paint_slot: None,
        gloss: None,
        metal: None,
        clear_coat: None,
        sampler: m::Sampler::Nearest,
        wrap: [m::Wrap::Repeat; 2],
        alpha: m::Alpha::Opaque,
        vertex_color: m::VertexColor::Modulate,
        double_sided: false,
        depth_write: None,
        reflection: None,
        emissive: None,
        alt: None,
        light: None,
        draw_layer: 0,
        layer_kind: None,
        ps1_sort: None,
        course: None,
        gs: None,
        self_lit: false,
        when_braking: None,
    }
}

fn sort(rule: SortRule, bias: f32) -> Ps1Sort {
    Ps1Sort {
        back: None,
        rule,
        bias,
        front_ccw: true,
        cull: true,
        back_far: true,
    }
}

#[test]
fn the_record_layer_wins() {
    let mut x = material();
    assert_eq!(draw_layer(Some(&x)), 0);
    x.draw_layer = 2;
    x.layer_kind = Some(LayerKind::Decal);
    x.ps1_sort = Some(sort(SortRule::Corners, 4.0));
    assert_eq!(draw_layer(Some(&x)), 2);
    x.draw_layer = -1;
    assert_eq!(draw_layer(Some(&x)), -1);
    x.draw_layer = 100;
    assert_eq!(draw_layer(Some(&x)), MAX);
    assert_eq!(draw_layer(None), 0);
}

#[test]
fn ps1_track_groups_are_layers_lower_group_over() {
    let mut x = material();
    for (bias, want) in [(0.0, 0), (2.0, -1), (4.0, -2), (6.0, -3)] {
        x.ps1_sort = Some(sort(SortRule::Corners, bias));
        assert_eq!(draw_layer(Some(&x)), want, "bias {bias}");
    }
    // trackside models: the nearest corner, or the farthest + 12 m (ground pieces): no plane order
    x.ps1_sort = Some(sort(SortRule::Nearest, 0.0));
    assert_eq!(draw_layer(Some(&x)), 0);
    x.ps1_sort = Some(sort(SortRule::Corners, 12.0));
    assert_eq!(draw_layer(Some(&x)), 0);
    x.ps1_sort = Some(sort(SortRule::Corners, 1.5));
    assert_eq!(draw_layer(Some(&x)), 0);
}

#[test]
fn a_range_layer_adds_within_the_range() {
    assert_eq!(with_range(1, 0), 1);
    assert_eq!(with_range(-1, 2), 1);
    assert_eq!(with_range(MAX, 3), MAX);
    assert_eq!(with_range(-MAX, -3), -MAX);
}
