use super::super::exclusive::LINES;
use super::*;

fn draws(seed: u64) -> impl Fn(&str) -> u64 {
    move |w| {
        let h = w.bytes().fold(seed ^ 0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        let z = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[test]
fn periods_are_ten_days() {
    assert_eq!((period(1), period(9), period(10)), (0, 0, 1));
    assert_eq!((days_left(1), days_left(9), days_left(10)), (9, 1, 10));
}

#[test]
fn a_period_s_stock_is_the_same_each_time_and_the_next_one_s_is_not() {
    assert_eq!(stock(3, &draws(7)), stock(3, &draws(7)));
    assert_ne!(stock(3, &draws(7)), stock(4, &draws(7)));
    assert_ne!(stock(3, &draws(7)), stock(3, &draws(8)));
}

#[test]
fn a_dealer_has_about_half_of_its_exclusives_and_others_the_next_period() {
    let all = |p: u32| -> Vec<Option<Make>> { LINES.iter().flat_map(|l| exclusives(l, p, &draws(5))).collect() };
    assert_eq!(all(3), all(3));
    assert_ne!(all(3), all(4));
    let n = (0..200).flat_map(all).flatten().count() as f64 / (200.0 * 78.0);
    assert!((0.48..0.52).contains(&n), "{n}");
}

#[test]
fn a_climbed_maker_is_seen_about_as_often_as_when_its_stages_were_drawn_alone() {
    for kind in LADDER {
        for grade in [Grade::Tuned, Grade::Works] {
            for b in table::brands_of(kind, grade, false) {
                let alone = |p: u32| stock(p, &draws(3)).iter().any(|s| s.kind == kind && s.stage < 4 && s.make.brand == b.key && s.make.kit.is_none());
                let share = |f: &dyn Fn(u32) -> bool| (0..1000).filter(|p| f(*p)).count() as f64 / 1000.0;
                let (was, now) = (share(&alone), share(&|p| maker_in(p, kind, b, &draws(3))));
                assert!((was - now).abs() < 0.06, "{kind} {}: {was} {now}", b.name);
                // a copy has its own roll, the first one the roll the stage had
                let of = |n| of_maker(4, kind, 1, b, n, &draws(3)).unwrap();
                assert!(of(0) == of(0) && (1..5).all(|n| of(n) != of(0)));
            }
        }
    }
}

#[test]
fn the_cheap_vendors_are_always_there_and_two_to_four_others() {
    use std::collections::BTreeMap;
    let mut seen: BTreeMap<&str, u32> = BTreeMap::new();
    let mut sizes = [0; 3];
    for p in 0..600 {
        let v = vendors_in(p, "turbo", &draws(5));
        let cheap = v.iter().filter(|b| matches!(b.grade, Grade::Budget | Grade::Club)).count();
        assert_eq!(cheap, 7);
        sizes[v.len() - 9] += 1;
        v.iter().for_each(|b| *seen.entry(b.key).or_default() += 1);
    }
    assert!(sizes.iter().all(|n| *n > 150), "{sizes:?}");
    assert_eq!(seen.len(), 14);
    for b in vendor::vendors() {
        let share = f64::from(seen[b.key]) / 600.0;
        match b.grade {
            Grade::Tuned => assert!((0.45..0.62).contains(&share), "{} {share}", b.name),
            Grade::Works => assert!((0.22..0.36).contains(&share), "{} {share}", b.name),
            _ => assert_eq!(seen[b.key], 600),
        }
    }
}

#[test]
fn a_cheap_vendor_s_part_stays_and_a_dear_one_s_is_new_each_period() {
    for b in vendor::vendors() {
        let of = |p, n| of_vendor(p, "na_tune", 2, b, n, &draws(5)).unwrap();
        let same = (1..40).all(|p| of(p, 0) == of(0, 0));
        assert_eq!(same, matches!(b.grade, Grade::Budget | Grade::Club), "{}", b.name);
        assert!((1..40).any(|n| of(0, n) != of(0, 0)));
    }
}

#[test]
fn most_of_the_stock_is_tuned() {
    let all: Vec<Stocked> = (0..200).flat_map(|p| stock(p, &draws(11))).collect();
    let kits = all.iter().filter(|s| s.make.kit.is_some()).count();
    assert!((90..150).contains(&kits), "{kits} of 6 pieces in 200 periods");
    let all: Vec<Stocked> = all.into_iter().filter(|s| s.make.kit.is_none()).collect();
    let works = all.iter().filter(|s| s.make.grade() == Grade::Works).count();
    let n = table::rolling().count() * 200;
    let share = |k: usize| k as f64 / n as f64;
    assert!((0.37..0.43).contains(&share(all.len() - works)), "{}", share(all.len() - works));
    assert!((0.10..0.14).contains(&share(works)), "{}", share(works));
    // every tire brand comes up
    let tires: std::collections::BTreeSet<&str> =
        all.iter().filter(|s| s.kind == "tires").map(|s| s.make.brand.as_str()).collect();
    assert_eq!(tires.len(), 8);
}
