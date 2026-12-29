//! GT4's installed folder against the converted OVol (run with `--ignored`; reads only): `GT4_INSTALLED` (the OVol
//! root `ovol-install` wrote, holding `gt4/`; default `~/.cache/gt-legacy/ovol/gt4`), `GT4_REF` (the
//! converted OVol's `gt4` volume, default `~/.cache/gt-legacy/ovol-v2-1203b/gt4`). The disc-reading tests (steps 2
//! and 3) are in `install.rs`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::compression::unpack;
use ovol::format::codec::decode_blocks;
use ovol::insert::{Field, NOT_IN_GAME, inserted};
use ovol::io::read::Volume;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::catalog::Catalog;
use ovol::models::records::course::{Cell, Course, Physics};
use ovol::models::records::origin::Origin;
use ovol::models::records::texture::TexSet;

fn reference() -> Option<Volume> {
    let p = std::env::var_os("GT4_REF").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".cache/gt-legacy/ovol-v2-1203b/gt4")
    });
    if !p.is_dir() {
        eprintln!("{}: no reference; comparisons skipped", p.display());
        return None;
    }
    Some(Volume::open(&p).expect("reference volume"))
}

/// id -> sub -> (unpacked length, SHA-256 unpacked, row number).
type Entries = BTreeMap<String, BTreeMap<u32, (u64, [u8; 32], usize)>>;

/// The reference's entries of one kind: id -> sub -> (unpacked length, SHA-256 unpacked, row number).
fn entries(v: &Volume, kind: Kind) -> Entries {
    let idx = &v.index;
    let mut m: Entries = BTreeMap::new();
    for i in 0..idx.len() {
        let r = idx.row(i);
        if r.kind == kind.tag() {
            m.entry(idx.id(r.id).to_string())
                .or_default()
                .insert(r.sub, (r.unpacked, r.sha_unpacked, i));
        }
    }
    m
}

fn record(v: &Volume, row: usize) -> Vec<u8> {
    let r = v.index.row(row);
    unpack(&v.read_row(&r).expect("read").bytes).expect("unpack")
}

/// A course head's stable frame against the reference: its ID, length, cells (range and bounds; the triangle count
/// moves with the pass split), levels of detail, scene settings and the resident groups' names. Left out: the
/// materials and meshes (since gt4-alpha keyed by each batch's own alpha test and split by draw pass), the lighting,
/// frame scale and time of day (new since the reference), the names (course-names).
fn course_frame(c: &Course) -> Vec<u8> {
    let mut f = c.clone();
    f.names.clear();
    f.lighting = None;
    f.exposure = None;
    f.time = None;
    f.materials.clear();
    f.shared.clear();
    for c in &mut f.cells {
        c.triangles = 0;
    }
    for g in &mut f.resident {
        g.meshes.clear();
        g.instances.clear();
    }
    ovol::format::codec::encode_blocks(&f).expect("encode")
}

/// An instance's place in a cell's frame: name, origin and linear part (as bits), layer, level of detail.
type Place = (String, [u64; 3], [[u32; 3]; 3], u32, Option<u8>);

/// A cell's stable frame: its index and its instances' places (name, origin, linear part, layer, level of detail),
/// in order, each place once (gt4-alpha's pass split places a mesh twice). Left out: the meshes and the instances'
/// mesh numbers.
fn cell_frame(c: &Cell) -> (u32, Vec<Place>) {
    let mut places: Vec<_> = c
        .instances
        .iter()
        .map(|i| {
            (
                i.name.clone(),
                i.origin.map(f64::to_bits),
                i.linear.map(|r| r.map(f32::to_bits)),
                i.layer,
                i.lod,
            )
        })
        .collect();
    places.dedup();
    (c.index, places)
}

/// Whether texture set `ours` holds `theirs` as its frame: the reference's textures' sizes in order, with the game's
/// own possibly adding textures between them (since gt4-alpha a picture used under two alpha tests is stored once per
/// test; the names are positions, `texture N`, so they move with the inserts).
fn texset_holds(ours: &TexSet, theirs: &TexSet) -> bool {
    let mut it = ours.textures.iter().map(|x| (x.width, x.height));
    theirs.textures.iter().all(|t| it.any(|o| o == (t.width, t.height)))
}

