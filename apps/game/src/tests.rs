use super::*;

fn read(name: &str, text: &str, args: &[&str]) -> Res<Settings> {
    let p = std::env::temp_dir().join(format!("gtl-settings-{name}-{}.cfg", std::process::id()));
    std::fs::write(&p, text).unwrap();
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let s = settings(&args, &p);
    let _ = std::fs::remove_file(&p);
    s
}

/// A line that is wrong is told and left out; the lines around it count, and the game starts.
#[test]
fn a_bad_cfg_line_is_told_and_skipped() {
    let s = read("bad", "volume = lots\nunits = km/h\npad = trackball\nsound\nhud = off\nmenu-volume = 40\n", &[]).unwrap();
    assert_eq!(s.wrong.0.len(), 3, "{:?}", s.wrong.0);
    assert!(s.wrong.note().unwrap().contains("(2 more in game.log in the logs folder)"));
    assert_eq!((s.host.volume, s.host.menu_volume), (game::options::Host::default().volume, 40));
    assert!(!s.controls.hud);
    // (a controller set-up from a save that cannot be read)
    let s = read("save", "controller-setup = garage\ngarage = /no/such/save.mcd\n", &[]).unwrap();
    assert_eq!(s.wrong.0.len(), 2);
    assert_eq!((s.garage, s.controls.setup_source), (None, game::pad::SetupSource::Gt2));
    // a flag was typed for this run: still an error
    assert!(read("flag", "", &["--volume", "lots"]).is_err());
    assert!(read("fine", "volume = 10\n# a note\n", &[]).unwrap().wrong.note().is_none());
}

#[test]
fn install_is_the_installer_only_as_the_first_word() {
    let of = |a: &[&str]| install_args(a.iter().map(|w| w.to_string()));
    assert_eq!(of(&["install", "look", "ROMS", "content"]).unwrap(), ["look", "ROMS", "content"]);
    assert_eq!(of(&["install"]).unwrap(), [""; 0]);
    assert!(of(&[]).is_none() && of(&["--roms", "install"]).is_none());
}

#[test]
fn it_starts_again_on_the_title() {
    let v = |a: &[&str]| a.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
    let again = again_args(v(&["--skip-title", "--drive", "x:current", "--volume", "20"]).into_iter());
    assert_eq!(again, v(&["--volume", "20"]));
}

/// Without a `game.cfg` the game starts with its defaults and tells of nothing; the first change makes the file. The
/// lines an older one has are no error.
#[test]
fn no_game_cfg_is_needed() {
    let d = std::env::temp_dir().join(format!("gtl-no-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("game.cfg");
    let none = settings(&[], &p).unwrap();
    assert!(none.wrong.0.is_empty() && !p.exists());
    // (what the shipped file said until there was none)
    let shipped = read("shipped", "text = pixel\nsaves = saves\nimports = saves\nrecord = off\n", &[]).unwrap();
    assert_eq!(none.controls.to_text(), shipped.controls.to_text());
    let old = read("old", "layout = gt-menu-v2.json\nbackground = gt-menu-bg.png\nart = .\n", &[]).unwrap();
    assert!(old.wrong.0.is_empty());
    menu::files::set_cfg(&p, "units", "km/h").unwrap();
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "units = km/h\n");
    assert_ne!(settings(&[], &p).unwrap().controls.to_text(), none.controls.to_text());
    // the logs: a folder of their own, or where the file says
    assert_eq!(logs_in(&d), d.join("logs"));
    std::fs::write(&p, "logs = .\n").unwrap();
    assert_eq!(logs_in(&d), d);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn sonys_controllers_have_a_way_out() {
    assert!(read("ps-none", "", &[]).unwrap().playstation);
    assert!(!read("ps-off", "playstation-pads = off\n", &[]).unwrap().playstation);
    assert!(read("ps-flag", "playstation-pads = off\n", &["--playstation-pads", "on"]).unwrap().playstation);
    let s = read("ps-bad", "playstation-pads = maybe\n", &[]).unwrap();
    assert!(s.playstation && s.wrong.note().is_some());
}

/// Full screen is kept in `game.cfg`: what the game says goes into the file and comes back at the next start;
/// a file without the line starts in a window.
#[test]
fn full_screen_is_kept_in_the_cfg() {
    assert!(!read("no-line", "volume = 50\n", &[]).unwrap().host.fullscreen);
    let p = std::env::temp_dir().join(format!("gtl-settings-full-{}.cfg", std::process::id()));
    std::fs::write(&p, "volume = 50\n").unwrap();
    for (word, is) in [("on", true), ("off", false), ("on", true)] {
        menu::files::set_cfg(&p, "fullscreen", word).unwrap();
        let s = settings(&[], &p).unwrap();
        assert_eq!((s.host.fullscreen, s.host.volume), (is, 50));
        assert!(s.wrong.0.is_empty());
    }
    let _ = std::fs::remove_file(&p);
}
