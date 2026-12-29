use super::*;

#[test]
fn a_name_is_typed_or_stepped() {
    let mut e = Edit::new("Career 2");
    for c in [ERASE, 'X', '\u{e9}', '!'] {
        e.typed(c);
    }
    assert_eq!(e.text(), "Career X!");
    // a controller: the first letter on, the caret past the end, a new letter
    let mut e = Edit { at: 0, ..Edit::new("Az") };
    e.step(Dir::Up);
    assert_eq!(e.text(), "Bz");
    e.step(Dir::Down);
    e.step(Dir::Down);
    assert_eq!(e.text(), " z");
    for _ in 0..9 {
        e.step(Dir::Right);
    }
    e.step(Dir::Up);
    assert_eq!((e.text().as_str(), e.at), (" zA", 2));
    e.cut();
    e.cut();
    assert_eq!(e.text(), " ");
    // no more than fit
    let mut e = Edit::new(&"m".repeat(NAME_MOST - 1));
    e.typed('a');
    e.typed('b');
    assert_eq!(e.text().len(), NAME_MOST);
    e.step(Dir::Left);
    e.step(Dir::Right);
    e.step(Dir::Right);
    e.step(Dir::Up);
    assert_eq!(e.text().len(), NAME_MOST);
    assert!(LETTERS.is_ascii());
}
