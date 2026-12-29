use super::*;

#[test]
fn a_standard_grid_has_no_more_cars() {
    assert_eq!((more(None, 1, 5), more(Some(8), 1, 5), more(Some(16), 2, 4), more(Some(99), 1, 5)), (0, 2, 10, 10));
    assert_eq!(more(Some(8), 1, 9), 0);
}

#[test]
fn new_cars_stand_behind_the_events_own() {
    // as `title_race` numbers them: the player last, the others from the back
    let title = |cars: u8| -> Vec<Option<u8>> { std::iter::once(cars - 1).chain((0..cars - 1).rev()).map(Some).collect() };
    assert_eq!(behind(&title(16), 5), [15, 4, 3, 2, 1, 0, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
    // nothing new: the order there was
    assert_eq!(behind(&title(6), 5), [5, 4, 3, 2, 1, 0]);
}
