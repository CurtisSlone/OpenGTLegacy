use super::*;

fn axle(radius: f32) -> Axle {
    Axle {
        z: -1.355,
        x: 0.8,
        inset: 0.01,
        radius,
        rim_radius: 0.23,
        width: 0.235,
    }
}

#[test]
fn the_body_sits_at_the_mean_ride_height() {
    let a = Some((axle(0.334), axle(0.367)));
    assert_eq!(lift(a, Some([0.11, 0.11]), Rule::Game), 0.11);
    assert!((lift(a, Some([0.10, 0.12]), Rule::Game) - 0.11).abs() < 1e-6);
    assert!((lift(a, Some([0.11, 0.11]), Rule::Legacy13) - (0.3505 - 0.165)).abs() < 1e-6);
    assert!((lift(a, None, Rule::Game) - (0.3505 - 0.165)).abs() < 1e-6);
    assert_eq!(lift(None, Some([0.11, 0.11]), Rule::Game), DEFAULT_LIFT);
    assert!((centre_over_origin(a, 0.11, Rule::Game) - 0.2405).abs() < 1e-6);
    assert_eq!(centre_over_origin(a, 0.11, Rule::Legacy13), LEGACY_WHEEL_CENTER_Y);
}

#[test]
fn the_hub_is_inset() {
    assert!((hub_x(&axle(0.3), Rule::Game) - 0.79).abs() < 1e-6);
    assert_eq!(hub_x(&axle(0.3), Rule::Legacy13), 0.8);
}

#[test]
fn the_tire_moves_out_by_its_middle() {
    use super::super::walk::Vertex;
    let v = |x: f32| Vertex {
        p: [x, 0.0, 0.0],
        n: None,
        c: None,
        uv: [0.0; 2],
    };
    let b = Batch {
        verts: vec![v(0.0), v(1.0), v(-0.1)],
        ..Batch::default()
    };
    let tire = [b];
    // the unit tire 0 .. 1 inward (and a bulge 0.1 past the face), 0.2 m wide, mirrored: x -0.2 .. 0.02
    let dx = outward(&tire, |x| -x * 0.2, Rule::Game);
    assert!((dx - 0.09).abs() < 1e-6);
    assert_eq!(outward(&tire, |x| -x * 0.2, Rule::Legacy13), 0.0);
    assert_eq!(outward(std::iter::empty(), |x| x, Rule::Game), 0.0);
}
