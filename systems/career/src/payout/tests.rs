use super::*;
use ovol::models::records::event::Param;
use ovol::models::records::value::Value;

fn prize(car: &str, condition: &str, pick: &str) -> Prize {
    Prize {
        car: car.into(),
        condition: condition.into(),
        pick: pick.into(),
    }
}

fn event(kind: EventKind, rewards: Rewards) -> Event {
    Event {
        id: "gtl-event-test".into(),
        names: Vec::new(),
        kind,
        group: None,
        order: 0,
        races: Vec::new(),
        license: None,
        requires: Vec::new(),
        rules: Vec::new(),
        rewards,
        params: Vec::new(),
        rows: Vec::new(),
    }
}

fn rewards() -> Rewards {
    Rewards {
        credits_by_place: vec![50, 30, 20, 10, 5, 2],
        points_by_place: vec![8, 6, 4, 3, 2, 1],
        bonus: Some(1000),
        prizes: vec![
            prize("a", "win", "random_one"),
            prize("b", "win", "random_one"),
            prize("c", "series_win", "random_one"),
            prize("d", "place_2", "all"),
        ],
        params: vec![Param {
            name: "scale".into(),
            value: Value::Int(100),
        }],
        ..Default::default()
    }
}

#[test]
fn single_race() {
    let e = event(EventKind::Race, rewards());
    let p = payout(&e, Finish::Race { place: 1 }, &Rules::GT2);
    assert_eq!((p.credits, p.prize_total, p.points), (5000, 5000, 0));
    let cars: Vec<&str> = p.candidates.iter().map(|c| c.car.as_str()).collect();
    assert_eq!(cars, ["a", "b"]);
    assert_eq!(pick(&p.candidates, 0).unwrap()[0].car, "a");
    assert_eq!(pick(&p.candidates, 7).unwrap()[0].car, "b");
    let p = payout(&e, Finish::Race { place: 2 }, &Rules::GT2);
    assert_eq!(p.credits, 3000);
    assert_eq!(pick(&p.candidates, 9).unwrap()[0].car, "d");
    for place in [0, 7, 100] {
        let p = payout(&e, Finish::Race { place }, &Rules::GT2);
        assert_eq!((p.credits, p.candidates.len()), (0, 0), "place {place}");
    }
    assert_eq!(finish_of(&e, 3), Finish::Race { place: 3 });
}

#[test]
fn series() {
    let e = event(EventKind::Series, rewards());
    assert_eq!(finish_of(&e, 1), Finish::Round { place: 1 });
    let p = payout(&e, Finish::Round { place: 1 }, &Rules::GT2);
    assert_eq!((p.credits, p.prize_total, p.points, p.candidates.len()), (5000, 5000, 8, 0));
    let p = payout(&e, Finish::Series { standing: 1 }, &Rules::GT2);
    assert_eq!((p.credits, p.prize_total), (100_000, 0));
    assert_eq!(pick(&p.candidates, 123).unwrap()[0].car, "c");
    let p = payout(&e, Finish::Series { standing: 1 }, &Rules::OURS);
    assert_eq!((p.credits, p.prize_total), (100_000, 100_000));
    let p = payout(&e, Finish::Series { standing: 2 }, &Rules::GT2);
    assert_eq!((p.credits, p.candidates.len()), (0, 0));
}

#[test]
fn no_payment_is_above_the_limit() {
    let mut r = rewards();
    (r.credits_by_place[0], r.bonus) = (12_000, Some(30_000));
    let e = event(EventKind::Series, r);
    for (finish, gt2, ours) in [
        (Finish::Race { place: 1 }, 1_200_000, 500_000),
        (Finish::Round { place: 1 }, 1_200_000, 500_000),
        (Finish::Round { place: 2 }, 3_000, 3_000),
        (Finish::Series { standing: 1 }, 3_000_000, 500_000),
    ] {
        assert_eq!(payout(&e, finish, &Rules::GT2).credits, gt2, "{finish:?}");
        let p = payout(&e, finish, &Rules::OURS);
        assert_eq!((p.credits, p.prize_total), (ours, ours), "{finish:?}");
    }
}

#[test]
fn points_by_title() {
    let mut r = rewards();
    r.points_by_place = vec![10, 6, 4, 3, 2, 1];
    assert_eq!([1, 2, 7].map(|p| place_points(&r, p)), [10, 6, 0]);
    r.points_by_place.clear();
    assert_eq!([0, 1, 2, 6, 7].map(|p| place_points(&r, p)), [0, 8, 6, 1, 0], "no table: GT2's");
}

#[test]
fn unknown_pick_is_an_error() {
    let p = prize("a", "win", "choice");
    assert!(pick(&[&p], 0).is_err());
    assert_eq!(pick(&[], 5).unwrap().len(), 0);
}

#[test]
fn credits_and_standings() {
    assert_eq!(add_credits(99_990_000, 500_000, &Rules::GT2), 99_999_999);
    assert_eq!(add_credits(99_990_000, 500_000, &Rules::OURS), 100_490_000);
    assert_eq!(add_credits(10, -50, &Rules::OURS), 0);
    assert_eq!(standings(&[14, 14, 8, 6, 4, 2]), [0, 1, 2, 3, 4, 5]);
    assert_eq!(standings(&[13, 16, 13, 8, 10, 12]), [1, 0, 2, 5, 4, 3]);
    assert_eq!(standing_of(&[13, 16, 13, 8, 10, 12], 0), 2);
}

#[test]
fn license() {
    let l = License {
        id: "gtl-license-x".into(),
        names: Vec::new(),
        level: "X".into(),
        order: 0,
        requires: Vec::new(),
        tests: vec!["t0".into(), "t1".into()],
        rewards: Rewards {
            prizes: vec![prize("gold", "all_gold", "all"), prize("held", "pass", "all")],
            ..Default::default()
        },
        params: Vec::new(),
        rows: Vec::new(),
    };
    let cars = |b: &[Option<u32>], a: &[Option<u32>]| -> Vec<String> {
        license_prizes(&l, b, a).iter().map(|p| p.car.clone()).collect()
    };
    assert_eq!(cars(&[Some(0), None], &[Some(0), Some(2)]), ["held"]);
    assert_eq!(cars(&[Some(0), Some(2)], &[Some(0), Some(0)]), ["gold"]);
    assert_eq!(cars(&[Some(0), None], &[Some(0), Some(0)]), ["gold", "held"]);
    // already all gold: nothing again
    assert!(cars(&[Some(0), Some(0)], &[Some(0), Some(0)]).is_empty());
    assert!(cars(&[Some(0)], &[Some(0)]).is_empty());
    assert!(license_held(&[Some(3), Some(0)]) && !license_held(&[Some(3), None]) && !license_held(&[]));
}
