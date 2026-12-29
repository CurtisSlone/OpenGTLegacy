use super::*;
use ovol::models::records::event::{EventKind, Param, Rewards};

struct P(&'static [&'static str], &'static [(&'static str, u32)]);
impl Progress for P {
    fn best_place(&self, event: &str) -> Option<u32> {
        self.1.iter().find(|e| e.0 == event).map(|e| e.1)
    }
    fn holds(&self, license: &str) -> bool {
        self.0.contains(&license)
    }
}

fn license(id: &str, requires: &[&str]) -> License {
    License {
        id: id.into(),
        names: Vec::new(),
        level: id.into(),
        order: 0,
        requires: requires.iter().map(|s| s.to_string()).collect(),
        tests: Vec::new(),
        rewards: Rewards::default(),
        params: Vec::new(),
        rows: Vec::new(),
    }
}

fn event(rules: Vec<Param>) -> Event {
    Event {
        id: "e".into(),
        names: Vec::new(),
        kind: EventKind::Race,
        group: None,
        order: 0,
        races: Vec::new(),
        license: Some("b".into()),
        requires: vec!["first".into()],
        rules,
        rewards: Rewards::default(),
        params: Vec::new(),
        rows: Vec::new(),
    }
}

fn p(name: &str, value: Value) -> Param {
    Param {
        name: name.into(),
        value,
    }
}

const CAR: Entrant = Entrant {
    car: "car-a",
    drivetrain: "FR",
    power: 200,
    turbo: false,
    racing_modification: false,
    tuning_parts: false,
    tires: &["dirt"],
    supercharger: false,
    weight_kg: Some(1_000),
    length_mm: Some(3_700),
    year: Some(1990),
    country: Some("JP"),
    kind: Some("road"),
    open: Some(false),
    tire_class: Some(TireClass::Sports),
    tags: &[],
    torque_nm: Some(250),
    displacement_cc: Some(1_998),
    maker: Some("nissan"),
    parts: Some(&[("turbo", 3), ("lsd", 1)]),
    stock: None,
};

#[test]
fn order_of_the_checks() {
    let ladder = [license("b", &[]), license("a", &["b"]), license("ic", &["a"])];
    let e = event(vec![
        p("requires_place", Value::Int(1)),
        p("tires", Value::Text("dirt".into())),
        p("drivetrain", Value::Text("FR".into())),
        p("aspiration", Value::Text("na".into())),
        p("tuning", Value::Text("none".into())),
        p("power_max", Value::Int(200)),
        p("cars", Value::List(vec![Value::Text("car-a".into())])),
    ]);
    assert!(unknown_rules(&e).is_empty());
    let ok = P(&["ic"], &[("first", 1)]);
    assert_eq!(may_enter(&e, &ladder, Some(&CAR), &ok), Ok(()));
    assert_eq!(may_enter(&e, &ladder, None, &ok), Err(Refusal::NoCar));
    // everything wrong at once: the first check answers
    let bad = Entrant {
        car: "car-b",
        drivetrain: "FF",
        power: 201,
        turbo: true,
        racing_modification: true,
        tuning_parts: true,
        tires: &[],
        ..CAR
    };
    let none = P(&[], &[("first", 2)]);
    assert_eq!(may_enter(&e, &ladder, Some(&bad), &none), Err(Refusal::Requires("first".into())));
    let won = P(&[], &[("first", 1)]);
    assert_eq!(may_enter(&e, &ladder, Some(&bad), &won), Err(Refusal::Tires("dirt".into())));
    let mut c = Entrant { tires: &["dirt"], ..bad.clone() };
    assert_eq!(may_enter(&e, &ladder, Some(&c), &won), Err(Refusal::License("b".into())));
    assert_eq!(may_enter(&e, &ladder, Some(&c), &ok), Err(Refusal::Drivetrain));
    c.drivetrain = "FR";
    assert_eq!(may_enter(&e, &ladder, Some(&c), &ok), Err(Refusal::Aspiration));
    c.turbo = false;
    assert_eq!(may_enter(&e, &ladder, Some(&c), &ok), Err(Refusal::Tuning));
    c.racing_modification = false;
    assert_eq!(may_enter(&e, &ladder, Some(&c), &ok), Err(Refusal::Tuning));
    c.tuning_parts = false;
    assert_eq!(may_enter(&e, &ladder, Some(&c), &ok), Err(Refusal::Power));
    c.power = 200;
    assert_eq!(may_enter(&e, &ladder, Some(&c), &ok), Err(Refusal::NotEligible));
}

