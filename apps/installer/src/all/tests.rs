use super::*;

/// The disk as the tests have it: the program can be stopped before any of its steps (each file deleted is one), after
/// which nothing more happens, and a file can be held open, which on Windows keeps it and the folders it is in as they are.
pub(super) mod disk {
    use std::cell::{Cell, RefCell};
    use std::io::{Error, ErrorKind, Result};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    thread_local! {
        /// The steps left until the stop (None: it is not stopped), and the file held open.
        static LEFT: Cell<Option<u32>> = const { Cell::new(None) };
        static HELD: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    /// From now on: `steps` steps, then the stop; the file `held` open. (Only the unix tests drive the stops.)
    #[cfg(unix)]
    pub fn now(steps: Option<u32>, held: Option<&Path>) {
        LEFT.set(steps);
        HELD.set(held.map(Path::to_path_buf));
    }

    /// Whether it was stopped.
    pub fn stopped() -> bool {
        LEFT.get() == Some(0)
    }

    fn step(moved: &Path) -> Result<()> {
        if stopped() {
            return Err(Error::other("stopped"));
        }
        if HELD.with_borrow(|h| h.as_ref().is_some_and(|h| h.exists() && h.starts_with(moved))) {
            return Err(Error::from(ErrorKind::PermissionDenied));
        }
        LEFT.set(LEFT.get().map(|n| n - 1));
        Ok(())
    }

    pub fn patience(most: Duration) -> Duration {
        let wait = LEFT.get().is_none() && HELD.with_borrow(Option::is_none);
        if wait { most } else { Duration::ZERO }
    }

    pub fn rename(from: &Path, to: &Path) -> Result<()> {
        std::fs::metadata(from)?;
        step(from)?;
        std::fs::rename(from, to)
    }

    pub fn remove_file(f: &Path) -> Result<()> {
        std::fs::metadata(f)?;
        step(f)?;
        std::fs::remove_file(f)
    }

    /// The folders first: the volume is gone before the mark is, as on Windows.
    pub fn remove_dir_all(dir: &Path) -> Result<()> {
        let mut all = std::fs::read_dir(dir)?.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>>>()?;
        all.sort_by_key(|p| (!p.is_dir(), p.clone()));
        for p in all {
            if p.is_dir() { remove_dir_all(&p)? } else { remove_file(&p)? }
        }
        step(dir)?;
        std::fs::remove_dir(dir)
    }
}

/// The files of a title's volume.
const FILES: [&str; 3] = ["cars.ovf", "catalog.ovf", "x"];

/// What title `t`'s folder holds, with every one of its files there: what [`whole`] wrote.
fn held(content: &Path, t: &str) -> Option<String> {
    let dir = content.join(t).join(t);
    let all = FILES.map(|f| std::fs::read_to_string(dir.join(f)).unwrap_or_default());
    (!all[0].is_empty() && all.iter().all(|a| *a == all[0])).then(|| all[0].trim().to_string())
}

/// A finished install in folder `root`, of files that all say `what`.
fn whole(root: &Path, t: &str, what: &str) {
    title(root, t, what, true);
    FILES.iter().for_each(|f| std::fs::write(root.join(t).join(f), what).unwrap());
}

/// What a test does to the installs.
#[cfg(unix)]
type Work<'a> = &'a dyn Fn() -> Result<(), String>;

/// The folders beside the titles' own.
fn left(content: &Path) -> Vec<String> {
    let names = std::fs::read_dir(content).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned());
    names.filter(|n| [".new", ".old", ".add", ".gone"].iter().any(|x| n.ends_with(x))).collect()
}

