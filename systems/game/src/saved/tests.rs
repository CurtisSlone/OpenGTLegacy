use super::*;
use engine_storage::bytes::crc32;

impl SavedRace {
    /// The same with another state, for what a build of another day writes.
    pub(crate) fn with_state(&self, f: impl Fn(&[u8]) -> Vec<u8>) -> SavedRace {
        SavedRace { state: Arc::new(f(&self.state)), ..self.clone() }
    }
}

/// A saved race of no real one.
pub(crate) fn sample() -> SavedRace {
    let words = "gt4-fisco car gt4-x event gtl-event-end-x 77 field gt4-a:3+DH-MF2-0-2-5+DH-CP0-RG0-2-B,gt2-b";
    let mut request = DriveRequest::parse(&words.split(' ').collect::<Vec<_>>()).unwrap();
    let choice = profiles::choice(Level::Master);
    request.paint = Some(3);
    request.drivers = Some(Choice::Styles(drivers::parse("cb@65,90").unwrap()));
    request.league = Some(SetPhysics { league: Hall::LongRaces, level: Level::Master, choice: choice.clone() });
    request.kept = Some(Kept { physics: choice, driver: computer_driver::DRIVER, rubs: true, cars: Some(3) });
    SavedRace {
        hall: Hall::LongRaces,
        request,
        car: Some((4, "gt4-x".into())),
        top_speed: 87.3125,
        name: "Fuji 1000 km".into(),
        said: "Lap 84 of 225, 6th, 2:17:33".into(),
        lap: 84,
        tick: 0,
        state: Arc::new((0..=255).cycle().take(900).collect()),
    }
}

#[test]
fn it_comes_back_as_it_was() {
    let s = sample();
    let b = s.encode().unwrap().0;
    assert_eq!(SavedRace::decode(&b).unwrap(), s);
    // what may be missing
    let mut s = sample();
    s.request.paint = None;
    s.request.league = None;
    s.request.drivers = Some(Choice::Gt2);
    s.request.kept.as_mut().unwrap().physics = PhysicsChoice::classic();
    s.car = None;
    assert_eq!(SavedRace::decode(&s.encode().unwrap().0).unwrap(), s);
}

/// Cut anywhere, or with any byte changed, it is refused in words.
#[test]
fn a_damaged_one_is_refused() {
    let b = sample().encode().unwrap().0;
    for k in 0..b.len() {
        assert!(SavedRace::decode(&b[..k]).is_err(), "cut at {k}");
        let mut d = b.clone();
        d[k] ^= 0x41;
        // (the two spare bytes of the header say nothing)
        assert!(SavedRace::decode(&d).is_err() || (6..8).contains(&k), "byte {k}");
    }
    assert!(SavedRace::decode(b"GTLS").is_err() && SavedRace::decode(&[]).is_err());
    // (the checksum right, the contents not)
    for head in ["", "hall x\n", "hall events-long\nrequest gt4-fisco car gt4-x\n", "hall events-long\nrequest - event\n"] {
        let mut body = b"HEAD".to_vec();
        body.extend((head.len() as u32).to_le_bytes());
        body.extend(head.as_bytes());
        body.extend(*b"STAT\0\0\0\0");
        let mut f = b"GTLR\x01\0\0\0".to_vec();
        f.extend((body.len() as u32).to_le_bytes());
        f.extend(&body);
        f.extend(crc32(&body).to_le_bytes());
        assert!(SavedRace::decode(&f).is_err(), "{head:?}");
    }
}