#[test]
fn a_rule_of_the_wrong_type_refuses() {
    let e = event(vec![p("power_max", Value::Text("lots".into()))]);
    let ok = P(&["b"], &[("first", 3)]);
    assert_eq!(may_enter(&e, &[], Some(&CAR), &ok), Err(Refusal::BadRule("power_max".into())));
    for name in RULES {
        let e = event(vec![p(name, Value::Number(1.0))]);
        if name != "power_unit" {
            assert_eq!(may_enter(&e, &[], Some(&CAR), &ok), Err(Refusal::BadRule(name.into())), "{name}");
        }
    }
}

/// A rule this crate does not know refuses and is named, before anything else of the event is looked at.
#[test]
fn a_rule_not_known_refuses() {
    let ok = P(&["b"], &[("first", 1)]);
    let e = event(vec![p("cars", Value::List(Vec::new())), p("paint_max", Value::Int(900))]);
    assert_eq!(unknown_rules(&e), ["paint_max"]);
    assert_eq!(may_enter(&e, &[], Some(&CAR), &ok), Err(Refusal::BadRule("paint_max".into())));
    assert_eq!(may_enter(&e, &[], Some(&CAR), &P(&[], &[])), Err(Refusal::BadRule("paint_max".into())));
    // GT4's share of the game: known, not asked
    let e = event(vec![p("requires_share_pct", Value::Int(25))]);
    assert_eq!(may_enter(&e, &[], Some(&CAR), &ok), Ok(()));
}

#[test]
fn the_other_titles_rules() {
    let ok = P(&["b"], &[("first", 1)]);
    let t = |v: &str| Value::Text(v.into());
    let l = |v: &[&str]| Value::List(v.iter().map(|x| t(x)).collect());
    let ask = |rules: &[(&str, Value)], car: &Entrant| {
        let e = event(rules.iter().map(|(n, v)| p(n, v.clone())).collect());
        may_enter(&e, &[], Some(car), &ok)
    };
    let race = Entrant { kind: Some("race"), ..CAR };
    let tuned = Entrant { tuning_parts: true, ..CAR };
    let modified = Entrant { racing_modification: true, ..CAR };
    let blown = Entrant { supercharger: true, ..CAR };
    // a tag that keeps a car out
    let tags = ["rally".to_string()];
    let rally = Entrant { tags: &tags, ..CAR };
    assert_eq!(ask(&[("not_tags", l(&["racecar", "rally"]))], &rally), Err(Refusal::Kind));
    assert_eq!(ask(&[("not_tags", l(&["racecar", "rally"]))], &CAR), Ok(()));
    // (rule, value that takes CAR at its limit, value that does not, the answer)
    for (name, fits, not, why) in [
        ("power_min", Value::Int(200), Value::Int(201), Refusal::PowerLow),
        ("weight_max_kg", Value::Int(1_000), Value::Int(999), Refusal::Weight),
        ("length_max_mm", Value::Int(3_700), Value::Int(3_699), Refusal::Length),
        ("year_min", Value::Int(1990), Value::Int(1991), Refusal::Year),
        ("year_max", Value::Int(1990), Value::Int(1989), Refusal::Year),
        ("countries", l(&["US", "JP"]), l(&["US", "GB"]), Refusal::Country),
        ("car_kind", t("road"), t("race"), Refusal::Kind),
        ("car_kind", t("road"), t("open"), Refusal::Kind),
        ("tires_max", t("sports"), t("normal"), Refusal::TireClass),
        ("tires", t("dirt"), t("snow"), Refusal::Tires("snow".into())),
        ("aspiration", t("na"), t("supercharger"), Refusal::Aspiration),
        ("tuning", t("normal"), t("tuned"), Refusal::Tuning),
        ("tuning", t("normal"), t("racing_car"), Refusal::Tuning),
    ] {
        assert_eq!(ask(&[(name, fits)], &CAR), Ok(()), "{name}");
        assert_eq!(ask(&[(name, not)], &CAR), Err(why), "{name}");
    }
    assert_eq!(ask(&[("aspiration", t("supercharger"))], &blown), Ok(()));
    // an open road car is both
    let roadster = Entrant { open: Some(true), ..CAR };
    assert_eq!(ask(&[("car_kind", t("open"))], &roadster), Ok(()));
    assert_eq!(ask(&[("car_kind", t("road"))], &roadster), Ok(()));
    assert_eq!(ask(&[("aspiration", t("na"))], &blown), Err(Refusal::Aspiration));
    for (rule, takes) in [("racing_car", [false, false, true, true]), ("tuned", [false, true, false, false]), ("normal", [true, false, false, false])] {
        let got = [&CAR, &tuned, &modified, &race].map(|c| ask(&[("tuning", t(rule))], c).is_ok());
        assert_eq!(got, takes, "{rule}");
    }
    // a fact that is not known stays out, and only where it is asked
    let bare = Entrant { car: "car-a", drivetrain: "FR", power: 200, ..Entrant::default() };
    assert_eq!(ask(&[], &bare), Ok(()));
    for (name, v) in [
        ("weight_max_kg", Value::Int(1)),
        ("length_max_mm", Value::Int(1)),
        ("year_min", Value::Int(1)),
        ("year_max", Value::Int(1)),
        ("countries", l(&["JP"])),
        ("car_kind", t("road")),
        ("car_kind", t("open")),
        ("tires_max", t("normal")),
    ] {
        assert_eq!(ask(&[(name, v)], &bare), Err(Refusal::NotKnown(name.into())), "{name}");
    }
    assert_eq!(ask(&[("tuning", t("normal"))], &bare), Err(Refusal::NotKnown("tuning".into())));
}

