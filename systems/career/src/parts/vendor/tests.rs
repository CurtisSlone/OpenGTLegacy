use std::collections::BTreeSet;

use super::super::serial::check;
use super::super::{Totals, decode, price, quality, serial};
use super::*;

fn draws(seed: u64) -> impl Fn(&str) -> u64 {
    move |w: &str| {
        let h = w.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        let mut z = (seed ^ h).wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn parts() -> impl Iterator<Item = (&'static str, u8)> {
    table::kinds_in(Family::Engine).flat_map(|(k, n)| (1..=n).map(move |s| (k, s)))
}

#[test]
fn fourteen_vendors_each_with_a_style() {
    let keys: BTreeSet<&str> = vendors().map(|b| b.key).collect();
    assert_eq!((keys.len(), keys.clone()), (14, HOUSES.iter().map(|h| h.key).collect()));
    let of = |g| vendors().filter(|b| b.grade == g).count();
    assert_eq!([Grade::Budget, Grade::Club, Grade::Tuned, Grade::Works].map(of), [3, 4, 4, 3]);
    for b in vendors() {
        let h = house(b.key).unwrap();
        assert_eq!(!h.minus.is_empty(), matches!(b.grade, Grade::Budget | Grade::Club), "{}", b.name);
        // (the smaller parts and half of it for a match still say something)
        assert!(step_bonus(h, &[]).all(|(_, v)| v != 0));
        for (kind, stage) in parts() {
            assert!(style(b, kind, stage).unwrap().effects.iter().all(|e| e.1 != 0));
        }
    }
}

#[test]
fn every_roll_keeps_the_rules_and_its_serial_reads_back() {
    let mut seen = BTreeSet::new();
    for b in vendors() {
        for (kind, stage) in parts() {
            for seed in 0..200 {
                let m = roll(b, kind, stage, &draws(seed)).unwrap();
                let rolled: Vec<&Modifier> = m.mods.iter().filter(|m| m.key != HOUSE).collect();
                let n = rolled.len();
                assert!(match b.grade {
                    Grade::Budget => n <= 1,
                    Grade::Club => n == 1,
                    Grade::Tuned => (1..=2).contains(&n),
                    _ => (2..=4).contains(&n),
                }, "{} {kind} {m:?}", b.name);
                let some = rolled.iter().filter(|m| when_of(m) != When::Always).count();
                assert!(some <= if b.grade == Grade::Works { 2 } else { 1 });
                seen.extend(rolled.iter().map(|m| when_of(m).key()));
                assert_eq!((m.mods.last().unwrap().key, m.grade()), (HOUSE, b.grade));
                assert!(quality(&m) <= 1000);
                let s = serial(kind, stage, &m).unwrap();
                assert_eq!(decode(&s), Ok((kind, stage, m)), "{s}");
            }
        }
    }
    assert_eq!(seen.len(), 4);
}

#[test]
fn a_wrong_serial_is_refused() {
    let of = |body: &str| decode(&format!("{body}{}", check(body)));
    assert!(of("DH-NA1-0-2-").is_ok() && of("RH-NA2-P9HW40-2-").is_ok());
    for body in [
        "SH-NA1-0-2-",        // only a Budget part has no bonus
        "DH-NA1--2-",         // and it says so
        "DH-NA1-P90Q40-2-",   // nor has one two
        "RH-NA2-P9-2-",       // two characters
        "RH-NA2-P9B-2-",      // peak power at low revs
        "RH-NA2-W9H-2-",      // weight at high revs
        "RH-NA2-P9HP40-2-",   // one twice
        "RH-NA2-P9HQ4B-2-",   // two that do not always work
        "RH-NA2-A90-2-",      // a trade-off on a Tuned part
        "CV-NA2-P90A40-2-",   // peak power twice over
        "BK-TB1-W90-2-",      // another family's
        "RH-CH1-W90-2-",
        "RH-NA2-P9-1-",       // no vendor of the first generation
        "XR34-TB4-G9S5-2-",
        "CV-NA2-K13-2-",
    ] {
        assert!(of(body).is_err(), "{body}");
    }
}

#[test]
fn the_first_generation_keeps_its_own_tables() {
    let (k, s, m) = decode("CV-NA2-P9B4R7-1-K").or_else(|_| {
        let body = "CV-NA2-P9B4R7-1-";
        decode(&format!("{body}{}", check(body)))
    }).unwrap();
    assert_eq!((k, s, m.generation, m.mods.len()), ("na_tune", 2, 1, 3));
    assert!(m.mods.iter().all(|m| m.key != HOUSE));
    // and three of them do not make a match
    assert_eq!(matching([("na_tune", &m), ("muffler", &m), ("computer", &m)].into_iter()), []);
    assert!(super::super::roll(table::brand("DH").unwrap(), "na_tune", 1, &draws(1)).is_none());
    assert_eq!(super::super::roll::roll_now(table::brand("BK").unwrap(), "clutch", 1, super::super::roll::Today { vendors: true, makers: false }, &draws(1)).unwrap().generation, 1);
}

#[test]
fn a_bonus_at_some_revs_is_half_as_strong_again() {
    let of = |body: &str| decode(&format!("{body}{}", check(body))).unwrap().2.mods[0].effects.clone();
    assert_eq!(of("CV-NA3-PZ0W00R00-2-"), [(PeakPower, 800)]);
    assert_eq!(of("CV-NA3-PZHW00R00-2-"), [(HighRevs, 1200)]);
    assert_eq!(of("SH-NA3-PZM-2-"), [(MiddleRevs, 600)]);
    assert_eq!(of("CM-NA3-QZB-2-"), [(LowRevs, 450)]);
    assert_eq!((of("CM-NA3-PZ0-2-"), of("DH-NA3-PZ0-2-")), (vec![(PeakPower, 300)], vec![(PeakPower, 200)]));
}

#[test]
fn a_bonus_that_gives_power_grows_with_the_stage() {
    let of = |body: &str| decode(&format!("{body}{}", check(body))).unwrap().2.mods[0].effects.clone();
    let power = |key: &str| of(&format!("SH-{key}-PZ0-2-"))[0].1;
    assert_eq!(["NA1", "NA2", "NA3", "MF1", "MF2", "MF3", "CP0"].map(power), [160, 220, 400, 40, 40, 132, 132]);
    // a trade has both its sides by the stage, and the other bonuses are whole
    assert_eq!(of("CV-NA1-AZ0QZ0W00-2-").len(), 2);
    assert_eq!(of("CV-NA1-QZ0AZ0W00-2-"), [(LowTorque, 280)]);
    assert_eq!(of("CV-NA1-AZ0QZ0W00-2-"), [(PeakPower, 240), (LowTorque, -200)]);
    assert_eq!((of("SH-NA1-RZ0-2-"), of("SH-NA3-RZ0-2-")), (vec![(RevLimit, 200)], vec![(RevLimit, 200)]));
    for (kind, stages) in table::kinds_in(Family::Engine) {
        for (stage, b) in (1..stages).flat_map(|s| vendors().map(move |b| (s, b))) {
            assert!(part_of_bonus(kind, stage) <= part_of_bonus(kind, stage + 1));
            // (and the weakest one still gives something)
            for d in table::mods_of(kind, stage, b.grade) {
                assert!(bonus(d, b, (kind, stage), 0, When::Always).effects.iter().all(|e| e.1 != 0), "{kind} {stage} {d:?}");
            }
        }
    }
}

#[test]
fn two_and_three_parts_of_one_vendor_add_a_little_each() {
    let of = |kind, key| (kind, roll(table::brand(key).unwrap(), kind, 1, &|_| 0).unwrap());
    let all = [of("muffler", "AV"), of("computer", "AV"), of("port_polish", "AV"), of("engine_balance", "AV")];
    // (each a kilogram of style, and the first three's own bonuses say nothing of weight but the muffler's)
    let alone: Vec<i32> = all.iter().map(|(k, m)| Totals::of([(*k, m)].into_iter()).get(Weight)).collect();
    let with = |n: usize| Totals::of(all[..n].iter().map(|(k, m)| (*k, m))).get(Weight);
    let more = |n: usize| with(n) - alone[..n].iter().sum::<i32>();
    assert_eq!([1, 2, 3, 4].map(more), [0, -1500, -3000, -3000]);
}

#[test]
fn prices_go_by_tier() {
    let cost = |key: &str, seed| price(10_000, &roll(table::brand(key).unwrap(), "na_tune", 2, &draws(seed)).unwrap());
    for seed in 0..100 {
        assert!((5_850..=7_150).contains(&cost("DH", seed)) && (9_000..=11_000).contains(&cost("CM", seed)));
        assert!((10_400..=15_600).contains(&cost("RH", seed)) && (16_000..=24_000).contains(&cost("KR", seed)));
    }
}
