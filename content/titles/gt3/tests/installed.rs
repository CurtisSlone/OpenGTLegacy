//! GT3's installed folder (`ovol-install` on the disc) against the disc and a converted OVol (run with `--ignored`;
//! needs the disc image, the installed folder and the OVol, all read only): `GT3_DISC`, `GT3_OVOL` as in `data.rs`,
//! `GT3_INSTALLED` (the installed OVol root, holding `gt3/`; default `~/.cache/gt-legacy/ovol/gt3`;
//! each test is skipped with a note when it is absent).
//!
//! `cargo test --release -p title-gt3 --test installed -- --ignored --nocapture`
//!
//! The disc-reading tests of the same steps are in `parts.rs` (step 2), `draw.rs` and `courses.rs` (step 4).

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use ovol::format::sha256;
use ovol::insert::{Field, inserted};
use title_disc::image::Image;
use ovol::io::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use ovol::models::records::course::{Cell, Course, MaterialLight, Physics};
use ovol::models::records::origin::Origin;
use ovol::models::records::texture::TexSet;
use title_gt3::install::{DATA_TOOL, DATA_VERSION};
use title_gt3::vol::{Gt3Disc, Inflated};
use title_gt3::{data, parts};

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn disc_path() -> PathBuf {
    std::env::var_os("GT3_DISC")
        .map(PathBuf::from)
        .expect("set GT3_DISC to the disc image")
}

fn reference() -> Volume {
    let root = std::env::var_os("GT3_OVOL")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/ovol-v2-1203b"));
    Volume::open(&root.join("gt3")).expect("the converted OVol's GT3 volume")
}

/// The installed OVol root (`GT3_INSTALLED`, default `~/.cache/gt-legacy/ovol/gt3`; skipped with a
/// note when it holds no `gt3` volume).
fn installed() -> Option<PathBuf> {
    let root = std::env::var_os("GT3_INSTALLED")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/ovol/gt3"));
    if root.join("gt3").is_dir() {
        Some(root)
    } else {
        eprintln!("{}: no installed GT3 volume, skipped", root.display());
        None
    }
}

fn record<T: Codec>(v: &Volume, id: &str, kind: Kind, sub: u32) -> Option<T> {
    let k = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub,
    };
    let u = v.unpacked(&k)?.ok()?;
    decode_blocks::<T>(&u, id).ok()
}

fn enc<T: Codec>(x: &T) -> Vec<u8> {
    encode_blocks(x).unwrap_or_default()
}

/// The markers the sector sets hold, as (type, key, f32 bits), sorted.
fn sector_marks(p: &Physics) -> Vec<(u16, u16, u32)> {
    let mut v: Vec<(u16, u16, u32)> = p
        .sector_sets
        .iter()
        .flat_map(|s| s.lines.iter().map(move |l| (s.tag[0], s.tag[1], l.raw)))
        .collect();
    v.sort_unstable();
    v
}

/// The same from the route marks (v1's form: the key as `side`, 0xFFFF as None; the distance as an f64).
fn route_marks(p: &Physics) -> Vec<(u16, u16, u32)> {
    let mut v: Vec<(u16, u16, u32)> = p
        .route_marks
        .iter()
        .flat_map(|r| &r.marks)
        .map(|m| (m.kind, m.side.unwrap_or(0xFFFF), (m.dist_m as f32).to_bits()))
        .collect();
    v.sort_unstable();
    v
}

/// The physics without its sector sets (the reference was written before them).
fn without_sectors(p: &Physics) -> Physics {
    Physics {
        sector_sets: Vec::new(),
        road_shade: Vec::new(),
        snow: false,
        ..p.clone()
    }
}

