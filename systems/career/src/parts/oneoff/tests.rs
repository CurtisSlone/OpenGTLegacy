use std::collections::{HashMap, HashSet};

use super::super::roll::price;
use super::super::serial::{decode, serial};
use super::super::table::rolling;
use super::*;

pub(super) fn draws(seed: u64) -> impl Fn(&str) -> u64 {
    move |w| {
        let h = w.bytes().fold(seed ^ 0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        let z = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Every one-off of some careers' first 300 periods.
fn many() -> impl Iterator<Item = (u64, u32, Stocked)> {
    (0..60).flat_map(|seed| (0..300).filter_map(move |p| of_period(p, &draws(seed)).map(|s| (seed, p, s))))
}

#[test]
fn two_periods_in_three_have_one_the_same_each_time() {
    let n = many().count() as f64 / (60.0 * 300.0);
    assert!((0.65..0.69).contains(&n), "{n}");
    for (seed, p, s) in many().take(500) {
        assert_eq!(of_period(p, &draws(seed)), Some(s));
    }
}

#[test]
fn every_one_has_something_clearly_better_than_its_maker_s_normal_parts() {
    let mut mixes: HashMap<char, u32> = HashMap::new();
    for (seed, p, s) in many() {
        let part = (s.kind, s.stage);
        let b = table::brand(&s.make.brand).unwrap();
        let first = &s.make.mods[0];
        let (e, v) = first.effects[0];
        let ser = serial(s.kind, s.stage, &s.make).unwrap();
        *mixes.entry(ser.split('-').nth(2).unwrap().chars().nth(2).unwrap()).or_default() += 1;
        let top = best(b, part, e);
        assert!(gain(e, v) * 10 >= top * 11, "{seed} {p} {ser}: {v} of {e:?}, a normal part up to {top}");
        // the whole part has it too: nothing on it takes that back
        let all: i32 = s.make.mods.iter().flat_map(|m| &m.effects).filter(|x| line(x.0) == line(e)).map(|x| gain(x.0, x.1)).sum();
        assert!(all >= gain(e, v), "{ser}");
        // one drawback at most, on a strong bonus, next to the house's own weak side
        let bad = s.make.mods.iter().filter(|m| m.key != HOUSE).flat_map(|m| &m.effects).filter(|x| gain(x.0, x.1) < 0).count();
        assert_eq!(bad, usize::from(first.effects.len() > 1), "{ser}");
        assert!(s.make.mods.iter().all(|m| m.effects.iter().all(|x| x.1 != 0)), "{ser}");
    }
    assert!(mixes.len() == 4 && mixes.values().all(|n| *n > 300), "{mixes:?}");
}

#[test]
fn the_mix_is_none_of_the_maker_s_normal_ones() {
    for (_, _, s) in many() {
        let b = table::brand(&s.make.brand).unwrap();
        let pool = table::mods_of(s.kind, s.stage, b.grade);
        let keys: Vec<char> = s.make.mods.iter().filter(|m| m.key != HOUSE).map(|m| m.key).collect();
        let sometimes = |m: &Modifier| matches!(m.effects[0].0, Effect::LowRevs | Effect::MiddleRevs | Effect::HighRevs);
        let two = s.make.mods.iter().filter(|m| m.key != HOUSE && sometimes(m)).count() == 2;
        let lent = !pool.iter().any(|d| d.key == keys[0]);
        let strong = s.make.mods[0].effects.len() > 1 && !pool.iter().any(|d| d.key == keys[0] && d.cost.is_some());
        assert!(two || lent || strong, "{s:?}");
        assert!(if b.grade == Grade::Works { keys.len() <= 4 } else { keys.len() <= 2 });
        assert_eq!(s.make.grade(), Grade::OneOff);
    }
}

#[test]
fn every_kind_and_stage_but_three_comes_by_and_every_bonus_at_its_place() {
    let seen: HashSet<(&str, u8)> = many().map(|(_, _, s)| (s.kind, s.stage)).collect();
    let missing: Vec<_> = rolling().filter(|p| !seen.contains(p)).collect();
    assert_eq!(missing, [("displacement", 2), ("tires", 7)]);
    // every special bonus the tables name can come up for some maker
    let firsts: Vec<(Family, char, bool)> = many()
        .map(|(_, _, s)| (table::family(s.kind).unwrap(), s.make.mods[0].key, s.make.mods[0].effects.len() > 1))
        .collect();
    for x in &STRONG {
        assert!(firsts.contains(&(x.family, x.key, true)), "{:?} {}", x.family, x.key);
    }
    for (f, keys) in BORROWED {
        for k in keys.chars() {
            assert!(firsts.contains(&(f, k, false)), "{f:?} {k}");
        }
    }
}

#[test]
fn names_and_serials_do_not_repeat_in_a_career() {
    for seed in 0..40 {
        let (mut names, mut serials) = (HashSet::new(), HashSet::new());
        for s in (0..1700).filter_map(|p| of_period(p, &draws(seed))) {
            assert!(names.insert(s.make.one_off.clone().unwrap().name));
            assert!(serials.insert(serial(s.kind, s.stage, &s.make).unwrap()));
        }
    }
}

#[test]
fn a_serial_reads_back_and_a_wrong_one_does_not() {
    for (_, _, s) in many() {
        let t = serial(s.kind, s.stage, &s.make).unwrap();
        assert_eq!(t.split('-').count(), 6, "{t}");
        assert_eq!(decode(&t), Ok((s.kind, s.stage, s.make)), "{t}");
        // one character changed
        for i in 0..t.len() {
            let mut w: Vec<char> = t.chars().collect();
            w[i] = if matches!(w[i], '0' | 'Z') { 'Y' } else { 'Z' }; // (0 and Z are the same to the check)
            let w: String = w.into_iter().collect();
            if w != t {
                assert!(decode(&w).is_err(), "{t} {w}");
            }
        }
    }
    let with = |body: &str| decode(&format!("{body}-{}", super::super::serial::check(&format!("{body}-"))));
    assert!(with("RH-TB3-GZS-000-3").is_ok());
    for bad in [
        "RH-TB3-GZ0-000-3",       // nothing special on it
        "RH-TB3-GZS-1J0-3",       // past the last name
        "RH-TB3-GZS-00-3",        // a short number
        "RH-TB3-GZSGZ0-000-3",    // the same bonus twice
        "RH-TB3-GZSNZ0SZ0-000-3", // too many for a Tuned part
        "RH-NA1-PZM-000-3",       // one of two
        "BK-NA1-TZN-000-3",       // not this maker's parts
        "DH-NA1-TZN-000-3",       // a Budget vendor
        "MR-TDT-2ZS-000-3",       // no dirt one-offs
        "RH-TB3--000-3",
        "RH-TB3-GZS-000-4",
    ] {
        assert!(with(bad).is_err(), "{bad}");
    }
}

#[test]
fn it_costs_two_to_three_times_gt2_s_price() {
    let all: Vec<i64> = many().map(|(_, _, s)| price(10_000, &s.make)).collect();
    let mean = all.iter().sum::<i64>() / all.len() as i64;
    assert!(all.iter().all(|p| (20_000..=30_000).contains(p)) && (24_000..26_000).contains(&mean), "{mean}");
}

#[test]
fn an_engine_one_is_by_a_vendor_in_stock_with_that_kind() {
    for (seed, p, s) in many().filter(|(_, _, s)| table::family(s.kind) == Some(Family::Engine)) {
        assert!(vendors_in(p, s.kind, &draws(seed)).iter().any(|b| b.key == s.make.brand));
        assert!(s.make.mods.last().is_some_and(|m| m.key == HOUSE));
    }
}
