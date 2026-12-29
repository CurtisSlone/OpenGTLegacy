use super::*;
use crate::payout::pick;
use ovol::models::records::event::{Param, Rewards};

fn award(condition: Vec<(&str, Value)>, cars: &[&str]) -> Award {
    let pick = if cars.len() > 1 { "random_one" } else { "all" };
    let prize = |c: &&str| Prize { car: (*c).into(), condition: "complete".into(), pick: pick.into() };
    Award {
        id: "gt4-award-x".into(),
        names: Vec::new(),
        condition: condition.into_iter().map(|(n, value)| Param { name: n.into(), value }).collect(),
        rewards: Rewards { prizes: cars.iter().map(prize).collect(), ..Rewards::default() },
        rows: Vec::new(),
    }
}

fn set(cars: &[&str]) -> Award {
    let l = ["a", "b", "c"].map(|e| Value::Text(e.into()));
    award(vec![("events", Value::List(l.into())), ("requires_place", Value::Int(1))], cars)
}

#[test]
fn the_car_comes_with_the_last_race_won_and_once() {
    let a = set(&["x"]);
    let n = |wins: [u32; 3], given: &[String]| {
        due(&a, &|e| wins[usize::from(e.as_bytes()[0] - b'a')], given).unwrap().len()
    };
    assert_eq!(n([0, 0, 0], &[]), 0);
    assert_eq!(n([4, 1, 0], &[]), 0, "one race not won");
    assert_eq!(n([1, 1, 1], &[]), 1);
    assert_eq!(n([2, 2, 2], &["x".into()]), 0);
}

#[test]
fn a_pool_gives_each_car_once_a_time_the_set_is_won() {
    let a = set(&["w", "x", "y", "z"]);
    let mut given: Vec<String> = Vec::new();
    for (won, draw) in [(1, 7), (2, 0), (3, 5), (4, 2), (5, 1)] {
        for _ in 0..2 {
            let d = due(&a, &|_| won, &given).unwrap();
            given.extend(pick(&d, draw).unwrap().iter().map(|p| p.car.clone()));
            assert_eq!(given.len(), won.min(4) as usize, "one a time");
        }
    }
    given.sort();
    assert_eq!(given, ["w", "x", "y", "z"]);
}

#[test]
fn a_condition_not_known_gives_nothing() {
    let wins = |_: &str| 9;
    let list = || Value::List(vec![Value::Text("a".into())]);
    let one = Value::Int(1);
    for (c, why) in [
        (vec![("share_pct", Value::Int(50))], Bad::Share),
        (vec![("events", list()), ("requires_place", Value::Int(3))], Bad::Condition("requires_place".into())),
        (vec![("events", list()), ("requires_place", one.clone()), ("fans", one)], Bad::Condition("fans".into())),
        (vec![("events", list())], Bad::Condition("events".into())),
        (Vec::new(), Bad::Condition("events".into())),
    ] {
        assert_eq!(due(&award(c, &["x"]), &wins, &[]), Err(why));
    }
    // a set of no races is never won
    let none = award(vec![("events", Value::List(Vec::new())), ("requires_place", Value::Int(1))], &["x"]);
    assert!(due(&none, &wins, &[]).unwrap().is_empty());
}
