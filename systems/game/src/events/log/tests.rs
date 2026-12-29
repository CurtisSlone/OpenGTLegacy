use super::*;

#[test]
fn results_keep_the_best_place_and_count_wins() {
    let mut l = EventLog::default();
    assert!(l.is_empty());
    l.finished("e", 3, &[]);
    assert_eq!((l.best("e"), l.wins("e")), (Some(3), 0));
    l.finished("e", 1, &["gt2-a".into()]);
    l.finished("e", 2, &[]);
    assert_eq!((l.best("e"), l.wins("e")), (Some(1), 1));
    assert_eq!(l.results["e"].given, ["gt2-a"]);
    assert_eq!((l.best("f"), l.wins("f")), (None, 0));
}

#[test]
fn a_draw_is_its_seed_and_words_only() {
    let mut a = EventLog { seed: 7, ..Default::default() };
    let first = a.draw("prize x 0");
    a.finished("y", 1, &[]);
    assert_eq!(a.draw("prize x 0"), first);
    assert_ne!(a.draw("prize x 1"), first);
    assert_ne!(EventLog { seed: 8, ..Default::default() }.draw("prize x 0"), first);
    // every car of a pool of four comes up
    let seen: std::collections::BTreeSet<u32> = (0..40).map(|k| a.draw(&format!("prize x {k}")) % 4).collect();
    assert_eq!(seen.len(), 4);
}
