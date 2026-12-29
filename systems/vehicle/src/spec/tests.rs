use super::*;
use ovol::models::records::car::Description;
use ovol::models::records::tuning::{Offered, StockPart};

fn car(spec: CarSpec) -> Car {
    Car {
        id: "gt4-test".into(),
        description: Description::default(),
        spec,
        rows: Vec::new(),
        tuning: None,
        engine_sound: None,
        visual: ovol::models::records::car::Visual {
            lods: Vec::new(),
            body: Default::default(),
            paints: Vec::new(),
            wheels: Vec::new(),
            lights: Vec::new(),
            night: None,
            placement: None,
        },
        paint_lighting: None,
        draw: None,
        facts: None,
        paint_swatches: None,
    }
}

#[test]
fn filled_fills_only_none_and_leaves_the_record() {
    let mut rec = CarSpec::default();
    rec.body.mass_kg = Some(1200.0);
    rec.aero.cl = [Some(0.0), None];
    let c = car(rec.clone());
    let mut donor = CarSpec::default();
    donor.body.mass_kg = Some(1500.0);
    donor.body.wheelbase_m = Some(2.5);
    donor.aero.cl = [Some(0.12), Some(0.21)];
    let v = Filled {
        inner: RecordSpec { car: &c },
        from: donor,
        donor: "gt2-uv12n".into(),
    }
    .vehicle_spec()
    .unwrap();
    assert_eq!(v.spec.body.mass_kg, Some(1200.0));
    assert_eq!(v.spec.body.wheelbase_m, Some(2.5));
    assert_eq!(v.spec.aero.cl, [Some(0.0), Some(0.21)]);
    assert!(v.filled.iter().any(|p| p.starts_with("aero.cl.1")));
    assert!(!v.filled.iter().any(|p| p.starts_with("body.mass_kg")));
    assert_eq!(c.spec, rec);
}

fn opt(kind: &str, effect: Vec<Op>) -> PartOption {
    PartOption {
        kind: kind.into(),
        stage: 0,
        price: None,
        offered: Offered::Sold,
        effect,
        params: Vec::new(),
    }
}

#[test]
fn tuned_applies_set_scale_add_in_order() {
    let mut rec = CarSpec::default();
    rec.body.mass_kg = Some(1000.0);
    rec.engine.torque_curve = Some(vec![[1000.0, 100.0], [2000.0, 200.0]]);
    let c = car(rec);
    let op = |path: &str, how, v: f64| Op {
        path: path.into(),
        how,
        value: Value::Number(v),
    };
    let t = Tuning {
        parts: vec![
            opt(
                "weight",
                vec![op("body.mass_kg", How::Set, 900.0), op("body.mass_kg", How::Scale, 0.9)],
            ),
            opt("engine", vec![op("engine.torque_curve", How::Scale, 1.1)]),
            opt("ballast", vec![op("body.mass_kg", How::Add, 50.0)]),
        ],
        stock: vec![
            StockPart {
                kind: "ballast".into(),
                part: PartRef::Own(0),
            },
            StockPart {
                kind: "weight".into(),
                part: PartRef::Own(0),
            },
            StockPart {
                kind: "engine".into(),
                part: PartRef::Own(0),
            },
        ],
    };
    let mut skipped = Vec::new();
    let fitted = stock_options(&t, &["weight", "engine", "ballast"], &mut skipped);
    assert!(skipped.is_empty());
    let v = Tuned {
        inner: RecordSpec { car: &c },
        fitted,
    }
    .vehicle_spec()
    .unwrap();
    // 900 x 0.9 + 50 (Set, Scale, Add in the kinds' order, not the stock list's)
    assert!((v.spec.body.mass_kg.unwrap() - 860.0).abs() < 1e-9);
    let tc = v.spec.engine.torque_curve.unwrap();
    assert!((tc[1][1] - 220.0).abs() < 1e-9 && tc[1][0] == 2000.0);
    assert_eq!(v.tuned.len(), 4);
}