#[test]
fn a_file_that_cannot_be_read_is_set_aside() {
    let d = std::env::temp_dir().join(format!("gtl-saved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = engine_storage::Store::new(&d);
    let two = |d: &Path| {
        let f = load(d, 2);
        (f.race, f.note)
    };
    assert_eq!(two(&d), (None, None), "none, and no word of it");
    forget(&s, &file_name(2)).unwrap();
    let b = sample().encode().unwrap().0;
    s.write("race-2.gtlr", &b).unwrap();
    assert_eq!(two(&d), (Some(sample()), None));
    // the backup stands in
    s.write("race-2.gtlr", b"cut").unwrap();
    let (got, said) = two(&d);
    assert!(got == Some(sample()) && said.is_some());
    assert_eq!(std::fs::read(d.join("race-2.gtlr.unread-1")).unwrap(), b"cut");
    // and with no good backup the career goes on without it
    std::fs::write(d.join("race-2.gtlr"), b"cut").unwrap();
    std::fs::write(d.join("race-2.gtlr.bak"), b"too").unwrap();
    let (got, said) = two(&d);
    assert!(got.is_none() && said.is_some());
    assert_eq!(two(&d), (None, None), "said once");
    s.write("race-2.gtlr", &b).unwrap();
    forget(&s, "race-2.gtlr").unwrap();
    assert!(!d.join("race-2.gtlr").exists());
    std::fs::remove_dir_all(&d).unwrap();
}

use crate::garage::{Garage, SaveBytes, SaveHealth, Writer, file};
use engine_core::Observer;

/// A save folder of its own with a career and its race in it, and its writer.
fn folder(what: &str) -> (PathBuf, Writer) {
    let d = std::env::temp_dir().join(format!("gtl-race-{what}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let store = engine_storage::Store::new(&d);
    store.write("career.gtls", &file::encode(&Garage::default())).unwrap();
    store.write("race.gtlr", &sample().encode().unwrap().0).unwrap();
    let health = SaveHealth::default();
    (d, Writer { store, file: "career.gtls".into(), log: |_| {}, health, race: RaceFile::Ours })
}

fn career(w: &mut Writer) {
    w.observe(&crate::GameEvent::Save(SaveBytes(file::encode(&Garage::default()))));
    assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)));
}

fn race(w: &mut Writer, s: Option<SavedRace>) {
    w.observe(&crate::GameEvent::SaveRace(s.map(Box::new)));
    assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)));
}

/// A race is taken away only once the career it paid is on the disk.
#[test]
fn a_failed_career_write_keeps_the_race() {
    let (d, mut w) = folder("career");
    std::fs::create_dir(d.join("career.gtls.tmp")).unwrap();
    career(&mut w);
    race(&mut w, None);
    assert!(w.health.failing() && load(&d, 1).race == Some(sample()), "it can still be gone on with");
    std::fs::remove_dir(d.join("career.gtls.tmp")).unwrap();
    career(&mut w);
    assert!(!w.health.failing() && !d.join("race.gtlr").exists(), "gone with the career's next write");
    std::fs::remove_dir_all(&d).unwrap();
}

/// A career that could not be written is written as the game or the career is left, and then the race it paid goes. One gone
/// back to its backup is not: what was owed it would undo that.
#[test]
fn an_owed_career_is_written_at_the_end() {
    use crate::garage::careers::{Desk, Op};
    let (d, mut w) = folder("owed");
    let wait = || assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)));
    let of = |credits: i64| {
        let mut g = Garage::default();
        g.progress.credits = credits;
        g
    };
    let credits = || file::decode(&std::fs::read(d.join("career.gtls")).unwrap()).unwrap().progress.credits;
    let save = |w: &mut Writer, c: i64| {
        w.observe(&crate::GameEvent::Save(SaveBytes(file::encode(&of(c)))));
        wait();
    };
    save(&mut w, 1);
    std::fs::create_dir(d.join("career.gtls.tmp")).unwrap();
    save(&mut w, 2);
    save(&mut w, 3);
    race(&mut w, None);
    assert!(w.health.failing() && credits() == 1 && d.join("race.gtlr").exists());
    std::fs::remove_dir(d.join("career.gtls.tmp")).unwrap();
    w.health.race_again();
    wait();
    assert!(!w.health.failing() && credits() == 3 && !d.join("race.gtlr").exists());
    // held for a moment only: written all the same
    std::fs::create_dir(d.join("career.gtls.tmp")).unwrap();
    let tmp = d.join("career.gtls.tmp");
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(120));
        std::fs::remove_dir(tmp).unwrap();
    });
    save(&mut w, 4);
    t.join().unwrap();
    assert!(!w.health.failing() && credits() == 4);
    // back to the backup while a save is owed
    std::fs::create_dir(d.join("career.gtls.tmp")).unwrap();
    save(&mut w, 5);
    std::fs::remove_dir(d.join("career.gtls.tmp")).unwrap();
    assert!(w.health.failing());
    let mut desk = Desk { dir: d.clone(), roots: vec![], running: 1, log: |_| {}, done: Default::default(), health: w.health.clone() };
    desk.observe(&crate::GameEvent::Career(Op::Revert(1)));
    w.health.race_again();
    wait();
    assert!(!w.health.failing() && credits() == 3, "{}", credits());
    std::fs::remove_dir_all(&d).unwrap();
}

