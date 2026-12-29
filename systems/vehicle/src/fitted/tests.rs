use super::*;
use ovol::models::records::gt2_rows as r;
use ovol::models::records::tuning::Offered;

fn set() -> CarRowSet {
    let mut s = CarRowSet {
        car: r::DbCar::default(),
        parts: crate::rows::PartRows::default(),
        race_start: None,
    };
    let p = &mut s.parts;
    p.chassis.mass = 1200;
    p.chassis.yaw_inertia = 46;
    p.chassis.roll_inertia = 38;
    p.engine.n_points = 3;
    (p.engine.rpm0, p.engine.rpm1, p.engine.rpm2) = (10, 40, 70);
    (p.engine.torque0, p.engine.torque1, p.engine.torque2) = (1000, 2000, 1500);
    p.engine.torque3 = 7;
    (p.engine.redline, p.engine.rev_limit) = (70, 75);
    p.gear.n_gears = 5;
    (
        p.gear.ratio1,
        p.gear.ratio2,
        p.gear.ratio3,
        p.gear.ratio4,
        p.gear.ratio5,
    ) = (3200, 1900, 1300, 1000, 800);
    (p.gear.ratio6, p.gear.ratio7) = (0xFFFF, 0xFFFF);
    (p.suspension.ride_min_f, p.suspension.ride_max_f, p.suspension.ride_f) = (140, 140, 140);
    (p.suspension.ride_min_r, p.suspension.ride_max_r, p.suspension.ride_r) = (20, 20, 20);
    (p.brake.torque_f, p.brake.torque_r) = (136, 124);
    (p.compound[0].grip, p.compound[1].grip) = (29, 29);
    s
}

fn op(path: &str, how: How, v: f64) -> Op {
    Op {
        path: path.into(),
        how,
        value: Value::Number(v),
    }
}

fn opt(kind: &str, stage: u8, effect: Vec<Op>) -> PartOption {
    PartOption {
        kind: kind.into(),
        stage,
        price: None,
        offered: Offered::Sold,
        effect,
        params: Vec::new(),
    }
}

#[test]
fn nothing_fitted_changes_nothing() {
    let mut s = set();
    let done = apply(&mut s, &[]).unwrap();
    assert_eq!(s, set());
    assert_eq!(done, Applied::default());
    // an option with no operation (ASC, the LSDs) too
    apply(&mut s, &[opt("asc", 1, Vec::new())]).unwrap();
    assert_eq!(s, set());
}

#[test]
fn order_is_the_kinds_and_rounding_is_once() {
    let fitted = [
        opt("muffler", 3, vec![op("engine.torque_curve", How::Scale, 1.0806)]),
        opt("tires", 2, vec![op("tires.0.compound.grip", How::Scale, 1.1034)]),
        opt("weight_reduction", 1, vec![op("body.mass_kg", How::Scale, 0.95)]),
        opt("computer", 1, vec![op("engine.torque_curve", How::Scale, 1.0299)]),
        opt(
            "racing_modification",
            1,
            vec![op("body.mass_kg", How::Scale, 0.96), op("aero.cl.1", How::Add, 0.26)],
        ),
    ];
    let kinds: Vec<&str> = ordered(&fitted).unwrap().iter().map(|o| o.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "weight_reduction",
            "racing_modification",
            "computer",
            "muffler",
            "tires"
        ]
    );
    let mut s = set();
    let done = apply(&mut s, &fitted).unwrap();
    assert!(done.notes.is_empty(), "{:?}", done.notes);
    assert_eq!(done.tuned.len(), 6);
    assert!(done.tuned[0].starts_with("weight_reduction 1: body.mass_kg"));
    // 1200 x 0.95 x 0.96 = 1094.4, rounded once
    assert_eq!(s.parts.chassis.mass, 1094);
    // 2000 x 1.0299 x 1.0806 = 2225.8..., rounded once (2060 then 2226.0 if rounded twice)
    assert_eq!(s.parts.engine.torque1, 2226);
    assert_eq!(
        (s.parts.engine.rpm0, s.parts.engine.rpm1, s.parts.engine.rpm2, s.parts.engine.n_points),
        (10, 40, 70, 3)
    );
    assert_eq!(s.parts.engine.torque3, 7, "slots past the curve keep their filler");
    assert_eq!(s.parts.compound[0].grip, 32);
    assert_eq!(s.parts.compound[1].grip, 29);
    assert_eq!(
        (s.parts.racing_modify.cl_r, s.parts.racing_modify.cl_r_max, s.parts.racing_modify.cl_r_min),
        (26, 26, 0)
    );
    // the same options in another order: the same rows
    let mut back = fitted.to_vec();
    back.reverse();
    let mut t = set();
    apply(&mut t, &back).unwrap();
    assert_eq!(s, t);
}