/// Stopped at any step of a change, of an install and of the game's start, or with any file held open, the next start
/// finds an install with every file in it: the one that was there, the one that waited or the new one; and nothing is
/// left over.
#[cfg(unix)]
#[test]
fn a_stop_at_any_step_leaves_an_install_that_is_whole() {
    // (writes the files of the folder named last, or of the second word for an install)
    let sh = "case \"$2\" in edition) for to in \"$@\"; do :; done; t=$7;; *) to=$1; t=$3;; esac; mkdir -p \"$to/$t\"; \
                  for f in cars.ovf catalog.ovf x; do echo made > \"$to/$t/$f\"; done; \
                  case \"$2\" in edition) cp \"$1/installed.txt\" \"$to\";; esac";
    let fake = Program { file: "/bin/sh".into(), first: vec!["-c".into(), sh.into()] };
    let how = Run { threads: 1, say: Say::Lines, watch: false, again: true };
    let d = folder("stops");
    for (t, _) in TITLES {
        let change_it = || change(&d, &Change { title: t, what: What::Add("m.iso".into(), mod_name(t, Path::new("m.iso"))) }, how, &fake);
        let install_it = || run(&d, &[Pick { title: t, image: "i.iso".into() }], how, &fake);
        let start = || settle(&d).iter().all(|l| l.ends_with("in place")).then_some(()).ok_or_else(String::new);
        let work: [(&str, Work<'_>); 3] = [("change", &change_it), ("install", &install_it), ("start", &start)];
        for (what, work) in work {
            for waits in [false, true] {
                let ready = || {
                    disk::now(None, None);
                    for e in std::fs::read_dir(&d).unwrap() {
                        let p = e.unwrap().path();
                        let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
                    }
                    if t != "gt2" {
                        whole(&d.join("gt2"), "gt2", "gt2");
                    }
                    whole(&d.join(t), t, "first");
                    if waits {
                        whole(&beside(&d, t, "new"), t, "waiting");
                    }
                };
                // whatever happened: the next start has a whole one, and the one after that finds nothing to do
                let next = |case: &str| {
                    disk::now(None, None);
                    assert!(settle(&d).iter().all(|l| l.ends_with("in place")), "{case}");
                    let is = held(&d, t).unwrap_or_else(|| panic!("{case}: not whole"));
                    assert!(is == "made" || is == if waits { "waiting" } else { "first" }, "{case}: {is}");
                    assert!(left(&d).is_empty(), "{case}: {:?}", left(&d));
                    assert!(matches!(state(&d, t), How::Installed(_)), "{case}");
                    is
                };
                let mut ends = std::collections::BTreeSet::new();
                for steps in 0.. {
                    let case = format!("{t} {what}, one waiting: {waits}, stopped after {steps} steps");
                    ready();
                    disk::now(Some(steps), None);
                    let done = work();
                    let stopped = disk::stopped();
                    let is = next(&case);
                    ends.insert(is.clone());
                    if !stopped {
                        assert!(done.is_ok() && (what == "start" || is == "made"), "{case}");
                        break;
                    }
                    assert!(steps < 60, "{case}");
                }
                assert!(what == "start" || ends.contains("made"), "{t} {what}: {ends:?}");
                for dir in [t.to_string(), format!("{t}.new")] {
                    for f in FILES.iter().map(|f| format!("{t}/{f}")).chain([MARK.to_string()]) {
                        ready();
                        let open = d.join(&dir).join(&f);
                        let case = format!("{t} {what}, one waiting: {waits}, {dir}/{f} held open");
                        disk::now(None, Some(&open));
                        let done = work();
                        // (a change that could not be made is said, one that was is there)
                        let is = next(&case);
                        assert!(what == "start" || done.is_ok() == (is == "made"), "{case}: {done:?}, {is}");
                    }
                }
            }
        }
    }
    disk::now(None, None);
    std::fs::remove_dir_all(&d).unwrap();
}

/// What a delete that was cut short leaves is never put in place; an install moved aside comes back when nothing took
/// its place.
#[test]
fn only_a_whole_install_is_put_in_place() {
    for (t, _) in TITLES {
        let d = folder(&format!("gone-{t}"));
        let [new, gone] = ["new", "gone"].map(|w| beside(&d, t, w));
        whole(&d.join(t), t, "good");
        // a waiting one without its mark
        whole(&new, t, "cut");
        std::fs::remove_file(new.join(MARK)).unwrap();
        assert!(settle(&d).is_empty());
        assert_eq!(held(&d, t).as_deref(), Some("good"));
        std::fs::remove_dir_all(&new).unwrap();
        // one moved aside, and nothing in its place
        whole(&gone, t, "waiting");
        assert_eq!(settle(&d).len(), 1);
        assert!(held(&d, t).as_deref() == Some("waiting") && left(&d).is_empty());
        // one moved aside beside the one that took its place
        whole(&gone, t, "older");
        whole(&new, t, "newer");
        assert_eq!(settle(&d).len(), 1);
        assert!(held(&d, t).as_deref() == Some("newer") && left(&d).is_empty());
        // one whose delete had begun
        whole(&gone, t, "cut");
        std::fs::remove_file(gone.join(MARK)).unwrap();
        assert!(settle(&d).is_empty());
        assert!(held(&d, t).as_deref() == Some("newer") && left(&d).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
}

/// The game as the installer.
fn game() -> Program {
    Program { file: "/x/game".into(), first: vec!["install".into()] }
}

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ovol-all-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A title's folder with a file saying `what`, finished or not.
fn title(root: &Path, t: &str, what: &str, done: bool) {
    std::fs::create_dir_all(root.join(t)).unwrap();
    std::fs::write(root.join(t).join("x"), what).unwrap();
    if done {
        std::fs::write(root.join(MARK), says(t, what)).unwrap();
    } else {
        std::fs::write(root.join(t).join("install.lock"), "").unwrap();
    }
}

/// Each disc's process is the installer again, not the game's window: the words before the arguments go along, and
/// the title is said.
#[test]
fn a_discs_process_starts_with_the_programs_words_and_the_title() {
    let words = |p: &Program, t: &str| -> Vec<String> {
        let to = format!("content/{t}.new");
        let c = disc_command(p, t, Path::new("a.cue"), Path::new(&to), Path::new("content/gt2"), 4);
        assert_eq!(c.get_program(), p.file.as_os_str());
        c.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    };
    let gt2 = ["install", "a.cue", "content/gt2.new", "as", "gt2", "threads", "4", "watch"];
    assert_eq!(words(&game(), "gt2"), gt2);
    let alone = Program { file: "/x/ovol-install".into(), first: Vec::new() };
    let gt1 = ["a.cue", "content/gt1.new", "as", "gt1", "threads", "4", "watch", "gt2", "content/gt2"];
    assert_eq!(words(&alone, "gt1"), gt1);
    assert_eq!((game().name(), alone.name()), ("game install".into(), "ovol-install".into()));
}

#[test]
fn each_title_has_its_own_version() {
    let mut v: Vec<String> = TITLES.iter().map(|t| version(t.0)).collect();
    assert!(v.iter().all(|x| x.starts_with(&version("gt2"))));
    v.sort();
    v.dedup();
    assert_eq!(v.len(), 4);
}

#[test]
fn a_bin_goes_with_its_cue_and_folders_are_looked_in() {
    let d = folder("images");
    let sub = d.join("a game");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("x.cue"), "FILE \"x (track 1).bin\" BINARY\n").unwrap();
    for f in ["x (track 1).bin", "y.bin", "notes.txt"] {
        std::fs::write(sub.join(f), "").unwrap();
    }
    std::fs::write(d.join("z.ISO"), "").unwrap();
    let names: Vec<String> =
        images(&d).unwrap().iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["x.cue", "y.bin", "z.ISO"]);
    std::fs::remove_dir_all(&d).unwrap();
}

/// The title is what the argument says, in the order of the installs, whatever the file is called.
#[test]
fn a_pick_is_a_title_and_a_file() {
    let args: Vec<String> = ["content", "gt1=/r/GT2 = x.cue", "report", "gt2=/r/a.iso"].map(String::from).to_vec();
    let p = picks(&args);
    assert_eq!(p[0], Pick { title: "gt2", image: "/r/a.iso".into() });
    assert_eq!(p[1], Pick { title: "gt1", image: "/r/GT2 = x.cue".into() });
    assert_eq!(p.len(), 2);
    let d = folder("picks");
    let how = Run { threads: 1, say: Say::Person, watch: false, again: false };
    assert!(run(&d, &[], how, &game()).unwrap_err().starts_with("No file was chosen"));
    assert!(run(&d, &p[1..], how, &game()).unwrap_err().starts_with("Gran Turismo 2 is needed first"));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_title_says_how_it_is() {
    let d = folder("state");
    let root = d.join("gt1");
    assert_eq!(state(&d, "gt1"), How::Missing);
    std::fs::create_dir_all(root.join("gt1")).unwrap();
    assert_eq!(state(&d, "gt1"), How::Installed(None), "put there some other way");
    std::fs::write(root.join(MARK), says("gt1", "my\tgame.cue")).unwrap();
    assert_eq!(state(&d, "gt1"), How::Installed(Some("my game.cue".into())));
    // (the marks of before: a disc's identity instead of the file)
    std::fs::write(root.join(MARK), format!("disc X#1\nversion {}\n", version("gt1"))).unwrap();
    assert_eq!(state(&d, "gt1"), How::Installed(None));
    std::fs::write(root.join(MARK), "file a\nversion 1\n").unwrap();
    assert_eq!(state(&d, "gt1"), How::Outdated(Some("a".into())));
    std::fs::write(root.join("gt1").join("install.lock"), "").unwrap();
    assert_eq!(state(&d, "gt1"), How::Missing);
    assert_eq!(field("a\tb\r\nc"), "a b c");
    std::fs::remove_dir_all(&d).unwrap();
}

/// A finished install beside the old one takes its place; an unfinished one goes; a stop in the middle of the change
/// leaves one of the two.
#[test]
fn the_old_install_stays_until_the_new_one_is_whole() {
    let d = folder("settle");
    let x = |t: &str| std::fs::read_to_string(d.join(t).join(t).join("x")).unwrap_or_default();
    title(&d.join("gt1"), "gt1", "old", true);
    title(&d.join("gt1.new"), "gt1", "half", false);
    assert_eq!(state(&d, "gt1"), How::Installed(Some("old".into())));
    assert!(settle(&d).is_empty());
    assert!(x("gt1") == "old" && !d.join("gt1.new").exists());

    title(&d.join("gt1.new"), "gt1", "new", true);
    assert_eq!(state(&d, "gt1"), How::Installed(Some("new".into())), "told before it is in place");
    assert_eq!(newest(&d, "gt1"), d.join("gt1.new"));
    tidy(&d);
    assert_eq!(x("gt1"), "old", "only a start of the game changes them");
    assert_eq!(settle(&d).len(), 1);
    assert!(x("gt1") == "new" && !d.join("gt1.new").exists() && !d.join("gt1.old").exists());

    // stopped after the old one was moved away, with and without the new one there
    std::fs::rename(d.join("gt1"), d.join("gt1.old")).unwrap();
    settle(&d);
    assert_eq!(x("gt1"), "new");
    std::fs::rename(d.join("gt1"), d.join("gt1.old")).unwrap();
    title(&d.join("gt1.new"), "gt1", "newer", true);
    settle(&d);
    assert!(x("gt1") == "newer" && !d.join("gt1.old").exists());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn what_an_install_left_out_is_told() {
    let of = |l: &str| left_out(l);
    assert_eq!(of("L\tgt2\tmenu art: a.idx: not in this image").as_deref(), Some("menu art"));
    assert_eq!(of("N\tgt1\tevents and licenses: left out: 8008F544: no event").as_deref(), Some("events and licenses"));
    assert_eq!(of("N\tgt2\tcar a26ss: no car database row"), None);
    assert_eq!((of("W\tgt2\tcars/x.ovf\t3\t100"), of("")), (None, None));
}

#[test]
fn a_change_is_a_title_and_a_mod() {
    let of = |a: &[&str]| Change::of(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let add = of(&["gt4", "add", "/r/Gran Turismo 4 Spec II (Pt-Br).iso", "threads", "4"]).unwrap();
    let What::Add(image, ed) = &add.what else { panic!("{add:?}") };
    assert_eq!((add.title, ed.tag.as_str(), ed.label.as_str()), ("gt4", "specii", "Spec II"));
    assert!(image.ends_with("Gran Turismo 4 Spec II (Pt-Br).iso"));
    let words = |c: &Change| -> Vec<String> {
        let c = c.command(&game(), Path::new("c/gt4"), Path::new("c/gt4.add"), Path::new("c/gt2"), 4);
        c.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    };
    let file = "/r/Gran Turismo 4 Spec II (Pt-Br).iso";
    let want = ["install", file, "c/gt4", "edition", "specii", "label", "Spec II", "as", "gt4", "threads", "4", "watch", "gt2", "c/gt2", "to", "c/gt4.add"];
    assert_eq!(words(&add), want);
    let out = of(&["gt2", "remove", "aspec", "report"]).unwrap();
    assert_eq!(out, Change { title: "gt2", what: What::Remove("aspec".into()) });
    assert_eq!(words(&out), ["install", "remove", "c/gt4", "gt2", "aspec", "watch", "to", "c/gt4.add"]);
    let named = of(&["gt2", "add", "x.cue", "label", "My Mod 2.1"]).unwrap();
    assert!(matches!(&named.what, What::Add(_, e) if e.label == "My Mod 2.1" && e.tag == "mymod21"));
    for bad in [&["gt5", "add", "x"][..], &["gt4", "add"], &["gt4", "sell", "x"], &[]] {
        assert!(of(bad).is_err(), "{bad:?}");
    }
}

/// A mod goes into a copy beside the installed title, which waits for the game's next start; a failure leaves all as
/// it was; a title that is not there is said first.
#[cfg(unix)]
#[test]
fn a_mod_is_made_beside_the_install() {
    let d = folder("mod");
    // (the last word is the folder the copy is made in)
    let sh = "for to in \"$@\"; do :; done; echo 'P\tgt4\t1\t2'; mkdir -p \"$to/gt4\"; echo \"$0\" > \"$to/gt4/x\"; cp \"$1/installed.txt\" \"$to\" 2>/dev/null; echo 'A\tgt4\tedition x\t7\tcars added\t2\tcourses added'; case \"$0\" in *bad*) echo 'it broke'; exit 1;; esac";
    let fake = Program { file: "/bin/sh".into(), first: vec!["-c".into(), sh.into()] };
    let add = |f: &str| Change { title: "gt4", what: What::Add(f.into(), mod_name("gt4", Path::new(f))) };
    let how = Run { threads: 1, say: Say::Lines, watch: false, again: false };
    assert!(change(&d, &add("a.iso"), how, &fake).unwrap_err().starts_with("Gran Turismo 4 is needed first"));
    title(&d.join("gt4"), "gt4", "stock", true);
    let x = |t: &str| std::fs::read_to_string(d.join(t).join("gt4/x")).unwrap_or_default();
    assert_eq!(change(&d, &add("bad.iso"), how, &fake).unwrap_err(), "it broke");
    assert!(x("gt4") == "stock" && !d.join("gt4.add").exists() && !d.join("gt4.new").exists());
    change(&d, &add("a.iso"), how, &fake).unwrap();
    assert!(x("gt4") == "stock" && x("gt4.new") == "a.iso\n" && !d.join("gt4.add").exists());
    assert_eq!(state(&d, "gt4"), How::Installed(Some("stock".into())), "still from its own disc");
    // the next one is made from the waiting copy, and takes its place
    change(&d, &add("b.iso"), how, &fake).unwrap();
    assert_eq!(x("gt4.new"), "b.iso\n");
    assert_eq!(settle(&d).len(), 1);
    assert!(x("gt4") == "b.iso\n" && !d.join("gt4.new").exists());
    // an install with no mark of its own takes a mod too
    std::fs::remove_file(d.join("gt4").join(MARK)).unwrap();
    change(&d, &add("c.iso"), how, &fake).unwrap();
    assert_eq!((settle(&d).len(), x("gt4").as_str()), (1, "c.iso\n"));
    assert_eq!(state(&d, "gt4"), How::Installed(None));
    // a copy that was not finished goes
    std::fs::create_dir_all(d.join("gt4.add/gt4")).unwrap();
    tidy(&d);
    assert!(!d.join("gt4.add").exists());
    std::fs::remove_dir_all(&d).unwrap();
}

/// Runs with a shell script as the program: what it is told, a failure that leaves the old install, a new one that
/// waits while the game runs.
#[cfg(unix)]
#[test]
fn a_wrong_file_leaves_the_old_install() {
    let d = folder("run");
    let sh = "case \"$0\" in *bad*) echo 'W\tone'; echo \"Gran Turismo's files are not in this image\"; exit 1;; *kill*) kill -9 $$;; esac\nmkdir -p \"$1/$3\"; echo \"$0 $2 $3\" > \"$1/$3/x\"; echo 'I\tsome cars are missing'; case \"$0\" in *part*) exit 4;; esac";
    let fake = Program { file: "/bin/sh".into(), first: vec!["-c".into(), sh.into()] };
    let pick = |t: &'static str, f: &str| [Pick { title: t, image: f.into() }];
    let how = Run { threads: 1, say: Say::Lines, watch: false, again: false };
    let x = |t: &str| std::fs::read_to_string(d.join(t).join(t.split('.').next().unwrap()).join("x")).unwrap_or_default();
    run(&d, &pick("gt2", "two.iso"), how, &fake).unwrap();
    assert_eq!(x("gt2"), "two.iso as gt2\n", "put in place at once: there was none");
    let e = run(&d, &pick("gt1", "bad.iso"), how, &fake).unwrap_err();
    assert!(e.starts_with("Not installed: Gran Turismo."));
    assert!(!d.join("gt1").exists() && !d.join("gt1.new").exists() && d.join("install-gt1.log").is_file());
    run(&d, &pick("gt1", "part.iso"), how, &fake).unwrap();
    assert_eq!(state(&d, "gt1"), How::Installed(Some("part.iso".into())));
    for bad in ["bad.iso", "kill.iso"] {
        assert!(run(&d, &pick("gt2", bad), how, &fake).is_err());
        assert!(x("gt2") == "two.iso as gt2\n" && !d.join("gt2.new").exists());
    }
    // the same file again: left as it is, unless it was asked for; then it waits for the game's next start
    run(&d, &pick("gt2", "two.iso"), how, &fake).unwrap();
    assert!(!d.join("gt2.new").exists());
    run(&d, &pick("gt2", "two.iso"), Run { again: true, ..how }, &fake).unwrap();
    assert!(d.join("gt2").exists() && x("gt2.new") == "two.iso as gt2\n");
    // the others are made beside the newest GT2, and by hand it changes at once
    run(&d, &pick("gt2", "three.iso"), Run { say: Say::Person, ..how }, &fake).unwrap();
    assert!(x("gt2") == "three.iso as gt2\n" && !d.join("gt2.new").exists());
    std::fs::remove_dir_all(&d).unwrap();
}
