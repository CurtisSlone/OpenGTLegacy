use super::*;
use crate::record::{Recording, replay};
use crate::tests::support::LAYOUT;
use crate::{GameCommand, GameState, Session};
use engine_controller::PadSnapshot;
use engine_controller::feed::PadSource;
use input::{MenuAction, Source};
use menu::Layout;

/// Controllers a test sets.
struct Fake(Arc<Mutex<[Option<PadSnapshot>; 4]>>);

impl PadSource for Fake {
    fn read(&self, i: usize) -> Option<PadSnapshot> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)[i]
    }

    fn error(&self) -> Option<String> {
        None
    }
}

fn game(roots: Vec<std::path::PathBuf>) -> Game {
    let session = Session {
        roots,
        titles: Vec::new(),
        skip_title: true,
        controls: Default::default(),
        ..Default::default()
    };
    let layout = Layout::from_json(LAYOUT).unwrap();
    Game::new(session, layout)
}

/// Runs `drive` against a sim started over `g` at `pace` with a recording in `dir` (input pushed from this
/// thread while the sim thread ticks, a fake controller), then checks every tick came once and in order and that
/// the recording replays EXACT. Returns the ticks and the last snapshot's state.
fn threaded_run(
    g: Game,
    pace: Pace,
    dir: &std::path::Path,
    drive: impl FnOnce(&mut Sim, &Mutex<[Option<PadSnapshot>; 4]>),
) -> (u64, GameState) {
    let rec = crate::record::Recorder::create(dir, &g.session, LAYOUT, &[]).unwrap();
    let path = rec.path().to_path_buf();
    let slots = Arc::new(Mutex::new([None; 4]));
    let pads = PadFeed::start_with(Box::new(Fake(slots.clone())));
    let mut sim = Sim::start(
        g,
        Some(rec),
        pads,
        Vec::new(),
        TickInput::default(),
        pace,
        Box::new(|| {}),
    );
    assert!(sim.threaded() && sim.pads_threaded(), "{:?}", sim.note());
    drive(&mut sim, &slots);
    sim.stop().unwrap();
    // every tick once, in order
    let mut ticks = Vec::new();
    let mut last = None;
    while let Ok(Some(m)) = sim.next() {
        if let FromSim::Ticked(t) = m {
            ticks.push(t.snapshot.tick);
            last = Some(t.snapshot.state);
        }
    }
    assert!(!ticks.is_empty());
    assert!(ticks.windows(2).all(|w| w[1] == w[0] + 1), "{ticks:?}");
    assert_eq!(ticks[0], 1);
    let r = Recording::read(&path).unwrap();
    assert_eq!(r.ticks(), *ticks.last().unwrap());
    let layout = Layout::from_json(&std::fs::read_to_string(&r.layout).unwrap()).unwrap();
    let rep = replay(&r, Game::new(r.session(None), layout), &mut []);
    assert!(rep.exact(), "{:?}", rep.diverged);
    (*ticks.last().unwrap(), last.unwrap_or(GameState::Menu))
}

/// `ms` of a window's loop: an ask for the ticks due every 4 ms (`Free`: the sim needs none).
fn wait(sim: &mut Sim, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        sim.kick(KICK_WAIT);
        std::thread::sleep(Duration::from_millis(4).min(end.saturating_duration_since(Instant::now())));
    }
}

fn started(pace: Pace) -> Sim {
    Sim::start(
        game(Vec::new()),
        None,
        PadFeed::start_with(Box::new(Fake(Arc::new(Mutex::new([None; 4]))))),
        Vec::new(),
        TickInput::default(),
        pace,
        Box::new(|| {}),
    )
}

fn count(sim: &Sim) -> usize {
    let mut n = 0;
    while let Ok(Some(_)) = sim.next() {
        n += 1;
    }
    n
}

