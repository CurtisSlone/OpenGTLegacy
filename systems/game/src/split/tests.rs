use super::*;
use crate::race::RaceMode;

#[test]
fn the_request_names_every_players_car() {
    let words = "laguna car gt2-ljb09 split 3 2 easy 1 7 with - car gt4-cizt0001 parts 0:800 with - car gt2-a1rsn";
    let w: Vec<&str> = words.split(' ').collect();
    let q = DriveRequest::parse(&w).unwrap();
    let rules = Rules { laps: 3, rivals: 2, level: Level::Easy, catch_up: 1, seed: 7 };
    assert_eq!(q.mode, RaceMode::Split(rules));
    let cars: Vec<_> = q.others.iter().map(|o| o.car.as_deref()).collect();
    assert_eq!(cars, [Some("gt4-cizt0001"), Some("gt2-a1rsn")]);
    assert!(!q.others[0].parts.is_empty() && q.parts.is_empty());
    assert_eq!(q.words(), words);
    assert!(format!("{q:?}").contains("others"));
    // one player's request has no word of it
    let one = DriveRequest::parse(&["laguna", "car", "gt2-ljb09", "single", "3"]).unwrap();
    assert!(!format!("{one:?}").contains("others"));
    // the rules on their own, and what is refused
    assert_eq!(Rules::parse(&[]).unwrap(), Rules::default());
    assert!(Rules::parse(&["0"]).is_err() && Rules::parse(&["2", "5"]).is_err());
    assert!(DriveRequest::parse(&["laguna", "car", "a", "single", "3", "with", "-", "car", "b"]).is_err());
    assert!(DriveRequest::parse(&["laguna", "car", "a", "split", "3"]).is_err());
}

#[test]
fn the_grid_holds_six_cars() {
    assert_eq!((rivals(4, 2), rivals(4, 3), rivals(4, 4), rivals(1, 4)), (4, 3, 2, 1));
    assert_eq!((grid(0, 4), grid(1, 4), grid(3, 2)), (4, 5, 5));
}
