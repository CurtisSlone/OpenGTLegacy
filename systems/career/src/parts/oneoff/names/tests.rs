use super::super::super::exclusive::LINES;
use super::super::super::{kit, table};
use super::super::tests::draws;
use super::*;
use std::collections::HashSet;

#[test]
fn a_career_never_has_a_name_twice() {
    for seed in 0..5 {
        let d = draws(seed);
        let all: HashSet<String> = (0..PERIODS).map(|p| name(number(p, &d).unwrap()).unwrap()).collect();
        assert_eq!(all.len(), N * N);
        assert_eq!((number(PERIODS, &d), number(u32::MAX, &d)), (None, None));
    }
    assert_eq!((name(1600), name(u16::MAX)), (None, None));
    let six = |seed| (0..6).map(|p| number(p, &draws(seed))).collect::<Vec<_>>();
    assert_ne!(six(1), six(2));
}

#[test]
fn no_word_is_one_of_the_hand_written_parts() {
    let ours: HashSet<&str> = FIRST.iter().chain(&SECOND).copied().collect();
    assert_eq!(ours.len(), 2 * N);
    let parts = LINES.iter().flat_map(|l| l.parts.iter().map(|p| p.name));
    let theirs = parts.chain(kit::KITS.iter().map(|k| k.name)).chain(table::BRANDS.iter().map(|b| b.name));
    for word in theirs.flat_map(|n| n.split(|c: char| !c.is_alphabetic())) {
        assert!(!ours.iter().any(|w| w.eq_ignore_ascii_case(word)), "{word}");
    }
}
