use super::*;
use std::sync::Arc;

const UP: PadSnapshot = PadSnapshot {
    up: false, down: false, left: false, right: false, a: false, b: false, lb: false, rb: false, start: false, lx: 0, ly: 0,
    x: false, y: false, lt: 0, rt: 0, back: false, l3: false, r3: false, rx: 0, ry: 0,
};
const A: PadSnapshot = PadSnapshot { a: true, ..UP };
const X0: Who = Who::XInput(0);
const X1: Who = Who::XInput(1);
const P1: Who = Who::Sony(1);
const P2: Who = Who::Sony(2);

struct Run(Places, Instant, u64, Vec<String>);

impl Run {
    fn new() -> Run {
        Run(Places::default(), Instant::now(), 0, Vec::new())
    }
    /// The state `ms` later.
    fn at(&mut self, ms: u64, there: &[(Who, PadSnapshot)]) -> Vec<Who> {
        self.2 += ms;
        let said = &mut self.3;
        let s = self.0.step(there, self.1 + Duration::from_millis(self.2), &mut |l| said.push(l));
        s.into_iter().flatten().collect()
    }
}

#[test]
fn one_kind_alone_is_as_it_was() {
    let mut r = Run::new();
    // XInput's keep their own slots
    r.0.step(&[(Who::XInput(2), UP), (X0, UP)], r.1, &mut |_| ());
    assert_eq!(r.0.slots, [Some(X0), None, Some(Who::XInput(2)), None]);
    assert_eq!(r.at(1, &[(Who::XInput(2), UP)]), [Who::XInput(2)]);
    assert_eq!(r.0.slots[2], Some(Who::XInput(2)));
    // Sony's are there at once
    let mut r = Run::new();
    assert_eq!(r.at(0, &[(P1, UP), (P2, UP)]), [P1, P2]);
    assert_eq!(r.at(5, &[(P2, UP)]), [P2]);
    assert_eq!(r.0.slots[1], Some(P2), "the other keeps its slot");
    assert!(r.3.is_empty());
}

#[test]
fn a_copy_never_shows_twice() {
    let mut r = Run::new();
    assert_eq!(r.at(0, &[(X0, UP), (P1, UP)]), [X0], "Sony's waits for its first press");
    assert_eq!(r.at(500, &[(X0, UP), (P1, A)]), [X0]);
    assert_eq!(r.at(6, &[(X0, A), (P1, A)]), [X0]);
    for k in 0..200 {
        let s = if k % 2 == 0 { UP } else { A };
        assert_eq!(r.at(300, &[(X0, s), (P1, s)]), [X0]);
    }
    assert_eq!(r.3.len(), 1);
    // the copy's press first, and both in one step
    for first in [[(X0, A), (P1, UP)], [(X0, A), (P1, A)]] {
        let mut r = Run::new();
        r.at(0, &[(X0, UP), (P1, UP)]);
        r.at(9, &first);
        assert_eq!(r.at(9, &[(X0, A), (P1, A)]), [X0]);
        assert_eq!(r.at(900, &[(X0, A), (P1, A)]), [X0]);
    }
}

#[test]
fn a_copy_that_comes_later_takes_the_slot_over() {
    let mut r = Run::new();
    assert_eq!(r.at(0, &[(P2, UP), (P1, UP)]), [P2, P1]);
    // DS4Windows starts: its controller is not shown until it is pressed, and then in place of the other
    assert_eq!(r.at(1, &[(P2, UP), (P1, UP), (X0, UP)]), [P2, P1]);
    assert_eq!(r.at(1, &[(P2, UP), (P1, A), (X0, UP)]), [P2, P1]);
    assert_eq!(r.at(4, &[(P2, UP), (P1, A), (X0, A)]), [P2, X0]);
    // it stops again: the DualSense is back
    assert_eq!(r.at(900, &[(P2, UP), (P1, A)]), [P2, P1]);
}

#[test]
fn two_controllers_are_two_after_the_first_press() {
    for pressed in [[(X0, A), (P1, UP)], [(X0, UP), (P1, A)]] {
        let mut r = Run::new();
        assert_eq!(r.at(0, &[(X0, UP), (P1, UP)]), [X0]);
        assert_eq!(r.at(10, &pressed), [X0]);
        assert_eq!(r.at(100, &pressed), [X0]);
        assert_eq!(r.at(1, &pressed), [X0, P1]);
        // and pressed together they stay two
        r.at(50, &[(X0, UP), (P1, UP)]);
        assert_eq!(r.at(50, &[(X0, A), (P1, A)]), [X0, P1]);
    }
}

