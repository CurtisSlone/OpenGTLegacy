use super::*;
use career::entry::{Entrant, Progress, may_enter};
use ovol::models::records::event::{EventKind, Param, Rewards};

struct New;
impl Progress for New {
    fn best_place(&self, _: &str) -> Option<u32> {
        None
    }
    fn holds(&self, _: &str) -> bool {
        false
    }
}

fn event(rules: &[(&str, Value)]) -> Event {
    Event {
        id: "gt4-event-x".into(),
        names: Vec::new(),
        kind: EventKind::Race,
        group: None,
        order: 0,
        races: Vec::new(),
        license: None,
        requires: Vec::new(),
        rules: rules.iter().map(|(n, v)| Param { name: n.to_string(), value: v.clone() }).collect(),
        rewards: Rewards::default(),
        params: Vec::new(),
        rows: Vec::new(),
    }
}

/// Every fact the other titles ask for: refused with what the event takes, and refused as not known.
#[test]
fn a_refusal_says_what_the_event_takes() {
    let text = |t: &str| Value::Text(t.into());
    let car = Entrant {
        power: 100,
        weight_kg: Some(1500),
        length_mm: Some(4500),
        year: Some(1995),
        country: Some("AU"),
        kind: Some("race"),
        open: Some(false),
        tire_class: Some(career::entry::TireClass::Racing),
        ..Entrant::default()
    };
    let unknown = Entrant { power: 100, ..Entrant::default() };
    let b = Book::default();
    for (rules, no, not_known, line) in [
        (vec![("weight_max_kg", Value::Int(1000))], "Your car weighs over 1,000 kg.", "weight is", "Up to 1,000 kg"),
        (vec![("length_max_mm", Value::Int(3400))], "Your car is longer than 3,400 mm.", "length is", "Up to 3,400 mm long"),
        (
            vec![("year_min", Value::Int(1970)), ("year_max", Value::Int(1979))],
            "Only for cars from 1970 to 1979.",
            "model year is",
            "From 1970 to 1979",
        ),
        (vec![("year_max", Value::Int(1980))], "Only for cars from 1980 or earlier.", "model year is", "From 1980 or earlier"),
        (
            vec![("countries", Value::List(vec![text("JP"), text("US")]))],
            "Only for Japanese or American cars.",
            "country is",
            "Japanese or American",
        ),
        (vec![("car_kind", text("road"))], "Only for road cars.", "kind (road", "Road cars"),
        (vec![("car_kind", text("open"))], "Only for open cars.", "kind (road", "Open cars"),
        (vec![("tires_max", text("sports"))], "Not for cars on racing tires.", "tires are", "No racing tires"),
    ] {
        let e = event(&rules);
        let say = |c: &Entrant| {
            let why = may_enter(&e, &[], Some(c), &New).unwrap_err();
            b.refusal(&e, why, (0, 0), Units::Metric)
        };
        assert_eq!(say(&car), no);
        let s = say(&unknown);
        assert!(s.contains(not_known) && s.ends_with("not known, so it cannot enter."), "{s}");
        assert_eq!(b.rules_text(&e, Units::Metric), line);
    }
    // (the rallies of Professional: by tag, without a kind; Amateur's name one)
    let out = ("not_tags", Value::List(vec![text("racecar"), text("jgtc")]));
    let tags = ["racecar".to_string()];
    let racer = Entrant { tags: &tags, ..car };
    for (rules, no, line) in [
        (vec![out.clone()], "Only for road and rally cars.", "Road and rally cars"),
        (vec![("car_kind", text("road")), out], "Only for road cars.", "Road cars"),
    ] {
        let e = event(&rules);
        let why = may_enter(&e, &[], Some(&racer), &New).unwrap_err();
        assert_eq!(b.refusal(&e, why, (0, 0), Units::Metric), no);
        assert_eq!(b.rules_text(&e, Units::Metric), line);
    }
    // (Master's Historic Racers: race cars, and no rally car, which is a race car by its record)
    let e = event(&[("car_kind", text("race")), ("not_tags", Value::List(vec![text("rally")]))]);
    let tags = ["rally".to_string()];
    let (rally, road) = (Entrant { tags: &tags, ..car }, Entrant { kind: Some("road"), ..car });
    assert_eq!(may_enter(&e, &[], Some(&car), &New), Ok(()));
    for c in [&rally, &road] {
        let why = may_enter(&e, &[], Some(c), &New).unwrap_err();
        assert_eq!(b.refusal(&e, why, (0, 0), Units::Metric), "Only for race cars, no rally cars.");
    }
    assert_eq!(b.rules_text(&e, Units::Metric), "Race cars, no rally cars");
    let e = event(&[("power_min", Value::Int(500))]);
    let why = may_enter(&e, &[], Some(&car), &New).unwrap_err();
    assert_eq!(b.refusal(&e, why, (0, 0), Units::Metric), "Your car has under 500 hp.");
    let many = b.refusal(&e, Refusal::Requires("a".into()), (3, 98), Units::Metric);
    assert!(many.contains("3 of 98 won"), "{many}");
}

/// A car with parts the event does not take is told which parts, and a car too strong as bought is told so; the
/// page's rule line names both rules.
#[test]
fn a_refusal_names_the_parts_and_the_car_as_bought() {
    let text = |t: &str| Value::Text(t.into());
    let limits = Value::List(vec![text("turbo=0"), text("muffler=2"), text("weight_reduction=1")]);
    let e = event(&[("parts", limits), ("stock_power_max", Value::Int(150)), ("torque_max_nm", Value::Int(400))]);
    let b = Book::default();
    let say = |c: &Entrant| {
        let why = may_enter(&e, &[], Some(c), &New).unwrap_err();
        b.refusal(&e, why, (0, 0), Units::Metric)
    };
    let bought = Entrant { power: 140, parts: Some(&[]), ..Entrant::default() };
    let fitted = [("turbo", 2), ("muffler", 3), ("weight_reduction", 1)];
    let raced = Entrant { power: 200, torque_nm: Some(300), ..Entrant::default() };
    let car = Entrant { parts: Some(&fitted), stock: Some(&bought), ..raced };
    let want = "This event does not take these parts: turbo (none allowed), muffler stage 3 (up to stage 2). \
        Take them off at GT Auto to enter.";
    assert_eq!(say(&car), want);
    let torque = Entrant { torque_nm: Some(450), ..car.clone() };
    assert_eq!(say(&torque), "Your car has over 400 N.m.");
    let strong = Entrant { power: 160, ..bought.clone() };
    let car = Entrant { parts: Some(&[]), stock: Some(&strong), ..car };
    let s = say(&car);
    assert!(s.starts_with("As bought, before any parts: ") && s.contains("150 hp"), "{s}");
    let unknown = Entrant { stock: None, ..car.clone() };
    assert!(say(&unknown).ends_with("not known, so it cannot enter."), "{}", say(&unknown));
    let line = b.rules_text(&e, Units::Metric);
    let want = "Up to 400 N.m, no turbo, muffler up to stage 2, weight reduction up to stage 1, \
        as bought: up to 150 hp";
    assert_eq!(line, want);
}
