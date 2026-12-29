use super::*;

/// GT2's layout file (data only; the test reads it as any layout).
const GT2: &str = include_str!("../../../content/titles/gt2/hud/classic.json");

#[test]
fn the_lap_counter_has_room_for_three_digits() {
    assert_eq!(counter(7, Some(5)), (" 7/5".into(), 0));
    assert_eq!(counter(12, Some(99)), ("12/99".into(), 0));
    for (lap, text) in [(7, "  7/225"), (84, " 84/225"), (225, "225/225"), (0, "  1/225")] {
        assert_eq!(counter(lap, Some(225)), (text.into(), 2));
    }
    // by the clock: the lap alone
    assert_eq!((counter(7, None), counter(262, None)), (("   7".into(), 0), (" 262".into(), 0)));
}

#[test]
fn tach_rules() {
    assert_eq!(dial_scale(7400), 8000);
    assert_eq!(dial_scale(8000), 8000);
    assert_eq!(dial_scale(8001), 9000);
    let l = Layout::from_json(GT2).unwrap();
    let t = l.tacho.as_ref().unwrap();
    // FORMULAS-HUD: rpm x 2412 / scale + 1274, C division
    assert_eq!(needle_angle(0, 8000, t), 1274);
    assert_eq!(needle_angle(8000, 8000, t), 1274 + 2412);
    assert_eq!(needle_angle(6200, 8000, t), 6200 * 2412 / 8000 + 1274);
    assert_eq!(needle_angle(3333, 9000, t), 893 + 1274);
    // 250 rpm segments: an 8,000 rpm dial has 32, white below a 6,800 redline (27), red from it
    assert_eq!(dial_scale(7400) / t.segment_rpm, 32);
    assert_eq!(6800 / t.segment_rpm, 27);
    assert!(Layout::from_json("{").is_err());
}

#[test]
fn tire_panel_colors_follow_gt2() {
    // 80043028: cold blue, warm green, yellow, red
    assert_eq!(wear_color(-64), [0, 0, 0]);
    assert_eq!(wear_color(-63), [0, 0, 126]);
    assert_eq!(wear_color(0), [0, 126, 0]);
    assert_eq!(wear_color(31), [124, 126, 0]);
    assert_eq!(wear_color(32), [126, 126, 0]);
    assert_eq!(wear_color(64), [126, 63, 0]);
    assert_eq!(wear_color(127), [126, 0, 0]);
    let t = Layout::from_json(GT2).unwrap().tires.unwrap();
    assert_eq!((t.origin, t.rows), ([296, 124], [-8, 8]));
    assert_eq!((t.bent_color(0), t.bent_color(128)), ([0, 0, 0], [64, 0, 0]));
}

#[test]
fn pedal_bars_follow_gt2() {
    // GT2's replay pedals (8002D9E8): v x 21 >> 12 high, standing on y + 6; throttle right, brake left
    // off in the race HUD; the layout section kept here for when it is wanted
    let pd: PedalLayout = serde_json::from_str(
        r#"{ "origin": [192, 208], "frame_piece": "pedal-frame", "frame_color": [128, 128, 128], "width": 6,
                "max_height": 21, "base": 6, "bars": [
                { "pedal": "brake", "dx": -10, "color": [0, 0, 122] },
                { "pedal": "throttle", "dx": 3, "color": [122, 0, 0] } ] }"#,
    )
    .unwrap();
    assert!(Layout::from_json(GT2).unwrap().pedals.is_none());
    let mut s = HudState::sample();
    (s.throttle, s.brake) = (1.0, 0.0);
    assert_eq!(pd.tiles(&s), vec![([195, 193, 6, 21], [122, 0, 0])]);
    (s.throttle, s.brake) = (0.5, 0.25);
    // 2048 x 21 >> 12 = 10; 1024 x 21 >> 12 = 5
    assert_eq!(
        pd.tiles(&s),
        vec![([182, 209, 6, 5], [0, 0, 122]), ([195, 204, 6, 10], [122, 0, 0])]
    );
    (s.throttle, s.brake) = (0.0, -1.0);
    assert!(pd.tiles(&s).is_empty());
}

#[test]
fn split_views_keep_each_hud_in_its_half() {
    let l = Layout::from_json(GT2).unwrap();
    let (w, h) = (1280.0, 720.0);
    // a quad in each corner of the layout
    let corner = |a: Anchor, x: f32, y: f32| (a, Quad2d::shaded([[x, y]; 4], [[0; 3]; 4]));
    let quads = vec![
        corner(Anchor::TopLeft, 0.0, 0.0),
        corner(Anchor::TopRight, 320.0, 0.0),
        corner(Anchor::BottomLeft, 0.0, 240.0),
        corner(Anchor::BottomRight, 320.0, 240.0),
    ];
    for y0 in [0.0, h / 2.0] {
        let out = fit_in(quads.clone(), &l, [0.0, y0, w, h / 2.0]);
        for q in &out {
            for p in q.pts {
                assert!(p[0] >= 0.0 && p[0] <= w, "{p:?}");
                assert!(p[1] >= y0 && p[1] <= y0 + h / 2.0, "{p:?} in the half from {y0}");
            }
        }
    }
    // the whole window: as before
    assert_eq!(fit(quads.clone(), &l, w, h), fit_in(quads, &l, [0.0, 0.0, w, h]));
}

#[test]
fn needles_turn_about_the_center() {
    // a point on +x at angle 0 stays on +x; a quarter turn takes +x to +y (screen y down)
    let p = turn(0, 4096, 16, (160, 0), [100, 100], [0.0, 0.0]);
    assert!((p[0] - 110.0).abs() < 1e-4 && (p[1] - 100.0).abs() < 1e-4);
    let p = turn(1024, 4096, 16, (160, 0), [100, 100], [0.0, 0.0]);
    assert!((p[0] - 100.0).abs() < 1e-4 && (p[1] - 110.0).abs() < 1e-4);
}
