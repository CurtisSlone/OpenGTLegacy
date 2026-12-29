use super::*;

#[test]
fn the_shipped_file_reads() {
    let t = Themes::parse(FILE).expect("data/car-themes.tsv");
    assert_eq!(t.of_event("wgn"), ["wagon"]);
    assert!(t.of_event("SND").is_empty() && t.of_event("").is_empty());
    assert!(t.cars.len() > 1800, "{} cars", t.cars.len());
    // every event's tags are on enough cars of the file
    for (g, tags) in &t.events {
        let n = t.cars.values().filter(|c| c.iter().any(|t| tags.contains(t))).count();
        assert!(n >= 10, "{g}: {n} cars");
    }
}

#[test]
fn a_wrong_line_is_an_error() {
    let t = Themes::parse("version\t1\ncar\tgt4-a\tcountry=jp kcar\topen\ncar\tgt4-b\t-\t-\n").unwrap();
    assert_eq!(t.of_car("gt4-a"), ["country=jp", "kcar", "open"]);
    assert!(t.of_car("gt4-b").is_empty() && t.of_car("gt4-c").is_empty());
    for bad in ["", "version\t2\n", "version\t1\ncar\tgt4-a\tx\n", "version\t1\nevent\tWGN\n"] {
        assert!(Themes::parse(bad).is_err(), "{bad:?}");
    }
}