#[test]
fn gears_ride_and_caps() {
    let mut s = set();
    let ratios = Op {
        path: "gearbox.ratios".into(),
        how: How::Set,
        value: Value::List([2.6, 1.7, 1.2, 0.95, 0.8].iter().map(|x| Value::Number(*x)).collect()),
    };
    let done = apply(
        &mut s,
        &[
            opt("transmission", 1, vec![ratios]),
            opt(
                "suspension",
                3,
                vec![
                    op("body.ride_height_m.0", How::Add, -0.034),
                    op("body.ride_height_m.1", How::Add, -0.034),
                    op("axles.0.camber_rad", How::Add, 0.0349),
                ],
            ),
            opt(
                "brakes",
                1,
                vec![
                    op("brakes.torque_nm.0", How::Scale, 1.9804),
                    op("steering.max_angle_rad", How::Scale, 1.1),
                ],
            ),
        ],
    )
    .unwrap();
    assert_eq!(
        (s.parts.gear.ratio1, s.parts.gear.ratio5, s.parts.gear.ratio6, s.parts.gear.n_gears),
        (2600, 800, 0xFFFF, 5)
    );
    assert_eq!(
        (s.parts.suspension.ride_f, s.parts.suspension.ride_min_f, s.parts.suspension.ride_max_f),
        (106, 106, 140)
    );
    // 20 mm - 34 mm: capped at 0 and noted; 136 x 1.9804 = 269: capped at 255 and noted
    assert_eq!(s.parts.suspension.ride_r, 0);
    assert_eq!(s.parts.brake.torque_f, 255);
    assert_eq!(s.parts.suspension.camber_f, 20);
    assert_eq!(
        done.notes.iter().filter(|n| n.contains("capped")).count(),
        2,
        "{:?}",
        done.notes
    );
    assert!(
        done.notes
            .iter()
            .any(|n| n.contains("steering.max_angle_rad") && n.contains("not carried"))
    );
}

#[test]
fn long_boxes_and_big_torques() {
    let mut s = set();
    let ratios = Op {
        path: "gearbox.ratios".into(),
        how: How::Set,
        value: Value::List(
            [3.0, 2.2, 1.7, 1.4, 1.2, 1.0, 0.9, 0.8]
                .iter()
                .map(|x| Value::Number(*x))
                .collect(),
        ),
    };
    s.parts.engine.torque1 = 9000;
    let done = apply(
        &mut s,
        &[
            opt("transmission", 3, vec![ratios]),
            opt("turbo", 4, vec![op("engine.torque_curve", How::Scale, 1.6)]),
        ],
    )
    .unwrap();
    // 8 forward gears: the first 7 are kept and it is noted
    assert_eq!((s.parts.gear.ratio1, s.parts.gear.ratio7, s.parts.gear.n_gears), (3000, 900, 7));
    assert!(
        done.notes.iter().any(|n| n.contains("the first 7 are kept")),
        "{:?}",
        done.notes
    );
    // 9000 x 1.6 = 14400: over what GT2's engine code holds, capped and noted
    assert_eq!(
        (s.parts.engine.torque0, s.parts.engine.torque1, s.parts.engine.torque2),
        (1600, 13374, 2400)
    );
    assert!(
        done.notes
            .iter()
            .any(|n| n.contains("engine.torque_curve") && n.contains("capped"))
    );
}

#[test]
fn two_of_a_kind_and_missing_values() {
    let mut s = set();
    let e = apply(&mut s, &[opt("turbo", 1, Vec::new()), opt("turbo", 3, Vec::new())]).unwrap_err();
    assert!(e.contains("two turbo options"), "{e}");
    // a box with no ratios of its own (filled at race start): a Scale is skipped and noted
    s.parts.gear.ratio1 = 0xFFFF;
    let done = apply(
        &mut s,
        &[opt("transmission", 1, vec![op("gearbox.ratios", How::Scale, 0.9)])],
    )
    .unwrap();
    assert!(done.tuned.is_empty());
    assert!(done.notes[0].contains("no value"));
    let t = Tuning {
        parts: vec![opt("asc", 1, Vec::new()), opt("brakes", 1, Vec::new())],
        stock: Vec::new(),
    };
    assert_eq!(options_of(&t, &[1]).unwrap()[0].kind, "brakes");
    assert!(options_of(&t, &[2]).is_err());
    assert_eq!(options_for(&t, [("brakes", 1)]).unwrap()[0].kind, "brakes");
    assert!(options_for(&t, [("brakes", 2)]).is_err());
    for p in CARRIED {
        assert!(ovol::models::records::spec::tunable(p).is_some(), "{p}");
    }
}
