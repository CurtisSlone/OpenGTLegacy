use super::*;

fn yaw(r: f64) -> M3 {
    let (s, c) = r.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn mul(a: &M3, b: &M3) -> M3 {
    core::array::from_fn(|i| core::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn pitch(r: f64) -> M3 {
    let (s, c) = r.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

const TIRES: [[f32; 3]; 2] = [[0.31, 0.225, 0.11], [0.32, 0.245, 0.10]];

/// A made-up lap: a car at up to 62 m/s round a 400 m circle with hills, braking and steering as it goes.
fn lap_frame(k: usize) -> CarFrame {
    let t = k as f64 / 30.0;
    let s = 45.0 * t + 80.0 * (t * 0.21).sin();
    let a = s / 400.0;
    let speed = 45.0 + 80.0 * 0.21 * (t * 0.21).cos();
    CarFrame {
        position: [
            400.0 * a.cos() + 1234.5,
            6.0 * (a * 3.0).sin() + 20.0,
            400.0 * a.sin() - 987.6,
        ],
        rotation: mul(&yaw(-a), &pitch(0.03 * (a * 3.0).cos())),
        wheels: core::array::from_fn(|w| WheelFrame {
            steer: if w < 2 { 0.05 + 0.02 * (t * 1.3).sin() } else { 0.0 },
            spin: (s / 0.31).rem_euclid(std::f64::consts::TAU),
            place: [
                if w % 2 == 0 { -0.75 } else { 0.75 },
                -0.2 + 0.01 * (t * 7.0 + w as f64).sin(),
                if w < 2 { 1.3 } else { -1.3 },
            ],
            camber: if w < 2 { -0.02 } else { -0.01 },
        }),
        light_row: (k / 400 % 3) as u8,
        braking: speed < 40.0,
        shine: 1.0 - k as f64 / 40_000.0,
    }
}

fn lap(n: usize) -> Track {
    let mut t = Track::new(Rate::hz(30), TIRES);
    for k in 0..n {
        assert!(t.push(&lap_frame(k)));
    }
    t
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

/// The angle between two rotations, radians.
fn angle(a: &M3, b: &M3) -> f64 {
    let tr: f64 = (0..3).map(|i| (0..3).map(|j| a[i][j] * b[i][j]).sum::<f64>()).sum();
    ((tr - 1.0) / 2.0).clamp(-1.0, 1.0).acos()
}

#[test]
fn a_sample_comes_back_within_its_steps() {
    let t = lap(1800);
    let (mut worst_m, mut worst_rad, mut worst_place) = (0f64, 0f64, 0f64);
    for k in 0..t.len() {
        let (a, b) = (lap_frame(k), t.frame(k).unwrap());
        worst_m = worst_m.max(dist(a.position, b.position));
        worst_rad = worst_rad.max(angle(&a.rotation, &b.rotation));
        for w in 0..4 {
            worst_place = worst_place.max(dist(a.wheels[w].place, b.wheels[w].place));
            assert!((a.wheels[w].steer - b.wheels[w].steer).abs() < 0.0008);
            let d = (a.wheels[w].spin - b.wheels[w].spin).rem_euclid(std::f64::consts::TAU);
            assert!(d.min(std::f64::consts::TAU - d) < 0.0008);
            assert!((a.wheels[w].camber - b.wheels[w].camber).abs() < 0.0008);
        }
        assert_eq!((a.light_row, a.braking), (b.light_row, b.braking));
        assert!((a.shine - b.shine).abs() < 0.0005);
    }
    // half a step on each axis at most: 0.49 mm x sqrt(3)
    assert!(worst_m < 0.00085, "{worst_m}");
    assert!(worst_rad < 0.0002, "{worst_rad}");
    assert!(worst_place < 0.00022, "{worst_place}");
    println!(
        "worst error over {} samples: position {:.3} mm, rotation {:.4} mrad, wheel place {:.3} mm",
        t.len(),
        worst_m * 1000.0,
        worst_rad * 1000.0,
        worst_place * 1000.0
    );
}

#[test]
fn the_bytes_give_the_same_track_and_the_same_bytes() {
    let mut t = lap(1800);
    t.set_origin(0.37);
    let b = t.encode();
    let back = Track::decode(&b).unwrap();
    assert_eq!(back, t);
    assert_eq!(back.encode(), b);
    println!(
        "{} samples (60 s at 30 Hz): {} bytes, {:.1} a sample; without the wheels' turn {} bytes",
        t.len(),
        b.len(),
        b.len() as f64 / t.len() as f64,
        t.without_wheel_turn().encode().len()
    );
    assert!(b.len() < 30 * t.len(), "{} bytes", b.len());
    // an empty track and a one-sample track
    for n in [0, 1] {
        let t = lap(n);
        assert_eq!(Track::decode(&t.encode()).unwrap(), t);
    }
}

#[test]
fn between_two_samples_the_pose_goes_evenly() {
    let mut t = Track::new(Rate::hz(30), TIRES);
    let mut a = CarFrame {
        position: [10.0, 1.0, -4.0],
        rotation: yaw(0.2),
        ..CarFrame::default()
    };
    a.wheels[0].spin = 6.2;
    a.wheels[0].steer = 0.1;
    let mut b = CarFrame {
        position: [12.0, 1.5, -4.0],
        rotation: yaw(0.4),
        braking: true,
        shine: 0.5,
        ..CarFrame::default()
    };
    b.wheels[0].spin = 0.1;
    b.wheels[0].steer = 0.3;
    t.push(&a);
    t.push(&b);
    let h = t.at(0.5 / 30.0).unwrap();
    assert!(dist(h.frame.position, [11.0, 1.25, -4.0]) < 0.001);
    assert!(angle(&h.frame.rotation, &yaw(0.3)) < 0.0005);
    assert!((h.frame.wheels[0].steer - 0.2).abs() < 0.001);
    // 6.2 to 0.1 through the seam: halfway is 6.2 + (0.1 + tau - 6.2) / 2
    let want = (6.2 + (0.1 + std::f64::consts::TAU - 6.2) / 2.0).rem_euclid(std::f64::consts::TAU);
    assert!(
        (h.frame.wheels[0].spin - want).abs() < 0.002,
        "{}",
        h.frame.wheels[0].spin
    );
    // the lamps are the later sample's, the shine goes evenly
    assert!(h.frame.braking);
    assert!((h.frame.shine - 0.75).abs() < 0.001);
    // the ends are the samples; outside there is nothing
    assert_eq!(t.at(0.0).unwrap().frame, t.frame(0).unwrap());
    assert_eq!(t.at(1.0 / 30.0).unwrap().frame, t.frame(1).unwrap());
    assert!(t.at(-0.01).is_none());
    assert!(t.at(1.0 / 30.0 + 0.01).is_none());
    assert!(t.at(f64::NAN).is_none());
    assert!(Track::new(Rate::hz(30), TIRES).at(0.0).is_none());
}

#[test]
fn time_zero_can_fall_between_two_samples() {
    let mut t = lap(10);
    // the line was crossed 0.4 of a step after sample 0
    t.set_origin(0.4);
    // (the origin is kept to 1/65536 of a sample)
    assert!((t.time_of(0) + 0.4 / 30.0).abs() < 1e-6);
    assert!((t.end().unwrap() - 8.6 / 30.0).abs() < 1e-6);
    let at = t.at(0.0).unwrap().frame;
    let (a, b) = (t.frame(0).unwrap(), t.frame(1).unwrap());
    let want: [f64; 3] = core::array::from_fn(|k| a.position[k] + (b.position[k] - a.position[k]) * 0.4);
    assert!(dist(at.position, want) < 1e-4);
    assert!(t.at(-0.5 / 30.0).is_none());
}

#[test]
fn a_cut_is_never_blended_across() {
    let mut t = Track::new(Rate::hz(30), TIRES);
    let f = |x: f64| CarFrame {
        position: [x, 0.0, 0.0],
        ..CarFrame::default()
    };
    // a cut before the first sample means nothing
    t.cut();
    t.push(&f(0.0));
    t.push(&f(1.0));
    // the car is put back 500 m away
    t.cut();
    t.push(&f(500.0));
    t.push(&f(501.0));
    assert_eq!(t.cuts(), &[2]);
    let x = |time: f64| t.at(time / 30.0).unwrap();
    assert!((x(0.5).frame.position[0] - 0.5).abs() < 0.001);
    // between the last sample before the cut and the first after it: the earlier one holds
    assert_eq!(x(1.5).frame.position[0], 1.0);
    assert_eq!((x(1.5).segment, x(2.0).segment), (0, 1));
    assert_eq!(x(2.0).frame.position[0], 500.0);
    assert!((x(2.5).frame.position[0] - 500.5).abs() < 0.001);
    // the cut is kept in the bytes
    assert_eq!(Track::decode(&t.encode()).unwrap(), t);
}

/// Bytes with the check made right again, so what is behind the check gets read.
fn rechecked(mut b: Vec<u8>) -> Vec<u8> {
    let crc = engine_storage::bytes::crc32(&b[12..]);
    b[8..12].copy_from_slice(&crc.to_le_bytes());
    b
}

#[test]
fn damaged_and_newer_bytes_are_errors_never_a_panic() {
    let t = lap(300);
    let good = t.encode();
    assert_eq!(Track::decode(b""), Err(Error::Magic));
    assert_eq!(Track::decode(b"GTLS\x01\x00"), Err(Error::Magic));
    // a newer version says so, whatever follows
    let mut newer = good.clone();
    newer[4] = 2;
    assert_eq!(Track::decode(&newer), Err(Error::Newer { found: 2, reads: 1 }));
    assert_eq!(Track::decode(b"GTLP\x09\x00"), Err(Error::Newer { found: 9, reads: 1 }));
    // every length the bytes can be cut to
    for n in 0..good.len() {
        assert!(Track::decode(&good[..n]).is_err(), "cut to {n}");
    }
    // every single bit flipped: the check, or the header's own tests, refuse it
    for k in 0..good.len() {
        for bit in 0..8 {
            let mut b = good.clone();
            b[k] ^= 1 << bit;
            assert!(Track::decode(&b).is_err(), "byte {k} bit {bit}");
        }
    }
    // the same bytes changed with the check made right: an error or a track, never a panic
    let mut errors = 0;
    for k in 12..good.len() {
        let mut b = good.clone();
        b[k] ^= 0x5A;
        if Track::decode(&rechecked(b)).is_err() {
            errors += 1;
        }
    }
    assert!(errors > 0);
    // counts that lie: more samples than a track holds, more than the bytes hold, a rate of zero
    let field = |at: usize, v: u32| {
        let mut b = good.clone();
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        Track::decode(&rechecked(b))
    };
    assert!(field(48, u32::MAX).is_err());
    assert!(field(48, 1 << 20).is_err());
    assert!(field(48, 301).is_err());
    assert!(field(52, 400).is_err());
    assert!(field(12, 0).is_err());
    assert!(field(16, 0).is_err());
    assert!(field(24, f32::NAN.to_bits()).is_err());
    // bytes after the end
    let mut long = good.clone();
    long.push(0);
    assert!(Track::decode(&rechecked(long)).is_err());
    // random bytes behind a good header
    let mut seed = 0x1234_5678u32;
    for len in [0usize, 1, 7, 40, 41, 60, 200, 2000] {
        let mut b = good[..12].to_vec();
        for _ in 0..len {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            b.push((seed >> 24) as u8);
        }
        assert!(Track::decode(&rechecked(b)).is_err(), "{len} random bytes");
    }
}

#[test]
fn a_matrix_that_is_no_rotation_does_not_break_a_sample() {
    let mut t = Track::new(Rate::hz(30), TIRES);
    let mut f = CarFrame {
        rotation: [[0.0; 3]; 3],
        ..CarFrame::default()
    };
    f.position = [f64::NAN, f64::INFINITY, -f64::INFINITY];
    f.wheels[0].spin = f64::NAN;
    f.shine = f64::NAN;
    assert!(t.push(&f));
    let back = t.frame(0).unwrap();
    assert!(back.position.iter().all(|v| v.is_finite()));
    assert!(back.rotation.iter().flatten().all(|v| v.is_finite()));
    assert_eq!(Track::decode(&t.encode()).unwrap(), t);
}
