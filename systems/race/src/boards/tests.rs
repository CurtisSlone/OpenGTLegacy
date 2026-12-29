use super::*;

#[test]
fn new_lap_append_and_insert() {
    let mut b = Board::default();
    b.insert(0, RaceTimeMs(500), CarIndex(5));
    assert_eq!((b.lap, b.times.len(), b.shown), (Some(0), 1, 0));
    b.insert(0, RaceTimeMs(510), CarIndex(4));
    b.insert(0, RaceTimeMs(505), CarIndex(3));
    assert_eq!(b.times.iter().map(|t| t.1.0).collect::<Vec<_>>(), [5, 3, 4]);
    let mut sb = SectorBoards::default();
    sb.boards[0] = b;
    let mut g = vec![];
    sb.gaps(3, &mut g);
    assert_eq!(
        g,
        vec![
            Gap {
                car: CarIndex(3),
                board: 0,
                gap: 5
            },
            Gap {
                car: CarIndex(4),
                board: 0,
                gap: 10
            }
        ]
    );
    assert_eq!(sb.boards[0].shown, 3);
    // after the gaps, a slower car appends; a faster time cannot pass the shown entries
    sb.boards[0].insert(0, RaceTimeMs(400), CarIndex(0));
    assert_eq!(sb.boards[0].times[3], (RaceTimeMs(400), CarIndex(0)));
    // an earlier lap is ignored, a later lap restarts
    sb.boards[0].insert(-1, RaceTimeMs(1), CarIndex(1));
    assert_eq!(sb.boards[0].times.len(), 4);
    sb.boards[0].insert(1, RaceTimeMs(900), CarIndex(2));
    assert_eq!((sb.boards[0].lap, sb.boards[0].times.len()), (Some(1), 1));
}
