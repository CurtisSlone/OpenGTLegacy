//! An installed GT1 volume (`ovol-install` on the disc image) against the converted OVol (run with `--ignored`):
//!
//! * `GT1_INSTALLED`: the installed OVol root, holding the `gt1` volume (default
//!   `~/.cache/gt-legacy/ovol/gt1`);
//! * `GT1_REFERENCE`: the converted OVol's (default `~/.cache/gt-legacy/ovol-v2-1203b/gt1`).
//!
//! Every entry is compared by kind: same key, same unpacked SHA-256, or (when the hashes differ) the decoded
//! records' parts. Prints the counts; asserts that every reference car is installed with its drawing identical,
//! every disc part's source entries are identical, and the installed volume holds nothing the reference lacks but
//! nothing unexplained (the courses are built in GT1's own form: same IDs, records compared by tests/courses.rs).
//! Courses are in OVol's world frame, as the reference's: each course's grid, heading and section start planes
//! equal the reference's, and its route runs the same way round seen from above.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::course::Physics;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn env_or(key: &str, default: PathBuf) -> PathBuf {
    std::env::var_os(key).map(PathBuf::from).unwrap_or(default)
}

fn count(m: &mut BTreeMap<String, usize>, k: impl Into<String>) {
    *m.entry(k.into()).or_default() += 1;
}

/// Every key of a volume with its kind's name.
fn keys(vol: &Volume) -> BTreeSet<(String, u32, u32)> {
    (0..vol.index.len())
        .map(|i| vol.index.row(i))
        .map(|r| (vol.index.id(r.id).to_string(), r.kind, r.sub))
        .collect()
}

fn kind_name(tag: u32) -> String {
    Kind::from_tag(tag).map_or_else(|| format!("{tag:#x}"), |k| format!("{k:?}"))
}

fn enc<T: Codec>(v: &T) -> Vec<u8> {
    encode_blocks(v).unwrap_or_default()
}

