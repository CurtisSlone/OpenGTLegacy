use super::super::serial::{ALPHABET, check};
use super::super::{Totals, decode, part_key, part_of_key, price, quality, roll, serial, table};
use super::*;

fn draws(seed: u64) -> impl Fn(&str) -> u64 {
    move |w: &str| {
        let h = w.bytes().fold(seed ^ 0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        let z = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn all() -> impl Iterator<Item = (&'static NewKind, u8)> {
    KINDS.iter().flat_map(|k| (1..=k.stages()).map(move |s| (k, s)))
}

#[test]
fn the_codes_and_makers_clash_with_none() {
    for (k, s) in all() {
        let key = part_key(k.id, s).unwrap();
        assert_eq!((key.len(), key.chars().all(|c| ALPHABET.contains(c))), (3, true));
        assert_eq!(part_of_key(key), Some((k.id, s)));
        // (a code of an older kind would be found first)
        assert!(table::rolling().all(|(id, n)| id != k.id && part_key(id, n) != Some(key)), "{key}");
        assert_eq!((k.price.len(), k.base.len()), (k.keys.len(), k.keys.len()));
        assert!(k.mods.chars().all(|c| table::mod_def(c, k.family).is_some()), "{}", k.id);
    }
    for (i, b) in BRANDS.iter().enumerate() {
        let same = |x: &&Brand| x.key == b.key || x.name == b.name;
        assert!(!table::BRANDS.iter().chain(&BRANDS[..i]).any(|x| same(&x)), "{}", b.name);
        assert!(b.key.chars().all(|c| ALPHABET.contains(c)) && table::brand(b.key) == Some(b));
    }
    for (i, d) in MODS.iter().enumerate() {
        let same = |x: &&ModDef| (x.key, x.family) == (d.key, d.family);
        assert!(!table::MODS.iter().chain(&MODS[..i]).any(|x| same(&x)), "{} {:?}", d.key, d.family);
    }
}

#[test]
fn every_roll_of_every_maker_reads_back_from_its_serial() {
    for (k, stage) in all() {
        assert!(makers(k.id).len() >= 2);
        for b in makers(k.id) {
            let mut seen = std::collections::BTreeSet::new();
            for seed in 0..150 {
                let p = of_maker(3, k.id, stage, b, 0, &draws(seed)).unwrap();
                assert_eq!((p.make.generation, p.make.grade()), (VENDORS, b.grade));
                let style = p.make.mods.last().unwrap();
                assert!(style.key == vendor::HOUSE && style.effects.iter().all(|e| e.1 != 0), "{} {}", k.id, b.name);
                assert!(p.make.mods.iter().flat_map(|m| &m.effects).all(|e| e.1 != 0));
                assert!(quality(&p.make) <= 1000 && price(k.price_of(stage).unwrap(), &p.make) > 0);
                let s = serial(k.id, stage, &p.make).unwrap();
                assert_eq!(decode(&s), Ok((k.id, stage, p.make)), "{s}");
                seen.insert(s);
            }
            assert!(seen.len() > 20, "{} {}", k.id, b.name);
        }
    }
}

#[test]
fn a_wrong_serial_is_refused() {
    let of = |body: &str| decode(&format!("{body}{}", check(body)));
    assert!(of("BM-SC2-PG0-2-").is_ok() && of("CV-CS0-PG0RG0AG0-2-").is_err() && of("AB-WG3-DG0AG0-2-").is_ok());
    for body in [
        "SH-AF0-TG-1-",     // none of the first generation
        "BM-SC2-PG-1-",
        "VA-BA0-0G-1-",
        "BM-WG1-DG0-2-",    // another family's maker
        "SH-SC1-PG0-2-",
        "BM-SC2-0-2-",      // only a Budget part has no bonus
        "VA-SP1-WG-2-",     // two characters
        "BM-SC4-PG0-2-",
        "XR34-SC2-PG-1-",
    ] {
        assert!(of(body).is_err(), "{body}");
    }
    // nor does the first generation roll one
    assert!(roll(table::brand("VA").unwrap(), "ballast", 1, &draws(1)).is_none());
}

#[test]
fn a_maker_is_always_there_and_the_works_one_in_a_third_of_the_periods() {
    for k in &KINDS {
        let mut works = 0;
        for p in 0..600 {
            let v = makers_in(p, k.id, &draws(5));
            assert!(v.iter().any(|b| b.grade != Grade::Works), "{} {p}", k.id);
            works += usize::from(v.iter().any(|b| b.grade == Grade::Works));
        }
        assert!(k.family == Family::Engine || (150..240).contains(&works), "{} {works}", k.id);
    }
}

/// The best roll of a supercharger or a wing stays under the same maker's next stage without a bonus.
#[test]
fn a_stage_is_worth_more_than_a_good_roll_of_the_one_below() {
    let of = |body: &str, e| {
        let body = format!("{body}-2-");
        let (k, _, m) = decode(&format!("{body}{}", check(&body))).unwrap();
        Totals::of([(k, &m)].into_iter()).get(e)
    };
    for (a, b) in [("BM-SC1-PZ0", "BM-SC2-TZ0"), ("BM-SC2-PZ0", "BM-SC3-TZ0")] {
        let power = |s| of(s, AllTorque) + of(s, PeakPower);
        assert!(power(a) < power(b), "{a} {b}");
    }
    for (a, b) in [("TK-WG1-DZ0AZ0WZ0", "TK-WG2-AZ0WZ0"), ("TK-WG2-DZ0AZ0WZ0", "TK-WG3-AZ0WZ0")] {
        let down = |s| of(s, RearDownforce) + of(s, FrontDownforce);
        assert!(down(a) < down(b), "{a} {b}");
    }
    // (a set of camshafts more torque, and fewer revs)
    for (a, b) in [("CV-CT1-QZ0BG0TZ0", "CV-CT2-BG0TZ0WZ0"), ("CV-CT1-9Z0BG0TZ0", "CV-CT2-BG0TZ0WZ0"), ("CV-CT2-QZ0BG0TZ0", "CV-CT3-BG0TZ0WZ0"), ("CV-CT2-9Z0BG0TZ0", "CV-CT3-BG0TZ0WZ0")] {
        assert!(of(a, LowTorque) <= of(b, LowTorque) && of(a, Limiter) >= of(b, Limiter), "{a} {b}");
    }
}

#[test]
fn a_setting_at_zero_adds_nothing_and_its_ends_stay_in_bounds() {
    for d in &DIALS {
        assert!(is(d.kind) && d.range.0 <= 0 && d.range.1 > 0);
        let p = of_maker(0, find(d.kind).unwrap().id, 1, makers(d.kind)[0], 0, &draws(1)).unwrap().make;
        assert!(d.effects(&p, 0).iter().all(|e| e.1 == 0));
        assert!(d.effects(&p, d.range.1).iter().any(|e| e.1 != 0));
        assert_eq!(d.effects(&p, i8::MAX), d.effects(&p, d.range.1));
    }
    let m = of_maker(0, "wing", 2, makers("wing")[0], 0, &|_| 0).unwrap().make;
    let up = DIALS[4].effects(&m, 5);
    assert!(up.iter().all(|(e, v)| matches!(e, FrontDownforce | RearDownforce | Drag) && *v > 0), "{up:?}");
}
