use super::*;

/// A rival draws with its own model where it has one; the player and a ghost after the field never take one.
#[test]
fn a_rival_draws_with_its_own_model() {
    let (of, cars) = ([Some(1), None, Some(0)], ["a", "b"]);
    let of_car = |k| field_model(&of, &cars, k, 4).copied();
    assert_eq!([0, 1, 2, 3, 4].map(of_car), [None, Some("b"), None, Some("a"), None]);
}

#[test]
fn coat_skips_wheels_shadow_and_interior_by_name() {
    for n in [
        "tyre",
        "lod0 tread",
        "hub",
        "rim",
        "tire",
        "shadow",
        "brake",
        "Interior",
        "wheels",
    ] {
        assert!(coat_skipped(n), "{n}");
    }
    for n in ["lod0", "body", "trim", "rimless"] {
        assert!(!coat_skipped(n), "{n}");
    }
}

#[test]
fn car_ids() {
    // "-" pads a short code
    let t2 = (0..5).fold(0u32, |v, i| {
        (v << 6)
            | b"-0123456789abcdefghijklmnopqrstuvwxyz"
                .iter()
                .position(|&c| c == b"ab---"[i])
                .unwrap() as u32
    });
    assert_eq!(car_id(t2).as_deref(), Some("gt2-ab"));
}

/// FARLISTS: the eye the visibility lists read is the race's point taken back into the record's frame.
#[test]
fn a_race_point_goes_back_into_the_record_frame() {
    let df = course::present::DrawFrame {
        scale: 0.5,
        origin_m: [10.0, -2.0, 300.0],
    };
    let rec = [123.0, 4.5, -678.0];
    let race = df.to_physics(rec).map(|x| x as f32);
    let back = record_point(&df.record_to_physics(), race);
    let want = df.to_record(race.map(f64::from));
    for a in 0..3 {
        assert!((back[a] - rec[a] as f32).abs() < 1e-3, "{back:?} {rec:?}");
        assert!((f64::from(back[a]) - want[a]).abs() < 1e-3);
    }
    // the identity frame leaves the point as is
    let p = [1.0, 2.0, 3.0];
    assert_eq!(
        record_point(&course::present::DrawFrame::IDENTITY.record_to_physics(), p),
        p
    );
}

/// Legacy's wheel matrix (psx-host `scene_native.rs` `car_instances`: column-major `rot_y`, `rot_x`, `rot_z`,
/// `mul3`), as row-major.
fn legacy(a: f64, b: f64, c: f64) -> M3 {
    type C = [[f64; 3]; 3];
    let rx = |t: f64| -> C { [[1.0, 0.0, 0.0], [0.0, t.cos(), -t.sin()], [0.0, t.sin(), t.cos()]] };
    let ry = |t: f64| -> C { [[t.cos(), 0.0, -t.sin()], [0.0, 1.0, 0.0], [t.sin(), 0.0, t.cos()]] };
    let rz = |t: f64| -> C { [[t.cos(), t.sin(), 0.0], [-t.sin(), t.cos(), 0.0], [0.0, 0.0, 1.0]] };
    let mul3 = |a: &C, b: &C| -> C {
        core::array::from_fn(|c| core::array::from_fn(|r| (0..3).map(|k| a[k][r] * b[c][k]).sum()))
    };
    let m = mul3(&mul3(&ry(a), &rx(b)), &rz(c));
    core::array::from_fn(|r| core::array::from_fn(|c| m[c][r]))
}

fn near(a: &M3, b: &M3) -> bool {
    (0..3).all(|i| (0..3).all(|j| (a[i][j] - b[i][j]).abs() < 1e-12))
}

#[test]
fn gt2s_rotation_from_angles_is_legacys_wheel_matrix() {
    for &(a, b, c) in &[(0.3, -0.05, 2.0), (-1.9, 0.02, -0.7), (4.0, 0.3, 5.5), (0.0, 0.0, 0.0)] {
        assert!(near(&rotation_from_angles(a, b, c), &legacy(a, b, c)), "{a} {b} {c}");
    }
    // column 2: (sin a cos b, sin b, cos a cos b)
    let m = rotation_from_angles(0.4, 0.1, 1.0);
    assert!((m[0][2] - 0.4f64.sin() * 0.1f64.cos()).abs() < 1e-12 && (m[1][2] - 0.1f64.sin()).abs() < 1e-12);
}

