use super::*;

/// Copies of a player's GT2 saves (GARAGE: ~/.cache/gt-legacy/garage/saves; never the originals): every
/// car read, the current car kept, ids by GT2 code; the game's file round trips each garage.
#[test]
#[ignore = "needs the save copies under ~/.cache/gt-legacy/garage/saves"]
fn the_user_saves_import_whole() {
    let dir =
        std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/gt-legacy/garage/saves");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let Ok(i) = Import::read(&p) else { continue };
        n += 1;
        let g = &i.garage;
        println!(
            "{}: {} cars, current {:?} {:?}, credits {:?}",
            i.name,
            g.cars.len(),
            g.current,
            g.current_car().map(|c| &c.id),
            i.credits
        );
        for c in g.cars.iter().take(4) {
            println!(
                "  {} body {:?} color {:?} parts {:#x} value {:?}",
                c.id,
                c.body,
                c.color,
                c.owned_bits(),
                c.value
            );
        }
        assert!(g.cars.iter().all(|c| c.id.starts_with("gt")));
        assert_eq!(file::decode(&file::encode(g)).unwrap(), *g);
    }
    assert!(n > 0, "no saves read in {}", dir.display());
}

/// C1: a career saved then loaded is equal; a damaged `PROG` in the file falls back to the backup like `GARG`.
#[test]
fn a_career_saves_and_loads_and_a_damaged_prog_reads_the_backup() {
    let dir = std::env::temp_dir().join(format!("gtl-c1-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = engine_storage::Store::new(&dir);
    let mut g = Garage::test(&["gt2-nr33n"]);
    g.progress.earn(90_000).unwrap();
    g.progress.advance_days(7);
    store.write(file::FILE, &file::encode(&g)).unwrap();
    let (back, note) = load(&dir, 1).unwrap();
    assert_eq!((back.as_ref(), note), (Some(&g), None));
    // the next save: more money; then its PROG is cut short (the CRC made right, so only PROG is wrong)
    let mut h = g.clone();
    h.progress.spend(5_000).unwrap();
    let mut b = file::encode(&h);
    let at = b.windows(4).position(|w| w == b"PROG").unwrap();
    b.truncate(at + 8 + 6);
    b[at + 4..at + 8].copy_from_slice(&6u32.to_le_bytes());
    let crc = engine_storage::bytes::crc32(&b[12..]);
    b[8..12].copy_from_slice(&crc.to_le_bytes());
    assert!(file::decode(&b).unwrap_err().contains("PROG"));
    store.write(file::FILE, &b).unwrap();
    let (back, note) = load(&dir, 1).unwrap();
    assert_eq!(back, Some(g), "the backup's career");
    assert!(note.is_some_and(|n| n.contains("Its backup was loaded")), "the player is told");
    let _ = std::fs::remove_dir_all(&dir);
}

/// C1: an import brings the cars only; the career's credits and day stay.
#[test]
fn an_import_keeps_the_career_s_money_and_day() {
    let mut g = Garage::default();
    g.progress.earn(5).unwrap();
    let mut from = Garage::test(&["gt2-nr33n"]);
    from.progress.credits = 2_976_595;
    g.take_cars(&from);
    assert_eq!(g.cars, from.cars);
    assert_eq!(g.progress.credits, 10_005);
}

/// An import adds to a garage with cars: the current car and the cars' part numbers stay, and the same save
/// again brings only what is not there.
#[test]
fn an_import_adds_to_the_garage_once() {
    let imported = |ids: &[&str]| {
        let mut g = Garage::test(ids);
        g.cars.iter_mut().for_each(|c| c.came = Came::Imported);
        g
    };
    let mut g = Garage::test(&["gt2-nr33n"]);
    // the save holds two of one car and one like the bought one
    let save = imported(&["gt2-nr33n", "gt2-a-a7r", "gt2-a-a7r"]);
    assert_eq!(g.take_cars(&save), 3, "a bought car does not stand for an imported one");
    assert_eq!((g.cars.len(), g.current), (4, Some(0)));
    assert_eq!(g.take_cars(&save), 0);
    let mut other = imported(&["gt2-a-a7r", "gt2-a-a7r", "gt2-a-a7r"]);
    other.cars[2].color = Some(7);
    assert_eq!(g.take_cars(&other), 1, "another color is another car");
    assert_eq!(g.cars.len(), 5);
    // no current car: the save's
    let mut none = Garage { cars: g.cars.clone(), ..Garage::default() };
    assert_eq!(none.take_cars(&imported(&["gt4-x1"])), 1);
    assert_eq!(none.current, Some(5));
}

#[test]
fn the_current_car_drives_with_its_set_up() {
    let mut g = Garage::test(&["gt2-nr33n", "gt4-x1"]);
    let q = g.drive_request("-").unwrap();
    assert_eq!((q.garage, q.car.as_deref()), (None, Some("gt2-nr33n")), "stock: by id");
    g.cars[0].setup = Some([0; SETUP_SIZE]);
    let q = g.drive_request("laguna").unwrap();
    assert_eq!(q.course.as_deref(), Some("laguna"));
    assert_eq!(q.garage.map(|c| GarageCar::code_text(c.car)), Some("nr33n".into()));
    g.set_current(1).unwrap();
    assert_eq!(g.drive_request("-").unwrap().car.as_deref(), Some("gt4-x1"));
    assert!(g.set_current(2).is_err());
    assert!(Garage::default().drive_request("-").is_err());
}

/// A racing modification: the car's picture is its body's, in the color the garage keeps (a letter of the
/// body's paints).
#[test]
fn a_racing_body_is_how_the_car_looks() {
    let mut g = Garage::test(&["gt2-bj22n", "gt2-nr33n"]);
    g.cars[0].body = Some("gt2-bj22r".into());
    g.cars[0].color = Some(0x31);
    let l = looks(&g, None);
    assert_eq!((l[0].id.as_str(), l[0].color), ("gt2-bj22r", Some(0x31)));
    assert_eq!(l[1].id, "gt2-nr33n");
}

/// The top bar names the year once: a name that already ends in it is kept as it is.
#[test]
fn the_top_bar_names_the_year_once() {
    let row = |name: &str| menu::garage::Row {
        id: "gt2-x".into(),
        root: None,
        title: "gt2".into(),
        name: name.into(),
        maker: None,
        maker_name: String::new(),
        year: Some(1999),
        power_w: None,
        mass_kg: None,
        layout: None,
        body: None,
        body_id: None,
        parts_owned: 0,
        tuned: false,
        color: None,
        wheel: None,
        price: None,
        mileage_m: None,
    };
    let us = hud::Units::Mph;
    assert_eq!(top_bar(Some(&row("Skyline GT '99")), us).0, "Skyline GT '99");
    assert_eq!(top_bar(Some(&row("CL 3.2 `99")), us).0, "CL 3.2 `99");
    assert_eq!(top_bar(Some(&row("R390 GT1 RoadCar'99")), us).0, "R390 GT1 RoadCar'99");
    assert_eq!(top_bar(Some(&row("Mustang GT")), us).0, "Mustang GT '99");
}
