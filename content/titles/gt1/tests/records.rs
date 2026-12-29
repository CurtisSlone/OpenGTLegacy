//! Installer step 3 on the disc image (run with `--ignored`; `GT1_IMAGE`, `GT1_REFERENCE` as in disc.rs): every
//! data record GT1's readers build, compared with the converted OVol's (ovol-v2-1203b). Prints what is the same,
//! what differs and why; asserts the counts found on the US v1.1 disc.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::decode_blocks;
use title_disc::image::Image;
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::catalog::Catalog;
use ovol::models::records::course::{Course, Physics, TimingLine};
use ovol::models::records::origin::Origin;
use ovol::models::records::paths::Sink;
use title_gt1::disc::Gt1Disc;
use title_gt1::records::{self, CarData};

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn env_or(key: &str, default: PathBuf) -> PathBuf {
    std::env::var_os(key).map(PathBuf::from).unwrap_or(default)
}

fn count(m: &mut BTreeMap<String, usize>, k: impl Into<String>) {
    *m.entry(k.into()).or_default() += 1;
}

fn ids_of(vol: &Volume, kind: Kind) -> Vec<String> {
    let mut v: Vec<String> = (0..vol.index.len())
        .map(|i| vol.index.row(i))
        .filter(|r| r.kind == kind.tag())
        .map(|r| vol.index.id(r.id).to_string())
        .collect();
    v.dedup();
    v
}

fn record<T: ovol::format::codec::Codec>(vol: &Volume, id: &str, kind: Kind) -> T {
    let b = vol
        .unpacked(&Key {
            id: id.into(),
            kind: kind.tag(),
            sub: 0,
        })
        .expect(id)
        .expect("read");
    decode_blocks(&b, id).expect("decode")
}

