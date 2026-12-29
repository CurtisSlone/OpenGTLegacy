use super::draw::{DrawKey, Step, draw_order};
use super::pipeline::layer_bias;
use crate::scene::Layer;

fn key(layer: Layer, blend: bool, dist: f32, draw_layer: i8, mat: u32) -> DrawKey {
    (layer, Step::of(false, blend, false), dist, draw_layer, mat, 0)
}

#[test]
fn opaque_draws_sort_by_draw_layer_first() {
    let mut v = [
        key(Layer::Scene, false, 1.0, 1, 0),
        key(Layer::Scene, true, 9.0, -1, 5),
        key(Layer::Scene, false, 1.0, 0, 7),
        key(Layer::Scene, false, 1.0, -1, 9),
        key(Layer::Backdrop, false, 0.0, 3, 2),
        key(Layer::Scene, false, 1.0, 0, 3),
        key(Layer::Backdrop, false, 0.0, -2, 1),
    ];
    v.sort_by(|a, b| draw_order(*a, *b));
    let got: Vec<(i8, u32)> = v.iter().map(|k| (k.3, k.4)).collect();
    // the backdrop in listed order, the opaque passes -1, 0, 1 (by material within one), the blended last
    assert_eq!(got, [(3, 2), (-2, 1), (-1, 9), (0, 3), (0, 7), (1, 0), (-1, 5)]);
}

#[test]
fn blended_draws_stay_far_to_near_and_tie_by_draw_layer() {
    let mut v = [
        key(Layer::Scene, true, 4.0, 2, 0),
        key(Layer::Scene, true, 4.0, 0, 1),
        key(Layer::Scene, true, 9.0, 5, 2),
        key(Layer::Scene, true, 1.0, -3, 3),
    ];
    v.sort_by(|a, b| draw_order(*a, *b));
    let got: Vec<u32> = v.iter().map(|k| k.4).collect();
    assert_eq!(got, [2, 1, 0, 3]);
}

#[test]
fn ground_decals_draw_between_the_ground_and_the_rest() {
    let k = |ground, blend, decal, dist, mat| (Layer::Scene, Step::of(ground, blend, decal), dist, 0i8, mat, 0u32);
    let mut v = [
        k(false, true, false, 9.0, 0), // a far glass pane
        k(false, false, false, 1.0, 1), // a car
        k(true, true, true, 2.0, 2), // a near shadow on the road
        k(true, true, false, 8.0, 3), // a fence of the course (not on the ground): blended as usual
        k(true, false, false, 5.0, 4), // the road
        k(true, true, true, 7.0, 5), // a far shadow
        k(false, true, true, 6.0, 6), // a decal material on another item: blended as usual
    ];
    v.sort_by(|a, b| draw_order(*a, *b));
    let got: Vec<u32> = v.iter().map(|k| k.4).collect();
    assert_eq!(got, [4, 5, 2, 1, 0, 3, 6]);
}

#[test]
fn the_depth_bias_is_steps_per_layer() {
    for l in [-3i8, -1, 0, 1, 2, 16] {
        let b = layer_bias(l);
        assert_eq!(b.constant, 64 * i32::from(l));
        assert_eq!(b.slope_scale, 2.0 * f32::from(l));
        assert_eq!(b.clamp, 0.0);
    }
    assert_eq!(layer_bias(0), wgpu::DepthBiasState::default());
}
