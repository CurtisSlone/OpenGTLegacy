use std::collections::BTreeSet;

use super::super::serial::ALPHABET;
use super::super::{Family, Grade, decode, part_key, quality, serial, table};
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

/// The cars of each line by title (GT1, GT2, GT3, GT4).
const COUNTS: [(&str, [usize; 4]); 26] = [
    ("R34", [0, 2, 5, 13]),
    ("S15", [0, 5, 0, 3]),
    ("FD3", [5, 13, 4, 22]),
    ("MX5", [8, 6, 27, 13]),
    ("NSX", [5, 10, 6, 16]),
    ("EK9", [1, 3, 1, 2]),
    ("JZ8", [6, 8, 3, 2]),
    ("AE8", [3, 4, 2, 3]),
    ("CP9", [0, 4, 7, 5]),
    ("FTX", [5, 5, 2, 7]),
    ("GC8", [10, 24, 5, 9]),
    ("BD5", [4, 6, 0, 1]),
    ("CV4", [2, 3, 1, 2]),
    ("CM4", [2, 3, 2, 2]),
    ("SN9", [0, 4, 1, 1]),
    ("FCS", [0, 2, 0, 2]),
    ("VPR", [2, 2, 1, 1]),
    ("CHG", [0, 1, 0, 2]),
    ("ES1", [0, 5, 3, 3]),
    ("ESP", [0, 3, 2, 5]),
    ("GRF", [2, 2, 2, 1]),
    ("CRB", [1, 3, 0, 1]),
    ("TT8", [0, 1, 2, 2]),
    ("B5S", [0, 1, 1, 1]),
    ("AWK", [0, 3, 2, 2]),
    ("CPP", [0, 1, 0, 2]),
];

#[test]
fn every_line_has_the_approved_cars_and_a_car_one_line() {
    let mut seen = BTreeSet::new();
    assert_eq!(LINES.len(), COUNTS.len());
    for (l, (key, n)) in LINES.iter().zip(COUNTS) {
        let by = ["gt1-", "gt2-", "gt3-", "gt4-"].map(|t| l.cars.iter().filter(|c| c.starts_with(t)).count());
        assert_eq!((l.key, by, by.iter().sum::<usize>()), (key, n, l.cars.len()));
        for c in l.cars {
            assert!(seen.insert(*c), "{c} twice");
            assert!(line_of(c).is_some_and(|x| x.key == key));
        }
    }
    assert_eq!(seen.len(), 382);
    assert!(line_of("gt2-none").is_none() && line_of_brand("CV").is_none() && line_of_brand("X").is_none());
}

#[test]
fn keys_names_and_parts_keep_the_rules() {
    let (mut keys, mut names) = (BTreeSet::new(), BTreeSet::new());
    for l in &LINES {
        assert!(l.key.len() == 3 && l.key.chars().all(|c| ALPHABET.contains(c)) && keys.insert(l.key));
        let families = l.parts.iter().map(|p| table::family(p.kind));
        assert!(families.eq([Family::Engine, Family::Drivetrain, Family::Chassis].map(Some)), "{}", l.key);
        for p in &l.parts {
            assert!(names.insert(p.name), "{}", p.name);
            assert!(part_key(p.kind, p.stage).is_some() && table::family_of(p.kind, p.stage) != table::family_of(p.kind, p.stage + 1) || part_key(p.kind, p.stage + 1).is_none(), "{}", p.name);
            assert!(matches!(p.license, "B" | "A" | "IA") && p.price.0 <= p.price.1);
            let pool = table::mods_of(p.kind, p.stage, Grade::Works);
            for &(key, e, (lo, hi)) in p.mods {
                // (Lunch Box is a weight part that lowers the car: no Works weight part does, so it goes by the
                // suspension's range)
                let other = (p.name == "Lunch Box").then(|| table::mod_def(key, Family::Chassis)).flatten();
                let d = pool.iter().copied().find(|d| d.key == key).or(other);
                let d = d.unwrap_or_else(|| panic!("{} {key}", p.name));
                assert!(lo.signum() == hi.signum() && lo.abs() < hi.abs(), "{} {key}", p.name);
                // the same way as the Works modifier, and from the middle of its range to 25% past its top
                let (_, _, (a, b)) = d.gain;
                assert_eq!(a.signum(), lo.signum(), "{} {key}", p.name);
                if e == d.gain.0 {
                    assert!(2 * lo.abs() >= a.abs() + b.abs() && 4 * hi.abs() <= 5 * b.abs(), "{} {key}", p.name);
                } else {
                    assert!(matches!(e, Effect::BandShare | Effect::RevLimitShare | Effect::SpoolShare));
                }
            }
        }
    }
    assert_eq!(names.len(), 78);
}