#[test]
fn standing_wheels_sit_as_in_the_garage_but_front_to_back() {
    // no steer, camber or spin: GT2's wheel frame is the garage part's (identity on the right, x mirrored on
    // the left) with z mirrored: the part's z is the template's -x, which GT2's matrix turns the other way round
    let p = physics::WheelPose::default();
    let left = wheel_rotation(&p, 0);
    let right = wheel_rotation(&p, 1);
    assert!(
        near(&left, &[[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]]),
        "{left:?}"
    );
    assert!(
        near(&right, &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]]),
        "{right:?}"
    );
    // steering left (a positive yaw) turns both front wheels' fronts (the car's -z) toward the car's left (-x)
    let s = physics::WheelPose { steer: 0.2, ..p };
    for k in [0, 1] {
        let m = wheel_rotation(&s, k);
        // the axle (part x) of either wheel turns by the same angle about y
        let axle = [m[0][0], m[1][0], m[2][0]];
        assert!((axle[1]).abs() < 1e-12);
        assert!((axle[2].abs() - 0.2f64.sin()).abs() < 1e-12, "{k} {axle:?}");
    }
    // the spin turns about the axle: the axle stays put
    let sp = wheel_rotation(&physics::WheelPose { spin: 1.0, ..p }, 1);
    assert!((sp[0][0] - 1.0).abs() < 1e-12);
}

/// A car whose wheel parts are laid as `lin` (left, right), at centers 0.8 m out, 0.33 m up, 1.3 m ahead.
struct Wheeled {
    parts: Vec<draw::Part>,
    wheels: Vec<draw::Wheel>,
    items: Vec<Mat4>,
}

fn wheeled(left: M3, right: M3) -> Wheeled {
    let mut car = Wheeled {
        parts: Vec::new(),
        wheels: Vec::new(),
        items: Vec::new(),
    };
    for (k, l) in [(0u8, left), (1u8, right)] {
        let c = [if k == 0 { -0.8 } else { 0.8 }, 0.33, -1.3];
        car.items.push(affine(&l, c));
        car.parts.push(draw::Part {
            name: "rim".into(),
            level: None,
            item: Some(k as usize),
            bounds: Some(([0.06, -0.3, -0.3], [0.13, 0.3, 0.3])),
        });
        car.wheels.push(draw::Wheel {
            place: k,
            centre: c.map(|v| v as f32),
            radius_m: Some(0.33),
            parts: vec![u32::from(k)],
        });
    }
    car
}

fn near4(a: &Mat4, b: &Mat4) -> bool {
    (0..4).all(|i| (0..4).all(|j| (a[i][j] - b[i][j]).abs() < 1e-5))
}

#[test]
fn imported_wheels_stand_as_laid_and_left_rims_face_out() {
    let mirror_x: M3 = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    // GT4's records: the left wheel mirrored. At rest each part is drawn where the record lays it
    let car = wheeled(mirror_x, IDENTITY);
    let parts = own_parts_of(&car.parts, &car.wheels, &car.items);
    assert_eq!(parts.len(), 2);
    for (k, wheel, _, own) in &parts {
        let p = physics::WheelPose {
            place: car.wheels[*wheel].centre.map(f64::from),
            ..Default::default()
        };
        let t = own_wheel_transform(&p, *wheel, own, 1.0, [0.0; 3]);
        assert!(near4(&t, &car.items[*k]), "{wheel}");
    }
    // GT3's records: the left wheel only moved (the rim facing in): drawn as the right one's mirror image
    let car = wheeled(IDENTITY, IDENTITY);
    let (_, _, _, left) = own_parts_of(&car.parts, &car.wheels, &car.items)[0];
    let p = physics::WheelPose {
        place: [-0.8, 0.33, -1.3],
        ..Default::default()
    };
    let t = own_wheel_transform(&p, 0, &left, 1.0, [0.0; 3]);
    // the rim's outer side (part x +0.13) lands outboard of the center
    let x = t[0][0] * 0.13 + t[3][0];
    assert!(x < -0.8, "{x}");
    // the race tire scales it, a steer turns it about y, the stroke moves it with the center
    let s = physics::WheelPose {
        steer: 0.3,
        place: [-0.8, 0.30, -1.3],
        ..p
    };
    let t = own_wheel_transform(&s, 0, &left, 1.1, [0.0, 0.0, 0.05]);
    assert!((t[3][1] - 0.30).abs() < 1e-6 && (t[3][2] + 1.25).abs() < 1e-6);
    let len = (t[1][0] * t[1][0] + t[1][1] * t[1][1] + t[1][2] * t[1][2]).sqrt();
    assert!((len - 1.1).abs() < 1e-5);
    assert!((left.scale(0.36) - 0.36 / 0.33).abs() < 1e-6);
    assert_eq!(left.scale(0.9), 1.0);
}

#[test]
fn imported_levels_fall_back_to_gt2s() {
    assert_eq!(fallback_levels(3), vec![5.0, 15.0, 300.0]);
    assert_eq!(fallback_levels(2), vec![5.0, 300.0]);
    assert_eq!(fallback_levels(1), vec![300.0]);
    assert_eq!(car_title("gt3-am0006"), Some(Title::Gt3));
}

