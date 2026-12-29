use super::*;
use ovol::models::records::event::{Param, Prize, Rewards};
use ovol::models::records::value::Value;

fn draws(seed: u64) -> impl Fn(&str) -> u64 {
    move |w| {
        let h = w.bytes().fold(seed ^ 0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        let z = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn event(id: &str, kind: EventKind, rule: Option<&str>, cars: usize) -> Event {
    let rule = rule.map(|n| Param { name: n.into(), value: Value::Int(300) });
    let car = Prize { car: "x".into(), condition: "win".into(), pick: "all".into() };
    Event {
        id: id.into(),
        names: Vec::new(),
        kind,
        group: None,
        order: 0,
        races: Vec::new(),
        license: None,
        requires: Vec::new(),
        rules: rule.into_iter().collect(),
        rewards: Rewards { prizes: vec![car; cars], ..Rewards::default() },
        params: Vec::new(),
        rows: Vec::new(),
    }
}

fn win<'a>(event: &'a Event, tier: Tier, number: u32, given: &'a [String]) -> Win<'a> {
    Win { event, tier, number, given, car: false }
}

/// The parts of `n` careers' win `w`.
fn many(w: &Win<'_>, offers: &[(&'static str, u8)], n: u64) -> Vec<Option<Won>> {
    let one = |s| of_win(w, &|_| Some(Tier::One), &Career { offers, owned: &[], today: Today::default(), draw: &draws(s) });
    (0..n).map(one).collect()
}

#[test]
fn tiers_go_by_the_license_and_the_features_by_kind() {
    let race = event("e", EventKind::Race, None, 0);
    assert_eq!(Tier::of(&race, &[]), Tier::One);
    assert_eq!([0, 1, 2, 3, 4, 5].map(Tier::of_license), [Tier::One, Tier::Two, Tier::Two, Tier::Three, Tier::Four, Tier::Four]);
    assert_eq!(Tier::of(&event("e", EventKind::Endurance, None, 2), &[]), Tier::Feature);
    assert_eq!(Tier::of(&event("e", EventKind::Series, None, 4), &[]), Tier::Feature);
    assert_eq!(Tier::of(&event("e", EventKind::Series, None, 0), &[]), Tier::One);
}

#[test]
fn the_first_win_and_every_fifth_are_sure_and_the_others_by_chance() {
    let (none, had) = (Vec::new(), vec![FIRST.to_string()]);
    let e = event("e", EventKind::Race, None, 0);
    for (tier, grade) in [(Tier::One, Grade::Tuned), (Tier::Two, Grade::Tuned), (Tier::Four, Grade::Works)] {
        let first = many(&win(&e, tier, 1, &none), &[], 300);
        assert!(first.iter().all(|w| w.as_ref().is_some_and(|w| w.make.grade() == grade && w.keep.as_deref() == Some(FIRST))));
    }
    for (tier, chance) in [(Tier::One, 0.10), (Tier::Two, 0.15), (Tier::Three, 0.20), (Tier::Four, 0.25)] {
        let later: Vec<Won> = many(&win(&e, tier, 2, &had), &[], 4000).into_iter().flatten().collect();
        assert!((later.len() as f64 / 4000.0 - chance).abs() < 0.03, "{tier:?} {}", later.len());
        let fifth: Vec<Won> = many(&win(&e, tier, 5, &had), &[], 2000).into_iter().flatten().collect();
        assert_eq!(fifth.len(), 2000);
        let works = fifth.iter().filter(|w| w.make.grade() == Grade::Works).count() as f64 / 2000.0;
        assert!((works - tier.works() as f64 / 100.0).abs() < 0.04, "{tier:?} {works}");
        assert!(fifth.iter().all(|w| w.keep.is_none() && w.stage <= tier.top_stage()));
    }
}

#[test]
fn a_win_with_a_car_gives_no_part_but_a_feature_gives_both() {
    let e = event("e", EventKind::Race, None, 1);
    let w = Win { car: true, ..win(&e, Tier::Four, 1, &[]) };
    assert!(many(&w, &[], 200).iter().all(Option::is_none));
    let e = event("e", EventKind::Endurance, None, 2);
    let w = Win { car: true, ..win(&e, Tier::Feature, 1, &[]) };
    assert!(many(&w, &[], 200).iter().all(|w| w.as_ref().is_some_and(|w| w.make.grade() == Grade::Works)));
}

#[test]
fn a_part_is_one_the_car_is_offered_and_leans_to_the_event() {
    let offers = [("muffler", 1), ("muffler", 2), ("clutch", 1), ("suspension", 1), ("asc", 1)];
    let e = event("e", EventKind::Race, Some("drivetrain"), 0);
    let all: Vec<Won> = many(&win(&e, Tier::One, 1, &[]), &offers, 2000).into_iter().flatten().collect();
    assert_eq!(all.len(), 2000);
    assert!(all.iter().all(|w| offers.contains(&(w.kind, w.stage)) && w.stage == 1));
    let clutch = all.iter().filter(|w| w.kind == "clutch").count() as f64 / 2000.0;
    assert!((clutch - 0.6).abs() < 0.05, "three of five: {clutch}");
    // nothing it could have on: no part
    assert!(many(&win(&e, Tier::One, 1, &[]), &[("asc", 1)], 1)[0].is_none());
}

#[test]
fn a_quick_400_m_gives_its_piece_once() {
    let (id, within) = kit::of_run400().unwrap();
    assert!(of_run400(within + 1, &|_| false).is_none());
    let won = of_run400(within, &|_| false).unwrap();
    assert_eq!((won.make.kit, won.keep.as_deref()), (Some(id), Some(&*id.word())));
    assert!(of_run400(within, &|w| w == id.word()).is_none());
}

#[test]
fn only_rallies_give_dirt_tires() {
    let offers = [("tires", 1), ("tires", 6), ("tires", 7)];
    let of = |e: &Event, tier| -> Vec<u8> {
        let mut v: Vec<u8> = many(&win(e, tier, 1, &[]), &offers, 200).into_iter().flatten().map(|w| w.stage).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    assert_eq!(of(&event("e", EventKind::Rally, Some("tires"), 0), Tier::One), [7]);
    assert_eq!(of(&event("e", EventKind::Rally, None, 0), Tier::One), [1], "a rally on a paved course");
    assert_eq!(of(&event("e", EventKind::Race, None, 0), Tier::Four), [1, 6]);
    assert_eq!(of(&event("e", EventKind::Race, None, 0), Tier::One), [1]);
}

#[test]
fn a_kit_s_home_gives_its_piece_once_for_sure_then_any_new_one_by_chance() {
    let e = event("gt2-event-htc0003", EventKind::Race, None, 1);
    let home = kit::at_home(&e.id).unwrap();
    // beside the prize car too
    let w = Win { car: true, ..win(&e, Tier::Two, 1, &[]) };
    assert!(many(&w, &[], 50).iter().all(|w| {
        w.as_ref().is_some_and(|w| w.make.kit == Some(home) && w.keep == Some(home.word()))
    }));
    let had = vec![home.word()];
    let w = win(&e, Tier::Two, 2, &had);
    let tier_of = |id: &str| Some(if id == e.id || id.contains("4wd") { Tier::Two } else { Tier::Four });
    let makes: Vec<Make> = kit::pieces().filter_map(|(id, ..)| id.make()).collect();
    let again = |owned: &[(&str, u8, &Make)]| -> Vec<PieceId> {
        let one = |s| of_win(&w, &tier_of, &Career { offers: &[], owned, today: Today::default(), draw: &draws(s) });
        (0..4000).filter_map(one).filter_map(|w| w.make.kit).collect()
    };
    let got = again(&[]);
    assert!((got.len() as f64 / 4000.0 - 0.25).abs() < 0.03, "{}", got.len());
    let kinds: std::collections::BTreeSet<PieceId> = got.into_iter().collect();
    assert_eq!(kinds.len(), 9, "the six stock pieces, its own, the 4WD one and the 0-400 m run's");
    // all of those but one owned: that one
    let last = *kinds.iter().next_back().unwrap();
    let own: Vec<(&str, u8, &Make)> = makes.iter().filter(|m| m.kit != Some(last)).map(|m| ("", 0, m)).collect();
    assert!(again(&own).iter().all(|id| *id == last));
    // and all owned: any of them
    let own: Vec<(&str, u8, &Make)> = makes.iter().map(|m| ("", 0, m)).collect();
    assert!(again(&own).iter().collect::<std::collections::BTreeSet<_>>().len() == 9);
}

#[test]
fn a_part_like_an_owned_one_is_drawn_once_more() {
    let offers = [("brakes", 1), ("clutch", 1)];
    let e = event("e", EventKind::Race, None, 0);
    let w = win(&e, Tier::One, 1, &[]);
    let makes: Vec<Make> = table::brands_of("brakes", Grade::Tuned, false).filter_map(|b| super::super::roll(b, "brakes", 1, &draws(1))).collect();
    let owned: Vec<(&str, u8, &Make)> = makes.iter().map(|m| ("brakes", 1, m)).collect();
    let share = |owned: &[(&str, u8, &Make)]| {
        let one = |s| of_win(&w, &|_| None, &Career { offers: &offers, owned, today: Today::default(), draw: &draws(s) });
        (0..2000).filter_map(one).filter(|w| w.kind == "brakes").count() as f64 / 2000.0
    };
    assert!((share(&[]) - 0.5).abs() < 0.04 && (share(&owned) - 0.25).abs() < 0.04);
}

#[test]
fn an_engine_part_is_one_of_today_s_vendors_and_never_a_cheap_one() {
    let offers = [("na_tune", 1), ("clutch", 1)];
    let e = event("e", EventKind::Race, None, 0);
    let w = win(&e, Tier::Two, 1, &[]);
    let of = |today| -> Vec<Make> {
        let one = |s| of_win(&w, &|_| None, &Career { offers: &offers, owned: &[], today, draw: &draws(s) });
        (0..400).filter_map(one).filter(|w| w.kind == "na_tune").map(|w| w.make).collect()
    };
    let brands = |v: &[Make]| v.iter().map(|m| m.brand.clone()).collect::<std::collections::BTreeSet<_>>().len();
    let (was, now) = (of(Today::default()), of(Today { vendors: true, makers: false }));
    assert_eq!((brands(&was), brands(&now)), (1, 4));
    assert!(was.iter().all(|m| m.generation == 1) && now.iter().all(|m| m.generation == 2));
    assert!(now.iter().all(|m| m.grade() == Grade::Tuned));
}

#[test]
fn a_license_gives_two_parts_once_each() {
    let d = draws(3);
    let c = Career { offers: &[], owned: &[], today: Today::default(), draw: &d };
    assert!(of_license(0, false, false, &[], &c).is_empty());
    let both = of_license(5, true, true, &[], &c);
    let grades: Vec<Grade> = both.iter().map(|w| w.make.grade()).collect();
    assert_eq!(grades, [Grade::Tuned, Grade::Works]);
    let kept: Vec<String> = both.into_iter().filter_map(|w| w.keep).collect();
    assert_eq!(kept, [PASSED, SILVER]);
    assert!(of_license(5, true, true, &kept, &c).is_empty());
    assert_eq!(of_license(5, true, true, &kept[..1], &c).len(), 1);
}
