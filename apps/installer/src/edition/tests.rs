use super::*;

/// A mod whose files all sit where its game's do, or another disc of one serial, still has parts of its own.
#[test]
fn a_disc_has_an_identity_of_its_own() {
    let ed = |t: &str| Edition::new(t, t).unwrap();
    let none = BTreeMap::new();
    assert_eq!(disc_of("SCUS-94488#aa", "SCUS-94488#bb", &none, &ed("a")), "SCUS-94488#aa");
    let a = disc_of("SCUS-94194", "SCUS-94194", &none, &ed("a"));
    assert!(a.starts_with("SCUS-94194#") && a.len() == 19, "{a}");
    assert_ne!(a, disc_of("SCUS-94194", "SCUS-94194", &none, &ed("b")));
    let had = BTreeMap::from([("a".to_string(), "X#1".to_string())]);
    assert_eq!(disc_of("X#1", "X#0", &had, &ed("a")), "X#1", "the same mod again");
    assert!(!["X#1", "X#0"].contains(&disc_of("X#1", "X#0", &had, &ed("b")).as_str()));
}
use title_disc::addon::{Adder, CarIn, CourseIn, CourseRecords, With};
use ovol::models::records::car::{Description, Visual};
use ovol::models::records::catalog::{CarLine, CourseLine, NOT_OFFERED, SourceFacts};
use ovol::models::records::course::{Course, Physics};
use ovol::models::records::origin::Part;
use ovol::models::records::texture::TexSet;

const STOCK: &str = "SCUS-97328#0";

fn car(mass: f64) -> Car {
    Car {
        id: "gt4-a".into(),
        description: Description { names: vec![("en-US".into(), "A".into())], ..Default::default() },
        spec: {
            let mut s = ovol::models::records::spec::CarSpec::default();
            s.body.mass_kg = Some(mass);
            s
        },
        rows: Vec::new(),
        tuning: None,
        engine_sound: None,
        visual: Visual {
            lods: Vec::new(),
            body: Default::default(),
            paints: Vec::new(),
            wheels: Vec::new(),
            lights: Vec::new(),
            night: None,
            placement: None,
        },
        paint_lighting: None,
        draw: None,
        facts: None,
        paint_swatches: None,
    }
}

fn course(id: &str, road: [f32; 2]) -> CourseRecords {
    let length_m = 400.0;
    CourseRecords {
        course: Course {
            id: id.into(),
            names: vec![("en-US".into(), "C".into())],
            length_m: Some(length_m),
            cells: Vec::new(),
            materials: Vec::new(),
            shared: Vec::new(),
            resident: Vec::new(),
            lods: Vec::new(),
            scene: None,
            lighting: None,
            exposure: None,
            time: None,
            look: None,
            resident_draw: Vec::new(),
            sky_light: None,
        },
        physics: Physics {
            id: id.into(),
            length_m,
            length_raw: 6400,
            unit_m: 1.0 / 16.0,
            road_points: vec![[0, road[0] as i32, 0], [1600, 32, 0], [1600, road[1] as i32, 1600]],
            road_tris: vec![[0, 1, 2]],
            road_surface: vec![0],
            road_flags: vec![0],
            road_section: vec![0],
            walls: Vec::new(),
            sections: Vec::new(),
            timing: Vec::new(),
            grid: Vec::new(),
            starts: Vec::new(),
            grid_unit_m: 1.0 / 16.0,
            grid_heading_raw: 1024,
            ai_lines: Vec::new(),
            surfaces: None,
            route_marks: None,
            pit_lines: None,
            ai_file: None,
            sector_sets: Vec::new(),
            road_shade: Vec::new(),
            snow: false,
        },
        textures: TexSet::default(),
        cells: Vec::new(),
        map: None,
        classic: None,
    }
}

fn from(disc: &str, code: &str) -> Origin {
    Origin {
        made_by: vec![Step { tool: title_gt4::edition::tool(), settings: Vec::new() }],
        inputs: Vec::new(),
        parts: Vec::<Part>::new(),
        found_on: vec![Found { disc: disc.into(), code: code.into() }],
    }
}

fn line_of(id: &str) -> CourseLine {
    CourseLine {
        id: id.into(),
        names: vec![("en-US".into(), "C".into())],
        length_m: Some(400.0),
        layout: None,
        surface: None,
        reverse_of: None,
        source: SourceFacts::default(),
    }
}

/// An installed `gt4` volume with one car and one course.
fn installed_game(root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    let note = LockNote { whole: true, ids: Vec::new() };
    let inst = Installer::begin(root, VolumeName::Gt4, Writer::Install, &note).unwrap();
    let put = |path: &str, recs: Vec<(&str, Kind, Vec<u8>)>| {
        let mut c = Contents::new();
        for (id, kind, d) in recs {
            let bytes = store_many(&[&d], LEVEL_INSTALL, 1).unwrap().remove(0);
            c.insert(edition::key(id, kind), stored(kind, &d, bytes));
        }
        inst.put(path, &c).unwrap();
    };
    let (a, c) = (car(1000.0), course("gt4-c", [32.0, 32.0]));
    put("cars/gt4-a.ovf", vec![
        ("gt4-a", Kind::Car, encode_blocks(&a).unwrap()),
        ("gt4-a", Kind::TexSet, encode_blocks(&TexSet::default()).unwrap()),
        ("gt4-a", Kind::Origin, encode_blocks(&from(STOCK, "a")).unwrap()),
    ]);
    put("courses/gt4-c.ovf", vec![
        ("gt4-c", Kind::Course, encode_blocks(&c.course).unwrap()),
        ("gt4-c", Kind::Physics, encode_blocks(&c.physics).unwrap()),
        ("gt4-c", Kind::TexSet, encode_blocks(&c.textures).unwrap()),
        ("gt4-c", Kind::Origin, encode_blocks(&from(STOCK, "c")).unwrap()),
    ]);
    put("discs/gt4-disc-x-y.ovf", vec![("gt4-disc-x-y", Kind::Origin, encode_blocks(&from(STOCK, "y")).unwrap())]);
    let line = CarLine {
        id: a.id.clone(),
        description: a.description.clone(),
        power_w: None,
        torque_nm: None,
        mass_kg: Some(1000.0),
        length_m: None,
        displacement_cc: None,
        layout: None,
        source: SourceFacts::default(),
    };
    let catalog = Catalog { cars: vec![line], courses: vec![line_of("gt4-c")] };
    put(CATALOG_FILE, vec![(CATALOG_ID, Kind::Catalog, encode_blocks(&catalog).unwrap())]);
    inst.commit().unwrap();
}

