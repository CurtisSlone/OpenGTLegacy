use super::*;

#[test]
fn the_starting_grid_stays_in_its_panel() {
    // (the rows start 120 down a panel of 740)
    for n in 1..=16 {
        let (many, step) = grid_rows(n);
        let lines = if many { 0.0 } else { 40.0 + 2.0 * 48.0 };
        assert!(120.0 + step * n as f32 + lines <= 740.0, "{n} rows");
    }
    assert_eq!(grid_rows(6), (false, 76.0));
}

#[test]
fn an_outline_is_drawn_inside_its_picture() {
    let o = Outline {
        points: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]],
        closed: true,
    };
    let img = outline_image(&o, 60, 40, [255, 255, 255], [255, 0, 0], 2);
    assert_eq!(img.len(), 60 * 40 * 4);
    let lit = img.chunks(4).filter(|px| px[3] == 255).count();
    assert!(lit > 100, "{lit} pixels drawn");
    // the corners stay clear (the route is padded in)
    assert_eq!(img[3], 0);
    // the start bar is in the mark's color
    assert!(img.chunks(4).any(|px| px == [255, 0, 0, 255]));
}

#[test]
fn the_shown_car_follows_the_picker() {
    let mut s = Shot {
        car: Some(CardItem {
            id: "gt2-a".into(),
            title: "GT2".into(),
            ..CardItem::default()
        }),
        ..Shot::default()
    };
    assert_eq!(s.shown_car(), Some(("gt2-a", "GT2")));
    s.picker = Some(PickerShot {
        cars: true,
        items: vec![Item {
            id: "gt4-b".into(),
            title: "GT4".into(),
            ..Item::default()
        }],
        sel: Some(0),
        ..PickerShot::default()
    });
    assert_eq!(s.shown_car(), Some(("gt4-b", "GT4")));
    assert_eq!(s.curve_id(), Some("gt4-b"));
    s.picker.as_mut().unwrap().cars = false;
    assert_eq!(s.shown_car(), None);
    assert_eq!(s.curve_id(), None);
    // the course picker asks for the highlighted course's outline (and the card's)
    assert_eq!(s.outline_ids(), vec!["gt4-b".to_string()]);
}

#[test]
fn axis_words_stay_inside_the_plot() {
    let plot = [100.0, 0.0, 600.0, 50.0];
    assert_eq!(word_left(plot, 100.0, 60.0), 100.0);
    assert_eq!(word_left(plot, 400.0, 60.0), 370.0);
    assert_eq!(word_left(plot, 700.0, 120.0), 580.0);
    assert_eq!(word_left(plot, 650.0, 120.0), 580.0);
}

#[test]
fn torque_and_the_rpm_span_as_shown() {
    assert_eq!(torque_text(300.0, Units::Us), "221 lb-ft");
    assert_eq!(torque_text(98.0665, Units::Metric), "10.0 kgf.m");
    let c = PowerCurve {
        points: vec![[1200.0, 1.0, 1.0], [7400.0, 2.0, 1.0]],
        ..PowerCurve::default()
    };
    assert_eq!(rpm_span(&c), (1000.0, 8000.0));
}
