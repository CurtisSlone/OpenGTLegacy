use super::*;
use crate::garage::{Came, OwnedCar};
use crate::tests::support::quiet;

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gtl-careers-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn garage(name: Option<&str>, credits: i64) -> Garage {
    let mut g = Garage::test(&["gt2-a", "gt2-b"]);
    g.name = name.map(String::from);
    g.progress.credits = credits;
    g
}

fn all(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let rd = std::fs::read_dir(dir).unwrap().flatten();
    rd.map(|e| (e.file_name().into_string().unwrap(), std::fs::read(e.path()).unwrap())).collect()
}

#[test]
fn files_have_numbers_and_names() {
    assert_eq!([file_name(1), file_name(2)], ["career.gtls", "career-2.gtls"]);
    assert_eq!((slot_of("career.gtls"), slot_of("career-12.gtls")), (Some(1), Some(12)));
    for no in ["career-1.gtls", "career-02.gtls", "career.gtls.unread-1", "career-x.gtls", "ghosts.gtlg", "race.gtlr", "race-2.gtlr"] {
        assert_eq!(slot_of(no), None, "{no}");
    }
    assert_eq!(tidy_name("  A name\n "), Some("A name".into()));
    assert_eq!(tidy_name("   "), None);
    assert_eq!(tidy_name(&"x".repeat(60)).unwrap().len(), NAME_MOST);
}

#[test]
fn the_folder_is_read_and_the_list_goes_through_text() {
    let d = folder("scan");
    assert_eq!((scan(&d, &[], 1), last(&d), free_slot(&d)), (Careers { running: 1, list: vec![] }, 1, 1));
    let s = Store::new(&d);
    s.write("career.gtls", &file::encode(&garage(None, 5))).unwrap();
    s.write("career.gtls", &file::encode(&garage(None, 6))).unwrap();
    s.write("career-3.gtls", &file::encode(&garage(Some("Tab\there"), 7))).unwrap();
    std::fs::write(d.join("career-4.gtls"), b"not a save").unwrap();
    std::fs::write(d.join("career-5.gtls.bak"), file::encode(&garage(None, 9))).unwrap();
    let before = all(&d);
    let c = scan(&d, &[], 3);
    assert_eq!(c.list.iter().map(|c| c.slot).collect::<Vec<_>>(), [1, 3, 4, 5]);
    assert_eq!((c.next(), free_slot(&d)), (2, 2));
    assert_eq!((c.list[0].name(), c.list[0].save.good().unwrap().credits), ("Career 1".into(), 6));
    assert_eq!(c.list[0].backup.good().unwrap().credits, 5);
    assert_eq!((c.list[2].save.clone(), c.list[3].save.clone()), (Found::Unread, Found::Missing));
    assert!(c.runs() && !Careers { running: 4, ..c.clone() }.runs() && Careers { running: 5, ..c.clone() }.runs());
    let back = Careers::parse(&c.text()).unwrap();
    assert_eq!(back.list[1].name(), "Tab here");
    assert_eq!(Careers::parse(&back.text()).unwrap(), back);
    assert!(Careers::parse("").is_err() && Careers::parse("1\n2\tx").is_err());
    assert_eq!(all(&d), before, "only read");
    // which was played last
    assert_eq!(last(&d), 1, "no line: the first");
    remember(&d, 3).unwrap();
    assert_eq!(last(&d), 3);
    remember(&d, 9).unwrap();
    assert_eq!(last(&d), 1, "one that is gone");
    std::fs::remove_dir_all(&d).unwrap();
}