/// Step 2 as installed: the OVol folder `ovol-install` wrote from the disc holds every part with its `Origin` (the
/// file names in order, the disc and part) and each file as stored (length and SHA-256 in the index).
#[test]
#[ignore = "needs a GT3 disc image and an installed OVol"]
fn step2_installed_ovol_holds_the_parts() {
    let Some(root) = installed() else { return };
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let disc = parts::identity(&gt3).expect("identity");
    let v = Volume::open(&root.join("gt3")).expect("installed GT3 volume");
    let mut rows: BTreeMap<(String, u32, u32), (u64, [u8; 32])> = BTreeMap::new();
    for i in 0..v.index.len() {
        let r = v.index.row(i);
        rows.insert(
            (v.index.id(r.id).to_string(), r.kind, r.sub),
            (r.unpacked, r.sha_unpacked),
        );
    }
    let mut files = 0usize;
    for (part, list) in parts::parts(&gt3) {
        let id = parts::part_id(&disc, &part);
        let k = Key {
            id: id.clone(),
            kind: Kind::Origin.tag(),
            sub: 0,
        };
        let o: Origin = decode_blocks(&v.unpacked(&k).expect("origin").expect("origin bytes"), &id).expect("origin");
        assert_eq!(
            o.inputs.iter().map(|i| i.name.clone()).collect::<Vec<_>>(),
            list,
            "{part}: inputs"
        );
        assert_eq!(
            (o.found_on[0].disc.as_str(), o.found_on[0].code.as_str()),
            (disc.as_str(), part.as_str())
        );
        for (sub, n) in list.iter().enumerate() {
            let b = parts::file(&gt3, n).unwrap_or_else(|e| panic!("{n}: {}", e.0));
            let got = rows
                .get(&(id.clone(), Kind::Source.tag(), sub as u32))
                .unwrap_or_else(|| panic!("{n}: no entry"));
            assert_eq!(*got, (b.len() as u64, sha256(&b)), "{part} {n}");
            files += 1;
        }
    }
    // (step 4's cars and catalog are checked by the tests below)
    let part_rows = rows.keys().filter(|k| k.0.starts_with("gt3-disc-")).count();
    assert_eq!(
        part_rows,
        files + parts::parts(&gt3).len(),
        "part entries beyond the parts' origins and files"
    );
    println!("{}: {files} source entries as stored on the disc", root.display());
}

/// Step 4 as installed: the OVol folder `ovol-install` wrote from the disc holds each car whole in
/// `cars/<id>.ovf` (its car record with the reference's visual and rows and the step 3 spec and description, the
/// reference's texture set, an `Origin` made by this installer) and the catalog with a line per car.
#[test]
#[ignore = "needs a GT3 disc image, an installed OVol and a converted OVol"]
fn step4_installed_ovol_holds_the_cars() {
    let Some(root) = installed() else { return };
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let dbs = data::paramdbs(&Inflated(&gt3)).expect("paramdbs");
    let disc = parts::identity(&gt3).expect("identity");
    let got = Volume::open(&root.join("gt3")).expect("installed GT3 volume");
    let v = reference();
    let models = parts::cars(&gt3);
    for m in &models {
        let id = data::car_id(m);
        assert!(
            root.join("gt3/cars").join(format!("{id}.ovf")).is_file(),
            "{id}: no car file"
        );
        let c: Car = record(&got, &id, Kind::Car, 0).unwrap_or_else(|| panic!("{id}: no car record"));
        let r: Car = record(&v, &id, Kind::Car, 0).expect("reference car");
        // the reflection passes are tagged with their GS state since the reference
        assert_eq!(
            enc(&title_gt3::draw::car::with_legacy_reflection_passes(&c.visual)),
            enc(&r.visual),
            "{id}: visual"
        );
        assert!(c.paint_lighting.is_some(), "{id}: no paint lighting");
        assert_eq!(enc(&c.rows), enc(&r.rows), "{id}: rows");
        let d = data::car(&dbs, m).expect("car data");
        assert_eq!(
            enc(&c.spec),
            enc(&d.as_ref().map(|d| d.spec.clone()).unwrap_or_default()),
            "{id}: spec"
        );
        let t: TexSet = record(&got, &id, Kind::TexSet, 0).unwrap_or_else(|| panic!("{id}: no texture set"));
        let rt: TexSet = record(&v, &id, Kind::TexSet, 0).expect("reference textures");
        assert_eq!(enc(&t), enc(&rt), "{id}: textures");
        let o: Origin = record(&got, &id, Kind::Origin, 0).unwrap_or_else(|| panic!("{id}: no origin"));
        assert_eq!(o.made_by[0].tool.name, DATA_TOOL);
        assert_eq!(o.made_by[0].tool.version, Some(DATA_VERSION));
        assert_eq!(
            (o.found_on[0].disc.as_str(), o.found_on[0].code.as_str()),
            (disc.as_str(), m.as_str())
        );
        assert_eq!(o.inputs[0].name, format!("cars/day/{m}"));
    }
    let cat: Catalog = record(&got, CATALOG_ID, Kind::Catalog, 0).expect("catalog");
    assert_eq!(cat.cars.len(), models.len(), "catalog car lines");
    println!(
        "{}: {} cars whole, catalog {} car lines",
        root.display(),
        models.len(),
        cat.cars.len()
    );
}

