use super::*;
use ovol::models::records::course::Light as CourseLightRec;

fn material() -> Material {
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

fn gs(material: Option<u8>, mode: Option<m::GsMode>, depth_masked: bool) -> m::Gs {
    m::Gs {
        mode,
        depth_masked,
        color_only: false,
        glint: false,
        material,
        env_rows: None,
    }
}

fn course(lighting: Option<Lighting>, exposure: Option<f32>) -> Course {
    Course {
        id: "c".into(),
        names: Vec::new(),
        length_m: None,
        cells: Vec::new(),
        materials: Vec::new(),
        shared: Vec::new(),
        resident: Vec::new(),
        lods: Vec::new(),
        scene: None,
        lighting,
        exposure,
        time: None,
        look: None,
        resident_draw: Vec::new(),
        sky_light: None,
    }
}

const ALL: [Title; 4] = [Title::Gt1, Title::Gt2, Title::Gt3, Title::Gt4];

const CX: ShadeCx<'static> = ShadeCx::PLAIN;

fn shaded(look: &dyn Look, mat: &Material, cx: &ShadeCx<'_>) -> (MaterialDesc, Report) {
    let mut d = MaterialDesc {
        cull: Cull::BackCcw,
        ..MaterialDesc::default()
    };
    let mut r = Report::default();
    look.shade(mat, cx, &mut d, &mut r);
    (d, r)
}

#[test]
fn a_look_per_title_by_volume() {
    let names: Vec<_> = VolumeName::ALL
        .iter()
        .map(|&v| look_of(Title::of_volume(v)).name())
        .collect();
    assert_eq!(names, ["gt1", "gt2", "gt3", "gt4", "plain", "plain"]);
}

#[test]
fn the_ordering_table_cull_is_the_ps1_looks_only() {
    let mut mat = material();
    mat.ps1_sort = Some(m::Ps1Sort {
        back: None,
        rule: m::SortRule::Corners,
        bias: 0.0,
        front_ccw: false,
        cull: true,
        back_far: false,
    });
    for t in ALL {
        let want = if matches!(t, Title::Gt1 | Title::Gt2) {
            Cull::BackCw
        } else {
            Cull::BackCcw
        };
        assert_eq!(shaded(t.look(), &mat, &CX).0.cull, want, "{t:?}");
    }
    assert_eq!(shaded(&PlainLook, &mat, &CX).0.cull, Cull::BackCcw);
    // the caller's two-sided check keeps every face
    let two = ShadeCx { two_sided: true, ..CX };
    let mut d = MaterialDesc {
        cull: Cull::None,
        ..MaterialDesc::default()
    };
    Title::Gt2.look().shade(&mat, &two, &mut d, &mut Report::default());
    assert_eq!(d.cull, Cull::None);
    // no culling in the rule: both sides
    if let Some(s) = mat.ps1_sort.as_mut() {
        s.cull = false;
    }
    assert_eq!(shaded(Title::Gt1.look(), &mat, &CX).0.cull, Cull::None);
}

#[test]
fn gt3_leaves_out_its_braking_and_environment_passes() {
    let mut braking = material();
    braking.when_braking = Some(true);
    let mut env = material();
    env.gs = Some(gs(
        None,
        Some(m::GsMode::Blend {
            equation: m::GsBlend::DestAlphaAdd,
        }),
        true,
    ));
    let mut unbraked = material();
    unbraked.when_braking = Some(false);
    let brakes = ShadeCx { braking: true, ..CX };
    for t in ALL {
        let gt3 = t == Title::Gt3;
        assert_eq!(t.look().leaves_out(&braking, &CX).is_some(), gt3, "{t:?}");
        assert_eq!(t.look().leaves_out(&env, &CX).is_some(), gt3, "{t:?}");
        assert!(t.look().leaves_out(&material(), &CX).is_none());
        // braking: the braking packets drawn, the unbraked lenses left out
        assert!(t.look().leaves_out(&braking, &brakes).is_none(), "{t:?}");
        assert!(t.look().leaves_out(&unbraked, &CX).is_none(), "{t:?}");
        assert_eq!(t.look().leaves_out(&unbraked, &brakes).is_some(), gt3, "{t:?}");
        assert!(t.look().leaves_out(&material(), &brakes).is_none());
    }
}

#[test]
fn gt3_paint_lighting_is_the_paint_tables_terms() {
    let lit = |d: f32| LitMaterial {
        ambient: [1.0, 0.75, 0.5, 1.0],
        diffuse: [d, d * 0.5, 0.25, 1.0],
        specular: [1.5; 4],
        emission: [0.0, 0.0, d, 0.0],
        shininess: 16.0,
        lamp: false,
    };
    let tables = vec![vec![lit(1.0)], vec![lit(0.5)]];
    let mut mat = material();
    mat.gs = Some(gs(Some(0), None, false));
    for (variant, d) in [(0, 1.0), (2, 0.5), (9, 1.0)] {
        let cx = ShadeCx {
            paint_lighting: Some(&tables),
            variant,
            ..CX
        };
        let (desc, _) = shaded(&Gt3Look, &mat, &cx);
        // GT3's lit model (the car model with terms): Ma, Md, Ms, Me and the exponent by the shininess; the base
        // color as stored
        assert_eq!(
            desc.shading,
            Some(Shading::specular_terms(
                [1.0, 0.75, 0.5],
                [d, d * 0.5, 0.25],
                [1.5; 3],
                [0.0, 0.0, d],
                16.0
            )),
            "variant {variant}"
        );
        // (untextured: the GS's untextured rule)
        assert!((desc.base_color[1] - 128.0 / 255.0).abs() < 1e-6 && desc.base_color[3] == 1.0);
        // GT4 reads the same table (CARLIGHT2, its MDLS materials)
        assert_eq!(shaded(&Gt4Look, &mat, &cx).0.shading, desc.shading);
        // the PS1 looks take no lit terms
        assert_eq!(shaded(Title::Gt2.look(), &mat, &cx).0.shading, None);
    }
    // a lamp's emission only while braking (GT3; GT4 keeps it: its walks carry their own)
    let lamp = vec![vec![LitMaterial { lamp: true, ..lit(1.0) }]];
    let cx = ShadeCx {
        paint_lighting: Some(&lamp),
        ..CX
    };
    assert_eq!(
        shaded(&Gt3Look, &mat, &cx).0.shading.map(|s| s.emission),
        Some([0.0; 3])
    );
    let cxb = ShadeCx { braking: true, ..cx };
    assert_eq!(
        shaded(&Gt3Look, &mat, &cxb).0.shading.map(|s| s.emission),
        Some([0.0, 0.0, 1.0])
    );
    assert_eq!(
        shaded(&Gt4Look, &mat, &cx).0.shading.map(|s| s.emission),
        Some([0.0, 0.0, 1.0])
    );
    // no lighting material: the car model without terms; GT3's untextured lit at 128 / 255
    let (plain, _) = shaded(&Gt3Look, &material(), &CX);
    assert_eq!(plain.shading, Some(Shading::specular()));
    assert!((plain.base_color[0] - 128.0 / 255.0).abs() < 1e-6);
    assert_eq!(shaded(&Gt4Look, &material(), &CX).0.shading, Some(Shading::specular()));
    let (_, r) = shaded(&Gt3Look, &mat, &CX);
    assert!(
        r.notes
            .contains_key("material names a lighting material the record does not hold")
    );
}

#[test]
fn the_gs_looks_light_cars_with_the_course_under_its_exposure() {
    let rec = |toward, on| CourseLightRec {
        toward,
        colors: [[0.2, 0.2, -0.1, 1.0], [1.0, 0.8, 0.6, 1.0], [0.0; 4]],
        on,
    };
    let l = Lighting {
        car_lights: vec![rec([0.0, 1.0, 0.0], false), rec([1.0, 0.0, 0.0], true)],
        ..Lighting::default()
    };
    let c = course(Some(l), Some(2.0));
    for t in [Title::Gt3, Title::Gt4] {
        let f = t.look().course_frame(&c, &mut Report::default());
        assert_eq!(f.exposure, Some(2.0));
        // the one light on, divided by the exposure; the ambient signed as stored (the car model clamps);
        // its roof (0.1 + 0) under the floor: the floor 0.3, after the exposure
        assert_eq!(
            f.light,
            Some(Light {
                floor: 0.15,
                ..Light::new([1.0, 0.0, 0.0], [0.5, 0.4, 0.3], [0.1, 0.1, -0.05])
            })
        );
    }
    // GT1 and GT2 light no car from a course: the caller's light
    for t in [Title::Gt1, Title::Gt2] {
        assert_eq!(t.look().course_frame(&c, &mut Report::default()), FrameLook::default());
    }
    assert_eq!(PlainLook.course_frame(&c, &mut Report::default()), FrameLook::default());
}

#[test]
fn every_car_light_on_is_summed_with_its_specular() {
    // GT4 Route 5's four lights (diffuse 0.23, 0.30, 0.28, 0.19)
    let rec = |toward: [f32; 3], a: f32, d: f32, s: f32| CourseLightRec {
        toward,
        colors: [[a; 4], [d; 4], [s; 4]],
        on: true,
    };
    let mut off = rec([0.0, 1.0, 0.0], 9.0, 9.0, 9.0);
    off.on = false;
    let l = Lighting {
        car_lights: vec![
            rec([0.0, 2.0, 0.0], 0.04, 0.23, 0.8),
            off,
            rec([1.0, 1.0, 0.0], 0.03, 0.30, 0.9),
            rec([0.0, 0.5, 0.5], 0.02, 0.28, 1.0),
            rec([0.0, 0.0, 0.0], 0.01, 0.19, 0.76),
        ],
        ..Lighting::default()
    };
    let x = course_light(&l, Some(2.0)).unwrap();
    // the lights with a direction (the fourth has none: its ambient only), normalized, divided by 2
    assert_eq!(x.toward, [0.0, 1.0, 0.0]);
    assert!((x.color[0] - 0.115).abs() < 1e-6 && (x.specular[0] - 0.4).abs() < 1e-6);
    let m: Vec<_> = x.more.iter().flatten().collect();
    assert_eq!(m.len(), 2);
    assert!((m[0].color[0] - 0.15).abs() < 1e-6 && (m[1].specular[0] - 0.5).abs() < 1e-6);
    assert!((m[0].toward[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    assert!((x.ambient[0] - 0.05).abs() < 1e-6, "{:?}", x.ambient);
    // roof: 0.10 + 0.23 + 0.30 x 0.707 + 0.28 x 0.707 = 0.74: no floor
    assert_eq!(x.floor, 0.0);
    // a dark route (roof 0.14 < 0.3, legacy's Route 11): the floor 0.3 / 2
    let dark = Lighting {
        car_lights: vec![rec([0.0, -0.9, 0.436], 0.14, 0.5, 0.5)],
        ..Lighting::default()
    };
    assert!((course_light(&dark, Some(2.0)).unwrap().floor - 0.15).abs() < 1e-6);
    assert!(
        (car_roof(
            [0.12, 0.16, 0.14],
            &[DirLight {
                toward: [0.0, -0.9, 0.436],
                color: [0.5; 3],
                specular: [0.0; 3]
            }]
        ) - 0.14)
            .abs()
            < 1e-5
    );
}

#[test]
fn gt2_reflections_take_the_schlick_weight_and_the_knee() {
    let mut mat = material();
    mat.reflection = Some((
        ovol::models::records::texture::TexRef { texture: 0, palette: 0 },
        0.75,
    ));
    let map = TextureId::from_raw(3);
    let cx = ShadeCx {
        reflection_map: Some(map),
        ..CX
    };
    let base = MaterialDesc {
        texture: Some(TextureId::from_raw(5)),
        vertex_color: VertexColorMode::Double,
        ..MaterialDesc::default()
    };
    let p = Title::Gt2.look().reflection(&mat, &cx, &base).unwrap();
    assert_eq!(p.material.light_mask, Some(TextureId::from_raw(5)));
    assert_eq!(
        p.material.shading,
        Some(Shading::reflection(GT2_REFLECTION_F0, Some(GT2_PAINT_KNEE), VertexColorMode::Double))
    );
    assert_eq!(p.strength, 0.75);
}

#[test]
fn the_ps1_looks_draw_unlit_and_take_the_light_mask() {
    let mask = TextureId::from_raw(7);
    let cx = ShadeCx {
        light_mask: Some(mask),
        ..CX
    };
    for t in [Title::Gt1, Title::Gt2] {
        let (d, r) = shaded(t.look(), &material(), &cx);
        assert!(!d.lit, "{t:?}");
        assert_eq!(d.light_mask, Some(mask));
        assert_eq!(r.notes.len(), 1);
    }
    // the GS looks keep the frame's light and no light rows
    for t in [Title::Gt3, Title::Gt4] {
        let (d, _) = shaded(t.look(), &material(), &cx);
        assert!(d.lit && d.light_mask.is_none(), "{t:?}");
    }
}

#[test]
fn a_reflective_ps1_material_gets_an_added_sphere_map_pass() {
    let map = TextureId::from_raw(3);
    let mut mat = material();
    mat.reflection = Some((
        ovol::models::records::texture::TexRef { texture: 1, palette: 0 },
        0.75,
    ));
    let cx = ShadeCx {
        reflection_map: Some(map),
        ..CX
    };
    let (desc, _) = shaded(Title::Gt2.look(), &mat, &cx);
    let p = Title::Gt2.look().reflection(&mat, &cx, &desc).expect("a pass");
    assert_eq!(p.strength, 0.75);
    let m = &p.material;
    assert_eq!(m.texture, Some(map));
    assert_eq!(m.uv, UvSource::SphereMap);
    assert_eq!(
        m.alpha,
        AlphaMode::Blend {
            mode: BlendMode::Add,
            stp: false
        }
    );
    assert_eq!((m.lit, m.depth_write, m.cull), (false, Some(false), desc.cull));
    assert_eq!(m.vertex_color, VertexColorMode::Ignore);
    // no map decoded, or no reflection in the record: no pass; the GS looks draw none from records
    assert!(Title::Gt2.look().reflection(&mat, &CX, &desc).is_none());
    assert!(Title::Gt2.look().reflection(&material(), &cx, &desc).is_none());
    for t in [Title::Gt3, Title::Gt4] {
        assert!(t.look().reflection(&mat, &cx, &desc).is_none(), "{t:?}");
    }
}

#[test]
fn a_gt2_course_picks_the_cars_map_and_light_rows() {
    use ovol::models::records::course::{CarLightRow as Row, DrawSections, Reflection, Scene, Sky};
    let scene = |reflection| Scene {
        crs_index: 0,
        crs_flags: 0,
        car_light: [
            Row {
                rgb: [0, 0, 0],
                factor_4_12: 614,
            },
            Row {
                rgb: [255, 0, 99],
                factor_4_12: 4096,
            },
            Row::default(),
        ],
        sky: Sky::default(),
        reflection,
        parallax: None,
        draw: DrawSections::default(),
    };
    for (r, k) in [(Reflection::Day, 0), (Reflection::Dusk, 1), (Reflection::Night, 2)] {
        let mut c = course(None, None);
        c.scene = Some(scene(r));
        assert_eq!(
            Title::Gt2.look().car_reflection_map(&c),
            Some(MapRef {
                id: GT2_REFLECTION_MAPS,
                texture: k
            })
        );
        // GT1's map is the course's refrect.tim, in no record; the GS titles keep no map
        for t in [Title::Gt1, Title::Gt3, Title::Gt4] {
            assert_eq!(t.look().car_reflection_map(&c), None, "{t:?}");
        }
        let row = Title::Gt2.look().car_light_row(&c, 0).expect("row 0");
        assert_eq!(row.color, [0.0; 3]);
        assert!((row.factor - 614.0 / 4096.0).abs() < 1e-6);
        let row = Title::Gt2.look().car_light_row(&c, 1).expect("row 1");
        assert_eq!((row.color, row.factor), ([1.0, 0.0, 99.0 / 255.0], 1.0));
        assert!(Title::Gt2.look().car_light_row(&c, 3).is_none());
        assert!(Title::Gt3.look().car_light_row(&c, 0).is_none());
    }
    assert_eq!(Title::Gt2.look().car_reflection_map(&course(None, None)), None);
}

#[test]
fn only_gt2_names_tread_materials() {
    let mut t = material();
    t.name = "car.tim#3 tread sidewall".into();
    assert!(Title::Gt2.look().is_tread(&t));
    assert!(!Title::Gt2.look().is_tread(&material()));
    for title in [Title::Gt1, Title::Gt3, Title::Gt4] {
        assert!(!title.look().is_tread(&t), "{title:?}");
    }
}
