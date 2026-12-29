use super::super::serial::ALPHABET;
use super::*;

#[test]
fn keys_are_serial_characters_and_named_once() {
    let ok = |s: &str| s.chars().all(|c| ALPHABET.contains(c));
    for (i, b) in BRANDS.iter().enumerate() {
        assert!(ok(b.key) && BRANDS[..i].iter().all(|x| x.key != b.key), "{}", b.key);
    }
    for (i, d) in MODS.iter().enumerate() {
        assert!(ALPHABET.contains(d.key), "{}", d.key);
        assert!(MODS[..i].iter().all(|x| (x.key, x.family) != (d.key, d.family)), "{}", d.key);
    }
    let mut keys: Vec<&str> = KINDS.iter().chain([&LSD]).flat_map(|k| k.keys).copied().collect();
    assert!(keys.iter().all(|k| ok(k) && k.len() == 3));
    let n = keys.len();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), n);
}

#[test]
fn every_list_names_modifiers_of_its_family() {
    for k in KINDS.iter().chain([&LSD]) {
        for c in k.mods.chars() {
            assert!(mod_def(c, k.family).is_some(), "{} {c}", k.id);
        }
        for s in 1..=k.keys.len() as u8 {
            assert!(!mods_of(k.id, s, Grade::Tuned).is_empty());
            assert!(mods_of(k.id, s, Grade::Standard).is_empty());
            assert_eq!(part_of_key(part_key(k.id, s).unwrap()), Some((k.id, s)));
        }
        assert_eq!(part_key(k.id, 0), None);
    }
    assert!(mods_of("racing_modification", 1, Grade::Works).is_empty());
    let wide = |id, s| mods_of(id, s, Grade::Works).iter().any(|d| d.key == 'V');
    assert!(wide("transmission", 3) && wide("lsd", 4) && wide("suspension", 1));
    assert!(!wide("transmission", 2) && !wide("lsd", 3));
}

#[test]
fn a_step_spans_its_range() {
    let (cv, sh) = (brand("CV").unwrap(), brand("SH").unwrap());
    let p = mod_def('P', Family::Engine).unwrap();
    assert_eq!(p.effects(cv, 0), [(PeakPower, 400)]);
    assert_eq!(p.effects(cv, 31), [(PeakPower, 800)]);
    assert_eq!(p.effects(sh, 31), [(PeakPower, 400)]);
    let a = mod_def('A', Family::Engine).unwrap();
    assert_eq!(a.effects(cv, 31), [(PeakPower, 600), (LowTorque, -500)]);
    let b = mod_def('B', Family::Engine).unwrap();
    let at = |s| b.effects(cv, s)[0].1;
    assert_eq!([at(0), at(15), at(16), at(31)], [-600, -200, 200, 600]);
}

#[test]
fn a_tire_brand_leans_inside_the_grades_range() {
    let d = |k| mod_def(k, Family::Tires).unwrap();
    let at = |b: &str, k, s| d(k).effects(brand(b).unwrap(), s)[0].1;
    assert_eq!((at("GR", '2', 0), at("GR", '2', 31)), (75, 150));
    assert_eq!((at("RB", '2', 0), at("RB", '2', 31)), (50, 125));
    assert_eq!((at("KX", '2', 0), at("KX", '2', 31)), (100, 250));
}
