use super::*;

#[test]
fn a_name_without_maker_year_and_brackets() {
    let m = |n, k| model_words(n, k).join(" ");
    assert_eq!(m("Nissan SKYLINE GT-R V-spec (R34) `99", "Nissan"), "skyline gtr vspec");
    assert_eq!(m("Skyline GT-R V-spec(R34)", "Nissan"), "skyline gtr vspec");
    assert_eq!(m("Toyota Celica'84", "Toyota"), "celica");
    assert_eq!(m("Mazda FDRX7 TypeRB", "Mazda"), "rx7 typerb");
    assert_eq!(m("Mazda RX-7 Type RB '96", "Mazda"), "rx7 type rb");
    assert_eq!(m("Aston Martin DB7 Vantage Coupe `00", "Aston Martin"), "db7 vantage coupe");
    assert_eq!(m("NSX '90", "Honda"), "nsx");
}

#[test]
fn the_figures_read() {
    let t = "version\t2\ntool\tmixed-cars\t1\nfit\tclassic\troad\t13\t-0.2\t13.5\t-0.1\n\
                 car\tgt4-a\t100000\t120000\tx\t130000\tkind=road\tyear=1985\nlisted\t7\t1\t2\t3\t4\narcade\t7\t5\t6\t7\t8\n";
    let f = Figures::parse(t).unwrap();
    let a = &f.cars["gt4-a"];
    assert_eq!((a.kind, a.year), (Some(CarKind::Road), Some(1985)));
    assert_eq!(a.pace[1], Some(Measured::NotFinished));
    assert_eq!(f.listed(EventSource::GtMode, 7, Profile::Modern), Some(Pace([3f64.ln(), 4f64.ln()])));
    assert_eq!(f.listed(EventSource::Arcade, 7, Profile::Classic), Some(Pace([5f64.ln(), 6f64.ln()])));
    assert!(f.estimate(Profile::Classic, false, 200.0).is_some());
    assert!(f.estimate(Profile::Modern, false, 200.0).is_none());
    for bad in ["", "version\t1\n", "version\t2\ncar\tgt4-a\t1\n", "version\t2\nwhat\n"] {
        assert!(Figures::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_shipped_file_reads() {
    let f = Figures::parse(FILE).expect("data/mixed-cars.tsv");
    assert!(f.arcade.len() >= 32, "the four classes' eight cars: {}", f.arcade.len());
    assert!(f.cars.len() > 1000 && f.listed.len() > 500, "{} cars, {} listed", f.cars.len(), f.listed.len());
    assert!(f.fits.iter().flatten().all(Option::is_some));
}
