use super::*;

#[test]
fn new_and_restyled_cars_are_added() {
    let of = |which, d: &[&str], offered| {
        wanted(which, Some(&d.iter().map(|s| s.to_string()).collect::<Vec<_>>()), offered)
    };
    let usual = Which::default();
    assert!(wanted(usual, None, false), "no car of its code");
    assert!(of(usual, &["paint"], true) && of(usual, &["model.night", "sound"], true));
    assert!(!of(usual, &["sound", "spec"], true), "the same to look at");
    assert!(of(usual, &["spec"], false), "a model the game only has the file of");
    assert!(of(Which::Every, &["spec"], true));
}

#[test]
fn where_a_texture_was_on_the_disc_does_not_count() {
    use ovol::models::records::texture::{Pixels, Texture};
    let of = |name: &str, red: u8| {
        let pixels = Pixels::Rgba8([red, 0, 0, 255].to_vec());
        let t = Texture { name: name.into(), width: 1, height: 1, mips: false, pixels };
        let mut b = Vec::new();
        texels(&mut b, &TexSet { textures: vec![t] }).unwrap();
        b
    };
    assert_eq!(of("CAR.DAT#12", 1), of("CAR.DAT#14", 1));
    assert_ne!(of("CAR.DAT#12", 1), of("CAR.DAT#12", 2));
}

#[test]
fn the_fills_behind_the_sky_do_not_count() {
    let of = |draw: &str, above: u8| format!(r#"{{"draw":"{draw}","horizon_fill":{{"above":{above}}}}}"#);
    assert_eq!(without_fills(&of("first", 1)), without_fills(&of("first", 2)));
    assert_ne!(without_fills(&of("first", 1)), without_fills(&of("last", 1)));
}

#[test]
fn a_damaged_piece_is_an_error() {
    assert_eq!(piece("a", || Ok(1)).unwrap(), 1);
    let e = piece("course x", || -> Result<(), Error> { Err(Error("cut short".into())) }).unwrap_err();
    assert_eq!(e.0, "course x: cut short");
    let none: [u8; 0] = [];
    let e = piece("course x", || Ok(none[std::hint::black_box(3)])).unwrap_err();
    assert!(e.0.starts_with("course x: not laid out as expected ("), "{}", e.0);
}
