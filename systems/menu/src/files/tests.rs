#[test]
fn set_cfg_replaces_or_adds_one_line() {
    let d = std::env::temp_dir().join(format!("gtl-setcfg-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("game.cfg");
    std::fs::write(&p, "# units = old\npad = dualshock\nunits = mph\n").unwrap();
    super::set_cfg(&p, "units", "km/h").unwrap();
    super::set_cfg(&p, "hud", "off").unwrap();
    let t = std::fs::read_to_string(&p).unwrap();
    assert_eq!(t, "# units = old\npad = dualshock\nunits = km/h\nhud = off\n");
    let _ = std::fs::remove_dir_all(&d);
}

/// The new file takes the old one's place in one step, with no other file left; lines that are nobody's stay.
#[test]
fn set_cfg_replaces_the_whole_file_and_a_bad_line_is_told() {
    let d = std::env::temp_dir().join(format!("gtl-setcfg2-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("game.cfg");
    // (a path in an old code page, a line that says nothing, Windows line ends, no end of line at the end)
    std::fs::write(&p, b"saves = C:\\Spiele\\M\xfcller\r\nfullscreen\r\nvolume = 80\r\npad = dualshock").unwrap();
    super::set_cfg(&p, "volume", "60").unwrap();
    super::set_cfg(&p, "fullscreen", "on").unwrap();
    assert_eq!(
        std::fs::read(&p).unwrap(),
        b"saves = C:\\Spiele\\M\xfcller\r\nfullscreen\r\nvolume = 60\r\npad = dualshock\nfullscreen = on\n"
    );
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    let (good, bad) = engine_ui::cfg::read_lines(&p);
    assert_eq!(good.len(), 4);
    assert_eq!(good[3], ("fullscreen".into(), "on".into()));
    assert_eq!(bad, ["fullscreen"]);
    // a write that cannot be done leaves the old file (a folder is where the new one would be written)
    std::fs::create_dir(d.join("game.cfg.tmp")).unwrap();
    assert!(super::set_cfg(&p, "volume", "10").is_err());
    assert_eq!(engine_ui::Cfg::read(&p).lines[1].1, "60");
    let _ = std::fs::remove_dir_all(&d);
}
