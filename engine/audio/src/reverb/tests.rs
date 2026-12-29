use super::*;

/// psx-spx's "Studio Large" (libspu's Studio C), the preset GT2 sets at boot.
fn studio_c() -> Preset {
    Preset {
        registers: [
            0x00E3, 0x00A9, 0x6F60, 0x4FA8, 0xBCE0, 0x4510, 0xBEF0, 0xA680, //
            0x5680, 0x52C0, 0x0DFB, 0x0B58, 0x0D09, 0x0A3C, 0x0BD9, 0x0973, //
            0x0B59, 0x08DA, 0x08D9, 0x05E9, 0x07EC, 0x04B0, 0x06EF, 0x03D2, //
            0x05EA, 0x031D, 0x031C, 0x0238, 0x0154, 0x00AA, 0x8000, 0x8000,
        ],
        work_bytes: 0x6FE0,
    }
}

#[test]
fn fir_is_unity_gain_at_dc_and_half_band() {
    assert_eq!(FIR.iter().sum::<i32>(), 0x7FFE);
    for (k, &c) in FIR.iter().enumerate() {
        if k != 19 && (k as i32 - 19) % 2 == 0 {
            assert_eq!(c, 0, "tap {k}");
        }
    }
}

#[test]
fn the_position_advances_once_per_two_cycles_and_wraps() {
    let mut r = Reverb::new(&Preset {
        registers: [0; 32],
        work_bytes: 16,
    });
    r.cycle([0, 0], [0, 0]);
    assert_eq!(r.cur, 0);
    r.cycle([0, 0], [0, 0]);
    assert_eq!(r.cur, 1);
    for _ in 0..14 {
        r.cycle([0, 0], [0, 0]);
    }
    assert_eq!(r.cur, 0, "wraps back to the start");
}

#[test]
fn an_impulse_echoes_and_decays() {
    let mut r = Reverb::new(&studio_c());
    let depth = [0x7FFF, 0x7FFF];
    let mut out = Vec::new();
    for n in 0..CYCLE_RATE as usize * 3 {
        let x = if n < 64 { 16000 } else { 0 };
        out.push(r.cycle([x, x], depth));
    }
    let energy =
        |a: usize, b: usize| -> f64 { out[a..b].iter().map(|o| f64::from(o[0]) * f64::from(o[0])).sum::<f64>() };
    let sec = CYCLE_RATE as usize;
    let early = energy(0, sec / 4);
    let late = energy(2 * sec, 3 * sec);
    assert!(early > 0.0, "the reverb answers");
    assert!(late < early / 100.0, "and dies away: {early} then {late}");
    // the work area's delays: nothing comes out in the first cycles (the shortest path is dAPF2's 0xA9 units)
    assert!(out[..8].iter().all(|o| o[0] == 0));
}

#[test]
fn depth_zero_is_silent_and_the_resampler_keeps_the_level() {
    let p = studio_c();
    let mut r = Resampled::new(&p, [0, 0], 48_000);
    for _ in 0..4800 {
        assert_eq!(r.frame([0.5, 0.5]), [0.0, 0.0]);
    }
    // a steady tone through the unit at 44.1 kHz and under a 48 kHz mixer: about the same level
    let level = |rate: u32| -> f64 {
        let mut r = Resampled::new(&p, [0x7FFF, 0x7FFF], rate);
        let n = rate as usize * 2;
        let mut sum = 0.0;
        for i in 0..n {
            let x = (i as f64 / f64::from(rate) * 220.0 * std::f64::consts::TAU).sin() as f32 * 0.25;
            let o = r.frame([x, x]);
            if i > n / 2 {
                sum += f64::from(o[0]) * f64::from(o[0]);
            }
        }
        (sum / (n / 2) as f64).sqrt()
    };
    let (a, b) = (level(44_100), level(48_000));
    assert!(a > 0.0 && (20.0 * (b / a).log10()).abs() < 1.0, "{a} {b}");
}
