use super::*;
use game::library::State;
use std::os::unix::fs::PermissionsExt;

/// A stand-in for the installer: GT2 is installed, a `bad` file fails, another GT1 goes on until told.
const FAKE: &str = r#"#!/bin/sh
if [ "$1 $2" = "install mod" ]; then
mkdir -p $3; echo "$*" >> $3/mods
case "$5 $6" in
export*) mkdir -p "$8"; printf 'gtl-mod 1\nname = %s\ntag = mine\ngame = %s\nmade-with = 0.1.0\nitem = car %s\nid = 0123456789abcdef\n' "${10}" "$4" "$6" > "$8/mod.txt"
  printf "I\\t$4\\texport\\t$6\nWritten: 34 files.\n" ;;
check*) printf "I\\t$4\\tcheck\\t1 items\nNo problems. Nothing was changed yet.\n" ;;
pack*) cp "$6/mod.txt" "$6/../mine.gtmod"; printf "I\\t$4\\tpack\\t1 cars\nWrote MODS/mine.gtmod.\n" ;;
add*broken*) printf "start\\tgt2\\nfailed\\tgt2\\tit broke\\nend\\tfailed\\tit broke\\n"; exit 1 ;;
add*) printf "start\\tgt2\\npart\\tgt2\\t1\\t4\\n"; while [ ! -e $3/go ]; do sleep 0.02; done; printf "added\\tgt2\\t61\\t1\\nend\\tok\\n" ;;
esac; exit 0; fi
[ "$1 $2" = "install all" ] || exit 9
content=$3; shift 3
say() { printf "$1\n"; }
mkdir -p $content; echo "$*" >> $content/told
for a in "$@"; do case "$a" in
gt2=*) say "start\tgt2"; say "files\tgt2\t10"; mkdir -p $content/gt2/gt2; say "done\tgt2\t" ;;
gt1=*bad*) say "start\tgt1"; say "failed\tgt1\tit broke"; say "end\tfailed\tNot installed: Gran Turismo."; exit 1 ;;
gt1=*) say "start\tgt1"; say "files\tgt1\t7"; cat > /dev/null; touch $content/stopped; exit 3 ;;
esac; done
say "end\tok"
"#;

