#[test]
fn the_room_a_line_has_on_the_page() {
    use super::{Align, room};
    assert_eq!(room(1920.0, 1150.0, Align::Left), Some(750.0));
    assert_eq!(room(1920.0, 1880.0, Align::Right), Some(1860.0));
    assert_eq!(room(1920.0, 1820.0, Align::Center), Some(160.0));
    assert_eq!(room(1920.0, 100.0, Align::Center), Some(160.0));
    assert_eq!((room(1920.0, 1905.0, Align::Left), room(1920.0, -40.0, Align::Right)), (None, None));
}

#[test]
fn a_car_name_without_its_year() {
    let f = super::without_year;
    assert_eq!(f("Giulia Sprint GTA 1600 `65"), "Giulia Sprint GTA 1600");
    assert_eq!(f("Skyline GT '99"), "Skyline GT");
    assert_eq!(f("XJ220"), "XJ220");
    assert_eq!(f("'99"), "'99");
    assert_eq!(f("\u{e9}t\u{e9}s"), "\u{e9}t\u{e9}s");
}

#[test]
fn a_car_name_without_its_maker() {
    let f = super::without_maker;
    assert_eq!(f("Alfa Romeo 156 2.5 V6 24V `98", "Alfa Romeo"), "156 2.5 V6 24V `98");
    assert_eq!(f("ALFA ROMEO 155", "Alfa Romeo"), "155");
    // not the maker as a word of its own, nothing after it, no maker
    assert_eq!(f("Fordson", "Ford"), "Fordson");
    assert_eq!(f("Ford", "Ford"), "Ford");
    assert_eq!(f("\u{e9}t\u{e9}", "F"), "\u{e9}t\u{e9}");
    assert_eq!(f("Civic", ""), "Civic");
}