/// Each thing done changes the files it is about, and no other; nothing is written over.
#[test]
fn no_save_is_lost() {
    let d = folder("ops");
    let s = Store::new(&d);
    for k in [1, 2, 3] {
        s.write("career.gtls", &file::encode(&garage(None, k))).unwrap();
        s.write("career-2.gtls", &file::encode(&garage(Some("Two"), 10 * k))).unwrap();
    }
    std::fs::write(d.join("ghosts.gtlg"), b"ghosts").unwrap();
    // (the second has a race under way, the first has none)
    let race = saved::tests::sample().encode().unwrap().0;
    s.write("race-2.gtlr", &race).unwrap();
    std::fs::write(d.join("career.gtls.unread-1"), b"old").unwrap();
    let credits = |f: &str| file::decode(&std::fs::read(d.join(f)).unwrap()).unwrap().progress.credits;
    let start = all(&d);
    // a copy takes a free number; the others keep their bytes
    assert_eq!(Op::Copy(2).run(&d).unwrap(), Some("Copied as Two copy.".into()));
    let mut now = all(&d);
    let copy = now.remove("career-3.gtls").unwrap();
    assert_eq!(now.remove("race-3.gtlr"), Some(race), "its race goes along");
    assert_eq!(now, start);
    assert_eq!(file::decode(&copy).unwrap().name, Some("Two copy".into()));
    // a new name leaves the backup as it was
    Op::Rename(2, " Zwei ".into()).run(&d).unwrap();
    let now = all(&d);
    assert_eq!(file::decode(&now["career-2.gtls"]).unwrap().name, Some("Zwei".into()));
    assert_eq!(now["career-2.gtls.bak"], start["career-2.gtls.bak"]);
    // back to the backup, and back again
    Op::Revert(2).run(&d).unwrap();
    assert_eq!((credits("career-2.gtls"), credits("career-2.gtls.bak")), (20, 30));
    Op::Revert(2).run(&d).unwrap();
    assert_eq!((credits("career-2.gtls"), credits("career-2.gtls.bak")), (30, 20));
    // a save that cannot be read is kept under another name
    std::fs::write(d.join("career-2.gtls"), b"damaged").unwrap();
    assert!(Op::Copy(2).run(&d).is_err() && Op::Rename(2, "x".into()).run(&d).is_err());
    Op::Revert(2).run(&d).unwrap();
    assert_eq!((credits("career-2.gtls"), credits("career-2.gtls.bak")), (20, 20));
    assert_eq!(std::fs::read(d.join("career-2.gtls.unread-1")).unwrap(), b"damaged");
    // a backup that cannot be read changes nothing
    std::fs::write(d.join("career-3.gtls.bak"), b"damaged").unwrap();
    let before = all(&d);
    assert!(Op::Revert(3).run(&d).is_err());
    assert_eq!(all(&d), before);
    // deleting takes the one career and its backup
    Op::Delete(3).run(&d).unwrap();
    let mut left = before;
    left.remove("career-3.gtls");
    left.remove("career-3.gtls.bak");
    left.remove("race-3.gtlr");
    assert_eq!(all(&d), left);
    assert!(Op::Delete(3).run(&d).is_err(), "nothing there");
    // a race that is held keeps its career
    std::fs::create_dir_all(d.join("race-2.gtlr.bak/x")).unwrap();
    assert!(Op::Delete(2).run(&d).is_err());
    assert!(d.join("career-2.gtls").exists() && d.join("race-2.gtlr").exists());
    std::fs::remove_dir_all(d.join("race-2.gtlr.bak")).unwrap();
    assert_eq!(all(&d)["career.gtls"], start["career.gtls"]);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_new_career_and_another_one() {
    let d = folder("begin");
    let mut card = Garage::test(&["gt2-x"]);
    card.cars[0].came = Came::Imported;
    card.progress.credits = 777_777;
    let old = Session {
        store: Some(d.clone()),
        garage: garage(None, 5),
        imports: vec![crate::garage::Import { name: "card.mcd".into(), garage: card, credits: Some(777_777) }],
        careers: Some(scan(&d, &[], 1)),
        ..Session::default()
    };
    Store::new(&d).write("career.gtls", &file::encode(&old.garage)).unwrap();
    let first = std::fs::read(d.join("career.gtls")).unwrap();
    let leave = |next: Next, session: &Session| Leave { next, session: session.clone() };
    let new = Next::New { name: "Card".into(), import: Some(0) };
    let (s, at) = leave(new, &old).begin(true, Some(9), quiet);
    assert_eq!(at, Some(GameCommand::ShowPage("Buy Cars".into())));
    assert_eq!((s.garage.name.as_deref(), s.garage.cars.len()), (Some("Card"), 1));
    assert_eq!((s.garage.progress.credits, s.garage.events.seed), (10_000, 9), "the card gives cars only");
    assert_eq!(s.careers.as_ref().map(|c| (c.running, c.list.len())), Some((2, 2)));
    assert_eq!((last(&d), std::fs::read(d.join("career.gtls")).unwrap()), (2, first.clone()));
    assert_eq!(file::decode(&std::fs::read(d.join("career-2.gtls")).unwrap()).unwrap(), s.garage);
    // back to the first
    let (back, at) = leave(Next::Load(1), &s).begin(true, None, quiet);
    assert_eq!((back.garage.clone(), at, last(&d)), (old.garage.clone(), None, 1));
    // one that is not there, one that could not be saved: the old one goes on
    let (same, _) = leave(Next::Load(7), &back).begin(true, None, quiet);
    assert!(same.garage == back.garage && same.notice.is_some() && same.careers.unwrap().running == 1);
    let mut unsaved = back;
    unsaved.garage.cars.push(OwnedCar::stock("gt2-z", Came::Bought));
    let (same, _) = leave(Next::Load(2), &unsaved).begin(false, None, quiet);
    assert!(same.garage == unsaved.garage && same.notice.unwrap().contains("could not be saved"));
    assert_eq!(std::fs::read(d.join("career.gtls")).unwrap(), first);
    // a race left behind in the new career's place, and held: no career is made that would have it
    std::fs::create_dir(d.join("race-3.gtlr")).unwrap();
    let new = || Next::New { name: "Third".into(), import: None };
    let (same, _) = leave(new(), &unsaved).begin(true, None, quiet);
    assert!(same.garage == unsaved.garage && same.notice.unwrap().contains("could not be saved"));
    assert!(!d.join("career-3.gtls").exists());
    std::fs::remove_dir(d.join("race-3.gtlr")).unwrap();
    std::fs::write(d.join("race-3.gtlr"), b"old").unwrap();
    let (s, _) = leave(new(), &unsaved).begin(true, None, quiet);
    assert_eq!((s.garage.name.as_deref(), s.saved.is_none()), (Some("Third"), true));
    assert!(!d.join("race-3.gtlr").exists());
    std::fs::remove_dir_all(&d).unwrap();
}