/// Step 4: an installed `gt4` volume (under `GT4_INSTALLED`, an OVol root, default
/// `~/.cache/gt-legacy/ovol/gt4`, made by `ovol-install`) against the reference: every reference
/// car whole (`Car`, `TexSet`, `Origin`, no `Source`), its visual frame and texture set compared; every reference course
/// whole (`Course`, `Physics`, its cells, `TexSet`, `Origin`, no `Source`): each record's SHA-256 compared, and where
/// it differs a stable frame (since gt4-alpha's course converter the materials, meshes and texture lists differ by
/// design): the course head's [`course_frame`], each cell's [`cell_frame`], the texture set's [`texset_holds`], the
/// physics without its sector sets (new since the reference); and the catalog's car and course lines in the same
/// order.
#[test]
#[ignore = "needs an installed GT4 volume"]
fn installed_folder_matches_the_reference() {
    let p = std::env::var_os("GT4_INSTALLED").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".cache/gt-legacy/ovol/gt4")
    });
    let inst = Volume::open(&p.join("gt4")).expect("installed volume");
    let Some(v) = reference() else { return };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut count = |k: String| *counts.entry(k).or_default() += 1;
    let mut kinds: BTreeMap<String, BTreeMap<u32, usize>> = BTreeMap::new();
    for i in 0..inst.index.len() {
        let r = inst.index.row(i);
        let id = inst.index.id(r.id);
        let group = if id.starts_with("gt4-disc-") { "disc" } else { "item" };
        let kind = Kind::from_tag(r.kind).map_or_else(|| format!("{:#x}", r.kind), |k| format!("{k:?}"));
        *kinds
            .entry(format!("{group} {kind}"))
            .or_default()
            .entry(r.sub.min(1))
            .or_default() += 1;
    }
    for (k, subs) in &kinds {
        println!("K\t{k}\t{subs:?}");
    }

    let (ic, it, io) = (
        entries(&inst, Kind::Car),
        entries(&inst, Kind::TexSet),
        entries(&inst, Kind::Origin),
    );
    let (rc, rt) = (entries(&v, Kind::Car), entries(&v, Kind::TexSet));
    let isrc = entries(&inst, Kind::Source);
    for (id, e) in &rc {
        let Some(c) = ic.get(id) else {
            count("reference car not installed".into());
            continue;
        };
        count(format!(
            "TexSet and Origin present {}",
            it.contains_key(id) && io.contains_key(id)
        ));
        count(format!("Source entries {}", isrc.contains_key(id)));
        let ours: Car = decode_blocks(&record(&inst, c[&0].2), "car").expect("installed car");
        let theirs: Car = decode_blocks(&record(&v, e[&0].2), "car").expect("reference car");
        let enc = |x: &ovol::models::records::car::Visual| ovol::format::codec::encode_blocks(x).expect("encode");
        let enc_paints = |x: &Vec<ovol::models::records::car::Paint>| {
            x.iter()
                .map(|p| (p.name.clone(), p.code.clone(), p.variant))
                .collect::<Vec<_>>()
        };
        count(format!(
            "visual {}",
            if enc(&ours.visual) == enc(&theirs.visual) {
                "identical"
            } else {
                "differs"
            }
        ));
        // What must still equal the reference: the car's frame of parts (levels, paints, night set, lamps' count,
        // wheel places, axle z and radii). The body's meshes and materials differ by design since car-look and
        // gt4-alpha (per-batch alpha cuts, the light-shadow hull left out; `tests/draw.rs` counts them), and since
        // data version 4 the wheels' x, the body's lift and `placement` follow the game's rule
        // (`tests/wheels.rs` checks them against the rules).
        let frame = |c: &Car| {
            let v = &c.visual;
            let wheels: Vec<(u8, u32, Option<u32>)> = v
                .wheels
                .iter()
                .map(|w| (w.place, w.centre[2].to_bits(), w.radius_m.map(f32::to_bits)))
                .collect();
            (
                v.lods.len(),
                enc_paints(&v.paints),
                v.night.is_some(),
                v.lights.len(),
                wheels,
            )
        };
        // a car file with no SpecDB row drew no wheels in the reference; since data version 2 it is drawn on the
        // axles of the linked car with its body
        count(if theirs.visual.wheels.is_empty() && !ours.visual.wheels.is_empty() {
            "visual: wheels added (no SpecDB row, the same-body car's axles)".to_string()
        } else {
            format!(
                "visual frame {}",
                if frame(&ours) == frame(&theirs) {
                    "identical"
                } else if ["gt4-dmlr0001", "gt4-benz0001"].contains(&id.as_str()) && {
                    // data version 5: the 1886 carriages' TIRESIZE rim bytes (26 to 45) are whole inches
                    // (`data::rim_inches`), so their wheel radii grew; the rest of the frame must still equal
                    let (mut a, mut b) = (frame(&ours), frame(&theirs));
                    a.4.iter_mut().chain(b.4.iter_mut()).for_each(|w| w.2 = None);
                    a == b
                } {
                    "identical but the carriages' wheel radii (whole-inch rims)"
                } else {
                    "differs"
                }
            )
        });
        count(format!(
            "description {}",
            if ours.description == theirs.description {
                "identical"
            } else {
                "differs"
            }
        ));
        let ts = |m: &Entries| m.get(id).map(|s| s[&0].1);
        count(format!(
            "TexSet {}",
            if ts(&it) == ts(&rt) && ts(&it).is_some() {
                "identical"
            } else {
                "differs"
            }
        ));
    }
    count(format!(
        "installed cars the reference lacks: {}",
        ic.keys().filter(|k| !rc.contains_key(*k)).count()
    ));
    for (k, n) in &counts {
        println!("C\t{k}\t{n}");
    }
    assert_eq!(
        counts.get("reference car not installed"),
        None,
        "every reference car installed"
    );
    assert_eq!(counts.get("TexSet and Origin present false"), None);
    assert_eq!(counts.get("Source entries true"), None);
    assert_eq!(counts.get("visual frame differs"), None);
    assert!(
        counts
            .get("visual: wheels added (no SpecDB row, the same-body car's axles)")
            .is_none_or(|n| *n <= 85),
        "wheels added only on the 85 car files with no SpecDB row"
    );

    // the courses: every reference course's records against the installed ones, by SHA-256 of the unpacked record
    let mut cc: BTreeMap<String, usize> = BTreeMap::new();
    let ref_courses = entries(&v, Kind::Course);
    for kind in [Kind::Course, Kind::Physics, Kind::Cell, Kind::TexSet] {
        let (ours, theirs) = (entries(&inst, kind), entries(&v, kind));
        for (id, subs) in &theirs {
            if !ref_courses.contains_key(id) {
                continue;
            }
            for (sub, e) in subs {
                let what = match ours.get(id).and_then(|s| s.get(sub)) {
                    None => "missing",
                    Some(x) if x.1 == e.1 => "identical",
                    // the physics' sector sets and snow mark are new since the reference (which reads them as empty
                    // and false)
                    Some(x) if kind == Kind::Physics => {
                        let bare = |v: &Volume, row: usize| {
                            let mut p: Physics = decode_blocks(&record(v, row), "physics").expect("physics");
                            p.sector_sets.clear();
                            p.snow = false;
                            ovol::format::codec::encode_blocks(&p).expect("encode")
                        };
                        if bare(&inst, x.2) == bare(&v, e.2) {
                            "identical but sector sets"
                        } else {
                            "differs"
                        }
                    }
                    // The course head's frame: since gt4-alpha the materials are keyed by
                    // each batch's own alpha test and the meshes split by draw pass, so the materials and the meshes'
                    // bytes differ by design; the lighting and the frame scale are new since the reference (None
                    // there), the names since course-names. What must still equal: [`course_frame`].
                    Some(x) if kind == Kind::Course => {
                        let ours: Course = decode_blocks(&record(&inst, x.2), "course").expect("course");
                        let theirs: Course = decode_blocks(&record(&v, e.2), "course").expect("course");
                        if ours.lighting.is_none() {
                            "differs"
                        } else if course_frame(&ours) == course_frame(&theirs) {
                            "frame identical"
                        } else {
                            "differs"
                        }
                    }
                    // a cell's frame: its index and its instances' places ([`cell_frame`])
                    Some(x) if kind == Kind::Cell => {
                        let ours: Cell = decode_blocks(&record(&inst, x.2), "cell").expect("cell");
                        let theirs: Cell = decode_blocks(&record(&v, e.2), "cell").expect("cell");
                        if cell_frame(&ours) == cell_frame(&theirs) {
                            "frame identical"
                        } else {
                            "differs"
                        }
                    }
                    // the textures: the same pictures (count, names), their alpha cut may differ
                    Some(x) if kind == Kind::TexSet => {
                        let ours: TexSet = decode_blocks(&record(&inst, x.2), "texset").expect("texset");
                        let theirs: TexSet = decode_blocks(&record(&v, e.2), "texset").expect("texset");
                        if texset_holds(&ours, &theirs) {
                            "frame identical"
                        } else {
                            "differs"
                        }
                    }
                    Some(_) => "differs",
                };
                *cc.entry(format!("{kind:?} {what}")).or_default() += 1;
            }
            let extra = ours
                .get(id)
                .map_or(0, |s| s.keys().filter(|k| !subs.contains_key(k)).count());
            if extra > 0 {
                *cc.entry(format!("{kind:?} extra subs")).or_default() += extra;
            }
        }
    }
    // courses with car light 0..3 and scene light 0..3 on; lamps (every course has its lighting, four of each)
    let (mut lights_on, mut lamps) = ([0usize; 8], 0);
    // the frame scale: Env0 +0x38 on every course, or on none (an install before the field reads None)
    let mut scales = BTreeMap::<String, usize>::new();
    for (id, subs) in entries(&inst, Kind::Course) {
        let c: Course = decode_blocks(&record(&inst, subs[&0].2), "course").expect("installed course");
        let l = c.lighting.unwrap_or_else(|| panic!("{id}: no lighting"));
        assert_eq!(
            (l.car_lights.len(), l.scene_lights.len()),
            (4, 4),
            "{id}: lights in place"
        );
        for (k, x) in l.car_lights.iter().chain(&l.scene_lights).enumerate() {
            lights_on[k] += usize::from(x.on);
        }
        lamps += l.lamps.len();
        *scales.entry(format!("{:?}", c.exposure)).or_default() += 1;
    }
    println!("frame scales (courses): {scales:?}");
    assert!(
        scales.len() == 1 || !scales.contains_key("None"),
        "some courses have a frame scale, some none: {scales:?}"
    );
    println!(
        "lights on (courses): car {:?}, scene {:?}; lamps {lamps}",
        &lights_on[..4],
        &lights_on[4..]
    );
    // the sector sets: (lines, sets, courses) per owner, kind and tag; the snow courses (data version 17, SNOWFX)
    let mut sectors: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut snow = Vec::new();
    for (id, subs) in entries(&inst, Kind::Physics) {
        let p: Physics = decode_blocks(&record(&inst, subs[&0].2), "physics").expect("installed physics");
        if p.snow {
            snow.push(id.clone());
        }
        let mut seen = std::collections::BTreeSet::new();
        for s in &p.sector_sets {
            let k = format!(
                "{} {:?} {:?}",
                if s.section.is_some() { "sub-course" } else { "course" },
                s.kind,
                s.tag
            );
            let e = sectors.entry(k.clone()).or_default();
            e.0 += s.lines.len();
            e.1 += 1;
            if !s.lines.is_empty() && seen.insert(k) {
                e.2 += 1;
            }
        }
    }
    for (k, (lines, sets, courses)) in &sectors {
        println!("S\t{k}\t{lines} lines\t{sets} sets\t{courses} courses with lines");
    }
    // the NTSC-U disc: only the runways' set 0 (the timing splits) holds lines; no course stores set 1 (the logger's)
    // and no sub-course stores a set
    assert_eq!(sectors.len(), 1, "sector set kinds");
    assert_eq!(
        sectors.get("course Splits [0, 0]"),
        Some(&(213, 86, 86)),
        "checkpoint set 0"
    );
    // SpecDB COURSE +0x10 = 3 on the NTSC-U disc: Chamonix and Ice Arena, both ways (an install before data
    // version 17 reads none)
    println!("snow courses: {snow:?}");
    assert!(
        snow.is_empty() || snow == ["gt4-icerace", "gt4-nursnow", "gt4-r-icerace", "gt4-r-nursnow"],
        "snow courses {snow:?}"
    );
    for id in ref_courses.keys() {
        *cc.entry(format!("course Origin present {}", io.contains_key(id)))
            .or_default() += 1;
        *cc.entry(format!("course Source entries {}", isrc.contains_key(id)))
            .or_default() += 1;
    }
    let ours_courses = entries(&inst, Kind::Course);
    *cc.entry("installed courses the reference lacks".into()).or_default() +=
        ours_courses.keys().filter(|k| !ref_courses.contains_key(*k)).count();
    for (k, n) in &cc {
        println!("C\t{k}\t{n}");
    }
    for kind in ["Course", "Physics", "Cell", "TexSet"] {
        assert_eq!(
            cc.get(&format!("{kind} missing")),
            None,
            "every reference {kind} installed"
        );
        assert_eq!(
            cc.get(&format!("{kind} differs")),
            None,
            "every {kind} identical or its frame identical"
        );
    }
    assert_eq!(cc.get("Cell extra subs"), None);
    assert_eq!(cc.get("course Origin present false"), None);
    assert_eq!(cc.get("course Source entries true"), None);

    let cat: Catalog = decode_blocks(
        &record(&inst, entries(&inst, Kind::Catalog)["catalog"][&0].2),
        "catalog",
    )
    .expect("installed catalog");
    let rcat: Catalog =
        decode_blocks(&record(&v, entries(&v, Kind::Catalog)["catalog"][&0].2), "catalog").expect("reference catalog");
    let ids_same = cat.cars.iter().map(|c| &c.id).eq(rcat.cars.iter().map(|c| &c.id));
    println!(
        "catalog: {} car lines (reference {}), same IDs in order: {ids_same}",
        cat.cars.len(),
        rcat.cars.len()
    );
    assert!(ids_same);
    let course_ids = cat.courses.iter().map(|c| &c.id).eq(rcat.courses.iter().map(|c| &c.id));
    let same = cat.courses.iter().zip(&rcat.courses).filter(|(a, b)| a == b).count();
    println!(
        "catalog: {} course lines (reference {}), same IDs in order: {course_ids}, {same} identical",
        cat.courses.len(),
        rcat.courses.len()
    );
    for (a, b) in cat.courses.iter().zip(&rcat.courses).filter(|(a, b)| a != b).take(3) {
        println!("course line differs: ours {a:?}\n  reference {b:?}");
    }
    assert!(course_ids);
    // the names from the GT Mode text: every course
    let named = cat.courses.iter().filter(|l| !l.names.is_empty()).count();
    println!("catalog: {named} of {} course lines named", cat.courses.len());
    assert_eq!(named, cat.courses.len(), "every course line named");
}

