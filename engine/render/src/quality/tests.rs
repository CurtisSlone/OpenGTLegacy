use super::*;

#[test]
fn high_is_the_whole_picture_and_each_level_below_is_cheaper() {
    for (software, scale) in [(false, 4), (true, 2)] {
        assert_eq!(Quality::High.scale(software, 1), scale);
        assert_eq!(Quality::High.scale(software, 2), scale / 2);
    }
    assert!(Quality::High.tube() && Quality::High.bloom());
    assert_eq!((Quality::High.cube_faces(), Quality::High.mirror_samples(2)), (3, 2));
    assert_eq!(Quality::ALL.map(|q| q.scale(false, 1)), [2, 3, 4]);
    assert_eq!(Quality::ALL.map(|q| q.scale(false, 2)), [1, 2, 2]);
    for rows in [1, 2] {
        assert!(Quality::ALL.iter().all(|q| (1..=2).contains(&q.scale(true, rows))));
    }
    assert_eq!(Quality::default(), Quality::High);
}

#[test]
fn the_words_read_back() {
    for q in Quality::ALL {
        assert_eq!(Quality::parse(q.word()), Some(q));
        assert!(q.below().is_none_or(|b| b < q));
    }
    assert_eq!(Quality::parse("auto"), None);
}
