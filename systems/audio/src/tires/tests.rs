use super::*;

fn source() -> BankSource {
    BankSource { part: "p".into(), file: 3, offset: 0, data: 0 }
}

/// Two ADPCM frames: the loop starts at the second and ends with it.
fn frames() -> Vec<u8> {
    let mut f = vec![0u8; 32];
    f[17] = 4 | 2 | 1;
    f
}

#[test]
fn an_effect_is_found_by_its_name() {
    let mut t = b"GTSE".to_vec();
    for v in [1u32, 100, 2, 132, 7, 138, 0x0100_C00C] {
        t.extend(v.to_le_bytes());
    }
    t.extend(b"other\0on_skill\0");
    assert_eq!(code(&t, SQUEAL), Ok(0x0100_C00C));
    assert_eq!(code(&t, "other"), Ok(7));
    t[16] = 255;
    assert_eq!(code(&t, SQUEAL), Err("a name past the table".into()));
    t[16] = 132;
    assert!(code(&t, "on_skil").is_err() && code(b"GTS", SQUEAL).is_err() && code(&t[..20], SQUEAL).is_err());
}

#[test]
fn gt3s_tones_are_24_bytes() {
    let mut b = vec![0u8; 0x28 + 48];
    b[..4].copy_from_slice(b"INST");
    let data = b.len() as u32;
    b[0x14..0x18].copy_from_slice(&data.to_le_bytes());
    b[0x18] = 2;
    b[0x1C] = 0x28;
    let t = 0x28 + 24;
    b[t] = 2;
    b[t + 6..t + 8].copy_from_slice(&12900i16.to_le_bytes());
    b[t + 8..t + 10].copy_from_slice(&(72u16 << 8).to_le_bytes());
    b[t + 16] = 60;
    b.extend([0; 16]);
    b.extend(frames());
    let e = gt3(&b, 0x0100_1001, source()).unwrap();
    assert_eq!((e.offset, e.frames, e.loop_start, e.pitch, e.volume), (16, 2, Some(1), 2048, 12900));
    assert_eq!((e.source.file, e.source.data), (3, data));
    assert!(gt3(&b, 0x0100_2002, source()).is_err(), "no tone 2");
    assert!(gt3(&b[..t + 10], 0x0100_1001, source()).is_err(), "cut");
}

fn slide(side: f32, along: f32, ratio: f32) -> Slide {
    Slide { on: true, side, along, ratio, ..Slide::default() }
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-3, "{a} {b}");
}

#[test]
fn a_skid_is_higher_the_more_it_slides() {
    let (three, four) = (|s| Skid::Gt3.pitch(&s), |s| Skid::Gt4.pitch(&s));
    assert_eq!((three(Slide::default()), four(Slide::default())), (0.75, 0.5));
    assert_eq!(Skid::Still.pitch(&slide(9.0, 9.0, 1.0)), 1.0);
    near(four(slide(4.0, 0.0, 1.0)), 0.594);
    near(four(slide(0.0, 64.0 / 18.0, 1.0)), 0.657);
    near(four(slide(60.0, -60.0, -1.0)), 0.5 + 0.2412f32.hypot(0.2961));
    near(three(slide(30.0 / 9.0, 60.0, 0.0)), 0.86);
    near(three(slide(0.0, 60.0, 52.0 / 255.0)), 0.838);
    near(three(slide(60.0, 60.0, 1.0)), 0.75 + 0.351f32.hypot(0.461));
}

/// The titles' volume before any gain, and what comes out of it against a full engine.
#[test]
fn a_skid_is_louder_the_more_it_slides() {
    near(GT4_VOLUME.of(1.0, 0.0, ALONG), 0.016);
    near(GT4_VOLUME.of(4.0, 0.0, ALONG), 0.439);
    near(GT4_VOLUME.of(10.0, 0.0, ALONG), 1.129);
    near(GT3_VOLUME.of(4.0, 0.0, RATIO), 0.408);
    near(GT3_VOLUME.of(10.0, 0.0, RATIO), 1.260);
    // spinning is louder than locked in GT3
    near(GT3_VOLUME.of(0.0, 1.0, RATIO), 1.592);
    near(GT3_VOLUME.of(0.0, -1.0, RATIO), 2.388);
    let s = slide(4.0, 0.0, 0.0);
    near(Skid::Gt4.level(&s, View::Behind, 70.0 / 127.0), 0.439 * 2.2 * std::f32::consts::FRAC_1_SQRT_2 * 0.8072 * 70.0 / 127.0);
    near(Skid::Gt3.level(&s, View::Behind, 0.787), 0.408 * 0.6 * std::f32::consts::FRAC_1_SQRT_2 * 0.787);
    for skid in [Skid::Gt3, Skid::Gt4] {
        for view in [View::Behind, View::Inside, View::Other, View::Outside] {
            let level = |s: Slide| skid.level(&s, view, 0.6);
            assert_eq!(level(slide(0.5, 0.5, 0.01)), 0.0, "rolling");
            assert_eq!(level(Slide { on: false, ..slide(9.0, 9.0, 1.0) }), 0.0, "off the road");
            let mut last = 0.0;
            for k in 0..400 {
                let k = k as f32;
                let l = level(slide(k / 10.0, k / 20.0, k / 400.0));
                assert!(l >= last && l <= 1.0, "{skid:?} {view:?} {k}: {l}");
                last = l;
            }
        }
    }
    assert_eq!(Skid::Still.level(&s, View::Behind, 1.0), 0.0);
}

#[test]
fn gt4s_programs_are_sonys() {
    let mut b = vec![0u8; 0x80];
    b[..4].copy_from_slice(b"INST");
    b[0x2C..0x30].copy_from_slice(b"SShd");
    b[0x30] = 0x20;
    // the last program is 1; 0 is not there, 1 at +8 with two splits
    b[0x40..0x46].copy_from_slice(&[1, 0, 0xFF, 0xFF, 8, 0]);
    b[0x48] = 1;
    b[0x50..0x60].copy_from_slice(&[0, 59, 60, 0, 0, 0, 9, 9, 0, 0, 0, 0, 127, 0x40, 0, 0]);
    b[0x60..0x70].copy_from_slice(&[60, 127, 72, 0xF8, 0x81, 0, 2, 0, 0, 0, 0, 0, 127, 0x40, 0, 0]);
    b[0x14] = 0x80;
    b.extend([0; 16]);
    b.extend(frames());
    let e = gt4(&b, 0x0100_013C, source()).unwrap();
    // an octave and a quarter tone under 44.1 kHz
    let pitch = (2048.0 * (-0.5f64 / 12.0).exp2()).round() as u32;
    assert_eq!((e.offset, e.frames, e.loop_start, e.pitch, e.volume), (16, 2, Some(1), pitch, 0x4000));
    assert!(gt4(&b, 0x0100_003C, source()).is_err() && gt4(&b, 0x0100_023C, source()).is_err());
}