/// GT2's licenses open the other titles' events (OE2).
#[test]
fn gt2_licenses_open_the_others() {
    let lic = |title: &str, level: &str, below: Option<&str>| {
        let id = |l: &str| format!("{title}-license-{}", l.to_lowercase());
        let below: Vec<String> = below.map(id).into_iter().collect();
        let mut l = license(&id(level), &below.iter().map(String::as_str).collect::<Vec<_>>());
        l.level = level.into();
        l
    };
    let gt2 = [lic("gt2", "B", None), lic("gt2", "A", Some("B")), lic("gt2", "IC", Some("A")), lic("gt2", "IB", Some("IC"))];
    let others = [lic("gt4", "B", None), lic("gt4", "IB", Some("A")), lic("gt3", "R", None), lic("gt4", "X", None)];
    let all: Vec<License> = gt2.iter().chain(&others).cloned().collect();
    assert_eq!(gate("gt4-license-ib", &all), Some("gt2-license-ib"));
    assert_eq!(gate("gt3-license-r", &all), Some("gt2-license-a"));
    assert_eq!(gate("gt2-license-ic", &all), Some("gt2-license-ic"));
    assert_eq!(gate("gt4-license-x", &all), Some("gt4-license-x"), "no such level: refused");
    assert_eq!(gate("gt4-license-ib", &others), None, "no GT2 license installed: none asked");
    let e = Event { license: Some("gt4-license-ib".into()), requires: Vec::new(), ..event(Vec::new()) };
    let enter = |held: &'static [&'static str]| may_enter(&e, &all, Some(&CAR), &P(held, &[]));
    assert_eq!(enter(&["gt2-license-ic"]), Err(Refusal::License("gt2-license-ib".into())));
    assert_eq!(enter(&["gt2-license-ib"]), Ok(()));
    assert_eq!(enter(&["gt4-license-ib"]), Err(Refusal::License("gt2-license-ib".into())), "GT2's is the one earned");
    assert_eq!(may_enter(&e, &others, Some(&CAR), &P(&[], &[])), Ok(()));
}

#[test]
fn ladder() {
    let ladder = [license("b", &[]), license("a", &["b"]), license("ic", &["a"])];
    assert!(license_reached("b", &ladder, &P(&["ic"], &[])));
    assert!(license_reached("a", &ladder, &P(&["a"], &[])));
    assert!(!license_reached("ic", &ladder, &P(&["a"], &[])));
    assert!(!license_reached("b", &ladder, &P(&[], &[])));
    assert!(may_take(&ladder[0], &P(&[], &[])));
    assert!(!may_take(&ladder[1], &P(&[], &[])));
    assert!(may_take(&ladder[1], &P(&["b"], &[])));
    // a loop in bad data ends
    let looped = [license("x", &["y"]), license("y", &["x"])];
    assert!(!license_reached("z", &looped, &P(&["x"], &[])));
}

/// The figures with a least and a greatest value, the maker and the facts that are not known.
#[test]
fn the_planned_events_figures() {
    let ok = P(&["b"], &[("first", 1)]);
    let enter = |rules: Vec<Param>, car: &Entrant| may_enter(&event(rules), &[], Some(car), &ok);
    let int = |name: &str, v: i64| p(name, Value::Int(v));
    for (name, v, want) in [
        ("weight_min_kg", 1_000, Ok(())),
        ("weight_min_kg", 1_001, Err(Refusal::WeightLow)),
        ("length_min_mm", 3_701, Err(Refusal::LengthLow)),
        ("torque_min_nm", 250, Ok(())),
        ("torque_min_nm", 251, Err(Refusal::TorqueLow)),
        ("torque_max_nm", 249, Err(Refusal::Torque)),
        // 200 hp on 1,000 kg: 200 hp for each tonne
        ("hp_per_tonne_max", 200, Ok(())),
        ("hp_per_tonne_max", 199, Err(Refusal::PowerToWeight)),
        ("hp_per_tonne_min", 201, Err(Refusal::PowerToWeightLow)),
        ("displacement_max_cc", 1_998, Ok(())),
        ("displacement_max_cc", 1_600, Err(Refusal::Displacement)),
        ("displacement_min_cc", 2_000, Err(Refusal::DisplacementLow)),
    ] {
        assert_eq!(enter(vec![int(name, v)], &CAR), want, "{name} {v}");
        let unknown = Entrant { weight_kg: None, length_mm: None, torque_nm: None, displacement_cc: None, ..CAR };
        assert_eq!(enter(vec![int(name, v)], &unknown), Err(Refusal::NotKnown(name.into())), "{name}");
    }
    let both = vec![int("torque_min_nm", 100), int("torque_max_nm", 300)];
    assert_eq!(enter(both, &CAR), Ok(()));
    let makers = |of: &[&str]| p("makers", Value::List(of.iter().map(|m| Value::Text(m.to_string())).collect()));
    assert_eq!(enter(vec![makers(&["honda", "nissan"])], &CAR), Ok(()));
    assert_eq!(enter(vec![makers(&["honda"])], &CAR), Err(Refusal::Maker));
    let unknown = Entrant { maker: None, ..CAR };
    assert_eq!(enter(vec![makers(&["honda"])], &unknown), Err(Refusal::NotKnown("makers".into())));
}

