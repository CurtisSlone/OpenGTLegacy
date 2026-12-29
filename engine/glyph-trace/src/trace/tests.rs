use super::*;

#[test]
fn pixel_squares_merge_and_corners_stay_apart() {
    // an L of three texels and one texel touching it only at a corner
    let (w, h) = (4, 4);
    let mut ink = vec![0f32; w * h];
    for (x, y) in [(0, 0), (0, 1), (1, 1), (2, 2)] {
        ink[y * w + x] = 1.0;
    }
    let c = pixels(&ink, w, h);
    assert_eq!(c.len(), 2, "{c:?}");
    let mut n: Vec<usize> = c.iter().map(|c| c.segs.len()).collect();
    n.sort_unstable();
    assert_eq!(n, vec![4, 6]);
}

#[test]
fn square_keeps_its_corners() {
    // a 4 x 4 ink block in an 8 x 8 bitmap
    let (w, h) = (8, 8);
    let mut ink = vec![0f32; w * h];
    for y in 2..6 {
        for x in 2..6 {
            ink[y * w + x] = 1.0;
        }
    }
    let polys = polylines(&ink, w, h);
    assert_eq!(polys.len(), 1);
    let (pts, cs) = corners(&polys[0], &DEFAULT);
    assert_eq!(cs.len(), 4, "{:?}\n{:?}\n{:?}", polys[0], pts, cs);
    let c = trace(&ink, w, h, &DEFAULT);
    assert_eq!(c.len(), 1);
    // four straight sides
    assert!(c[0].segs.iter().all(|s| matches!(s, Seg::Line(_))), "{:?}", c[0].segs);
    assert_eq!(c[0].segs.len(), 4);
    let mut xs: Vec<f64> = c[0]
        .segs
        .iter()
        .map(|s| if let Seg::Line(p) = s { p.x } else { 0.0 })
        .collect();
    xs.sort_by(f64::total_cmp);
    assert!((xs[0] - 2.0).abs() < 0.05 && (xs[3] - 6.0).abs() < 0.05, "{xs:?}");
}

#[test]
fn tall_stem_traces_close_to_its_pixels() {
    let (w, h) = (8, 30);
    let mut ink = vec![0f32; w * h];
    for y in 2..28 {
        for x in 2..6 {
            ink[y * w + x] = if x == 2 || x == 5 { 0.6 } else { 1.0 };
        }
    }
    let c = trace(&ink, w, h, &DEFAULT);
    let polys: Vec<crate::raster::Poly> = c
        .iter()
        .map(|c| {
            let mut p = vec![(c.start.x, c.start.y)];
            let mut at = (c.start.x, c.start.y);
            for s in &c.segs {
                match *s {
                    Seg::Line(q) => p.push((q.x, q.y)),
                    Seg::Cubic(a, b, q) => crate::raster::cubic(&mut p, at, (a.x, a.y), (b.x, b.y), (q.x, q.y)),
                }
                at = *p.last().unwrap_or(&at);
            }
            p
        })
        .collect();
    let cov = crate::raster::coverage(&polys, w, h);
    let (mut i, mut u) = (0, 0);
    for (a, b) in ink.iter().zip(&cov) {
        i += usize::from(*a >= 0.5 && *b >= 0.5);
        u += usize::from(*a >= 0.5 || *b >= 0.5);
    }
    assert!(i as f64 / u as f64 > 0.95, "{i}/{u} {:?}", c);
}

#[test]
fn ring_has_a_hole_the_other_way() {
    let (w, h) = (12, 12);
    let mut ink = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f64 - 5.5).powi(2) + (y as f64 - 5.5).powi(2)).sqrt();
            ink[y * w + x] = if (2.5..=4.5).contains(&d) { 1.0 } else { 0.0 };
        }
    }
    let polys = polylines(&ink, w, h);
    assert_eq!(polys.len(), 2);
    let a: Vec<f64> = polys.iter().map(|p| area(p)).collect();
    assert!(a[0].signum() != a[1].signum(), "{a:?}");
}
