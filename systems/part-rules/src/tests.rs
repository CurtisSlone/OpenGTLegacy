use crate::measure::band;
use crate::metrics::{METRICS, fields, slot, spread};
use crate::rule::{MAPPED, r4, spread_ratios};

#[test]
fn debug_fields() {
    let f = fields("DbGear { owner: 7, price: 0, stage: 1, n_gears: 5, ratio0: 3400, adjustable: true }");
    assert_eq!(f.len(), 6);
    assert_eq!(f[3], ("n_gears".to_string(), 5.0));
    assert_eq!(f[5], ("adjustable".to_string(), 1.0));
}

#[test]
fn spreads_and_bands() {
    let mut v = vec![5.0, 1.0, 3.0, 2.0, 4.0];
    assert_eq!(spread(&mut v), Some([1.0, 3.0, 5.0]));
    assert_eq!(spread(&mut []), None);
    let e = [10.0, 20.0, 30.0];
    assert_eq!(band(&e, 5.0), 0);
    assert_eq!(band(&e, 20.0), 1);
    assert_eq!(band(&e, 31.0), 3);
    let r = spread_ratios(&[4.0, 2.0, 1.0], 0.5);
    assert_eq!(r, vec![2.0, 1.414, 1.0]);
}

#[test]
fn fitted_order_and_carried_paths() {
    // the order fitted options apply in is GT2's kind order
    let kinds: Vec<&str> = title_gt2::shop::KINDS.iter().map(|k| k.0).collect();
    assert_eq!(kinds, vehicle::fitted::FITTED_ORDER);
    // every path the rule can write is carried to the presented rows, but the track (no GT2 item moves it; the
    // model box sets the raced track)
    for m in MAPPED.iter().filter(|m| !m.1.starts_with("body.track_m")) {
        assert!(vehicle::fitted::CARRIED.contains(&m.1), "{}", m.1);
    }
    assert!(vehicle::fitted::CARRIED.contains(&"gearbox.ratios"));
    assert_eq!(r4(1.029_949), 1.0299);
    assert_eq!(r4(-0.024), -0.024);
}

#[test]
fn every_kind_has_a_slot() {
    for (k, _) in title_gt2::shop::KINDS {
        assert!(slot(k).is_some(), "{k}");
    }
    assert!(METRICS.len() > 50);
    for m in MAPPED {
        assert!(ovol::models::records::spec::tunable(m.1).is_some(), "{}", m.1);
    }
}