fn installed() -> Volume {
    let p = std::env::var_os("GT4_INSTALLED").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".cache/gt-legacy/ovol/gt4")
    });
    Volume::open(&p.join("gt4")).expect("installed volume")
}

/// Every installed car's `Origin`, by content ID.
fn origins(inst: &Volume) -> BTreeMap<String, Origin> {
    entries(inst, Kind::Origin)
        .into_iter()
        .filter(|(id, _)| !id.starts_with("gt4-disc-"))
        .map(|(id, s)| {
            let o: Origin = decode_blocks(&record(inst, s[&0].2), "origin").expect("origin");
            (id, o)
        })
        .collect()
}

/// Makers (data version 5): every car has one but the car files GT4's insert facts mark "not in game" (no guessed
/// maker); `org-0002` and `rov10001` take theirs from the insert facts. Legacy's v1 catalog had
/// 801.
#[test]
#[ignore = "needs an installed GT4 volume"]
fn every_car_has_a_maker() {
    let inst = installed();
    let cat: Catalog = decode_blocks(
        &record(&inst, entries(&inst, Kind::Catalog)["catalog"][&0].2),
        "catalog",
    )
    .expect("installed catalog");
    let mut makers: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &cat.cars {
        *makers
            .entry(c.description.maker.as_deref().unwrap_or("(none)"))
            .or_default() += 1;
    }
    println!("catalog makers: {makers:?}");
    let none: Vec<&str> = cat
        .cars
        .iter()
        .filter(|c| c.description.maker.is_none())
        .map(|c| c.id.as_str())
        .collect();
    println!(
        "catalog: {} of {} cars with no maker: {none:?}",
        none.len(),
        cat.cars.len()
    );
    let o = origins(&inst);
    let not_in_game = |id: &str| {
        o.get(id)
            .is_some_and(|o| inserted(o, Field::Note).contains(&NOT_IN_GAME))
    };
    let unmarked: Vec<&&str> = none.iter().filter(|id| !not_in_game(id)).collect();
    assert!(
        unmarked.is_empty(),
        "cars with no maker not marked not in game: {unmarked:?}"
    );
    let maker = |id: &str| {
        cat.cars
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.description.maker.as_deref())
    };
    assert_eq!(maker("gt4-org-0002"), Some("nissan"));
    assert_eq!(maker("gt4-rov10001"), Some("mg-rover"));
}

