use super::super::serial::{decode, serial};
use super::super::table::{BRANDS, part_key};
use super::*;

/// A generator for the tests: SplitMix64's step on the words' FNV-1a.
fn draws(seed: u64) -> impl Fn(&str) -> u64 {
    move |w: &str| {
        let h = w.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        let mut z = (seed ^ h).wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

const KINDS: [&str; 17] = [
    "na_tune", "computer", "port_polish", "engine_balance", "displacement", "muffler", "turbo", "intercooler",
    "flywheel", "clutch", "transmission", "driveshaft", "lsd", "suspension", "brakes", "weight_reduction", "tires",
];

#[test]
fn every_roll_keeps_the_rules_and_its_serial_reads_back() {
    for b in BRANDS.iter().filter(|b| b.since == GENERATION) {
        for kind in KINDS {
            for stage in 1..=7 {
                for seed in 0..200 {
                    let Some(m) = roll(b, kind, stage, &draws(seed)) else {
                        assert!(table::family_of(kind, stage) != Some(b.family) || part_key(kind, stage).is_none());
                        break;
                    };
                    let n = m.mods.len();
                    let pool = table::mods_of(kind, stage, b.grade);
                    let trades = m
                        .mods
                        .iter()
                        .filter(|m| pool.iter().any(|d| d.key == m.key && d.trade_off()))
                        .count();
                    assert!(n >= 1 && trades <= 1, "{b:?} {kind} {stage} {m:?}");
                    assert!(if b.grade == Grade::Tuned { n <= 2 && trades == 0 } else { n <= 4 });
                    let s = serial(kind, stage, &m).unwrap();
                    assert_eq!(decode(&s), Ok((table::part_of_key(part_key(kind, stage).unwrap()).unwrap().0, stage, m)));
                }
            }
        }
    }
}

#[test]
fn the_same_draws_roll_the_same_part() {
    let b = table::brand("CV").unwrap();
    assert_eq!(roll(b, "na_tune", 2, &draws(5)), roll(b, "na_tune", 2, &draws(5)));
    let serials: std::collections::BTreeSet<_> =
        (0..100).filter_map(|s| serial("na_tune", 2, &roll(b, "na_tune", 2, &draws(s))?)).collect();
    assert!(serials.len() > 95, "{}", serials.len());
}

#[test]
fn middle_steps_are_common_and_the_top_ones_rare() {
    let b = table::brand("SH").unwrap();
    let steps: Vec<u8> = (0..4000)
        .filter_map(|s| roll(b, "na_tune", 1, &draws(s)))
        .flat_map(|m| m.mods.into_iter().map(|m| m.step))
        .collect();
    let share = |f: &dyn Fn(u8) -> bool| steps.iter().filter(|s| f(**s)).count() as f64 / steps.len() as f64;
    assert!(share(&|s| (8..24).contains(&s)) > 0.65);
    assert!(share(&|s| s >= 30) < 0.02 && steps.contains(&0) && steps.iter().any(|s| *s >= 30));
}

#[test]
fn better_rolls_cost_more() {
    let make = |brand: &str, step| Make {
        brand: brand.into(),
        generation: 1,
        mods: vec![Modifier { key: 'P', step, effects: Vec::new() }],
        kit: None,
    one_off: None,
    };
    assert_eq!(price(10_000, &make("??", 31)), 10_000);
    assert_eq!(price(10_000, &make("CV", 0)), 16_000);
    assert_eq!(price(10_000, &make("CV", 31)), 24_000);
    assert_eq!(price(10_000, &make("SH", 31)), 15_600);
    assert_eq!((price(10_000, &make("XR34", 0)), price(10_000, &make("XR34", 31))), (24_000, 36_000));
    assert_eq!(price(10_000, &super::super::kit::PieceId { kit: 0, piece: 0 }.make().unwrap()), 22_000);
}
