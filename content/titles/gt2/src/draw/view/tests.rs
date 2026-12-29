use super::*;

/// A model with no body and four wheels {x, y, z, menu x}, a one-paint texture whose sub-palette 0 color 0 is
/// light gray, and a one-strip template (a ring at unit radius, +-half width): the view under `rule`.
fn view(rule: WheelRule) -> View {
    let m = Model {
        menu_wheels: [1354, 1187, 1351, 1187],
        wheels: [
            [-3581, 900, -5000, -2988],
            [3581, 900, -5000, 2988],
            [-4058, 900, 5000, -3331],
            [4058, 900, 5000, 3331],
        ],
        ..Model::default()
    };
    let mut colors = vec![[0u16; 16]; 16];
    colors[0][0] = 0x4210; // gray, as gt2-nr34n
    let t = Texture {
        codes: vec!['A'],
        paints: vec![cdp::Paint { colors, keep: [0; 16] }],
        pixels: vec![0; WIDTH * HEIGHT],
    };
    let ring: Vec<[i16; 6]> = (0..=8)
        .map(|k| {
            let a = f64::from(k) * std::f64::consts::TAU / 8.0;
            let (x, y) = ((a.cos() * 4096.0) as i16, (a.sin() * 4096.0) as i16);
            [x, y, 2048, -2048, x, y]
        })
        .collect();
    let templates: Templates = [vec![ring.clone()], vec![ring.clone()], vec![ring]];
    let reflection = Tim {
        bpp: 16,
        width: 1,
        height: 1,
        indices: Vec::new(),
        clut: None,
        clut_width: 0,
        halfwords: vec![0],
        block_width: 1,
        end: 0,
    };
    let inp = Inputs {
        templates: &templates,
        reflection: &reflection,
        code: "test",
        night: false,
        rules: false,
        wheels: rule,
    };
    build(&m, &t, &inp).expect("view")
}

/// The texel a UV points at in image `img`.
fn texel(v: &View, img: usize, uv: [f32; 2]) -> [u8; 4] {
    let i = &v.images[img];
    let (x, y) = ((uv[0] * i.width as f32) as usize, (uv[1] * i.height as f32) as usize);
    let o = (y * i.width as usize + x) * 4;
    [i.rgba[o], i.rgba[o + 1], i.rgba[o + 2], i.rgba[o + 3]]
}

/// GT2's garage lays each tire's middle at the menu x, and every tread face seen from
/// outside the tire is black (the tread color only inside), as single-sided materials the renderer culls.
#[test]
fn garage_tires_are_black_outside_at_the_menu_x() {
    let v = view(WheelRule::Garage);
    let xs: Vec<f64> = v.wheels.iter().map(|w| w.1[0]).collect();
    assert_eq!(
        xs,
        [-2988.0, 2988.0, -3331.0, 3331.0].map(|x: f64| f64::from(x as f32 / 4096.0))
    );
    let (mut outside, mut inside) = (0, 0);
    for mesh in v.meshes.iter().filter(|m| m.name.contains(" tread lod")) {
        assert_eq!(mesh.name.ends_with(" outside"), mesh.prims.iter().all(|p| !p.textured));
        for p in &mesh.prims {
            let mat = &v.materials[p.material];
            let s = mat.psx.faces.expect("a tread sorts as the PS1");
            assert!(!mat.double_sided && s.cull && s.back.is_none(), "{}", mat.name);
            // every triangle is wound counter-clockwise seen from outside (its normal away from the center)
            for t in p.prim.idx.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|k| p.prim.pos[t[k] as usize]);
                let (e1, e2) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
                let n = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                let m = [0, 1, 2].map(|k| a[k] + b[k] + c[k]);
                assert!(n[0] * m[0] + n[1] * m[1] + n[2] * m[2] > 0.0);
            }
            if mat.name.ends_with(" outside") {
                // its front the outside, untextured black, made after every textured material
                assert!(s.front_ccw && mat.image.is_none() && !p.textured);
                assert!(p.prim.col.iter().all(|c| *c == [0.0, 0.0, 0.0, 1.0]));
                assert!(p.material > v.materials.iter().rposition(|m| m.image.is_some()).unwrap_or(0));
                outside += 1;
            } else {
                // its front the inside, the tread color (sub-palette 0 color 0)
                assert!(!s.front_ccw);
                let px = texel(&v, mat.image.expect("textured"), p.prim.uv[0]);
                assert_eq!(px, [0x80, 0x80, 0x80, 255]);
                inside += 1;
            }
        }
    }
    assert!(outside > 0 && outside == inside);
}

/// The reference comparison's rule keeps what the converted OVol holds: the stored x, one two-sided tread.
#[test]
fn legacy_rule_keeps_the_stored_x_and_two_sided_treads() {
    let v = view(WheelRule::Legacy);
    assert_eq!(v.wheels[1].1[0], f64::from(3581f32 / 4096.0));
    assert!(v.materials.iter().all(|m| !m.name.ends_with(" outside")));
    assert!(
        v.materials
            .iter()
            .filter(|m| m.name.contains(" tread"))
            .all(|m| m.double_sided)
    );
}
