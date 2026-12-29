use super::*;
use ovol::models::records::course::SkyLightRec;

fn physics(shade: Vec<[u8; 2]>) -> Physics {
    let mut p = crate::guide::tests::physics();
    // two triangles over the square 0..100 m: the first open, the second given
    p.road_shade = shade;
    p
}

#[test]
fn the_law_is_one_on_the_open_road_and_the_courses_in_shade() {
    let rec = SkyLightRec {
        shadow: [2.0, 1.2],
        no_sun: [1.0, 0.4, 0.5],
        no_sky: [0.49, 0.2, 0.1],
        ambient: None,
    };
    let law = ShadeLaw {
        no_sun: rec.no_sun,
        no_sky: rec.no_sky,
        shadow: rec.shadow,
        source: ShadeSource::Course,
    };
    assert_eq!(law.shade(1.0, 1.0), CarShade::OPEN);
    let s = law.shade(0.0, 1.0);
    for i in 0..3 {
        assert!((s.terms[i] - rec.term(i, 0.0, 1.0)).abs() < 1e-6);
        assert!((law.shade(0.3, 0.6).terms[i] - rec.term(i, 0.3, 0.6)).abs() < 1e-6);
    }
    // the shaded share: 1.2 / 2 = 0.6, held to the no-sun diffuse 0.4
    assert!((s.shadow - 0.4).abs() < 1e-6, "{s:?}");
    assert!((law.shade(0.5, 1.0).shadow - 0.7).abs() < 1e-6);
    let t = law.shade(0.0, 0.0);
    assert!((t.terms[0] - 0.49).abs() < 1e-6 && t.shadow == 0.0);
    // a shaded F over the lit one: never darker than the open road
    let m = ShadeLaw {
        shadow: [0.5, 1.0],
        ..law
    };
    assert!((m.shade(0.0, 1.0).shadow - 0.4).abs() < 1e-6);
    assert!(m.shade(1.0, 1.0).shadow == 1.0 && m.shade(1.0, 0.0).shadow == 0.0);
    assert_eq!(ShadeLaw::OFF.shade(0.0, 0.0), CarShade::OPEN);
}

#[test]
fn levels_take_the_sun_first() {
    assert_eq!(level_terms(1.0), [1.0; 3]);
    assert_eq!(level_terms(FLOOR_SHARE), [1.0, 0.0, 0.0]);
    let t = level_terms(0.5);
    assert!((t[0] - 0.5 / FLOOR_SHARE).abs() < 1e-6 && t[1] == 0.0);
    let h = level_terms(0.8);
    assert!(h[0] == 1.0 && (h[1] - (0.8 - FLOOR_SHARE) / (1.0 - FLOOR_SHARE)).abs() < 1e-6);
}

#[test]
fn the_road_under_the_wheels() {
    let p = physics(Vec::new());
    assert!(RoadShade::from_physics(&p, false).is_none());
    let n = p.road_tris.len();
    let mut shade = vec![[255u8, 255]; n];
    shade[n - 1] = [0, 0];
    let p = physics(shade);
    let r = RoadShade::from_physics(&p, false).unwrap();
    // every contact on the road at 2 m: a mix of the open and the dark triangle
    let pts: Vec<[f32; 3]> = (0..n)
        .map(|i| {
            let t = p.road_tris[i].map(|k| p.road_points[k as usize].map(|v| v as f32 * p.unit_m as f32));
            [0, 1, 2].map(|a| (t[0][a] + t[1][a] + t[2][a]) / 3.0)
        })
        .collect();
    assert_eq!(r.at(pts[n - 1]), Some([0.0, 0.0]));
    assert_eq!(r.at(pts[0]), Some([1.0, 1.0]));
    let (m, k) = r.under(&[pts[0], pts[n - 1]]).unwrap();
    assert_eq!((m, k), ([0.5, 0.5], 2));
    // a contact far under the road: the road is over it by more than the reach
    assert!(r.at([pts[0][0], pts[0][1] - 5.0, pts[0][2]]).is_none());
    // the road's height: the triangle's own at its center, from a point over it; none far under it
    for q in [pts[0], pts[n - 1]] {
        let h = r.height([q[0], q[1] + 0.5, q[2]]).unwrap();
        assert!((h - q[1]).abs() < 1e-4, "{h} {q:?}");
    }
    assert!(r.height([pts[0][0], pts[0][1] - 5.0, pts[0][2]]).is_none());
    // off the road
    assert!(r.under(&[[-500.0, 0.0, -500.0]]).is_none());
    // interpolated: the dark triangle's corners shared with open ones are lighter than its own pair
    let v = RoadShade::from_physics(&p, true).unwrap();
    assert!(v.interpolated() && v.at(pts[n - 1]).unwrap()[1] > 0.0);
}

#[test]
fn the_ease_takes_a_fifth_of_a_second() {
    let mut e = ShadeEase::default();
    assert_eq!(e.step(Some([1.0, 1.0]), 0.0), [1.0, 1.0]);
    let h = e.step(Some([0.0, 0.0]), 0.1);
    assert!((h[0] - 0.5).abs() < 1e-5, "{h:?}");
    assert_eq!(e.step(Some([0.0, 0.0]), 0.2), [0.0, 0.0]);
    // held off the road
    assert_eq!(e.step(None, 0.3), [0.0, 0.0]);
    // time back: taken as is
    assert_eq!(e.step(Some([1.0, 1.0]), 0.0), [1.0, 1.0]);
    e.reset();
    assert_eq!(e.step(Some([0.2, 0.3]), 5.0), [0.2, 0.3]);
}
