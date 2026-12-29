use super::*;

fn car(id: &str, title: &str, name: &str, maker: Option<&str>, hidden: bool) -> Car {
    Car {
        root: 0,
        id: id.into(),
        title: title.into(),
        name: name.into(),
        year: Some(1999),
        maker: maker.map(str::to_string),
        hidden,
        sale: Sale::For(9_000),
        worth: Some(9_000),
        ..Car::default()
    }
}

fn sample() -> Lineup {
    Lineup::build(
        vec![
            car("gt4-a", "gt4", "Skyline", Some("nissan"), false),
            car("gt2-b", "gt2", "Skyline", Some("nissan"), false),
            car("gt3-c", "gt3", "Z-tune", Some("nismo"), false),
            car("gt2-d", "gt2", "Supra", Some("toyota"), false),
            car("gt4-e", "gt4", "Mystery", None, false),
            car("gt4-f", "gt4", "Ghost", Some("no-such-maker"), false),
            car("gt4-g", "gt4", "Hidden one", Some("aston-martin"), true),
            car("gt1-h", "gt1", "Altima", Some("nissan"), false),
        ],
        &MakerTable::new(Some(&crate::dealers::tests::shared_record())),
    )
}

#[test]
fn every_car_is_in_exactly_one_dealer() {
    let l = sample();
    l.check().unwrap();
    let names: Vec<&str> = l.dealers.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Aston Martin", "Nissan", "Toyota", "Other"]);
    // NISMO under Nissan; Nissan's cars by title
    let n = &l.dealers[1];
    let ids: Vec<&str> = n.cars.iter().map(|&c| l.cars[c].id.as_str()).collect();
    assert_eq!(ids, ["gt1-h", "gt2-b", "gt3-c", "gt4-a"]);
    assert_eq!(n.country.as_deref(), Some("jp"));
    assert_eq!(l.titles(1, false), ["gt1", "gt2", "gt3", "gt4"]);
    // no maker and an unknown maker: Other
    let o: Vec<&str> = l.others().iter().map(|c| c.id.as_str()).collect();
    assert_eq!(o, ["gt4-f", "gt4-e"]);
    // a dealer with only hidden cars is not listed unless asked
    assert_eq!(l.listed(false), [1, 2, 3]);
    assert_eq!(l.listed(true), [0, 1, 2, 3]);
    assert_eq!(l.shown(0, false), Vec::<usize>::new());
    assert_eq!(l.coverage()[3], ("gt4".to_string(), 4, 3));
}

#[test]
fn the_check_finds_a_car_twice_or_missing() {
    let mut l = sample();
    let c = l.dealers[1].cars[0];
    l.dealers[2].cars.push(c);
    assert!(l.check().unwrap_err().contains("in 2 dealers"));
    l.dealers[2].cars.pop();
    l.dealers[1].cars.remove(0);
    assert!(l.check().unwrap_err().contains("in 0 dealers"));
}

/// The real installs, when `GTL_DEALERS_ROOTS` names them (colon-separated OVol roots): every installed car is
/// in exactly one dealer. Without the variable there is nothing to read (no game data in the repository).
#[test]
fn every_installed_car_is_in_exactly_one_dealer() {
    let Ok(v) = std::env::var("GTL_DEALERS_ROOTS") else {
        eprintln!("GTL_DEALERS_ROOTS not set: skipped");
        return;
    };
    let paths: Vec<std::path::PathBuf> = v.split(':').filter(|s| !s.is_empty()).map(Into::into).collect();
    let roots = content_library::open_roots(&paths, engine_ui::log);
    let inst = crate::dealers::catalog_read(&roots);
    assert!(!inst.cars.is_empty(), "no cars installed in {v}");
    let l = Lineup::build(Lineup::cars_of(&inst, &catalog::price::computed(&inst.cars)), &MakerTable::new(inst.makers.as_ref()));
    l.check().unwrap();
    let placed: usize = l.dealers.iter().map(|d| d.cars.len()).sum();
    assert_eq!(placed, inst.cars.len());
    eprintln!(
        "{} cars in {} dealers (makers from {})",
        placed,
        l.dealers.len(),
        l.source.name()
    );
}

impl Default for Car {
    fn default() -> Car {
        Car {
            root: 0,
            id: String::new(),
            title: String::new(),
            name: String::new(),
            year: None,
            maker: None,
            hidden: false,
            sale: Sale::Not(catalog::sale::NotForSale::NoPrice),
            worth: None,
            priced: None,
            power_w: None,
            mass_kg: None,
            layout: None,
            used: None,
        }
    }
}
