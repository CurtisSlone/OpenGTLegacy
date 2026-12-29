use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};

use engine_audio::{DeviceError, Opening};
use game::snapshot::RaceShot;
use game::{GameState, RaceStep};

use super::*;

/// What the next device asked for is: none, or an unheard one whose ends the test holds.
type Ends = (Receiver<Command>, Sender<DeviceError>);
thread_local! {
    static NEXT: RefCell<Vec<Result<Output, String>>> = const { RefCell::new(Vec::new()) };
}

fn opener() -> Opening {
    let (tx, rx) = channel();
    let next = NEXT.with(|n| n.borrow_mut().pop()).unwrap_or_else(|| Err("no device".into()));
    assert!(tx.send(next).is_ok());
    rx
}

fn a_device() -> Ends {
    let (out, heard, errors) = Output::unheard();
    NEXT.with(|n| n.borrow_mut().push(Ok(out)));
    (heard, errors)
}

fn sound() -> Sound {
    sound_of(Race::new(Reading::LIVE, Listen::default()))
}

fn sound_of(race: Race) -> Sound {
    let reverb = audio::reverb::boot(&[] as &[PathBuf]).0;
    Sound::new(opener, reverb, None, &Host { menu_volume: 50, ..Host::default() }, race)
}

/// A snapshot of a race in `state` whose car has no recordings of its own.
fn racing(state: GameState) -> Snapshot {
    let layout = menu::Layout::from_json(include_str!("../../../../assets/menu/gt-menu-v2.json")).unwrap();
    let mut s = game::Game::new(Default::default(), layout).snapshot().clone();
    let mut r = RaceShot::default();
    r.sound.car = true;
    r.sound.rpm = 4000.0;
    s.race = Some(r);
    s.state = state;
    s
}

fn starts(heard: &Receiver<Command>) -> usize {
    heard.try_iter().filter(|c| matches!(c, Command::Start { .. })).count()
}

const DRIVING: GameState = GameState::Race(RaceStep::Racing);

#[test]
fn nothing_is_heard_on_the_loading_page_or_on_results() {
    let (heard, _errors) = a_device();
    let mut s = sound();
    s.snapshot(&racing(DRIVING), false);
    assert_eq!(starts(&heard), 0, "the picture is loading");
    s.snapshot(&racing(DRIVING), true);
    assert_eq!(starts(&heard), 1);
    s.snapshot(&racing(GameState::Results), true);
    let last: Vec<Command> = heard.try_iter().collect();
    assert!(matches!(last.as_slice(), [Command::Stop { .. }]), "{last:?}");
}

#[test]
fn a_device_that_went_away_is_looked_for_again_and_told_everything() {
    let (heard, errors) = a_device();
    let mut s = sound();
    s.snapshot(&racing(DRIVING), true);
    assert_eq!(starts(&heard), 1);
    // a glitch is not the end of the stream
    let say = |ended| errors.send(DeviceError { text: "x".into(), ended }).unwrap();
    say(false);
    s.snapshot(&racing(DRIVING), true);
    assert!(s.out.is_some());
    // pulled, and no other device there: asked again after a while
    say(true);
    s.snapshot(&racing(DRIVING), true);
    assert!(s.out.is_none() && s.opening.is_none());
    let (heard, _errors) = a_device();
    s.snapshot(&racing(DRIVING), true);
    assert!(s.out.is_none(), "not before the wait is over");
    s.retry = Instant::now();
    s.snapshot(&racing(DRIVING), true);
    let got: Vec<Command> = heard.try_iter().collect();
    assert!(
        matches!(got.as_slice(), [Command::Master(m), Command::Reverb(Some(_)), Command::Start { .. }] if *m == 0.8),
        "{got:?}"
    );
}

/// The window's way with real recordings: they come from the worker while the race runs, a pause silences the
/// rivals and the race's end lets them go.
#[test]
#[ignore = "needs GT2 and GT4 installs with sounds (SOUND_INSTALLS, default ~/.cache/gt-legacy/ovol)"]
fn a_rival_is_heard_once_its_recordings_came() {
    rivals_heard(false);
    rivals_heard(true);
}

/// `gt2`: GT2 is installed too, so the rival with no recordings has its engine.
fn rivals_heard(gt2: bool) {
    use game::heard::{CarHeard, Ear};
    use game::race::FieldCar;
    let base = std::env::var_os("SOUND_INSTALLS").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol")
    });
    let (heard, _errors) = a_device();
    let roots = if gt2 { vec![base.join("gt2")] } else { Vec::new() };
    let mut s = sound_of(Race::load(&roots, Reading::LIVE, Listen::default(), &mut |_| ()));
    let mut shot = racing(DRIVING);
    let r = shot.race.as_mut().unwrap();
    let rival = |id: &str| FieldCar { id: id.into(), root: base.join("gt4"), ..FieldCar::default() };
    // (the second has no recordings)
    r.key.draw.field = vec![rival("gt4-mits0008"), rival("gt4-hond0020")];
    r.heard.cars = vec![CarHeard { sound: r.sound, place: [0.0, 0.0, -8.0], ..CarHeard::default() }; 3];
    r.heard.cars[0].player = true;
    r.heard.ears = vec![Ear { right: [1.0, 0.0, 0.0], ..Ear::default() }];
    // (the player's own car is none)
    let block = |v: usize| audio::split::of(v).map(|c| c.1).filter(|k| *k > 0);
    let voices = |heard: &Receiver<Command>| -> Vec<Option<usize>> {
        let started = |c| if let Command::Start { voice, .. } = c { Some(block(voice)) } else { None };
        heard.try_iter().filter_map(started).collect()
    };
    s.snapshot(&shot, true);
    assert!(voices(&heard).iter().all(Option::is_none), "the player's alone: nobody waits for the others");
    let end = Instant::now() + Duration::from_secs(20);
    let mut got = Vec::new();
    let rivals = if gt2 { vec![Some(1), Some(2)] } else { vec![Some(1)] };
    while !rivals.iter().all(|r| got.contains(r)) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
        s.snapshot(&shot, true);
        got.extend(voices(&heard));
    }
    assert!(got.iter().all(|v| rivals.contains(v)), "{got:?}");
    assert!(rivals.iter().all(|r| got.contains(r)), "{got:?}");
    shot.race.as_mut().unwrap().hud.paused = true;
    s.snapshot(&shot, true);
    let stopped = |c: &Command| matches!(c, Command::Stop { voice } if block(*voice) == Some(1));
    assert!(heard.try_iter().filter(stopped).count() >= 2);
    shot.race.as_mut().unwrap().hud.paused = false;
    s.snapshot(&shot, true);
    assert!(voices(&heard).contains(&Some(1)), "heard again");
    s.snapshot(&racing(GameState::Results), true);
    assert!(heard.try_iter().filter(stopped).count() >= 2);
    assert_eq!(s.race.kept().0, 0);
}