fn until(status: &Status, what: &str, ok: impl Fn(&State) -> bool) -> State {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(20) {
        let s = status.get();
        if ok(&s) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{what}: {:?}", status.get());
}

fn setup(name: &str) -> (PathBuf, Paths, Program) {
    let d = std::env::temp_dir().join(format!("gtl-library-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let p = Paths { roms: d.join("ROMS"), content: d.join("content") };
    let fake = Program { file: d.join("fake"), first: vec![INSTALL.into()] };
    std::fs::create_dir_all(&p.roms).unwrap();
    std::fs::write(&fake.file, FAKE).unwrap();
    std::fs::set_permissions(&fake.file, std::fs::Permissions::from_mode(0o755)).unwrap();
    (d, p, fake)
}

fn ask(s: &Service, a: Ask) {
    s.tx.send(Msg::Ask(a)).unwrap();
}

fn picks(s: &State) -> [Option<&str>; 4] {
    std::array::from_fn(|i| s.titles[i].pick.as_deref())
}

const NEXT: fn(usize) -> Ask = |title| Ask::Pick { title, step: 1 };

#[test]
fn files_are_chosen_installed_and_stopped() {
    let (d, p, fake) = setup("stop");
    let status = Status::default();
    let service = Service::start(p.clone(), fake, status.clone(), |_| {});
    ask(&service, Ask::Main);
    // discs put there are seen by themselves, once they have been still; none is chosen for anything
    for f in ["GT2.iso", "a.iso"] {
        std::fs::write(p.roms.join(f), "a").unwrap();
    }
    let s = until(&status, "the discs", |s| s.images == 2);
    assert!(picks(&s) == [None; 4] && s.doing == Doing::Nothing && !p.content.join("told").exists());
    // by name, whatever case; round over "none" both ways
    ask(&service, NEXT(0));
    until(&status, "the first", |s| picks(s)[0] == Some("a.iso"));
    ask(&service, NEXT(0));
    until(&status, "the second", |s| picks(s)[0] == Some("GT2.iso"));
    ask(&service, NEXT(0));
    until(&status, "none", |s| picks(s)[0].is_none());
    ask(&service, Ask::Pick { title: 0, step: -1 });
    ask(&service, NEXT(1));
    until(&status, "both", |s| picks(s) == [Some("GT2.iso"), Some("a.iso"), None, None]);
    ask(&service, Ask::Main);
    let s = until(&status, "installing", |s| s.doing == Doing::Installing { at: Some(1), files: 7 });
    assert!(picks(&s) == [None, Some("a.iso"), None, None] && !status.fresh(false));
    // GT2 is done, and its row says so while the next one installs
    assert_eq!((&s.titles[0].is, &s.titles[1].is), (&Is::Installed(Some("GT2.iso".into())), &Is::Missing));
    let told = std::fs::read_to_string(p.content.join("told")).unwrap();
    let roms = p.roms.display();
    assert_eq!(told, format!("threads 4 again gt2={roms}/GT2.iso gt1={roms}/a.iso report watch\n"));
    // nothing is chosen while it installs
    ask(&service, NEXT(1));
    ask(&service, Ask::Main);
    let s = until(&status, "stopped", |s| s.doing == Doing::Nothing && s.said.is_some());
    assert!(s.said.as_ref().unwrap().starts_with("Stopped."));
    assert!(p.content.join("stopped").is_file(), "the installer ended by itself");
    assert_eq!((&s.titles[0].is, &s.titles[1].is), (&Is::Installed(None), &Is::Missing));
    assert_eq!(picks(&s)[1], Some("a.iso"), "it goes on with this one");
    assert!(status.fresh(false) && !status.fresh(true), "GT2 is new, and a file is still chosen");
    // a file chosen for the installed GT2: Install says what it replaces first, and does nothing yet
    ask(&service, NEXT(0));
    until(&status, "GT2 again", |s| picks(s)[0] == Some("a.iso"));
    let told = || std::fs::read(p.content.join("told")).unwrap();
    let before = told();
    ask(&service, Ask::Main);
    let s = until(&status, "told", |s| s.said.as_deref().is_some_and(|t| t == "Replaces the installed Gran Turismo 2. Install again to go on."));
    assert_eq!(s.doing, Doing::Nothing);
    assert_eq!(told(), before, "nothing was started");
    ask(&service, Ask::Pick { title: 0, step: -1 });
    until(&status, "GT2 not chosen", |s| picks(s)[0].is_none());
    // the game ends in the middle of an install: the installer ends with it
    std::fs::remove_file(p.content.join("stopped")).unwrap();
    ask(&service, Ask::Main);
    until(&status, "installing again", |s| s.doing == Doing::Installing { at: Some(1), files: 7 });
    drop(service);
    assert!(p.content.join("stopped").is_file());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_failure_stays_on_its_row() {
    let (d, p, fake) = setup("bad");
    // two files of one name, told apart by their folders
    for f in ["x", "y"] {
        std::fs::create_dir_all(p.roms.join(f)).unwrap();
        std::fs::write(p.roms.join(f).join("bad.iso"), "x").unwrap();
    }
    let status = Status::default();
    let service = Service::start(p.clone(), fake, status.clone(), |_| {});
    ask(&service, NEXT(1));
    ask(&service, Ask::Main);
    let s = until(&status, "failed", |s| s.doing == Doing::Nothing && s.said.is_some());
    assert_eq!(s.titles[1].failed.as_deref(), Some("it broke"));
    assert_eq!(s.said.as_deref(), Some("Not installed: Gran Turismo."));
    ask(&service, Ask::Look);
    ask(&service, NEXT(0));
    let s = until(&status, "looked", |s| picks(s)[0].is_some());
    assert_eq!((picks(&s)[1], s.titles[1].failed.as_deref()), (Some("x/bad.iso"), Some("it broke")));
    // another file: the failure was the other one's
    ask(&service, NEXT(1));
    let s = until(&status, "another", |s| picks(s)[1] == Some("y/bad.iso"));
    assert_eq!(s.titles[1].failed, None);
    // a file taken away is chosen no more
    std::fs::remove_dir_all(p.roms.join("y")).unwrap();
    until(&status, "gone", |s| s.images == 1 && picks(s)[1].is_none());
    drop(service);
    std::fs::remove_dir_all(&d).unwrap();
}

/// A car is exported into the MODS folder, its folder is chosen, checked and installed into its own game.
#[test]
fn a_car_is_exported_and_its_folder_checked() {
    let (d, p, fake) = setup("own");
    std::fs::create_dir_all(p.content.join("gt4/gt4")).unwrap();
    let status = Status::default();
    let service = Service::start(p.clone(), fake, status.clone(), |_| {});
    until(&status, "GT4", |s| s.titles[3].is == Is::Installed(None));
    let readme = std::fs::read_to_string(d.join("MODS/README.txt")).unwrap();
    assert!(readme.lines().all(|l| l.chars().count() <= 110) && readme.contains("Export car") && readme.contains("Export track"));
    // nothing driven yet: nothing happens; a car's ID that is no folder's name is not made one
    ask(&service, Ask::ExportCar);
    let bad = Last { id: "../out".into(), title: "gt4".into(), name: "Out".into() };
    service.tx.send(Msg::Last(Some(bad.clone()), Some(bad))).unwrap();
    ask(&service, Ask::ExportCar);
    let s = until(&status, "the refusal", |s| s.mods.more[0].is_some());
    assert_eq!((s.mods.more[0].as_deref(), s.mods.pick), (Some("This car cannot be exported."), None));
    ask(&service, Ask::ExportTrack);
    let s = until(&status, "the track's refusal", |s| s.mods.more[3].is_some());
    assert_eq!((s.mods.more[3].as_deref(), &s.mods.more[0], s.mods.pick), (Some("This track cannot be exported."), &None, None));
    assert!(!d.join("out").exists() && std::fs::read_dir(d.join("MODS")).unwrap().count() == 1);
    let car = Last { id: "gt4-niss0034".into(), title: "gt4".into(), name: "My Skyline".into() };
    // the course of that race: its folder is written and chosen, as the car's is next
    let course = Last { id: "gt4-r_laguna".into(), title: "gt4".into(), name: "Laguna Seca".into() };
    service.tx.send(Msg::Last(Some(car), Some(course))).unwrap();
    ask(&service, Ask::ExportTrack);
    let s = until(&status, "the track's export", |s| s.mods.pick.is_some());
    assert_eq!((s.mods.pick.map(|p| p.file), s.mods.last_course.as_deref()), (Some("MODS/gt4-r_laguna".into()), Some("Laguna Seca")));
    assert_eq!((s.mods.more[3].as_deref(), s.mods.folder), (Some("In MODS/gt4-r_laguna. Written: 34 files."), true));
    ask(&service, Ask::ExportCar);
    let s = until(&status, "the export", |s| s.mods.more[0].is_some());
    assert_eq!(s.mods.pick, Some(Chosen { file: "MODS/gt4-niss0034".into(), name: "My Skyline".into(), tag: "mine".into() }));
    assert_eq!((s.mods.last_car.as_deref(), s.mods.folder, s.mods.title()), (Some("My Skyline"), true, 3));
    assert_eq!(s.mods.more[0].as_deref(), Some("In MODS/gt4-niss0034. Written: 34 files."));
    // the folder's game stays its own
    ask(&service, Ask::ModGame(1));
    ask(&service, Ask::ModCheck);
    let s = until(&status, "the check", |s| s.mods.more[1].is_some());
    assert_eq!((s.mods.more[1].as_deref(), &s.mods.more[0], s.mods.title()), (Some("No problems. Nothing was changed yet."), &None, 3));
    ask(&service, Ask::ShareMod);
    let s = until(&status, "the mod file", |s| s.mods.more[2].is_some());
    assert_eq!((s.mods.more[2].as_deref(), &s.mods.more[1]), (Some("Wrote MODS/mine.gtmod."), &None));
    ask(&service, Ask::ModAdd);
    // (the stand-in says gt2 whatever it is asked: the words it was given are looked at below)
    until(&status, "adding", |s| matches!(s.doing, Doing::Adding { percent: 25, .. }));
    std::fs::write(p.content.join("go"), "").unwrap();
    until(&status, "added", |s| s.doing == Doing::Nothing);
    let told = std::fs::read_to_string(p.content.join("mods")).unwrap();
    let folder = d.join("MODS/gt4-niss0034");
    let ends = [
        format!("gt4 export gt4-r_laguna to {} name Laguna Seca", d.join("MODS/gt4-r_laguna").display()),
        format!("gt4 export gt4-niss0034 to {} name My Skyline", folder.display()),
        format!("gt4 check {}", folder.display()),
        format!("gt4 pack {}", folder.display()),
        format!("gt4 add {} threads 4 report watch", folder.display()),
    ];
    let lines: Vec<&str> = told.lines().collect();
    assert!(lines.len() == 5 && lines.iter().zip(&ends).all(|(l, e)| l.ends_with(e.as_str())), "{told}");
    // the folder is stepped to after the disc images, and a folder without a mod.txt is none
    std::fs::create_dir_all(d.join("MODS/notes")).unwrap();
    ask(&service, Ask::Look);
    // (added: no file is chosen now)
    until(&status, "none", |s| s.mods.pick.is_none() && !s.mods.folder);
    ask(&service, Ask::ModFile(1));
    until(&status, "the folder again", |s| s.mods.folder);
    ask(&service, Ask::ModFile(1));
    until(&status, "the track's folder", |s| s.mods.pick.as_ref().is_some_and(|p| p.file == "MODS/gt4-r_laguna"));
    // then the mod file (the stand-in's is no zip: it is listed by its name, and Share does nothing on it)
    ask(&service, Ask::ModFile(1));
    until(&status, "the mod file", |s| s.mods.pick.as_ref().is_some_and(|p| p.file == "MODS/mine.gtmod"));
    ask(&service, Ask::ShareMod);
    ask(&service, Ask::ModFile(1));
    until(&status, "round", |s| s.mods.pick.is_none());
    // a friend's mod file copied into MODS while the page is open is offered at the next step, with no new look
    std::fs::write(d.join("MODS/a-friend.gtmod"), b"not a zip").unwrap();
    ask(&service, Ask::ModFile(1));
    until(&status, "the new mod file", |s| s.mods.pick.as_ref().is_some_and(|p| p.file == "MODS/a-friend.gtmod"));
    drop(service);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_mod_is_counted() {
    let of = [(61, 0), (0, 1), (1, 14)].map(|(c, t)| counted(c, t));
    assert_eq!(of, ["61 cars", "1 track", "1 car and 14 tracks"]);
}

/// The installer's lines name a title by its place in the installer's list: the page's list is in that order.
#[test]
fn the_titles_are_in_the_installers_order() {
    assert_eq!(TITLES.map(|t| (t.0, t.1)), all::TITLES);
}

/// A mod is added to an installed game: not before the game is there, its progress and its cars said, a failure said on
/// its own tab.
#[test]
fn a_mod_is_added_to_an_installed_game() {
    let (d, p, fake) = setup("mods");
    for f in ["Gran Turismo 2 My Mod (v1).iso", "broken.iso"] {
        std::fs::write(p.roms.join(f), "x").unwrap();
    }
    let status = Status::default();
    let service = Service::start(p.clone(), fake, status.clone(), |_| {});
    until(&status, "the files", |s| s.images == 2);
    ask(&service, Ask::ModFile(-1));
    ask(&service, Ask::ModAdd);
    ask(&service, Ask::ModGame(-1));
    let s = until(&status, "another game", |s| s.mods.title() == 3);
    assert!(s.doing == Doing::Nothing && !p.content.join("mods").exists(), "GT2 is not installed");
    ask(&service, Ask::ModGame(1));
    std::fs::create_dir_all(p.content.join("gt2/gt2")).unwrap();
    ask(&service, Ask::Look);
    let s = until(&status, "GT2", |s| s.mods.title() == 0 && s.titles[0].is == Is::Installed(None));
    assert_eq!(s.mods.pick.unwrap().file, "Gran Turismo 2 My Mod (v1).iso");
    ask(&service, Ask::ModFile(-1));
    ask(&service, Ask::ModAdd);
    let s = until(&status, "the failure", |s| s.doing == Doing::Nothing && s.mods.said.is_some());
    assert!(s.mods.said.as_deref() == Some("it broke") && s.said.is_none() && !s.fresh);
    ask(&service, Ask::ModFile(1));
    until(&status, "the mod", |s| s.mods.pick.as_ref().is_some_and(|m| m.name == "My Mod"));
    ask(&service, Ask::ModAdd);
    until(&status, "adding", |s| s.doing == Doing::Adding { at: 0, percent: 25 });
    std::fs::write(p.content.join("go"), "").unwrap();
    let s = until(&status, "added", |s| s.doing == Doing::Nothing);
    assert_eq!((s.mods.said.as_deref(), s.mods.pick, s.fresh), (Some("My Mod: 61 cars and 1 track added."), None, true));
    let told = std::fs::read_to_string(p.content.join("mods")).unwrap();
    let line = format!("install mod {} gt2 add {}/Gran Turismo 2 My Mod (v1).iso threads 4 report watch", p.content.display(), p.roms.display());
    assert_eq!(told.lines().last(), Some(line.as_str()));
    drop(service);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_program_that_does_not_start_is_said() {
    let (d, p, mut fake) = setup("none");
    fake.file = d.join("no-such");
    let status = Status::default();
    std::fs::write(p.roms.join("a.iso"), "x").unwrap();
    let service = Service::start(p, fake, status.clone(), |_| {});
    ask(&service, NEXT(0));
    ask(&service, Ask::Main);
    let s = until(&status, "said", |s| s.said.is_some());
    assert!(s.doing == Doing::Nothing && s.said.unwrap().starts_with("The installer did not start"));
    drop(service);
    std::fs::remove_dir_all(&d).unwrap();
}
