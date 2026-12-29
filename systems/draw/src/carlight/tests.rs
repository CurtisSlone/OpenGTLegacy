use super::*;
use ovol::models::records::course::{CarLightRow as Row, Lighting, Reflection, Scene as CScene};

fn course() -> Course {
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
        lighting: None,
        exposure: None,
        time: None,
        look: None,
        resident_draw: Vec::new(),
        sky_light: None,
    }
}

fn ps1(rows: [(u8, u16); 3], r: Reflection) -> Course {
    Course {
        scene: Some(CScene {
            crs_index: 0,
            crs_flags: 0,
            car_light: rows.map(|(c, f)| Row {
                rgb: [c; 3],
                factor_4_12: f,
            }),
            sky: Default::default(),
            reflection: r,
            parallax: None,
            draw: Default::default(),
        }),
        ..course()
    }
}

fn lit(toward: [f32; 3], ambient: f32, diffuse: f32, on: bool, exposure: Option<f32>) -> Course {
    let light = ovol::models::records::course::Light {
        toward,
        colors: [[ambient; 4], [diffuse; 4], [0.0; 4]],
        on,
    };
    Course {
        lighting: Some(Lighting {
            car_lights: vec![light],
            shadow_color: Some([0.02, 0.02, 0.02, 1.0]),
            ..Lighting::default()
        }),
        exposure,
        ..course()
    }
}

/// The level a light gives D4's reference normal, every light counted, in shown units.
fn open_of(l: &Light) -> f32 {
    crate::skylight::open_level(l)
}

#[test]
fn ps1_courses_light_every_car_by_the_sky_light() {
    // GT2's day rows: 0 open, 1 at 30 %, 2 at 60 % toward black
    let c = ps1([(0, 0), (0, 1229), (0, 2458)], Reflection::Day);
    let painted = Some(crate::skylight::toward_at(200.0, 12.0));
    let l = RaceCarLight::of_course(&c, Some(Title::Gt2), painted);
    assert_eq!(l.source, CarLightSource::StandIn);
    assert_eq!(l.sky.sun.source, crate::SunSource::PaintedSky);
    assert_eq!(l.time, TimeOfDay::Day);
    // the painted sun lifted, its azimuth kept
    let (az, el) = crate::skylight::azimuth_elevation(l.light.toward);
    assert!(
        (az - 200.0).abs() < 1e-2 && (el - crate::SUN_MIN_ELEVATION).abs() < 1e-2,
        "{az} {el}"
    );
    // row 0: the open level at D4's reference normal, the ambient and floor at the floor share of it
    let d0 = l.at_row(0).drawn();
    assert!((open_of(&d0) - crate::DAY_OPEN).abs() < 1e-4, "{d0:?}");
    let f = crate::FLOOR_SHARE * crate::DAY_OPEN;
    assert!(
        (d0.ambient[0] - f).abs() < 1e-5 && (d0.floor - f).abs() < 1e-5,
        "{d0:?}"
    );
    // the rows relative to row 0
    let d2 = l.at_row(2).drawn();
    assert!(
        (d2.color[0] / d0.color[0] - (1.0 - 2458.0 / 4096.0)).abs() < 1e-4,
        "{d2:?}"
    );
    assert_eq!(l.at_row(3).drawn().color, [0.0; 3]);
    // PS1 cars lit too: the same light (light 0 and the ambient), the rows as black shares
    assert!(l.lights_ps1());
    let p = l.ps1_light().unwrap();
    assert!((p.color[0] - d0.color[0]).abs() < 1e-6 && (p.ambient[0] - f).abs() < 1e-6);
    let rows = l.ps1_rows().unwrap();
    assert!(rows[0].factor.abs() < 1e-6 && (rows[2].factor - 2458.0 / 4096.0).abs() < 1e-4);
    assert!(l.d4_rows().is_none());
    assert_eq!(l.ps1_tint(), 1.0);
    // no sky items: the fallback sun
    let fb = RaceCarLight::of_course(&c, Some(Title::Gt2), None);
    assert_eq!(fb.sky.sun.source, crate::SunSource::Fallback);
    // a night PS1 course: not normalized, PS1 cars keep their own rows (unlit)
    let n = RaceCarLight::of_course(&ps1([(0, 0); 3], Reflection::Night), None, None);
    assert_eq!(n.time, TimeOfDay::Night);
    assert!(!n.lights_ps1() && n.ps1_rows().is_none());
    assert!((n.at_row(0).drawn().ambient[0] - STAND_IN_AMBIENT).abs() < 1e-6);
    // the shade hook: the sun's terms only
    let s = l.with_sun_shade(0.5).drawn();
    assert!((s.color[0] - 0.5 * d0.color[0]).abs() < 1e-6 && s.ambient == d0.ambient);
}