#[test]
fn every_car_at_its_top_level() {
    let max = [5.0, 15.0, 300.0];
    let top = CarPick {
        level: Some(0),
        wheels: Some(0),
        shadow: true,
    };
    // RACELOD: other cars as the own car at every distance, past the
    // last level's too
    for dz in [0.0, 4.9, 5.0, 15.0, 24.0, 30.0, 300.0, 5000.0] {
        assert_eq!(race_pick(false, false, dz, &max, 0), top, "dz {dz}");
        assert_eq!(race_pick(false, false, dz, &max, 2), top, "dz {dz}");
    }
    // the black ghost: level 0, no wheels, the shadow kept
    let g = race_pick(false, false, 100.0, &max, 3);
    assert_eq!((g.level, g.wheels, g.shadow), (Some(0), None, true));
    // GTL_CAR_LOD=game: GT2's picks (the own car still at level 0)
    assert_eq!(race_pick(false, true, 20.0, &max, 0), car_pick(false, 20.0, &max, 0));
    assert_eq!(race_pick(false, true, 20.0, &max, 0).level, Some(2));
    assert_eq!(race_pick(true, true, 5000.0, &max, 0), top);
}

#[test]
fn gt2s_level_and_wheel_rules() {
    let max = [5.0, 15.0, 300.0];
    // the own car: level 0, full wheels, the shadow, wherever it is
    assert_eq!(
        car_pick(true, 1000.0, &max, 0),
        CarPick {
            level: Some(0),
            wheels: Some(0),
            shadow: true
        }
    );
    // others by distance x zoom: levels below 5 / 15 / 300, wheels below 6 / 12 / 24, the shadow at levels 0, 1
    let p = |dz: f64| car_pick(false, dz, &max, 0);
    assert_eq!((p(4.9).level, p(4.9).wheels, p(4.9).shadow), (Some(0), Some(0), true));
    assert_eq!((p(5.0).level, p(5.0).wheels), (Some(1), Some(0)));
    assert_eq!(
        (p(13.0).level, p(13.0).wheels, p(13.0).shadow),
        (Some(1), Some(2), true)
    );
    assert_eq!(
        (p(20.0).level, p(20.0).wheels, p(20.0).shadow),
        (Some(2), Some(2), false)
    );
    assert_eq!((p(30.0).wheels, p(300.0).level), (None, None));
    // the black ghost: no wheels, the shadow kept
    let g = car_pick(false, 100.0, &max, 3);
    assert_eq!((g.level, g.wheels, g.shadow), (Some(2), None, true));
}

#[test]
fn the_race_tire_is_gt2s() {
    // 225/45R17: width 921, sidewall 414, radius 1298 (1/4096 m): hub ratio 4096 - (414 << 12) / 1298 = 2790,
    // half size (1298 x 2790) >> 12 = 884 (the rim's radius), plane 460 - the inset
    let size = physics::TireSize {
        radius: 1298.0 / 4096.0,
        width: 921.0 / 4096.0,
        sidewall: 414.0 / 4096.0,
    };
    let t = TireFit::race(&size, hub_inset(None));
    assert_eq!((t.hub_half * 4096.0).round(), 884.0);
    assert_eq!((t.hub_plane * 4096.0).round(), 338.0);
    // the set-up word's bits 8 and 9 pick 80091768's inset: variant 2 (163), variant 5 (& 3 = 1: 81)
    assert_eq!(hub_inset(Some(0x30073 | 2 << 8)), 163);
    assert_eq!(hub_inset(Some(0x30073 | 5 << 8)), 81);
    assert_eq!(hub_inset(Some(0)), 0);
    assert_eq!(
        (TireFit::race(&size, hub_inset(Some(0x300))).hub_plane * 4096.0).round(),
        460.0 - 245.0
    );
    let g = TireFit {
        radius: 0.5,
        width: 0.25,
        hub_half: 0.375,
        hub_plane: 0.1,
    };
    let s = t.scale_from(&g, false);
    assert!((s[0] - t.width / 0.25).abs() < 1e-12 && (s[1] - t.radius / 0.5).abs() < 1e-12);
    let h = t.scale_from(&g, true);
    assert!((h[0] - t.hub_plane / 0.1).abs() < 1e-12 && (h[2] - t.hub_half / 0.375).abs() < 1e-12);
}

#[test]
fn car_ids_of_every_number() {
    // pinned (systems/physics/profiles/classic/cardb/tests/car_codes.rs pins GT2's other car code printers): the top
    // two bits are not read, a group that is no code character gives None, trailing `-` are dropped
    let want = [
        (0x0104_1041, Some("gt2-00000")),
        (0x1E0D_E098, Some("gt2-t2t1n")),
        (0x0B30_0000, Some("gt2-ab")),
        (0x0D00_4058, Some("gt2-c-30n")),
        (0x0000_02CC, Some("gt2----ab")),
        (0, Some("gt2-")),
        (0x3F, None),
        (0x5E0D_E098, Some("gt2-t2t1n")),
        (0xFFFF_FFFF, None),
    ];
    for (n, id) in want {
        assert_eq!(car_id(n).as_deref(), id, "{n:#010x}");
    }
}
