use super::*;

#[test]
fn the_rivals_are_the_field_and_a_ghost_is_not() {
    let key = |id: &str| Some(((id.to_string(), PathBuf::new(), 5), false));
    let mut cars: Vec<Car> = ["gt2-a", "gt2-b", "gt2-c"].map(|id| Car { key: key(id), ..Car::default() }).into();
    cars[0].car.player = true;
    cars[2].ghost = true;
    let ids = |all| keys(&cars, all).into_iter().map(|k| k.map(|k| k.0.0)).collect::<Vec<_>>();
    assert_eq!(ids(false), [None, Some("gt2-b".to_string()), None]);
    assert_eq!(ids(true), [Some("gt2-a".to_string()), Some("gt2-b".to_string()), None]);
}

#[test]
fn a_rival_blows_off_once_and_is_never_heard_to_crash() {
    let mut c = Car::default();
    c.car.engine.blow_off = Some(0.5);
    c.car.engine.hit = Some(crate::Hit::default());
    let mut counts = Counts::default();
    let mut at = |blow_offs| {
        c.shots = crate::race::Shots { blow_offs, hits: blow_offs };
        input(&c, counts.news(Some(c.shots))).engine
    };
    // (the first tick only sets the counts)
    let got = [at(3), at(3), at(4), at(4)].map(|e| (e.blow_off, e.hit));
    assert_eq!(got, [(None, None), (None, None), (Some(0.5), None), (None, None)]);
}

/// Sixteen cars: the places go to the nearest, one a tick, and stay while the order does.
#[test]
fn the_nearest_cars_have_the_voices() {
    let mut p = Places::default();
    let turn = |p: &mut Places, cars: &[(usize, f64)]| {
        if let Some((place, car)) = p.next.take() {
            p.cars[place] = Some(car);
        }
        p.change(1, cars);
    };
    let mut cars: Vec<(usize, f64)> = (1..16).map(|k| (k, 10.0 * k as f64)).collect();
    (0..8).for_each(|_| turn(&mut p, &cars));
    let has = |p: &Places| {
        let mut v: Vec<usize> = p.cars.iter().flatten().copied().collect();
        v.sort_unstable();
        v
    };
    assert_eq!((has(&p), p.cars[0], p.next), (vec![1, 2, 3, 4, 5], None, None));
    // a car that comes by takes the farthest one's, after a tick of silence
    cars[14].1 = 5.0;
    turn(&mut p, &cars);
    assert_eq!((has(&p), p.next.map(|n| n.1)), (vec![1, 2, 3, 4], Some(15)));
    turn(&mut p, &cars);
    assert_eq!((has(&p), p.next), (vec![1, 2, 3, 4, 15], None));
}