#[test]
#[ignore = "needs an installed GT1 volume and a converted OVol"]
fn installed_matches_the_converted_ovol() {
    let inst = Volume::open(&env_or("GT1_INSTALLED", home().join(".cache/gt-legacy/ovol/gt1")).join("gt1"))
        .expect("installed volume");
    let refv = Volume::open(&env_or(
        "GT1_REFERENCE",
        home().join(".cache/gt-legacy/ovol-v2-1203b/gt1"),
    ))
    .expect("reference volume");
    let (ki, kr) = (keys(&inst), keys(&refv));
    let cars: BTreeSet<&String> = kr.iter().filter(|k| k.1 == Kind::Car.tag()).map(|k| &k.0).collect();
    let item = |id: &String| {
        if cars.contains(id) {
            "car"
        } else if id.starts_with("gt1-disc-") {
            "disc part"
        } else if id == "catalog" {
            "catalog"
        } else {
            "course"
        }
    };
    let mut tally = BTreeMap::new();
    for k in ki.intersection(&kr) {
        let key = Key {
            id: k.0.clone(),
            kind: k.1,
            sub: k.2,
        };
        let (a, b) = (inst.unpacked(&key), refv.unpacked(&key));
        let (Some(Ok(a)), Some(Ok(b))) = (a, b) else {
            count(&mut tally, format!("{}: unreadable", kind_name(k.1)));
            continue;
        };
        let what = if a == b { "identical" } else { "differs" };
        count(&mut tally, format!("{} {} {what}", item(&k.0), kind_name(k.1)));
        if k.1 == Kind::Car.tag() && a != b {
            let (Ok(ca), Ok(cb)) = (decode_blocks::<Car>(&a, &k.0), decode_blocks::<Car>(&b, &k.0)) else {
                count(&mut tally, "Car: undecodable");
                continue;
            };
            count(
                &mut tally,
                if enc(&ca.visual) == enc(&cb.visual) {
                    "Car visual identical"
                } else {
                    "Car visual differs"
                },
            );
            count(
                &mut tally,
                if ca.description.names == cb.description.names {
                    "Car names identical"
                } else {
                    "Car names differ"
                },
            );
            count(
                &mut tally,
                if ca.rows == cb.rows {
                    "Car rows identical"
                } else {
                    "Car rows differ"
                },
            );
            count(
                &mut tally,
                if enc(&ca.spec) == enc(&cb.spec) {
                    "Car spec identical"
                } else {
                    "Car spec differs"
                },
            );
        }
    }
    let mut only = BTreeMap::new();
    for k in ki.difference(&kr) {
        count(&mut only, format!("installed only: {}", kind_name(k.1)));
    }
    for k in kr.difference(&ki) {
        count(&mut only, format!("reference only: {} {}", item(&k.0), kind_name(k.1)));
    }
    println!(
        "installed {} keys, reference {} keys\n{tally:#?}\n{only:#?}",
        ki.len(),
        kr.len()
    );
    assert_eq!(tally.get("car TexSet differs"), None, "textures");
    assert_eq!(
        tally.get("car TexSet identical"),
        Some(&cars.len()),
        "every reference car installed"
    );
    assert_eq!(tally.get("Car visual differs"), None, "drawing");
    assert_eq!(tally.get("disc part Source differs"), None, "disc parts");
    // the reference's cars also kept their pair files as source entries; the install keeps them once, in the parts
    let unexplained = |k: &&String| {
        (k.contains("reference only: car") && !k.ends_with("Source")) || k.contains("reference only: disc part")
    };
    assert!(!only.keys().any(|k| unexplained(&k)), "{only:#?}");
    // GT1's courses are built in GT1's own form: every reference course is installed (same IDs),
    // its records differ by design and its cells are cut from GT1's own route (`tests/courses.rs` compares them)
    let course_ids = |ks: &BTreeSet<(String, u32, u32)>| -> BTreeSet<String> {
        ks.iter()
            .filter(|k| k.1 == Kind::Course.tag())
            .map(|k| k.0.clone())
            .collect()
    };
    assert_eq!(course_ids(&ki), course_ids(&kr), "course IDs");
    let installed_only_unexplained = |k: &&String| k.starts_with("installed only") && !k.ends_with("Cell");
    assert!(!only.keys().any(|k| installed_only_unexplained(&k)), "{only:#?}");
    for id in course_ids(&ki) {
        for kind in [Kind::Course, Kind::Physics, Kind::TexSet, Kind::Origin, Kind::Cell] {
            let key = Key {
                id: id.clone(),
                kind: kind.tag(),
                sub: 0,
            };
            assert!(matches!(inst.unpacked(&key), Some(Ok(_))), "{id}: no {kind:?}");
        }
        // the world frame: the start, the route's planes and its turning sense are the reference's
        let phys = |v: &Volume| -> Option<Physics> {
            let key = Key {
                id: id.clone(),
                kind: Kind::Physics.tag(),
                sub: 0,
            };
            decode_blocks(&v.unpacked(&key)?.ok()?, &id).ok()
        };
        let (Some(p), Some(rp)) = (phys(&inst), phys(&refv)) else {
            panic!("{id}: physics unreadable");
        };
        assert_eq!(p.grid, rp.grid, "{id}: grid");
        assert_eq!(p.grid_heading_raw, rp.grid_heading_raw, "{id}: grid heading");
        let planes = |q: &Physics| {
            q.sections
                .iter()
                .map(|s| (s.plane_point, s.plane_normal))
                .collect::<Vec<_>>()
        };
        assert_eq!(planes(&p), planes(&rp), "{id}: section start planes");
        // twice the signed area of the route's start points seen from above (x right, -z up): counterclockwise > 0
        let turn = |q: &Physics| {
            let n = q.sections.len();
            (0..n)
                .map(|k| {
                    let (a, b) = (q.sections[k].plane_point, q.sections[(k + 1) % n].plane_point);
                    f64::from(a[2]) * f64::from(b[0]) - f64::from(a[0]) * f64::from(b[2])
                })
                .sum::<f64>()
        };
        assert_eq!(turn(&p) > 0.0, turn(&rp) > 0.0, "{id}: route turning sense");
    }
}

/// Every record of the installed OVol read through the typed read (kind and kind version checked;
/// `Volume::verify_records`, `Ovol::read_record`, `Ovol::read_each`): no errors.
#[test]
#[ignore = "needs an installed GT1 OVol"]
fn every_record_reads_typed() {
    use ovol::io::Ovol;
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    use ovol::models::records::RecordError;
    use ovol::models::records::car::Car;
    use ovol::models::records::catalog::{CATALOG_ID, Catalog};

    let root = std::env::var_os("GT1_INSTALLED").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".cache/gt-legacy/ovol/gt1")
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