#[test]
fn every_part_rolls_inside_its_range_and_its_serial_reads_back() {
    for l in &LINES {
        for p in &l.parts {
            let mut serials = BTreeSet::new();
            for seed in 0..200 {
                let m = l.roll(p, &draws(seed));
                assert_eq!((m.grade(), m.mods.len()), (Grade::Exclusive, p.mods.len()));
                for (m, &(key, e, (lo, hi))) in m.mods.iter().zip(p.mods) {
                    assert_eq!((m.key, m.effects[0].0, m.effects.len()), (key, e, 1));
                    assert!((lo.min(hi)..=lo.max(hi)).contains(&m.effects[0].1));
                }
                assert!(quality(&m) <= 1000);
                let s = serial(p.kind, p.stage, &m).unwrap();
                assert!(s.starts_with(&format!("X{}-{}-", l.key, part_key(p.kind, p.stage).unwrap())), "{s}");
                assert_eq!(decode(&s), Ok((p.kind, p.stage, m.clone())), "{s}");
                assert_eq!(named(p.kind, &m).map(|(a, b)| (a.key, b.name)), Some((l.key, p.name)));
                serials.insert(s);
            }
            // (a part with one modifier has 32 rolls)
            assert!(serials.len() > 10, "{}: {}", p.name, serials.len());
        }
    }
}

#[test]
fn a_wrong_exclusive_serial_is_refused() {
    let l = &LINES[0];
    let good = serial("turbo", 4, &l.roll(&l.parts[0], &draws(1))).unwrap();
    let groups: Vec<&str> = good.split('-').collect();
    let with = |k: usize, s: &str| {
        let mut g = groups.clone();
        g[k] = s;
        let body = format!("{}-", g[..4].join("-"));
        decode(&format!("{body}{}", serial::check(&body)))
    };
    assert!(with(0, groups[0]).is_ok());
    assert!(with(0, "XZZZ").unwrap_err().contains("brand"));
    assert!(with(0, "XS15").is_err(), "that line's turbo has other modifiers");
    assert!(with(1, "TB3").is_err() && with(1, "NA3").is_err());
    assert!(with(2, "G9").is_err() && with(2, "S9G5").is_err() && with(2, "G9S").is_err() && with(2, "K11").is_err());
}

/// `assets/parts/exclusives.yaml` holds the built-in list, entry for entry.
#[test]
fn the_yaml_file_is_the_built_in_list() {
    use assets::exclusives;
    let snake = |e: Effect| {
        let mut s = String::new();
        for c in format!("{e:?}").chars() {
            if c.is_ascii_uppercase() && !s.is_empty() {
                s.push('_');
            }
            s.push(c.to_ascii_lowercase());
        }
        s
    };
    let built_in: Vec<exclusives::Line> = LINES
        .iter()
        .map(|l| exclusives::Line {
            key: l.key.into(),
            dealer: l.dealer.into(),
            name: l.name.into(),
            cars: l.cars.iter().map(|c| c.to_string()).collect(),
            parts: l
                .parts
                .iter()
                .map(|p| exclusives::Part {
                    name: p.name.into(),
                    kind: p.kind.into(),
                    stage: p.stage,
                    license: p.license.into(),
                    price: p.price,
                    mods: (p.mods.iter())
                        .map(|&(key, e, range)| exclusives::Mod { key, effect: snake(e), range })
                        .collect(),
                })
                .collect(),
        })
        .collect();
    let read = exclusives::read(&assets::repository().join(exclusives::FOLDER)).unwrap();
    assert_eq!(read.len(), built_in.len());
    for (r, b) in read.iter().zip(&built_in) {
        assert_eq!(r, b, "line {}", b.key);
    }
}
