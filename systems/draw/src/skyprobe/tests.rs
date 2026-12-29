use super::*;

#[test]
fn holes_take_the_horizon_fills_and_the_strip_is_laid_out_by_face() {
    let n = 8u32;
    let len = (6 * n * n) as usize;
    // nothing covered: above the horizon its fill, below the other
    let h = engine_render::Horizon {
        above: [0.2, 0.4, 0.8],
        below: [0.1, 0.1, 0.0],
    };
    let dome = SkyDome::new(n, vec![[0.0; 3]; len], vec![0.0; len], Some(h), 1.0, 0.0);
    assert_eq!(dome.at([0.0, 1.0, 0.0]), h.above);
    assert_eq!(dome.at([0.3, -1.0, 0.1]), h.below);
    let p = SkyProbe::build(&dome, None);
    assert_eq!((p.image.width, p.image.height), (6 * n, n));
    // face 2 (+y) holds the sky above, face 3 the fill below
    let px = |f: u32, x: u32, y: u32| {
        let o = ((y * 6 * n + f * n + x) * 4) as usize;
        [p.image.rgba[o], p.image.rgba[o + 1], p.image.rgba[o + 2]]
    };
    assert_eq!(px(2, 4, 4), [51, 102, 204]);
    assert_eq!(px(3, 4, 4), [25, 25, 0]);
    // deterministic
    assert_eq!(SkyProbe::build(&dome, None).image.rgba, p.image.rgba);
    // a sun adds its spot toward it, nothing on the far side
    let sun = Sun {
        toward: unit(dir_of(2, 4.5 / n as f32, 4.5 / n as f32)),
        color: [1.0; 3],
        specular: [0.0; 3],
        source: crate::SunSource::PaintedSky,
    };
    let q = SkyProbe::build(&dome, Some(&sun));
    let o = ((4 * 6 * n + 2 * n + 4) * 4) as usize;
    assert!(q.image.rgba[o] > p.image.rgba[o] + 50);
    let o3 = ((4 * 6 * n + 3 * n + 4) * 4) as usize;
    assert_eq!(q.image.rgba[o3], p.image.rgba[o3]);
}