/// Step 4 as installed: the OVol folder `ovol-install` wrote from the disc holds each course whole in
/// `courses/<id>.ovf` (its head, texture set, physics and cells equal to the reference's, an `Origin` made by this
/// installer naming the course file) and the catalog with a line per course and per car.
#[test]
#[ignore = "needs a GT3 disc image, an installed OVol and a converted OVol"]
fn step4_installed_ovol_holds_the_courses() {
    let Some(root) = installed() else { return };
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let disc = parts::identity(&gt3).expect("identity");
    let got = Volume::open(&root.join("gt3")).expect("installed GT3 volume");
    let v = reference();
    let names = parts::courses(&gt3);
    // per set kind and tag: (lines, courses)
    let mut sectors: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    // courses with car light 0..3 and scene light 0..3 on; lamps
    let (mut lights_on, mut lamps) = ([0usize; 8], 0);
    let mut named = 0;
    let mut lit_courses = 0;
    for n in &names {
        let id = data::course_id(n);
        assert!(
            root.join("gt3/courses").join(format!("{id}.ovf")).is_file(),
            "{id}: no course file"
        );
        let c: Course = record(&got, &id, Kind::Course, 0).unwrap_or_else(|| panic!("{id}: no course record"));
        let r: Course = record(&v, &id, Kind::Course, 0).expect("reference course");
        // the lighting is new since the reference (None there): filled from Env0 and the road's lamps
        let l = c.lighting.as_ref().unwrap_or_else(|| panic!("{id}: no lighting"));
        assert_eq!(
            (l.car_lights.len(), l.scene_lights.len()),
            (4, 4),
            "{id}: lights in place"
        );
        for (k, x) in l.car_lights.iter().chain(&l.scene_lights).enumerate() {
            lights_on[k] += usize::from(x.on);
        }
        lamps += l.lamps.len();
        // the names are new since the reference (none there): the database's and the Arcade menus'
        named += usize::from(!c.names.is_empty());
        let bare = |c: &Course| Course {
            lighting: None,
            time: None,
            names: Vec::new(),
            look: None,
            ..c.clone()
        };
        // the look is new since the reference: one light per material; with lit packets, those packets' own
        // materials (named `@L<material>`) and normals, so the head matches the reference only without them
        let look = c.look.as_ref().unwrap_or_else(|| panic!("{id}: no course look"));
        assert_eq!(look.materials.len(), c.materials.len(), "{id}: a light per material");
        if look.materials.iter().any(|m| matches!(m, MaterialLight::Lit(_))) {
            lit_courses += 1;
            let plain = |c: &Course| -> Vec<String> {
                let mut v: Vec<String> = c
                    .materials
                    .iter()
                    .map(|m| m.name.split('@').next().unwrap_or("").to_string())
                    .collect();
                v.sort();
                v.dedup();
                v
            };
            assert_eq!(plain(&c), plain(&r), "{id}: material names but the lit marks");
        } else {
            assert_eq!(enc(&bare(&c)), enc(&r), "{id}: course but lighting, names and look");
        }
        let t: TexSet = record(&got, &id, Kind::TexSet, 0).unwrap_or_else(|| panic!("{id}: no texture set"));
        let rt: TexSet = record(&v, &id, Kind::TexSet, 0).expect("reference textures");
        assert_eq!(enc(&t), enc(&rt), "{id}: textures");
        let p: Physics = record(&got, &id, Kind::Physics, 0).unwrap_or_else(|| panic!("{id}: no physics"));
        let rp: Physics = record(&v, &id, Kind::Physics, 0).expect("reference physics");
        assert_eq!(
            sector_marks(&p),
            route_marks(&rp),
            "{id}: sector sets against the reference's marks"
        );
        assert_eq!(enc(&without_sectors(&p)), enc(&without_sectors(&rp)), "{id}: physics");
        for s in &p.sector_sets {
            let e = sectors.entry(format!("{:?} {:?}", s.kind, s.tag)).or_insert((0, 0));
            e.0 += s.lines.len();
            e.1 += 1;
        }
        for k in 0..r.cells.len() as u32 {
            let a: Option<Cell> = record(&got, &id, Kind::Cell, k);
            let b: Option<Cell> = record(&v, &id, Kind::Cell, k);
            assert_eq!(a.as_ref().map(enc), b.as_ref().map(enc), "{id}: cell {k}");
        }
        let o: Origin = record(&got, &id, Kind::Origin, 0).unwrap_or_else(|| panic!("{id}: no origin"));
        assert_eq!(o.made_by[0].tool.name, DATA_TOOL);
        assert_eq!(o.made_by[0].tool.version, Some(DATA_VERSION));
        assert_eq!(
            (o.found_on[0].disc.as_str(), o.found_on[0].code.as_str()),
            (disc.as_str(), n.as_str())
        );
        assert_eq!(
            (o.inputs[0].name.clone(), o.inputs[0].sha),
            (format!("courses/EU/{n}"), None)
        );
        // then the files its names came from
        assert!(
            o.inputs[1..]
                .iter()
                .all(|i| i.sha.is_none() && (i.name.starts_with("database/") || i.name.ends_with("/arcade1.pmb"))),
            "{id}: origin inputs {:?}",
            o.inputs
        );
        assert_eq!(o.inputs.len() > 1, !c.names.is_empty(), "{id}: name inputs");
    }
    for (k, (lines, courses)) in &sectors {
        println!("sector sets {k}: {lines} lines on {courses} courses");
    }
    println!(
        "lights on (courses): car {:?}, scene {:?}; lamps {lamps}",
        &lights_on[..4],
        &lights_on[4..]
    );
    // the census: the data logger's lines (type 2 key 1) and the timing gates (type 2 key 0)
    assert_eq!(sectors.get("Logger [2, 1]"), Some(&(1175, 73)), "logger lines");
    assert_eq!(sectors.get("Splits [2, 0]"), Some(&(115, 53)), "timing gates");
    // the earlier port named 76 of the 80 (its)
    println!("courses named: {named} of {}", names.len());
    println!("courses with lit packets: {lit_courses} of {}", names.len());
    assert!(named >= 76, "{named} courses named");
    let cat: Catalog = record(&got, CATALOG_ID, Kind::Catalog, 0).expect("catalog");
    assert_eq!(cat.courses.len(), names.len(), "catalog course lines");
    assert_eq!(cat.cars.len(), parts::cars(&gt3).len(), "catalog car lines");
    let ref_cat: Catalog = record(&v, CATALOG_ID, Kind::Catalog, 0).expect("the reference's catalog");
    for l in &cat.courses {
        let r: Course = record(&v, &l.id, Kind::Course, 0).expect("reference course");
        assert_eq!(l.length_m, r.length_m, "{}: catalog length", l.id);
        let p: Physics = record(&got, &l.id, Kind::Physics, 0).expect("installed physics");
        assert_eq!(l.surface, data::main_ground(&p), "{}: catalog surface", l.id);
        let c: Course = record(&got, &l.id, Kind::Course, 0).expect("installed course");
        assert_eq!(l.names, c.names, "{}: catalog names", l.id);
        let theirs = ref_cat.courses.iter().find(|x| x.id == l.id).and_then(|x| x.surface);
        assert_eq!(l.surface, theirs, "{}: catalog surface against the reference", l.id);
    }
    println!(
        "{}: {} courses whole, catalog {} course and {} car lines",
        root.display(),
        names.len(),
        cat.courses.len(),
        cat.cars.len()
    );
}