#[test]
fn two_taken_for_one_are_two_after_three_presses() {
    let mut r = Run::new();
    r.at(0, &[(X0, UP), (P1, UP)]);
    assert_eq!(r.at(10, &[(X0, A), (P1, A)]), [X0]);
    for k in 0..3 {
        assert_eq!(r.at(200, &[(X0, UP), (P1, UP)]), [X0], "{k}");
        r.at(200, &[(X0, UP), (P1, A)]);
    }
    assert_eq!(r.at(200, &[(X0, UP), (P1, A)]), [X0, P1]);
}

#[test]
fn two_copied_controllers_find_their_own() {
    let mut r = Run::new();
    let all = |a, b, c, d| [(X0, a), (X1, b), (P1, c), (P2, d)];
    assert_eq!(r.at(0, &all(UP, UP, UP, UP)), [X0, X1]);
    // (the first DualSense is XInput's second)
    r.at(10, &all(UP, UP, A, UP));
    r.at(5, &all(UP, A, A, UP));
    assert_eq!(r.at(300, &all(UP, UP, UP, UP)), [X0, X1]);
    r.at(10, &all(A, UP, UP, A));
    assert_eq!(r.at(300, &all(UP, UP, UP, UP)), [X0, X1]);
}

#[test]
fn a_fifth_waits_for_a_slot() {
    let five: Vec<(Who, PadSnapshot)> = (1..=5).map(|n| (Who::Sony(n), UP)).collect();
    let mut r = Run::new();
    assert_eq!(r.at(0, &five).len(), 4);
    assert_eq!(r.at(1, &five[1..]), [Who::Sony(5), P2, Who::Sony(3), Who::Sony(4)]);
}

#[derive(Default)]
struct Fakes {
    x: [Option<PadSnapshot>; 4],
    sony: Vec<(u32, PadSnapshot)>,
    told: Vec<(Who, Motors)>,
}
struct Fake(Arc<Mutex<Fakes>>);

impl PadSource for Fake {
    fn read(&self, i: usize) -> Option<PadSnapshot> {
        self.0.lock().unwrap().x[i]
    }
    fn error(&self) -> Option<String> {
        None
    }
    fn shake(&self, i: usize, m: Motors) -> bool {
        self.0.lock().unwrap().told.push((Who::XInput(i), m));
        true
    }
}

impl Sony for Fake {
    fn states(&self) -> Vec<(u32, PadSnapshot)> {
        self.0.lock().unwrap().sony.clone()
    }
    fn shake(&self, id: u32, m: Motors) {
        self.0.lock().unwrap().told.push((Who::Sony(id), m));
    }
}

#[test]
fn the_vibration_goes_where_the_slot_goes() {
    let f = Arc::new(Mutex::new(Fakes { sony: vec![(1, UP)], ..Default::default() }));
    let t = Together::new(Box::new(Fake(f.clone())), Box::new(Fake(f.clone())), |_| {});
    let on = Motors { strong: 50, weak: 0 };
    assert_eq!(t.read(0), Some(UP));
    assert_eq!(t.read(1), None);
    assert!(t.shake(0, on) && !t.shake(1, on));
    assert_eq!((t.shakes(0), t.shakes(1)), (Some(true), None));
    assert_eq!(std::mem::take(&mut f.lock().unwrap().told), [(P1, on)]);
    // the same controller through XInput: the DualSense is left at rest, the other goes on
    // (slot 4 was not looked at yet, so it is seen at once)
    f.lock().unwrap().x[3] = Some(UP);
    assert_eq!((t.read(3), t.read(0)), (None, Some(UP)));
    {
        let mut f = f.lock().unwrap();
        f.x[3] = Some(A);
        f.sony[0].1 = A;
    }
    t.read(3);
    assert_eq!(t.read(0), Some(A));
    assert_eq!(f.lock().unwrap().told, [(P1, Motors::OFF), (Who::XInput(3), on)]);
    // both gone
    f.lock().unwrap().x[3] = None;
    f.lock().unwrap().sony.clear();
    t.read(3);
    assert_eq!(t.read(0), None);
}
