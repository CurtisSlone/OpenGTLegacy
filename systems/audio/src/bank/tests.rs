use super::*;

/// A bank of one square wave `level` high.
fn square(level: i16) -> Bank {
    let samples: Vec<i16> = (0..56).map(|k| if k % 28 < 14 { level } else { -level }).collect();
    let r = Recording { ref_rpm: 6000, lo_rpm: 0, hi_rpm: i16::MAX, volume: 0x4000, pitch: 4096, samples: samples.into(), loop_start: 28 };
    Bank { recordings: vec![r] }
}

#[test]
fn a_quiet_engine_gains_more_and_stays_the_quieter() {
    // the exhaust alone, from behind: its samples' level times the mix and the pan
    let level = |s: i16| 20.0 * (f32::from(s) / 32768.0 * EXHAUST_MIX * CENTER_PAN).log10();
    let gain = |s: i16| boost_db(None, Some(&square(s)));
    let middle = (10f32.powf(MIDDLE_DB / 20.0) / EXHAUST_MIX / CENTER_PAN * 32768.0) as i16;
    assert!((gain(middle) - BOOST_DB).abs() < 0.01, "{}", gain(middle));
    let (quiet, loud) = (middle / 2, middle + middle / 3);
    assert!((gain(quiet) - BOOST_DB - 3.01).abs() < 0.05, "{}", gain(quiet));
    assert!(gain(loud) < BOOST_DB && level(quiet) + gain(quiet) < level(loud) + gain(loud));
    // the ends, and nothing to hear
    assert_eq!((gain(30), gain(32767)), (BOOST_RANGE_DB.1, BOOST_RANGE_DB.0));
    assert_eq!((gain(0), boost_db(None, None)), (0.0, 0.0));
}
