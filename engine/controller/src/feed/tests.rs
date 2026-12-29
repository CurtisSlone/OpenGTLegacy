use super::*;

/// A source whose slots a test sets.
struct Fake(Arc<Mutex<[Option<PadSnapshot>; 4]>>);

impl PadSource for Fake {
    fn read(&self, i: usize) -> Option<PadSnapshot> {
        self.0.lock().unwrap()[i]
    }

    fn error(&self) -> Option<String> {
        None
    }
}

fn pressed(a: bool) -> PadSnapshot {
    PadSnapshot {
        a,
        ..Default::default()
    }
}

/// Waits (up to 2 s) until `f` holds.
fn until(f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() && t.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_slot_gives_the_states_since_the_last_take_ending_with_now() {
    let mut s = Slot::default();
    let mut ch = Vec::new();
    assert_eq!(s.take(&mut ch), Taken::Unknown);
    let t = Instant::now();
    s.read(None, t);
    assert_eq!(s.take(&mut ch), Taken::Empty);
    // a press and release between two takes: both, then the state now once
    s.read(Some(pressed(false)), t);
    s.read(Some(pressed(true)), t);
    s.read(Some(pressed(true)), t);
    s.read(Some(pressed(false)), t);
    assert_eq!(
        s.take(&mut ch),
        Taken::States(vec![pressed(false), pressed(true), pressed(false)])
    );
    assert_eq!(ch.len(), 3, "three changes: connected, pressed, let go");
    // nothing read since: the state now alone
    assert_eq!(s.take(&mut ch), Taken::States(vec![pressed(false)]));
    // pulled out
    s.read(None, t);
    assert_eq!(s.take(&mut ch), Taken::Empty);
}

#[test]
fn the_pad_thread_reads_a_press_between_two_takes() {
    let slots = Arc::new(Mutex::new([None; 4]));
    let mut f = PadFeed::start_with(Box::new(Fake(slots.clone())));
    assert!(f.threaded() && f.error().is_none());
    let mut ch = Vec::new();
    until(|| f.shared.slots()[0].checked);
    assert_eq!(f.take(0, &mut ch), Taken::Empty);
    slots.lock().unwrap()[1] = Some(pressed(false));
    // slot 1 is empty for the pad thread until its next check (at most EMPTY_EVERY)
    until(|| f.shared.slots()[1].now.is_some());
    assert_eq!(f.take(1, &mut ch), Taken::States(vec![pressed(false)]));
    slots.lock().unwrap()[1] = Some(pressed(true));
    until(|| f.shared.slots()[1].now == Some(pressed(true)));
    slots.lock().unwrap()[1] = Some(pressed(false));
    until(|| f.shared.slots()[1].now == Some(pressed(false)));
    // (a read between the last take and the press gives the state from before it once more, first)
    let Taken::States(mut got) = f.take(1, &mut ch) else { panic!("the slot has a controller") };
    if got.len() == 3 {
        assert_eq!(got.remove(0), pressed(false));
    }
    assert_eq!(got, [pressed(true), pressed(false)]);
    assert!(f.read_ns() > 0);
}

/// Slot 0's controller, and what its motors were told.
struct Shaking(Arc<Mutex<(bool, Vec<Motors>)>>);

impl PadSource for Shaking {
    fn read(&self, i: usize) -> Option<PadSnapshot> {
        (i == 0 && self.0.lock().unwrap().0).then(PadSnapshot::default)
    }
    fn error(&self) -> Option<String> {
        None
    }
    fn shake(&self, i: usize, m: Motors) -> bool {
        assert_eq!(i, 0, "only a slot with a controller is told");
        self.0.lock().unwrap().1.push(m);
        true
    }
    fn shakes(&self, i: usize) -> Option<bool> {
        (i == 0).then_some(true)
    }
}

const ON: Motors = Motors { strong: 80, weak: 255 };

#[test]
fn motors_rest_when_the_game_falls_silent_and_at_the_end() {
    let c = Arc::new(Mutex::new((true, Vec::new())));
    let told = || c.lock().unwrap().1.clone();
    let mut f = PadFeed::start_with(Box::new(Shaking(c.clone())));
    until(|| f.shakes()[0].is_some());
    assert_eq!(f.shakes(), [Some(true), None, None, None]);
    assert!(told().is_empty(), "nothing to say to one that rests");
    f.shake([ON; 4]);
    until(|| !told().is_empty());
    assert_eq!(told(), [ON]);
    // not a word more from the game
    until(|| told().len() == 2);
    assert_eq!(told(), [ON, Motors::OFF]);
    f.shake([ON; 4]);
    until(|| told().len() == 3);
    drop(f);
    assert_eq!(told(), [ON, Motors::OFF, ON, Motors::OFF]);
}

#[test]
fn one_pulled_out_while_it_shakes_rests_when_it_is_back() {
    let c = Arc::new(Mutex::new((true, Vec::new())));
    let mut f = PadFeed::start_with(Box::new(Shaking(c.clone())));
    f.shake([ON; 4]);
    until(|| !c.lock().unwrap().1.is_empty());
    c.lock().unwrap().0 = false;
    until(|| f.shared.slots()[0].now.is_none());
    f.shake([Motors::OFF; 4]);
    c.lock().unwrap().0 = true;
    until(|| c.lock().unwrap().1.len() == 2);
    assert_eq!(c.lock().unwrap().1, [ON, Motors::OFF]);
}

#[test]
fn no_source_reads_nothing_and_starts_no_thread() {
    struct None_;
    impl PadSource for None_ {
        fn read(&self, _: usize) -> Option<PadSnapshot> {
            None
        }
        fn error(&self) -> Option<String> {
            Some("no XInput".into())
        }
    }
    let mut f = PadFeed::start_with(Box::new(None_));
    assert!(!f.threaded());
    assert_eq!(f.error(), Some("no XInput"));
    f.poll();
    assert_eq!(f.take(0, &mut Vec::new()), Taken::Empty);
}
