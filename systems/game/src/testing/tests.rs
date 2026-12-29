use super::*;
use crate::pad::Controls;

#[test]
fn at_rest_there_is_no_word_of_them() {
    let c = Controls::default();
    assert_eq!((c.testing, c.testing.grid(), c.testing.rolling()), (Testing::default(), None, false));
    assert!(!c.to_text().contains("debug-") && !format!("{c:?}").contains("testing"));
    // a start file without the lines, and one from before them
    assert_eq!(Controls::from_text(&c.to_text()).unwrap().testing, Testing::default());
}

#[test]
fn every_value_goes_round_by_its_word() {
    for (k, r) in ROWS.iter().enumerate() {
        for (at, v) in r.values.iter().enumerate() {
            let mut c = Controls::default();
            c.set(r.key, v.0).unwrap();
            assert_eq!((c.testing.value(k), c.to_text().contains(r.key)), (*v, at > 0));
            assert_eq!(Controls::from_text(&c.to_text()).as_ref(), Ok(&c));
        }
        assert!(Controls::default().set(r.key, "perhaps").is_err());
        assert!(crate::pad::keys().contains(&r.key.to_string()), "{} is kept in game.cfg", r.key);
    }
    let mut c = Controls::default();
    c.set("debug-grid", "16").unwrap();
    c.set("debug-start", "rolling").unwrap();
    assert_eq!((c.testing.grid(), c.testing.rolling()), (Some(16), true));
}

/// The tab is the last one, and a recording from before it has none.
#[test]
fn the_page_has_a_row_for_each_and_older_recordings_none() {
    let tabs = |c: &Controls| crate::options::model(c, &Default::default(), &Default::default()).tabs;
    let mut c = Controls::default();
    c.set("debug-start", "rolling").unwrap();
    let now = tabs(&c);
    let last = now.last().unwrap();
    assert_eq!(last.name, "Debug");
    let rows: Vec<_> = last.sheets[0].rows.iter().map(|r| (r.name.as_str(), r.value.as_str())).collect();
    assert_eq!(rows, [("Cars on grid", "Standard"), ("Start", "Rolling")]);
    c.generation = 7;
    assert_eq!(tabs(&c).last().unwrap().name, "Sound");
}