/// Adds a mod with a heavier car A, a course C with another road and a new one (not offered by its own Arcade Mode) as
/// `tag`, from disc `disc`. The number of tracks the player is told.
fn add(root: &Path, tag: &str, disc: &str) -> Result<usize, String> {
    let ed = Edition::new(tag, tag).unwrap();
    let decided = Decided::default();
    let vol = Volume::open(&root.join("gt4")).unwrap();
    let stock = Installed::open(&vol, "GT4", &title_gt4::edition::tool(), None).map_err(|e| e.0)?;
    let build = |each: &mut dyn FnMut(Item) -> Result<(), Error>| {
        let step = from("", "").made_by.remove(0);
        let decided = &decided;
        let with = With { ed: &ed, which: Which::Every, step, tune: &|_| None, line: None, always: false, decided };
        let mut add = Adder::new(with, &stock)?;
        add.read_cars(&|_| {}, &|_, _| true)?;
        let c = CarIn { code: "a".into(), car: car(1200.0), textures: TexSet::default(), origin: from(disc, "a"), sound: None };
        add.car(c, &|_| {}, each)?;
        for (id, road) in [("gt4-c", [32.0, 40.0]), ("gt4-n", [48.0, 32.0]), ("gt4-lasvegas", [64.0, 32.0])] {
            let records = course(id, road);
            let offered = Some(id != "gt4-n");
            let c = CourseIn { code: id.into(), records, origin: from(disc, id), line: line_of(id), offered };
            add.course(c, each)?;
        }
        Ok(add.finish())
    };
    let src = Source {
        volume: VolumeName::Gt4,
        disc: disc.into(),
        part_id: title_gt4::parts::part_id,
        tool: ("t", 1),
        stock: (stock.disc.clone(), stock.editions.clone()),
        files: &|_, _| Ok(Vec::new()),
        build: &build,
    };
    let how = How { ed: &ed, which: Which::Every, tune: &|_| None, threads: 1, dry: false, decided: &decided };
    let ready = gather(&src, &vol, root, &how)?.ok_or("nothing")?;
    let tracks = ready.tracks;
    write(ready, root, None, &ed)?;
    Ok(tracks)
}

/// Two mods that bring the same car and tracks each have their own: taking one out, or adding it again, leaves the
/// other's as they are. The number of tracks told is of those in Arcade Mode.
#[test]
fn each_mod_is_whole_by_itself() {
    let root = std::env::temp_dir().join(format!("ovol-mods-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    installed_game(&root);
    let before = std::fs::read(root.join("gt4/cars/gt4-a.ovf")).unwrap();
    let ids = || {
        let vol = Volume::open(&root.join("gt4")).unwrap();
        let c: Catalog = edition::record(&vol, CATALOG_ID, Kind::Catalog).unwrap();
        let ids: Vec<String> = c.cars.iter().map(|c| &c.id).chain(c.courses.iter().map(|c| &c.id)).cloned().collect();
        // (each with its records, and nothing installed that is not listed)
        ids.iter().for_each(|id| assert!(edition::record::<Origin>(&vol, id, Kind::Origin).is_ok(), "{id}"));
        let files = files_of(&vol.dir, CARS).unwrap().len() + files_of(&vol.dir, COURSES).unwrap().len();
        assert_eq!(files, ids.len());
        ids
    };
    let of = |tag: &str| ids().into_iter().filter(|i| edition::tag_of(i) == Some(tag)).collect::<Vec<_>>();
    // (C: the new one is not offered, Las Vegas has no finish)
    assert_eq!(add(&root, "one", "M#1"), Ok(1));
    assert_eq!(of("one"), ["gt4-a~one", "gt4-c~one", "gt4-lasvegas~one", "gt4-n~one"]);
    let vol = Volume::open(&root.join("gt4")).unwrap();
    let hidden: Origin = edition::record(&vol, "gt4-n~one", Kind::Origin).unwrap();
    assert!(hidden.made_by[0].settings.iter().any(|(k, _)| k == NOT_OFFERED));
    drop(vol);
    assert_eq!(add(&root, "two", "M#2"), Ok(1));
    assert_eq!(of("two").len(), 4, "its own of each");
    // the first again, then out
    assert_eq!(add(&root, "one", "M#1"), Ok(1));
    assert_eq!((of("one").len(), of("two").len()), (4, 4));
    take_out(&root, None, VolumeName::Gt4, "one").unwrap();
    assert_eq!((of("one").len(), of("two").len()), (0, 4));
    take_out(&root, None, VolumeName::Gt4, "two").unwrap();
    assert_eq!(ids(), ["gt4-a", "gt4-c"]);
    assert!(std::fs::read(root.join("gt4/cars/gt4-a.ovf")).unwrap() == before);
    std::fs::remove_dir_all(&root).unwrap();
}