/// Every record of the installed OVol read through the typed read (kind and kind version checked;
/// `Volume::verify_records`, `Ovol::read_record`, `Ovol::read_each`): no errors.
#[test]
#[ignore = "needs an installed GT3 OVol"]
fn every_record_reads_typed() {
    use ovol::io::Ovol;
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    use ovol::models::records::RecordError;
    use ovol::models::records::car::Car;
    use ovol::models::records::catalog::{CATALOG_ID, Catalog};

    let root = std::env::var_os("GT3_INSTALLED").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".cache/gt-legacy/ovol/gt3")
    });
    let o = Ovol::open(&root).expect("OVol");
    assert!(o.incomplete.is_empty(), "install incomplete: {:?}", o.incomplete);
    let mut errors = Vec::new();
    let mut cars = 0;
    for (name, v) in &o.volumes {
        let (counts, bad) = v.verify_records();
        let line: Vec<String> = counts.iter().map(|(k, n)| format!("{} {n}", k.name())).collect();
        eprintln!("{}: {}; {} errors", name.dir(), line.join(", "), bad.len());
        errors.extend(bad.into_iter().map(|(k, e)| format!("{} {k:?}: {e}", name.dir())));
        for i in 0..v.index.len() {
            let r = v.index.row(i);
            if r.kind == Kind::Car.tag() {
                let key = v.index.entry(&r).key;
                cars += 1;
                if let Some(Err(e)) = o.read_record::<Car>(&key) {
                    errors.push(format!("OVol {}: {e}", key.id));
                }
            }
        }
    }
    let ck = Key {
        id: CATALOG_ID.into(),
        kind: Kind::Catalog.tag(),
        sub: 0,
    };
    let each = o.read_each::<Catalog>(&ck);
    assert!(!each.is_empty(), "no catalog");
    for (name, c) in &each {
        if let Err(e) = c {
            errors.push(format!("{} catalog: {e}", name.dir()));
        }
    }
    assert!(
        matches!(o.read_record::<Catalog>(&ck), Some(Err(RecordError::PerVolume { .. }))),
        "the catalog is per volume"
    );
    eprintln!(
        "{cars} cars through Ovol::read_record, {} catalogs through Ovol::read_each",
        each.len()
    );
    assert!(
        errors.is_empty(),
        "{} typed read errors, first: {:?}",
        errors.len(),
        errors.iter().take(10).collect::<Vec<_>>()
    );
}

