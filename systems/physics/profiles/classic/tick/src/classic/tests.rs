use super::*;

/// A synthetic table of the right shape: `atan` from libm, mirror / base as the game's octant scheme.
fn synthetic() -> ClassicTables {
    let atan = (0..=4096)
        .map(|i| ((i as f64 / 4096.0).atan() / core::f64::consts::TAU * 4096.0).round() as i16)
        .collect();
    let sine = (0..5120)
        .map(|i| ((i as f64 / 4096.0 * core::f64::consts::TAU).sin() * 4096.0).round() as i16)
        .collect();
    // octant = (x<0)*4 | (y<0)*2 | flat; the base turns the first-octant angle into the vector's angle with
    // the game's convention 1024 = +y (mirrored octants invert the table value: !t = -t - 1)
    ClassicTables {
        sine,
        atan,
        atan_mirror: [-1, 0, 0, -1, 0, -1, -1, 0],
        atan_base: [1024, 0, -1024, 0, 1024, 2048, -1024, -2048],
    }
}

#[test]
fn sin_cos_wrap() {
    let t = synthetic();
    assert_eq!(t.sin(1024), 4096);
    assert_eq!(t.cos(0), 4096);
    assert_eq!(t.sin(1024 + 4096), t.sin(1024));
}

#[test]
fn atan2s_scales_large_arguments() {
    let t = synthetic();
    // same direction, different magnitudes: same angle once both are scaled to 16 bits
    assert_eq!(t.atan2s(3 << 20, 4 << 20), t.atan2s(3 << 10, 4 << 10));
    assert_eq!(t.atan2s(0, 0), 0);
}