#[test]
#[ignore = "needs a GT1 disc image"]
fn records_match_the_converted_ovol() {
    let p = std::env::var_os("GT1_IMAGE")
        .map(PathBuf::from)
        .expect("set GT1_IMAGE to the disc image");
    let img = Image::open(&p).expect("image");
    let gt1 = Gt1Disc::open(&img).expect("GT1 disc");
    let db = title_gt1::rows::open(&gt1).expect("CARINF from the disc");
    let built = records::cars(&db);
    let errors: Vec<&String> = built.iter().filter(|(_, r)| r.is_err()).map(|(c, _)| c).collect();
    println!(
        "cars: {} SPEC codes, {} built, errors {:?}",
        built.len(),
        built.len() - errors.len(),
        errors
    );
    assert!(errors.is_empty());
    let by_sha: BTreeMap<[u8; 32], &CarData> = built
        .iter()
        .filter_map(|(_, r)| r.as_ref().ok())
        .filter_map(|c| Some((c.rows.first()?.sha?, c)))
        .collect();

    let reference = env_or("GT1_REFERENCE", home().join(".cache/gt-legacy/ovol-v2-1203b/gt1"));
    if !reference.is_dir() {
        println!("no reference OVol: compare skipped");
        return;
    }
    let vol = Volume::open(&reference).expect("reference volume");

    // Cars: the reference car whose SPEC row hash is a built car's.
    let mut tally = BTreeMap::new();
    let mut fields = BTreeMap::new();
    let mut lines = BTreeMap::new();
    let mut used = std::collections::BTreeSet::new();
    for id in ids_of(&vol, Kind::Car) {
        let c: Car = record(&vol, &id, Kind::Car);
        let Some(sha) = c.rows.iter().find(|r| r.table == "SPEC").and_then(|r| r.sha) else {
            count(&mut tally, "reference cars with no SPEC row");
            continue;
        };
        let Some(b) = by_sha.get(&sha) else {
            count(&mut tally, "reference cars whose SPEC row no code has");
            continue;
        };
        used.insert(b.code.clone());
        count(&mut tally, "reference cars matched to a built car");
        count(
            &mut tally,
            if b.spec == c.spec {
                "spec identical"
            } else {
                "spec differs"
            },
        );
        count(
            &mut tally,
            if b.description == c.description {
                "description identical"
            } else {
                "description differs"
            },
        );
        // The reference also names the SYSTEM.DAT body row, which no GT1 reader reads yet.
        let spec_ref = c.rows.iter().find(|r| r.table == "SPEC");
        let same = spec_ref == b.rows.first();
        count(
            &mut tally,
            if same {
                "SPEC row reference identical"
            } else {
                "SPEC row reference differs"
            },
        );
        if c.rows.iter().any(|r| r.table != "SPEC") {
            count(&mut tally, "reference rows no reader builds (SYSTEM.DAT body)");
        }
        let mine = ovol::models::records::spec::values_of(&b.spec);
        let theirs = ovol::models::records::spec::values_of(&c.spec);
        for (n, v, _) in &theirs {
            let what = match mine.iter().find(|x| &x.0 == n) {
                Some(x) if x.1.to_bits() == v.to_bits() => "same",
                Some(_) => "differs",
                None => "reference only",
            };
            count(&mut fields, format!("{n}: {what}"));
        }
        for (n, _, _) in mine.iter().filter(|x| !theirs.iter().any(|t| t.0 == x.0)) {
            count(&mut fields, format!("{n}: built only"));
        }
        if b.description.price != c.description.price {
            count(&mut fields, "description.price: differs");
        }
        lines.insert(id.clone(), records::car_line(&id, b, &gt1.serial));
    }
    let unused = built.iter().filter(|(c, _)| !used.contains(c)).count();
    println!("built cars no reference car reads: {unused}");
    for (k, n) in &tally {
        println!("{n:5} {k}");
    }
    for (k, n) in &fields {
        println!("{n:5}   {k}");
    }

    // The catalog's car lines, built from the built records.
    let cat: Catalog = record(&vol, "catalog", Kind::Catalog);
    let mut cl = BTreeMap::new();
    for l in &cat.cars {
        match lines.get(&l.id) {
            None => count(&mut cl, "reference car lines with no built car"),
            Some(m) if m == l => count(&mut cl, "car lines identical"),
            Some(m) => {
                count(&mut cl, "car lines differ");
                for (what, same) in [
                    ("description", m.description == l.description),
                    ("power_w", m.power_w == l.power_w),
                    ("torque_nm", m.torque_nm == l.torque_nm),
                    ("mass_kg", m.mass_kg == l.mass_kg),
                    ("length_m", m.length_m == l.length_m),
                    ("displacement_cc", m.displacement_cc == l.displacement_cc),
                    ("layout", m.layout == l.layout),
                    ("source", m.source == l.source),
                ] {
                    if !same {
                        count(&mut cl, format!("  car line {what} differs"));
                    }
                }
            }
        }
    }
    println!(
        "catalog: {} car lines, {} course lines",
        cat.cars.len(),
        cat.courses.len()
    );
    for (k, n) in &cl {
        println!("{n:5} {k}");
    }

    // Courses: the header fill (grid, timing, length in raw units) on the reference's records with those fields
    // cleared, found by the course origin's COURSE.DAT inputs.
    let mut ct = BTreeMap::new();
    for id in ids_of(&vol, Kind::Physics) {
        let o: Origin = record(&vol, &id, Kind::Origin);
        let inputs: Vec<String> = o.inputs.iter().map(|i| i.name.clone()).collect();
        let roots = match title_gt1::rows::course_roots(&gt1, &inputs) {
            Ok(r) if r.is_empty() => {
                count(&mut ct, "courses with no root structure");
                continue;
            }
            Ok(r) => r,
            Err(e) => {
                count(&mut ct, format!("course roots error: {}", e.0));
                continue;
            }
        };
        let (head, phys): (Course, Physics) = (record(&vol, &id, Kind::Course), record(&vol, &id, Kind::Physics));
        let (mut c, mut p) = (head.clone(), phys.clone());
        (p.timing, p.grid, p.grid_heading_raw, p.length_raw) = (Vec::new(), Vec::new(), 0, 0);
        let mut sink = Sink::course(&mut c, &mut p);
        let r = title_gt1::layouts::fill_in_files(&roots, &Default::default(), &mut sink);
        drop(sink);
        if let Err(e) = r {
            count(&mut ct, format!("course fill error: {}", e.0));
            continue;
        }
        count(&mut ct, "courses filled");
        for (what, same) in [
            ("timing", p.timing == phys.timing),
            ("grid", p.grid == phys.grid),
            ("grid_heading_raw", p.grid_heading_raw == phys.grid_heading_raw),
            ("length_raw", p.length_raw == phys.length_raw),
            ("course head", c == head),
        ] {
            count(&mut ct, format!("{what}: {}", if same { "same" } else { "differs" }));
        }
        // The earlier port's importer went through GT2's course form, which mirrors z.
        let mirrored: Vec<[i32; 3]> = p.grid.iter().map(|g| [g[0], g[1], -g[2]]).collect();
        if p.grid != phys.grid && mirrored == phys.grid {
            count(&mut ct, "grid: same with z mirrored");
        }
        if p.timing != phys.timing {
            let kinds = |t: &[TimingLine]| t.iter().map(|x| (x.kind, x.raw)).collect::<Vec<_>>();
            let what = if kinds(&p.timing) == kinds(&phys.timing) {
                "kind and raw same, dist_m differs"
            } else {
                "kind or raw differs"
            };
            count(&mut ct, format!("timing: {what}"));
            if ct.get(&format!("timing: {what}")) == Some(&1) {
                println!("{id} timing: built {:?}\n   reference {:?}", p.timing, phys.timing);
            }
        }
        if p.grid != phys.grid && ct.get("grid: differs") == Some(&1) {
            let (g, r) = (&p.grid[..p.grid.len().min(3)], &phys.grid[..phys.grid.len().min(3)]);
            println!("{id} grid: built {g:?}\n   reference {r:?}");
            println!(
                "{id} timing: built {:?}\n   reference {:?}",
                p.timing.first(),
                phys.timing.first()
            );
            let (l, rl, h, rh) = (p.length_raw, phys.length_raw, p.grid_heading_raw, phys.grid_heading_raw);
            println!("{id} length_raw: built {l} reference {rl}; heading {h} / {rh}");
        }
    }
    for (k, n) in &ct {
        println!("{n:5} {k}");
    }

    // The counts on the US v1.1 disc.
    let n = |m: &BTreeMap<String, usize>, k: &str| m.get(k).copied().unwrap_or(0);
    assert_eq!(built.len(), 178);
    assert_eq!(n(&tally, "reference cars matched to a built car"), 178);
    assert_eq!(n(&tally, "SPEC row reference identical"), 178);
    assert_eq!(n(&ct, "courses filled"), 59);
    assert_eq!(n(&ct, "grid_heading_raw: same"), 59);
    assert_eq!(n(&ct, "grid: same with z mirrored"), 59);
    assert_eq!(
        n(&ct, "timing: same") + n(&ct, "timing: kind and raw same, dist_m differs"),
        59
    );
}