/// Course layouts from the insertion file and the shared `Makers` record in `meta` (makers-layouts):
/// every catalog line's layout is the file's, marked in the course's `Origin` with its file and line; the `meta`
/// volume holds the makers file's record (and its `Origin`), and every car's maker is one of its ids.
#[test]
#[ignore = "needs an installed GT3 volume"]
fn layouts_and_makers_from_the_insertion_files() {
    use ovol::io::Ovol;
    use ovol::models::container::key::Key;
    use ovol::models::records::catalog::CATALOG_ID;
    use ovol::models::records::meta::{MAKERS_ID, Makers};
    let root: PathBuf = match installed() {
        Some(r) => r,
        None => return,
    };
    let o = Ovol::open(&root).expect("ovol");
    let key = |kind: Kind, id: &str| Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    };
    let decided = assets::repository_decided().expect("the game volume");
    let ins = decided.inserts("gt3").expect("GT3's facts");
    let cats = o.read_each::<Catalog>(&key(Kind::Catalog, CATALOG_ID));
    let cat = cats.into_iter().next().expect("a catalog").1.expect("catalog reads");
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for l in &cat.courses {
        let want = ins.get(&l.id, Field::Layout);
        assert_eq!(
            l.layout,
            want.and_then(|e| ovol::insert::layout(&e.value)),
            "{}: layout",
            l.id
        );
        let og = o
            .read_record::<Origin>(&key(Kind::Origin, &l.id))
            .expect("course origin")
            .expect("origin reads");
        let marks = inserted(&og, Field::Layout);
        assert_eq!(
            marks,
            want.map(|e| vec![e.value.as_str()]).unwrap_or_default(),
            "{}: mark",
            l.id
        );
        if let Some(e) = want {
            let at = ins.mark(e);
            assert!(
                og.made_by
                    .iter()
                    .any(|s| s.settings.iter().any(|(k, v)| k == "insert" && *v == at)),
                "{at}"
            );
        }
        *counts.entry(format!("{:?}", l.layout)).or_default() += 1;
    }
    println!("layouts: {counts:?}");
    assert_eq!(
        counts,
        BTreeMap::from([("Some(Circuit)", 43), ("Some(PointToPoint)", 37)].map(|(k, v)| (k.to_string(), v)))
    );
    let m = o
        .read_record::<Makers>(&key(Kind::Makers, MAKERS_ID))
        .expect("a Makers record in meta")
        .expect("makers read");
    let (want, origin) = (&decided.makers, &decided.makers_origin);
    assert_eq!(m, *want);
    let mo = o
        .read_record::<Origin>(&key(Kind::Origin, MAKERS_ID))
        .expect("makers origin")
        .expect("origin reads");
    assert_eq!(mo, *origin);
    let unknown: Vec<&str> = cat
        .cars
        .iter()
        .filter_map(|c| c.description.maker.as_deref())
        .filter(|id| !m.makers.iter().any(|x| x.id == *id))
        .collect();
    println!(
        "makers: {}, cars' makers unknown to the record: {unknown:?}",
        m.makers.len()
    );
    assert!(unknown.is_empty());
}
