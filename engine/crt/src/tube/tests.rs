use super::*;

/// A frame at source size (one frame pixel a source pixel, 240p lines).
fn unit(w: usize, h: usize, rgb: Vec<u8>) -> Frame {
    Frame {
        w,
        h,
        rgb,
        sx: 1.0,
        sy: 1.0,
    }
}

fn flat(w: usize, h: usize, v: u8) -> Frame {
    unit(w, h, vec![v; w * h * 3])
}

#[test]
#[allow(clippy::needless_range_loop, reason = "the loop indexes two lists by one counter")]
fn energy_is_conserved_in_steady_state() {
    // a uniform white field: mean light per field = 1 (beam, mask and phosphor only move light around)
    let mut p = Profile::bvm();
    p.overscan = 0.1;
    let mut t = Tube::new(p, 192, 144, 2);
    let f = flat(320, 240, 255);
    let mut last = None;
    for _ in 0..6 {
        last = t.field(&f, 1).pop();
    }
    let o = last.unwrap();
    for c in 0..3 {
        let mean: f32 = o[c].iter().sum::<f32>() / o[c].len() as f32;
        assert!((mean - 1.0).abs() < 0.03, "channel {c}: {mean}");
    }
}

#[test]
fn two_windows_carry_the_same_energy() {
    // 120 Hz: the two half-field windows together emit what one 60 Hz window does, in steady state
    let mut a = Tube::new(Profile::square(), 96, 72, 2);
    let mut b = Tube::new(Profile::square(), 96, 72, 2);
    let f = flat(320, 240, 200);
    let (mut one, mut two) = (0.0f64, 0.0f64);
    for _ in 0..8 {
        one = a.field(&f, 1)[0][1].iter().map(|&v| v as f64).sum();
        two = b
            .field(&f, 2)
            .iter()
            .map(|o| o[1].iter().map(|&v| v as f64).sum::<f64>())
            .sum();
    }
    assert!((one - two).abs() / one < 0.01, "{one} {two}");
}

#[test]
fn deterministic() {
    let f = unit(320, 240, (0..320 * 240 * 3).map(|i| (i * 7 % 251) as u8).collect());
    let mut a = Tube::new(Profile::consumer(), 160, 120, 3);
    let mut b = Tube::new(Profile::consumer(), 160, 120, 1);
    let (la, lb) = (a.still(&f), b.still(&f));
    assert_eq!(a.encode(&la), b.encode(&lb));
}

#[test]
#[allow(clippy::needless_range_loop, reason = "the loop indexes two lists by one counter")]
fn signal_grid_keeps_the_energy() {
    // a white 3x render averaged to 240 / 360 / 720 lines, on a 4:3 and a 16:9 tube: mean light 1 every time
    use crate::supersample::{Average, SignalLines, to_signal};
    for (rw, tw, th) in [(960usize, 192usize, 144usize), (1280, 256, 144)] {
        let rgb = vec![255u8; rw * 720 * 3];
        for lines in [SignalLines::L240, SignalLines::L360, SignalLines::Native] {
            for spot_pitch in [0.0, 1.0] {
                let mut p = Profile::pvm();
                p.overscan = 0.1;
                p.spot_pitch = spot_pitch;
                let mut t = Tube::new(p, tw, th, 2);
                let f = to_signal(&rgb, rw, 720, 3.0, lines, Average::Linear, 2.4);
                let mut last = None;
                for _ in 0..6 {
                    last = t.field(&f, 1).pop();
                }
                let o = last.unwrap();
                for c in 0..3 {
                    let mean: f32 = o[c].iter().sum::<f32>() / o[c].len() as f32;
                    assert!(
                        (mean - 1.0).abs() < 0.03,
                        "{rw} {lines:?} pitch {spot_pitch} channel {c}: {mean}"
                    );
                }
            }
        }
    }
}

#[test]
fn signal_grid_lines_land_where_the_240p_lines_do() {
    // a 3x render at 240 lines draws its lines where a 320x240 frame at source size does, so crops line up
    let t = Tube::new(Profile::pvm(), 1440, 1080, 1);
    let g = Frame {
        w: 960,
        h: 240,
        rgb: Vec::new(),
        sx: 3.0,
        sy: 1.0,
    };
    let n = unit(320, 240, Vec::new());
    let (a, b) = (
        t.frame_to_display(&g, 300.0, 100.0),
        t.frame_to_display(&n, 100.0, 100.0),
    );
    assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6, "{a:?} {b:?}");
    let m = Frame {
        w: 960,
        h: 720,
        rgb: Vec::new(),
        sx: 3.0,
        sy: 3.0,
    };
    let c = t.frame_to_display(&m, 300.0, 300.0);
    assert!((c.1 - b.1).abs() < 1e-6, "{c:?} {b:?}");
}

#[test]
fn talbot_plateau_120hz_slices_average_to_the_60hz_light() {
    // in linear light, before the display's knee: the two 120 Hz slices together = the 60 Hz slice, so each
    // slice shown for half the time needs gain 2 (radiance = energy / duration) to keep the brightness
    let f = unit(320, 240, (0..320 * 240 * 3).map(|i| (i * 13 % 256) as u8).collect());
    let mut a = Tube::new(Profile::pvm(), 192, 144, 2);
    let mut b = Tube::new(Profile::pvm(), 192, 144, 2);
    let (mut one, mut two) = (Vec::new(), Vec::new());
    for _ in 0..6 {
        one = a.field(&f, 1);
        two = b.field(&f, 2);
    }
    for c in 0..3 {
        let s1: f64 = one[0][c].iter().map(|&v| v as f64).sum();
        let s2: f64 = two.iter().map(|o| o[c].iter().map(|&v| v as f64).sum::<f64>()).sum();
        assert!((s1 - s2).abs() / s1 < 1e-3, "channel {c}: {s1} {s2}");
        // per pixel, too (the split only moves light in time)
        for i in (0..one[0][c].len()).step_by(97) {
            let (x, y) = (one[0][c][i], two[0][c][i] + two[1][c][i]);
            assert!((x - y).abs() <= 1e-3 * x.max(0.05) + 2e-3, "pixel {i}: {x} {y}");
        }
    }
}

#[test]
fn color_matrix_keeps_white() {
    let m = color_matrix(&crate::profile::SMPTE_C);
    for row in m {
        assert!((row.iter().sum::<f32>() - 1.0).abs() < 1e-4);
    }
}