#[test]
fn gs_courses_give_their_normalized_light_and_d4_rows() {
    // the median day light (ambient 0.30, sun 1.0 at 34 degrees)
    let e = 34f32.to_radians();
    let c = lit([e.cos(), e.sin(), 0.0], 0.30, 1.0, true, Some(2.0));
    let l = RaceCarLight::of_course(&c, Some(Title::Gt4), None);
    assert_eq!(l.source, CarLightSource::Course);
    // in exposed units: x 2 is the open level
    assert!(
        (open_of(&l.light.scaled(2.0)) - crate::DAY_OPEN).abs() < 1e-4,
        "{:?}",
        l.light
    );
    assert_eq!(l.ps1_tint(), 0.5);
    let rows = l.d4_rows().unwrap();
    assert!(rows[2].factor > 0.29, "{rows:?}");
    // a tunnel (row 2) at D4's share
    assert!((l.at_row(2).drawn().color[0] / l.at_row(0).drawn().color[0] - 0.7).abs() < 1e-5);
    // the course frame reaches the program (GT4's hull)
    let cam = engine_render::Camera {
        eye: [0.0, 1.0, 5.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        fov_y: 0.8,
        near: 0.1,
        center: [0.0; 2],
        x_scale: 1.0,
    };
    let mut s = Scene::of(&Drawable::default(), cam);
    l.decorate(&Drawable::default(), &mut s);
    assert!(s.course.is_some_and(|f| f.shadow.is_some()) && s.exposure == 2.0);
    // no light on: the night floor, after the exposure
    let n = RaceCarLight::of_course(
        &lit([0.0, 1.0, 0.0], 0.3, 1.0, false, Some(2.0)),
        Some(Title::Gt4),
        None,
    );
    assert_eq!(n.source, CarLightSource::NightFloor);
    assert!((n.drawn().ambient[0] * 2.0 - NIGHT_FLOOR).abs() < 1e-6);
    assert_eq!(n.time, TimeOfDay::Night);
    assert!((n.d4_rows().unwrap()[0].factor - 0.7).abs() < 1e-6);
    // a dusk course: DUSK_SHARE of the day's open level
    let mut d = lit([e.cos(), e.sin(), 0.0], 0.30, 1.0, true, None);
    d.time = Some(TimeOfDay::Dusk);
    let dl = RaceCarLight::of_course(&d, Some(Title::Gt3), None);
    assert!((open_of(&dl.light) - crate::DAY_OPEN * crate::DUSK_SHARE).abs() < 1e-4);
}

#[test]
fn ps1_cars_on_gs_courses_take_the_same_light() {
    // Trial Mountain's GT4 light as stored: ambient 0.30, sun 1.07 at 31 degrees, exposure 2
    let e = 31f32.to_radians();
    let c = lit([-e.cos(), e.sin(), 0.0], 0.30, 1.07, true, Some(2.0));
    let l = RaceCarLight::of_course(&c, Some(Title::Gt4), None);
    let p = l.ps1_light().unwrap();
    // shown units: the lit cars' light times the exposure, light 0 and the ambient, no specular
    let shown = l.light.scaled(2.0);
    assert!((p.color[0] - shown.color[0]).abs() < 1e-5 && (p.ambient[0] - shown.ambient[0]).abs() < 1e-5);
    assert_eq!(p.specular, [0.0; 3]);
    // rows: tunnel shares only
    let rows = l.ps1_rows().unwrap();
    assert!(rows[0].factor.abs() < 1e-6 && (rows[2].factor - 0.3).abs() < 1e-6);
    // a night GS course: the night floor's ambient, PS1_LEVEL of D4's level there (as before)
    let n = RaceCarLight::of_course(
        &lit([0.0, 1.0, 0.0], 0.3, 1.0, false, Some(2.0)),
        Some(Title::Gt4),
        None,
    );
    let p = n.ps1_light().unwrap();
    assert!(
        (p.ambient[0] - PS1_LEVEL * NIGHT_FLOOR).abs() < 1e-5 && p.color == [0.0; 3],
        "{p:?}"
    );
}

#[test]
fn night_sets_and_maps_by_time() {
    assert!(night_set(Some(Title::Gt3), TimeOfDay::Dusk));
    assert!(!night_set(Some(Title::Gt4), TimeOfDay::Dusk));
    assert!(night_set(Some(Title::Gt1), TimeOfDay::Night));
    // CARLIGHT2: GT2's .cno on night courses, not at dusk
    assert!(night_set(Some(Title::Gt2), TimeOfDay::Night));
    assert!(!night_set(Some(Title::Gt2), TimeOfDay::Dusk));
    assert_eq!(gt2_reflection_map(TimeOfDay::Dusk).texture, 1);
    let mut c = course();
    c.time = Some(TimeOfDay::Dusk);
    assert_eq!(course_time(&c), TimeOfDay::Dusk);
}
