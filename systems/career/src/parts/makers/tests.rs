use std::collections::BTreeSet;

use super::super::{Totals, decode, price, serial, stock::stock, vendor};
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

fn of(key: &str, kind: &str, stage: u8) -> Make {
    vendor::of_bonuses(table::brand(key).unwrap(), kind, stage, "").unwrap()
}

#[test]
fn every_part_has_a_maker_in_each_tier_and_a_cheap_one_at_all_times() {
    assert_eq!(parts().count(), 32);
    for (kind, stage) in parts() {
        let all = makers(kind, stage);
        for g in TIERS {
            assert!(all.iter().any(|b| b.grade == g), "{kind} {stage} {g:?}");
        }
        let here = makers_in(3, kind, stage, &draws(1));
        assert!(all.iter().filter(|b| matches!(b.grade, Grade::Budget | Grade::Club)).all(|b| here.contains(b)));
        assert!(here.iter().all(|b| is_new(b)) && always_made(kind, stage), "{kind} {stage}");
    }
    for f in [(Family::Drivetrain, "clutch", 12), (Family::Chassis, "suspension", 12), (Family::Electronics, "asc", 4)] {
        assert_eq!(makers(f.1, 1).len(), f.2);
        assert!(makers(f.1, 1).iter().all(|b| b.family == f.0));
    }
    assert_eq!(makers("tires", 1).len(), 4 + table::brands_of("tires", Grade::Tuned, true).count() + table::brands_of("tires", Grade::Works, true).count());
    assert_eq!(makers("ballast", 1).iter().map(|b| b.key).collect::<Vec<_>>(), ["BW"]);
    assert!(makers("na_tune", 1).is_empty() && !always_made("racing_modification", 1) && !always_made("ballast", 1));
    assert!(always_made("computer", 1));
}

#[test]
fn keys_and_names_are_one_maker_s_each() {
    let all: Vec<&Brand> = table::BRANDS.iter().chain(&kinds::BRANDS).chain(&BRANDS).collect();
    let names: BTreeSet<&str> = all.iter().map(|b| b.name).collect();
    let keys: BTreeSet<&str> = all.iter().map(|b| b.key).collect();
    for b in &BRANDS {
        assert_eq!(all.iter().filter(|x| x.key == b.key || x.name == b.name).count(), 1, "{}", b.name);
        assert!(b.key.len() == 2 && !b.key.contains(['I', 'L', 'O', 'U']), "{}", b.key);
        let h = house(b.key).unwrap();
        assert_eq!(!h.minus.is_empty(), matches!(b.grade, Grade::Budget | Grade::Club), "{}", b.name);
    }
    assert!(keys.len() >= names.len());
    assert_eq!(HOUSES.iter().map(|h| h.key).collect::<BTreeSet<_>>().len(), HOUSES.len());
}

#[test]
fn every_serial_reads_back() {
    let new = ["final_drive", "light_wheels", "anti_roll_bars", "ballast"].map(|k| (k, 1));
    for (kind, stage) in parts().chain(new) {
        for b in makers(kind, stage) {
            for seed in 0..60 {
                let m = vendor::roll(b, kind, stage, &draws(seed)).unwrap();
                let s = serial(kind, stage, &m).unwrap();
                assert_eq!(decode(&s), Ok((kind, stage, m.clone())), "{s}");
                let n = m.mods.len() - 1;
                let (lo, hi) = match b.grade {
                    Grade::Budget => (0, 1),
                    Grade::Club => (1, 1),
                    Grade::Tuned => (1, 2),
                    _ => (if stage == DIRT_STAGE { 1 } else { 2 }, 4),
                };
                assert!((lo..=hi).contains(&n), "{s}");
                assert!(is_part(kind, &m));
            }
        }
    }
}

#[test]
fn the_tiers_cost_as_the_engine_s_do() {
    for (kind, stage) in parts() {
        for b in makers(kind, stage) {
            let p = price(10_000, &vendor::roll(b, kind, stage, &draws(5)).unwrap());
            let (lo, hi) = match b.grade {
                Grade::Budget => (5_800, 7_200),
                Grade::Club => (9_000, 11_000),
                Grade::Tuned => (10_400, 15_600),
                _ => (16_000, 24_000),
            };
            assert!((lo..=hi).contains(&p), "{} {kind} {p}", b.name);
        }
    }
}

#[test]
fn a_style_is_what_the_part_can_do() {
    for (kind, stage) in parts() {
        for b in makers(kind, stage) {
            let s = style(b, kind, stage).unwrap();
            assert!(!s.effects.is_empty(), "{} {kind} {stage}", b.name);
            let kinds: BTreeSet<Effect> = s.effects.iter().map(|e| e.0).collect();
            assert!(kinds.len() == s.effects.len() && s.effects.iter().all(|e| e.1 != 0));
            if b.family == Family::Electronics {
                assert!(kinds.iter().all(|e| *e == Weight || does(kind).contains(e)), "{} {kind} {kinds:?}", b.name);
                assert!(kinds.iter().any(|e| *e != Weight), "{} {kind}", b.name);
            }
            if (kind, stage) == ("tires", DIRT_STAGE) {
                assert_eq!(kinds, BTreeSet::from([TireGrip]), "{}", b.name);
            }
            if kinds.contains(&SettingRange) {
                assert_eq!((kind, stage), ("lsd", 4));
            }
        }
    }
    // Murram keeps the best dirt tire
    let grip = |key: &str| style(table::brand(key).unwrap(), "tires", DIRT_STAGE).unwrap().effects[0].1;
    assert!(makers("tires", DIRT_STAGE).iter().all(|b| grip(b.key) <= grip("MX")));
}

