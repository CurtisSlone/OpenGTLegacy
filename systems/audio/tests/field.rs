//! Every installed car as an opponent: its own set or GT2's engine for opponents. Needs
//! the installs under `SOUND_INSTALLS` (default `~/.cache/gt-legacy/ovol`, one folder per title).
//!
//! `cargo test --release -p audio --test field -- --ignored --nocapture`

use std::path::PathBuf;

use audio::bank::Shelf;
use audio::field::Loader;

#[test]
#[ignore = "needs the four installs (SOUND_INSTALLS)"]
fn every_car_has_its_set_or_gt2s_engine() {
    let base = std::env::var_os("SOUND_INSTALLS").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol")
    });
    let gt2 = || vec![base.join("gt1"), base.join("gt2")];
    for title in ["gt1", "gt2", "gt3", "gt4"] {
        let root = base.join(title);
        let mut ids: Vec<String> = std::fs::read_dir(root.join(title).join("cars"))
            .expect("cars folder")
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".ovf").map(String::from))
            .collect();
        ids.sort();
        let (mut own, mut generic, mut first) = (0, 0, None);
        for id in &ids {
            // (a loader a car: the whole title's recordings are not kept)
            let mut loader = Loader::new(Shelf::new(&gt2()), gt2());
            match loader.load(&root, id, 0, true).unwrap_or_else(|e| panic!("{id}: {e}")) {
                Some(b) if b.id == "engine/ene_t.es" => {
                    // (a blow-off for a car of a title that has one, the tires for all)
                    let has = [b.blow_off.is_some(), b.squeal.is_some(), b.loops.is_some()];
                    assert_eq!(has, [title != "gt1", true, true], "{id}");
                    assert!(b.engine.is_none() && b.exhaust.is_some_and(|b| b.recordings.len() > 1));
                    assert!(Loader::default().load(&root, id, 0, true).expect("loads").is_none(), "no GT2: silent");
                    generic += 1;
                    first.get_or_insert(id.clone());
                }
                Some(b) => {
                    assert!(b.engine.is_some() || b.exhaust.is_some(), "{id}");
                    assert_eq!((b.squeal.is_some(), b.loops.is_some(), b.loops_error), (true, true, None), "{id}");
                    own += 1;
                }
                None => panic!("{id} is silent"),
            }
        }
        println!("{title}: {} cars: {own} with a set, {generic} with GT2's engine; {first:?}", ids.len());
        assert!(own > 0);
    }
    // a turbo car's is another recording, and two cars with the same one share its samples
    let root = base.join("gt2");
    let mut l = Loader::new(Shelf::new(&gt2()), gt2());
    let mut id = |turbo| l.load(&root, "gt2-a26ss", 0, turbo).expect("loads").expect("GT2's engine");
    let (n, t, again) = (id(false), id(true), id(false));
    assert_eq!((n.id.as_str(), t.id.as_str()), ("engine/ene_n.es", "engine/ene_t.es"));
    let first = |b: &audio::bank::CarBanks| b.exhaust.as_ref().expect("a bank").recordings[0].samples.clone();
    assert!(std::sync::Arc::ptr_eq(&first(&n), &first(&again)));
    println!("{}: {} bytes, {}: {} bytes", n.id, n.bytes(), t.id, t.bytes());
}
