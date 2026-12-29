use super::*;

fn words(n: &str) -> Vec<String> {
    n.split_whitespace().map(str::to_string).collect()
}

#[test]
fn words_in_a_row() {
    let w = words("elise sport 190");
    assert!(has(&w, "elise") && has(&w, "sport 190") && has(&w, "") && has(&w, "el* sp*"));
    assert!(!has(&w, "elise 190") && !has(&w, "eli") && !has(&w, "190 elise"));
}

#[test]
fn a_k_car_by_its_years_limits() {
    let w = words("beat");
    let f = |year, length_m, displacement_cc, country| Facts {
        country: Some(country),
        tuner: false,
        race: false,
        rally: false,
        name: "Beat".into(),
        words: &w,
        year,
        length_m,
        displacement_cc,
        hp: 63.1,
        layout: Some(Layout::Mr),
    };
    assert!(f(Some(1991), 3.295, 656.0, "jp").kcar());
    assert!(f(Some(1991), 3.295, 0.0, "jp").kcar());
    // (the S500 of 1963: 531 cc and 3.3 m)
    assert!(!f(Some(1963), 3.3, 0.0, "jp").kcar());
    assert!(!f(None, 3.295, 0.0, "jp").kcar());
    assert!(!f(Some(1998), 3.22, 1108.0, "it").kcar());
    assert!(f(Some(1991), 3.295, 656.0, "jp").tags().contains(&"kcar".to_string()));
}

#[test]
fn a_race_car_is_a_rally_car_or_a_circuit_one() {
    let of = |derived: &[&str], hand: &[&str]| {
        let set = |v: &[&str]| v.iter().map(|t| t.to_string()).collect();
        let mut t = Tags { derived: set(derived), hand: set(hand) };
        t.circuit();
        t.derived.contains("racecar")
    };
    assert!(of(&["country=jp"], &[]) && of(&["jgtc"], &["gt300"]));
    assert!(!of(&["rally"], &[]) && !of(&["country=it"], &["rally"]));
}

#[test]
fn the_hand_list_reads() {
    let h = ByHand::parse(BY_HAND).unwrap();
    assert!(h.events.len() > 10 && h.rules.len() > 50);
    assert!(ByHand::parse("event WGN").is_err());
    assert!(ByHand::parse("what is this").is_err());
}