/// The insert facts' marks: every car file with no SpecDB row is either shown as the linked car (`data_from`
/// in its `Origin`, with that car's description) or marked "not in game" with no name and an empty spec; every
/// mark names its file and line.
#[test]
#[ignore = "needs an installed GT4 volume"]
fn insertion_marks_in_origin() {
    let inst = installed();
    let decided = assets::repository_decided().expect("the game volume");
    let ins = title_gt4::install::inserts(&decided).expect("GT4's facts");
    let cars: BTreeMap<String, Car> = entries(&inst, Kind::Car)
        .into_iter()
        .map(|(id, s)| {
            let c: Car = decode_blocks(&record(&inst, s[&0].2), "car").expect("car");
            (id, c)
        })
        .collect();
    let o = origins(&inst);
    let (mut linked, mut blank, mut marks) = (0, 0, 0);
    for (id, c) in &cars {
        let og = &o[id];
        let steps: Vec<_> = og
            .made_by
            .iter()
            .filter(|s| s.tool.name == ovol::insert::TOOL)
            .collect();
        assert!(steps.len() <= 1, "{id}: one insert step");
        let applied: Vec<_> = ins.of(id).collect();
        assert_eq!(
            steps.len(),
            usize::from(!applied.is_empty()),
            "{id}: marked when an entry applies"
        );
        for (e, pair) in applied.iter().zip(steps.iter().flat_map(|s| s.settings.chunks(2))) {
            assert_eq!(pair[0], (e.field.name().to_string(), e.value.clone()), "{id}");
            assert_eq!(pair[1], (ovol::insert::MARK.to_string(), ins.mark(e)), "{id}");
            marks += 1;
        }
        let rows = c.rows.is_empty();
        if let Some(from) = inserted(og, Field::DataFrom).first() {
            linked += 1;
            let d = &cars[*from];
            assert_eq!(c.description, d.description, "{id}: the description of {from}");
            assert_eq!(c.rows, d.rows, "{id}: the rows of {from}");
        } else if inserted(og, Field::Note).contains(&NOT_IN_GAME) {
            blank += 1;
            assert!(
                c.description.names.is_empty() && rows,
                "{id}: not in game, yet named or with rows"
            );
        } else {
            assert!(!rows, "{id}: no SpecDB rows, no data_from and not marked not in game");
        }
    }
    println!(
        "cars: {} ; data from a linked car {linked}, not in game {blank}, marks {marks}",
        cars.len()
    );
    assert_eq!((linked, blank, marks), (77, 8, 87));
}

