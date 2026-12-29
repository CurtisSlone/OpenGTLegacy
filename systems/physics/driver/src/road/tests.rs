use super::*;

/// A ring of radius `r`, the road `half` wide to each side, driven to the left.
pub fn ring(r: f64, half: f64) -> Road {
    let n = (std::f64::consts::TAU * r / STEP_M) as usize;
    let base: Vec<(P2, f64)> = (0..n)
        .map(|k| {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            ([r * libm::cos(a), r * libm::sin(a)], a * r)
        })
        .collect();
    let way = ways(&base.iter().map(|b| b.0).collect::<Vec<_>>(), true);
    let seen: Vec<Seen> = (0..n)
        .map(|_| Seen { wall: [half + 1.0; 2], edge: [half; 2], height: 0.0, bank: 0.0, surface: 0 })
        .collect();
    lay(&base, &way, &seen, true, std::f64::consts::TAU * r)
}

#[test]
fn a_ring_is_driven_on_its_inside() {
    // (round and round, the short way is the quick one)
    let r = ring(100.0, 5.0);
    let near = len(r.at[10].p);
    assert!((near - 96.3).abs() < 0.4, "{near}");
    assert!((1.0 / r.at[10].bend - near).abs() < 2.0, "{}", r.at[10].bend);
}

#[test]
fn a_place_is_found_again() {
    let r = ring(80.0, 4.0);
    for s in [0.0, 33.0, 200.0, r.length - 1.0] {
        let k = r.station(s);
        let a = r.at[k];
        let p = [a.p[0] + left(a.way)[0] * 1.5, a.p[1] + left(a.way)[1] * 1.5];
        let by = r.near(r.station(s + 30.0), p);
        assert!((by.n - 1.5).abs() < 0.05 && r.ahead(a.s, by.s).abs() < 0.1, "{by:?} {}", a.s);
    }
    assert!((r.ahead(r.length - 5.0, 5.0) - 10.0).abs() < 1e-9);
    assert!((r.ahead(5.0, r.length - 5.0) + 10.0).abs() < 1e-9);
}