/// A race file that cannot be deleted, or written, is tried again after the career's next write.
#[test]
fn a_held_race_file_is_tried_again() {
    let (d, mut w) = folder("held");
    // (a folder in its place: neither is possible)
    let held = |name: &str| {
        let _ = std::fs::remove_file(d.join(name));
        std::fs::create_dir(d.join(name)).unwrap();
    };
    held("race.gtlr");
    race(&mut w, None);
    assert!(w.health.failing());
    std::fs::remove_dir(d.join("race.gtlr")).unwrap();
    std::fs::write(d.join("race.gtlr"), sample().encode().unwrap().0).unwrap();
    career(&mut w);
    assert!(!w.health.failing() && !d.join("race.gtlr").exists());

    held("race.gtlr.tmp");
    let s = SavedRace { tick: 77, ..sample() };
    race(&mut w, Some(s));
    assert!(w.health.race_failing() && !w.health.race_written(77));
    std::fs::remove_dir(d.join("race.gtlr.tmp")).unwrap();
    career(&mut w);
    assert!(!w.health.race_failing() && w.health.race_written(77));
    assert_eq!(load(&d, 1).race, Some(sample()));
    // without a career's write: as the game or the career is left
    held("race.gtlr.tmp");
    race(&mut w, Some(SavedRace { tick: 78, ..sample() }));
    std::fs::remove_dir(d.join("race.gtlr.tmp")).unwrap();
    w.health.race_again();
    assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)));
    assert!(w.health.race_written(78));
    std::fs::remove_dir_all(&d).unwrap();
}

/// One held for a moment as the game starts is read a moment later, and one held for good is never written over.
#[cfg(unix)]
#[test]
fn a_race_held_at_the_start_is_not_lost() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
    let (d, mut w) = folder("start");
    let f = d.join("race.gtlr");
    mode(&f, 0);
    let late = f.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(120));
        std::fs::set_permissions(&late, std::fs::Permissions::from_mode(0o644)).unwrap();
    });
    assert_eq!(load(&d, 1), Found { race: Some(sample()), ..Found::default() });
    t.join().unwrap();
    // (a folder nothing can be renamed in)
    std::fs::write(&f, b"unread").unwrap();
    mode(&d, 0o555);
    let found = load(&d, 1);
    mode(&d, 0o755);
    assert!(found.race.is_none() && found.file == RaceFile::Locked && found.note.is_some());
    w.race = found.file;
    race(&mut w, Some(sample()));
    race(&mut w, None);
    assert_eq!(std::fs::read(&f).unwrap(), b"unread");
    std::fs::remove_dir_all(&d).unwrap();
}

/// A newer build's race stays where it is, and is moved aside, never written over, when another one is saved.
#[test]
fn a_newer_builds_race_stays() {
    let (d, mut w) = folder("newer");
    let mut s = sample();
    s.request.kept.as_mut().unwrap().driver = computer_driver::DRIVER + 1;
    let b = s.encode().unwrap().0;
    for _ in 0..2 {
        w.store.write("race.gtlr", &b).unwrap();
    }
    let found = load(&d, 1);
    assert!(found.race.is_none() && found.file == RaceFile::Newer);
    assert!(found.note.unwrap().contains("needs a newer version"));
    assert_eq!(std::fs::read(d.join("race.gtlr")).unwrap(), b);
    w.race = found.file;
    race(&mut w, None);
    assert_eq!(std::fs::read(d.join("race.gtlr")).unwrap(), b, "not its finish");
    for _ in 0..3 {
        race(&mut w, Some(sample()));
    }
    assert_eq!(load(&d, 1).race, Some(sample()));
    for k in [1, 2] {
        assert_eq!(std::fs::read(d.join(format!("race.gtlr.unread-{k}"))).unwrap(), b);
    }
    assert!(!d.join("race.gtlr.unread-3").exists());
    std::fs::remove_dir_all(&d).unwrap();
}

/// A career that cannot be read takes its race along out of the place the next one begins in.
#[test]
fn a_lost_careers_race_goes_aside_with_it() {
    let (d, _) = folder("lost");
    std::fs::write(d.join("career.gtls"), b"cut").unwrap();
    let (g, note) = crate::garage::load(&d, 1).unwrap();
    assert!(g.is_none() && note.unwrap().contains("race.gtlr.unread-1"));
    assert_eq!(load(&d, 1), Found::default());
    std::fs::remove_dir_all(&d).unwrap();
}