/// Every record of the installed OVol read through the typed read (kind and kind version checked;
/// `Volume::verify_records`, `Ovol::read_record`, `Ovol::read_each`): no errors.
#[test]
#[ignore = "needs an installed GT4 OVol"]
fn every_record_reads_typed() {
    use ovol::io::Ovol;
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    use ovol::models::records::RecordError;
    use ovol::models::records::car::Car;
    use ovol::models::records::catalog::{CATALOG_ID, Catalog};

    let root = std::env::var_os("GT4_INSTALLED").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".cache/gt-legacy/ovol/gt4")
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

/// Course layouts from the insert facts and the shared `Makers` record in `meta` (makers-layouts):
/// every catalog line's layout is the file's, marked in the course's `Origin` with its file and line; the `meta`
/// volume holds the makers file's record (and its `Origin`), and every car's maker is one of its ids.
#[test]
#[ignore = "needs an installed GT4 volume"]
fn layouts_and_makers_from_the_insertion_files() {
    use ovol::io::Ovol;
    use ovol::models::container::key::Key;
    use ovol::models::records::catalog::CATALOG_ID;
    use ovol::models::records::meta::{MAKERS_ID, Makers};
    let root: PathBuf = std::env::var_os("GT4_INSTALLED").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".cache/gt-legacy/ovol/gt4")
    });
    let o = Ovol::open(&root).expect("ovol");
    let key = |kind: Kind, id: &str| Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    };
    let decided = assets::repository_decided().expect("the game volume");
    let ins = decided.inserts("gt4").expect("GT4's facts");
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
        BTreeMap::from(
            [("None", 15), ("Some(Circuit)", 87), ("Some(PointToPoint)", 8)].map(|(k, v)| (k.to_string(), v))
        )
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