/// The menu driven from another thread (keys, the mouse, a controller) while the sim thread ticks, at both
/// paces: the ticks come in order and the recording replays EXACT.
#[test]
fn menu_input_from_the_window_thread_replays_exact() {
    for pace in [Pace::Aligned, Pace::Free] {
        let dir = std::env::temp_dir().join(format!("gtl-sim-menu-{pace:?}-{}", std::process::id()));
        let (n, state) = threaded_run(game(Vec::new()), pace, &dir, |sim, pads| {
            let now = || Some(Instant::now());
            wait(sim, 150);
            for k in 0..6 {
                sim.push(
                    InputItem::Action(MenuAction::Move(input::Dir::Down), Source::Keyboard),
                    now(),
                );
                wait(sim, 37 + k * 11);
            }
            pads.lock().unwrap()[0] = Some(PadSnapshot::default());
            wait(sim, 700);
            for _ in 0..3 {
                pads.lock().unwrap()[0] = Some(PadSnapshot {
                    down: true,
                    ..Default::default()
                });
                wait(sim, 20);
                pads.lock().unwrap()[0] = Some(PadSnapshot::default());
                wait(sim, 45);
            }
            sim.push(
                InputItem::Action(MenuAction::PointerMove { x: 300.0, y: 200.0 }, Source::Mouse),
                now(),
            );
            sim.push(InputItem::Command(GameCommand::Note("threaded".into(), 1.0)), None);
            wait(sim, 200);
        });
        assert!(n >= 30, "{pace:?}: {n} ticks");
        assert_eq!(state, GameState::Menu);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// `Aligned`: no tick runs until the window asks (or a tick is STALL overdue); an ask is answered with the
/// ticks due.
#[test]
fn aligned_ticks_run_when_asked_or_when_the_window_stalls() {
    // a busy machine can stretch the 80 ms past STALL, or keep the sim thread from an answer in KICK_WAIT: such a
    // try says nothing and is made again
    let mut tries = 0;
    let mut sim = loop {
        let start = std::time::Instant::now();
        let mut sim = started(Pace::Aligned);
        std::thread::sleep(Duration::from_millis(80));
        let early = count(&sim);
        let waited = sim.kick(KICK_WAIT);
        let mut ticks = Vec::new();
        while let Ok(Some(FromSim::Ticked(t))) = sim.next() {
            ticks.push(t.snapshot.tick);
        }
        let took = start.elapsed();
        tries += 1;
        if early == 0 && ticks == [1, 2] {
            break sim;
        }
        let busy = took > Duration::from_millis(95) || waited >= KICK_WAIT;
        assert!(busy && tries < 20, "{early} ticks before an ask, then {ticks:?}; try {tries}: {took:?}, {waited:?}");
        sim.stop().unwrap();
    };
    // no asks: the sim goes on by itself once a tick is STALL overdue
    std::thread::sleep(STALL * 2);
    let n = count(&sim);
    assert!(n >= 3, "{n} ticks while the window stalled");
    sim.stop().unwrap();
}

/// The hold: no tick runs while held; they go on when let go.
#[test]
fn held_ticks_wait() {
    for pace in [Pace::Aligned, Pace::Free] {
        let mut sim = started(pace);
        wait(&mut sim, 100);
        sim.hold(true);
        wait(&mut sim, 10);
        let _ = count(&sim);
        wait(&mut sim, 250);
        assert_eq!(count(&sim), 0, "{pace:?}: no tick while held");
        sim.hold(false);
        wait(&mut sim, 200);
        assert!(count(&sim) >= 3, "{pace:?}");
        sim.stop().unwrap();
    }
}

/// A free drive through the sim thread (GT2 installed): drive, throttle, pause, Quit race; the recording
/// replays EXACT.
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_threaded_free_drive_replays_exact() {
    let gt2 = std::env::var_os("GT2_INSTALLED")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol/gt2")
        });
    let dir = std::env::temp_dir().join(format!("gtl-sim-drive-{}", std::process::id()));
    let key = |sim: &Sim, k, down| sim.push(InputItem::Key(k, down), Some(Instant::now()));
    let menu = |sim: &Sim, a| sim.push(InputItem::Action(a, Source::Keyboard), Some(Instant::now()));
    let (n, state) = threaded_run(game(vec![gt2]), Pace::Aligned, &dir, |sim, _| {
        sim.push(
            InputItem::Command(GameCommand::Drive(Box::new(crate::DriveRequest::parse(&["-", "59"]).unwrap()))),
            None,
        );
        wait(sim, 5000);
        key(sim, crate::DriveKey::Throttle, true);
        wait(sim, 1500);
        key(sim, crate::DriveKey::Left, true);
        wait(sim, 400);
        key(sim, crate::DriveKey::Left, false);
        key(sim, crate::DriveKey::Throttle, false);
        menu(sim, input::key_action(input::MenuKey::Escape));
        wait(sim, 300);
        menu(sim, MenuAction::Move(input::Dir::Up));
        wait(sim, 200);
        menu(sim, input::key_action(input::MenuKey::Enter));
        wait(sim, 800);
    });
    println!("threaded free drive: {n} ticks, ended in {state:?}, replays EXACT");
    assert!(n > 150, "{n} ticks");
    let _ = std::fs::remove_dir_all(&dir);
}
