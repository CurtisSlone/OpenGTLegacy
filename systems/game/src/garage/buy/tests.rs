use super::super::file;
use super::*;

fn p(id: &str, price: u32) -> Purchase {
    Purchase {
        id: id.into(),
        color: Some(u32::from('r')),
        price,
        mileage_m: 0,
    }
}

#[test]
fn a_purchase_saves_and_loads_equal() {
    let dir = std::env::temp_dir().join(format!("gtl-c2-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let store = engine_storage::Store::new(&dir);
    let mut g = Garage::default();
    g.progress.earn(50_000).unwrap();
    g.progress.advance_days(4);
    assert_eq!(g.buy(&p("gt2-nr33n", 26_980)), Ok(0));
    assert_eq!(g.current, Some(0), "the first car is the current car");
    assert_eq!(g.buy(&p("gt4-x1", 33_020)), Ok(1), "to the last credit");
    assert_eq!((g.current, g.progress.credits), (Some(0), 0), "the current car stays");
    let c = &g.cars[1];
    assert_eq!((c.value, c.mileage_m, c.day, c.came), (Some(33_020), Some(0), Some(5), Came::Bought));
    assert_eq!((c.setup, c.owned_bits(), c.dirt, c.body.as_ref()), (None, 0, 0, None), "stock");
    store.write(file::FILE, &file::encode(&g)).unwrap();
    let (back, note) = super::super::load(&dir, 1).unwrap();
    assert_eq!((back, note), (Some(g.clone()), None));
    assert!(g.expect("last gt4-x1 33020 5").is_ok());
    assert!(g.expect("current gt2-nr33n").is_ok());
    assert!(g.expect("credits 1").unwrap_err().contains("it is 0"));
    assert!(g.expect("luck").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A save this build cannot read outlives the session's autosaves.
#[test]
fn a_save_that_cannot_be_read_is_kept() {
    let dir = std::env::temp_dir().join(format!("gtl-unread-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = engine_storage::Store::new(&dir);
    let good = file::encode(&Garage::test(&["gt2-nr33n"]));
    let mut newer = good.clone();
    newer[4] = 200;
    let autosaves = |n: usize| {
        for _ in 0..n {
            store.write(file::FILE, &file::encode(&Garage::default())).unwrap();
        }
    };
    // a newer build's save over a good backup: the backup is played, the newer save is kept
    std::fs::write(store.path(file::FILE), &newer).unwrap();
    std::fs::write(store.backup_path(file::FILE), &good).unwrap();
    let (g, note) = super::super::load(&dir, 1).unwrap();
    assert_eq!(g.unwrap().cars.len(), 1);
    assert!(note.unwrap().contains("career.gtls.unread-1"));
    autosaves(3);
    assert_eq!(std::fs::read(dir.join("career.gtls.unread-1")).unwrap(), newer);
    // both unreadable: a new career, and both are kept
    std::fs::write(store.path(file::FILE), &newer).unwrap();
    std::fs::write(store.backup_path(file::FILE), b"damaged").unwrap();
    let (g, note) = super::super::load(&dir, 1).unwrap();
    assert!(g.is_none());
    assert!(note.unwrap().contains("career.gtls.unread-2, career.gtls.unread-3"));
    autosaves(3);
    assert_eq!(std::fs::read(dir.join("career.gtls.unread-2")).unwrap(), newer);
    assert_eq!(std::fs::read(dir.join("career.gtls.unread-3")).unwrap(), b"damaged");
    // and the career started then loads as usual, with nothing said
    let (g, note) = super::super::load(&dir, 1).unwrap();
    assert_eq!((g, note), (Some(Garage::default()), None));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refused_purchase_leaves_the_save_s_bytes() {
    for cars in [&[][..], &["gt2-nr33n"][..]] {
        let mut g = Garage::test(cars);
        let before = file::encode(&g);
        let why = g.buy(&p("gt2-nr33n", 10_001)).unwrap_err();
        assert_eq!(why, "Not enough credits. You need 1 Cr. more.");
        assert_eq!(file::encode(&g), before);
    }
}
