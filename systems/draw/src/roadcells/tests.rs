use super::*;

const SLACK: Inside = Inside { flat: 1e-9, edge: Edge::AtLeast(-1e-4) };

/// A triangle over x, z 0..10 at height `y`, rising 1 m along x.
fn tri(y: f32) -> Tri {
    [[0.0, y, 0.0], [10.0, y + 1.0, 0.0], [0.0, y, 10.0]]
}

#[test]
fn hits_come_in_the_given_order_with_weights_and_height() {
    let r = RoadCells::new(8.0, Some(64), [tri(0.0), tri(5.0)]);
    let hits: Vec<Hit> = r.over(2.0, 2.0, SLACK).collect();
    assert_eq!(hits.iter().map(|h| h.tri).collect::<Vec<_>>(), [0, 1]);
    assert!((hits[0].y - 0.2).abs() < 1e-6 && (hits[1].y - 5.2).abs() < 1e-6);
    assert!((hits[0].weights.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    // outside the triangle, and in a cell with no triangle
    assert_eq!(r.over(7.0, 7.0, SLACK).count(), 0);
    assert_eq!(r.over(100.0, 100.0, SLACK).count(), 0);
}

#[test]
fn the_edge_rule_decides_points_on_a_side() {
    let r = RoadCells::new(8.0, None, [tri(0.0)]);
    let on = |edge| r.over(0.0, 5.0, Inside { flat: 1e-9, edge }).count();
    assert_eq!(on(Edge::AtLeast(0.0)), 1);
    assert_eq!(on(Edge::AtLeast(-1e-4)), 1);
    assert_eq!(on(Edge::Over(1e-3)), 0);
    // a flat triangle has no inside
    let flat = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
    assert!(weights(&flat, 1.0, 0.0, SLACK).is_none());
}

#[test]
fn a_triangle_over_too_many_cells_is_listed_only_without_a_limit() {
    let wide = [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 0.0, 10.0]];
    assert_eq!(RoadCells::new(8.0, Some(64), [wide]).over(1.0, 1.0, SLACK).count(), 0);
    assert_eq!(RoadCells::new(8.0, None, [wide]).over(1.0, 1.0, SLACK).count(), 1);
    assert_eq!(RoadCells::new(16.0, Some(64), [wide]).over(1.0, 1.0, SLACK).count(), 1);
}

#[test]
fn around_gives_the_neighbor_cells() {
    let r = RoadCells::new(8.0, Some(64), [tri(0.0)]);
    // the triangle is in cells 0..=1: from cell (2, 2) the neighbor (1, 1) holds it
    assert_eq!(r.around(17.0, 17.0).count(), 1);
    assert_eq!(r.around(30.0, 30.0).count(), 0);
    assert_eq!(RoadCells::default().around(0.0, 0.0).count(), 0);
}
