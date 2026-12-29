use super::*;

#[test]
fn tags() {
    let e = Edition::new("aspec", " A-Spec ").unwrap();
    assert_eq!((e.label.as_str(), e.id("gt2-evo5n").as_str()), ("A-Spec", "gt2-evo5n~aspec"));
    assert!(e.holds("gt2-evo5n~aspec") && !e.holds("gt2-evo5n") && !e.holds("gt2-evo5n~aspec2"));
    assert_eq!((e.classic_file().as_str(), e.sound_file().as_str()), ("classic~aspec.ovf", "sound~aspec.ovf"));
    for bad in ["", "A", "1a", "a-b", "a~b", "aaaaaaaaaaaaaaaaa"] {
        assert!(Edition::new(bad, "x").is_err(), "{bad}");
    }
    assert!(Edition::new("a", "").is_err());
}

#[test]
fn a_file_names_its_edition() {
    let of = |f: &str, g: &str| {
        let e = named(f, g);
        assert_eq!(Edition::new(&e.tag, &e.label).unwrap(), e, "{f}");
        (e.label, e.tag)
    };
    let is = |l: &str, t: &str| (l.to_string(), t.to_string());
    assert_eq!(of("Gran Turismo 4 Spec II (Pt-Br).iso", "Gran Turismo 4"), is("Spec II", "specii"));
    assert_eq!(of("Gran Turismo 2 A-Spec (v1.2.1).cue", "Gran Turismo 2"), is("A-Spec", "aspec"));
    assert_eq!(of("gran turismo 4 - Online_Beta [NTSC].iso", "Gran Turismo 4"), is("Online Beta", "onlinebeta"));
    assert_eq!(of("Gran Turismo 4 (Japan) (Disc 1).iso", "Gran Turismo 4"), is("Japan", "japan"));
    assert_eq!(of("Gran Turismo 2.cue", "Gran Turismo 2"), is("Mod", "mod"));
    assert_eq!(of("2.1 (x.iso", "Gran Turismo 2"), is("2.1", "mod21"));
    assert_eq!(of("\u{e9}\u{e8}.iso", "Gran Turismo 2"), is("\u{e9}\u{e8}", "mod014e"));
    assert_eq!(of("", "Gran Turismo 2"), is("Mod", "mod"));
    let long = of("A very long name of a mod that goes on and on.iso", "Gran Turismo 2");
    assert_eq!(long, is("A very long name of a mo", "averylongnamadb5"));
    // two mods of nearly one name are two mods
    let [a, b] = ["A", "B"].map(|v| of(&format!("Gran Turismo 4 Online Beta Reloaded {v}.iso"), "Gran Turismo 4"));
    assert_eq!((a.0.as_str(), b.0.as_str()), ("Online Beta Reloaded A", "Online Beta Reloaded B"));
    assert!(a.1 != b.1 && a.1.starts_with("onlinebetare") && a.1.len() == MAX_TAG, "{} {}", a.1, b.1);
}