/// The parts rule: a kind with a highest stage, or none of a kind. The refusal names every part over its limit and
/// the car is left as it is.
#[test]
fn a_car_with_parts_over_the_limit_is_refused_with_the_parts() {
    let ok = P(&["b"], &[("first", 1)]);
    let parts = |of: &[&str]| p("parts", Value::List(of.iter().map(|m| Value::Text(m.to_string())).collect()));
    let enter = |rule: Param, car: &Entrant| may_enter(&event(vec![rule]), &[], Some(car), &ok);
    // the car has a stage 3 turbo and a stage 1 LSD
    assert_eq!(enter(parts(&["turbo=3", "lsd=1", "muffler=0"]), &CAR), Ok(()));
    let over = |kind: &str, fitted, allowed| PartOver { kind: kind.into(), fitted, allowed };
    assert_eq!(enter(parts(&["turbo=2"]), &CAR), Err(Refusal::Parts(vec![over("turbo", 3, 2)])));
    let both = Refusal::Parts(vec![over("lsd", 1, 0), over("turbo", 3, 1)]);
    assert_eq!(enter(parts(&["lsd=0", "muffler=0", "turbo=1"]), &CAR), Err(both));
    let before = CAR.clone();
    assert!(enter(parts(&["turbo=0"]), &CAR).is_err());
    assert_eq!(CAR, before);
    // not known: refused; a rule that does not read: refused
    let unknown = Entrant { parts: None, ..CAR };
    assert_eq!(enter(parts(&["turbo=0"]), &unknown), Err(Refusal::NotKnown("parts".into())));
    assert_eq!(enter(parts(&["turbo"]), &CAR), Err(Refusal::BadRule("parts".into())));
    assert_eq!(enter(parts(&["turbo=high"]), &CAR), Err(Refusal::BadRule("parts".into())));
}

/// The rules for the car as bought: read on [`Entrant::stock`], after the rules for the car as raced, and answered
/// with the rule that is broken.
#[test]
fn the_car_as_bought_has_rules_of_its_own() {
    let ok = P(&["b"], &[("first", 1)]);
    let bought = Entrant { power: 120, weight_kg: Some(1_100), parts: Some(&[]), ..CAR };
    let car = Entrant { stock: Some(&bought), ..CAR };
    let int = |name: &str, v: i64| p(name, Value::Int(v));
    let enter = |rules: Vec<Param>, car: &Entrant| may_enter(&event(rules), &[], Some(car), &ok);
    // 200 hp as raced, 120 hp as bought
    assert_eq!(enter(vec![int("stock_power_max", 150)], &car), Ok(()));
    assert_eq!(enter(vec![int("stock_power_max", 100)], &car), Err(Refusal::Stock(Box::new(Refusal::Power))));
    assert_eq!(enter(vec![int("power_max", 150), int("stock_power_max", 100)], &car), Err(Refusal::Power));
    let old = vec![int("stock_year_max", 1979)];
    assert_eq!(enter(old.clone(), &car), Err(Refusal::Stock(Box::new(Refusal::Year))));
    // the car as bought is not known: refused
    assert_eq!(enter(old, &CAR), Err(Refusal::NotKnown("stock".into())));
    // a rule that the car as bought cannot have is not known
    for name in ["stock_tires", "stock_parts", "stock_tuning", "stock_tires_max", "stock_paint"] {
        let e = event(vec![p(name, Value::Text("dirt".into()))]);
        assert_eq!(unknown_rules(&e), [name]);
        assert_eq!(may_enter(&e, &[], Some(&car), &ok), Err(Refusal::BadRule(name.into())));
    }
}
