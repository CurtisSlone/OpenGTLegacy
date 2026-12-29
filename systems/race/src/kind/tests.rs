use super::*;

#[test]
fn codes_round_trip() {
    for c in 0..=12u8 {
        assert_eq!(RaceKind::from_code(c).unwrap().code(), c);
    }
    assert_eq!(RaceKind::from_code(13), None);
}

#[test]
fn kind_rules_match_the_formulas() {
    let k = |c| RaceKind::from_code(c).unwrap();
    let no_limit: Vec<u8> = (0..=12).filter(|&c| !k(c).has_lap_limit()).collect();
    assert_eq!(no_limit, [1, 6, 10]);
    let stops: Vec<u8> = (0..=12).filter(|&c| k(c).finish_stops()).collect();
    assert_eq!(stops, [3, 7, 8, 11]);
    let pts: Vec<u8> = (0..=12).filter(|&c| k(c).gives_points()).collect();
    assert_eq!(pts, [2, 11]);
    let tl: Vec<u8> = (0..=12).filter(|&c| k(c).has_time_limit()).collect();
    assert_eq!(tl, [2, 4, 12]);
    let gap: Vec<u8> = (0..=12).filter(|&c| k(c).shows_leader_gap()).collect();
    assert_eq!(gap, [2, 4, 11]);
    assert_eq!(k(7).machine_test_mark(), Some(0x1900000));
    assert_eq!(k(8).machine_test_mark(), Some(0x3E80000));
    let plain: Vec<u8> = (0..=12).filter(|&c| k(c).finish_rule() == FinishRule::Plain).collect();
    assert_eq!(plain, [1, 6, 7, 8, 9, 10]);
    let other: Vec<u8> = (0..=12).filter(|&c| k(c).finish_rule() == FinishRule::Other).collect();
    assert_eq!(other, [0, 4, 5, 12]);
}