#[test]
fn the_stock_there_was_is_today_s_with_the_house_style() {
    for p in 0..20 {
        for s in stock(p, &draws(2)) {
            let now = today(s.clone());
            let engine = table::family(s.kind) == Some(Family::Engine);
            if s.make.kit.is_some() || engine {
                assert_eq!(now, s);
                continue;
            }
            assert_eq!((now.make.generation, now.make.grade()), (VENDORS, s.make.grade()));
            assert_eq!(now.make.mods[..s.make.mods.len()], s.make.mods[..]);
            assert_eq!(now.make.mods.len(), s.make.mods.len() + 1);
            let text = serial(now.kind, now.stage, &now.make).unwrap();
            assert_eq!(decode(&text), Ok((now.kind, now.stage, now.make)), "{text}");
        }
    }
}

#[test]
fn parts_from_before_have_no_style_and_do_not_match() {
    for (key, kind) in [("BK", "final_drive"), ("CD", "final_drive"), ("VA", "anti_roll_bars"), ("BD", "light_wheels"), ("VA", "ballast")] {
        let b = table::brand(key).unwrap();
        let m = vendor::roll(b, kind, 1, &draws(3)).unwrap();
        assert!(!is_part(kind, &m));
        let base = kinds::base(kind, 1, b.grade).unwrap();
        assert_eq!(style_of_kind(b, kind, base), None);
        assert!(vendor::matching([(kind, &m), (kind, &m)].into_iter()).is_empty());
    }
    let old = super::super::roll(table::brand("BK").unwrap(), "clutch", 1, &draws(1)).unwrap();
    assert!(!is_part("clutch", &old) && vendor::matching([("clutch", &old), ("flywheel", &old)].into_iter()).is_empty());
}

#[test]
fn parts_of_one_maker_add_half_its_plus_twice() {
    let m = |kind: &str| of("NZ", kind, 1);
    let (a, b, c, d) = (m("clutch"), m("flywheel"), m("driveshaft"), m("transmission"));
    let all = [("clutch", &a), ("flywheel", &b), ("driveshaft", &c), ("transmission", &d)];
    let sum = |n: usize| vendor::matching(all[..n].iter().copied()).iter().map(|e| e.1).sum::<i32>();
    assert_eq!([sum(1), sum(2), sum(3), sum(4)], [0, 300, 600, 600]);
    // electronics: only what the kinds there can do
    let (a, b) = (of("RG", "asc", 1), of("RG", "lsd", 5));
    let got: BTreeSet<Effect> = vendor::matching([("asc", &a), ("lsd", &b)].into_iter()).iter().map(|e| e.0).collect();
    assert_eq!(got, BTreeSet::from([AscEarly, YawForce]));
    assert_eq!(Totals::of([("asc", &a), ("lsd", &b)].into_iter()).get(AscEarly), 2000 + 1000);
}

#[test]
fn no_part_pulls_the_brakes_both_ways() {
    for (b, seed) in makers("brake_controller", 1).into_iter().flat_map(|b| (0..400).map(move |s| (b, s))) {
        let m = vendor::roll(b, "brake_controller", 1, &draws(seed)).unwrap();
        let bias: BTreeSet<i32> =
            m.mods.iter().flat_map(|m| &m.effects).filter(|e| e.0 == BrakeBias).map(|e| e.1.signum()).collect();
        assert!(bias.len() <= 1, "{} {m:?}", b.name);
        let text = serial("brake_controller", 1, &m).unwrap();
        assert_eq!(decode(&text), Ok(("brake_controller", 1, m)), "{text}");
    }
}

/// Every tire maker's hard, medium and soft, with every set of bonuses a serial can have at every step.
#[test]
fn no_tire_reaches_the_next_compound() {
    let next = [(2, 165.0 / 160.0), (3, 170.0 / 165.0), (4, 175.0 / 170.0)];
    let digits = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut n = 0;
    for (stage, next) in next {
        for b in makers("tires", stage) {
            let keys: Vec<char> = table::mods_of("tires", stage, b.grade).iter().map(|d| d.key).collect();
            for set in 0u32..1 << keys.len() {
                for step in digits.chars() {
                    let on = keys.iter().enumerate().filter(|(i, _)| set >> i & 1 == 1);
                    let text: String = on.map(|(_, k)| format!("{k}{step}0")).collect();
                    // (what does not go together is no part)
                    let Some(m) = vendor::of_bonuses(b, "tires", stage, &text) else { continue };
                    let grip = Totals::of([("tires", &m)].into_iter()).get(TireGrip);
                    assert!(1.0 + f64::from(grip) / 10_000.0 < next, "{} {stage} {text}: {grip}", b.name);
                    n += 1;
                }
            }
        }
    }
    assert!(n > 5_000, "{n}");
    // a Works soft with the trade-off at its top: the house style gives the rest back
    let m = vendor::of_bonuses(table::brand("GX").unwrap(), "tires", 4, "6Z0").unwrap();
    assert_eq!(Totals::of([("tires", &m)].into_iter()).get(TireGrip), 280);
}
