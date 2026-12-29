//! GT4's install on the player's disc, against the converted OVol (run with `--ignored`; needs the
//! disc, read only): `GT4_DISC` (the NTSC-U image), `GT4_REF` (the converted OVol's `gt4` volume, default
//! `~/.cache/gt-legacy/ovol-v2-1203b/gt4`; read only). Nothing is written; step 4's test (a folder `ovol-install`
//! wrote) is in `installed.rs`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::compression::unpack;
use ovol::format::codec::decode_blocks;
use ovol::format::sha256;
use title_disc::image::Image;
use ovol::io::read::Volume;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::catalog::Catalog;
use ovol::models::records::origin::Origin;
use title_gt4::vol::Gt4Disc;
use title_gt4::{data, parts};

fn disc_path() -> PathBuf {
    std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image")
}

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

/// Step 2: every part's files from the disc; each reference part's source entries (ID up to the disc identity,
/// number, name, length, SHA-256) must match.
#[test]
#[ignore = "needs a GT4 disc image"]
fn disc_parts_match_the_reference() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let disc = parts::identity(&gt4).expect("identity");
    let serial = parts::serial(&gt4);
    let listing = parts::listing(&gt4, &img).expect("parts");
    let files: usize = listing.values().map(Vec::len).sum();
    println!("disc {disc}: {} parts, {files} files", listing.len());
    assert!(disc.starts_with("SCUS-97328#"));

    // The stored-form question in numbers (members only; the ToC is in vol-rest as stored).
    let (mut stored, mut size, mut packed, mut mv) = (0u64, 0u64, 0usize, 0u64);
    for (p, m) in &gt4.members {
        stored += m.stored;
        size += m.size;
        packed += usize::from(m.packed);
        if parts::is_movie(p) {
            mv += m.stored;
        }
    }
    println!(
        "members: {} ({packed} compressed), {stored} bytes as stored, {size} inflated; movies {mv} (not stored)",
        gt4.members.len()
    );

    let refv = reference();
    let (origins, sources) = match &refv {
        Some(v) => (entries(v, Kind::Origin), entries(v, Kind::Source)),
        None => Default::default(),
    };
    let (mut same, mut parts_same, mut new_parts) = (0usize, 0usize, Vec::new());
    for (part, list) in &listing {
        let ref_id = parts::part_id(&serial, part);
        let ours = parts::part_id(&disc, part);
        assert!(ours.starts_with("gt4-disc-scus97328"), "{ours}");
        let Some(src) = sources.get(&ref_id) else {
            new_parts.push(part.clone());
            continue;
        };
        let v = refv.as_ref().expect("reference");
        let o: Origin = decode_blocks(&record(v, origins[&ref_id][&0].2), "origin").expect("reference origin");
        let names: Vec<&str> = list.iter().map(|x| x.0.as_str()).collect();
        let want: Vec<&str> = o.inputs.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, want, "{part}: file names and order");
        assert_eq!(src.len(), list.len(), "{part}: source entries");
        for (k, (n, b)) in parts::part_files(&gt4, &img, list)
            .expect("part files")
            .into_iter()
            .enumerate()
        {
            let (len, sha, _) = src[&(k as u32)];
            assert_eq!(b.len() as u64, len, "{part}: {n} length");
            assert!(sha256(&b) == sha, "{part}: {n} differs from the reference");
            same += 1;
        }
        parts_same += 1;
    }
    let ref_parts: Vec<&String> = sources.keys().filter(|k| k.starts_with("gt4-disc-")).collect();
    println!(
        "{parts_same} of {} reference parts identical ({same} source entries: name, number, length, SHA-256); \
         parts the reference lacks: {} ({})",
        ref_parts.len(),
        new_parts.len(),
        new_parts.iter().take(4).cloned().collect::<Vec<_>>().join(", ")
    );
    if refv.is_some() {
        assert_eq!(parts_same, ref_parts.len(), "every reference part made");
        assert!(new_parts.is_empty(), "parts the reference lacks: {new_parts:?}");
    }
}

/// Step 3: every car's data record from the disc against the reference's Car (description, spec values, rows),
/// and the catalog.
#[test]
#[ignore = "needs a GT4 disc image"]
fn data_records_match_the_reference() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let disc = parts::identity(&gt4).expect("identity");
    let sdb = data::Specdb::open(&gt4).expect("SpecDB");
    let codes = data::car_codes(&gt4);
    let mut built = Vec::new();
    let makers = data::MakerIds::of(&assets::repository_decided().expect("the game volume"));
    for c in &codes {
        built.push(data::car(&sdb, &disc, c, &makers).unwrap_or_else(|e| panic!("{c}: {}", e.0)));
    }
    let linked = built.iter().filter(|b| b.row.is_some()).count();
    println!(
        "{} car files, {linked} with a SpecDB row, {} without",
        built.len(),
        built.len() - linked
    );
    assert!(built.len() >= 800 && linked >= 700);
    for b in &built {
        assert_eq!(b.car.id, b.car.id.to_ascii_lowercase());
    }

    let Some(v) = reference() else { return };
    let cars = entries(&v, Kind::Car);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut count = |k: String| *counts.entry(k).or_default() += 1;
    let mut shown = 0;
    for b in &built {
        let Some(e) = cars.get(&b.car.id) else {
            count("car not in the reference".into());
            continue;
        };
        let r: Car = decode_blocks(&record(&v, e[&0].2), "car").expect("reference car");
        if shown < 1 && b.row.is_some() {
            println!(
                "reference {}: description {:?}\n  rows {:?}",
                r.id, r.description, r.rows
            );
            println!(
                "built {}: description {:?}\n  rows {} (first {:?})",
                b.car.id,
                b.car.description,
                b.car.rows.len(),
                b.car.rows.first()
            );
            shown += 1;
        }
        count(format!(
            "description {}",
            if r.description == b.car.description {
                "identical"
            } else {
                "differs"
            }
        ));
        for (f, same) in [
            ("names", r.description.names == b.car.description.names),
            ("price", r.description.price == b.car.description.price),
            ("year", r.description.year == b.car.description.year),
            ("kind", r.description.kind == b.car.description.kind),
            ("maker", r.description.maker == b.car.description.maker),
        ] {
            if !same {
                count(format!("description.{f} differs"));
            }
        }
        count(format!(
            "spec {}",
            if r.spec == b.car.spec { "identical" } else { "differs" }
        ));
        let ours = ovol::models::records::spec::values_of(&b.car.spec);
        let theirs = ovol::models::records::spec::values_of(&r.spec);
        for (n, val, _) in &theirs {
            match ours.iter().find(|x| &x.0 == n) {
                Some(x) if x.1.to_bits() == val.to_bits() => count(format!("spec value {n}: same")),
                Some(x) if (x.1 - val).abs() <= 1e-6 * val.abs().max(1.0) => {
                    count(format!("spec value {n}: same to 1e-6"))
                }
                Some(_) => count(format!("spec value {n}: differs")),
                None => count(format!("spec value {n}: reference only")),
            }
        }
        count(format!(
            "spec values: built {} / reference {}",
            ours.len().min(1),
            theirs.len().min(1)
        ));
        let rr: Vec<(&str, Option<u32>)> = r.rows.iter().map(|x| (x.table.as_str(), x.row)).collect();
        let br: Vec<(&str, Option<u32>)> = b.car.rows.iter().map(|x| (x.table.as_str(), x.row)).collect();
        // The reference keeps the earlier port's row closure (labels, shop rows, every word pair that looks like a row
        // link); the built car keeps the rows its fill read. The built GENERIC_CAR row must be among the reference's.
        let g = br.iter().find(|x| x.0 == "GENERIC_CAR").and_then(|x| x.1);
        let in_ref = |x: &(&str, Option<u32>)| rr.contains(x);
        count(format!(
            "GENERIC_CAR row {}",
            match g {
                Some(id) if rr.contains(&("GENERIC_CAR", Some(id))) => "among the reference's",
                Some(_) => "differs",
                None if rr.is_empty() => "none in either",
                None => "reference only",
            }
        ));
        if !br.is_empty() {
            count(format!("rows: built all in the reference {}", br.iter().all(in_ref)));
            let sha = |rows: &[ovol::models::records::model::RowRef], t: &str, n: Option<u32>| {
                rows.iter().find(|x| x.table == t && x.row == n).and_then(|x| x.sha)
            };
            let same_sha = b
                .car
                .rows
                .iter()
                .all(|x| sha(&r.rows, &x.table, x.row).is_none_or(|h| Some(h) == x.sha));
            count(format!("rows: shared rows' SHA-256 equal {same_sha}"));
        }
    }
    for (k, n) in &counts {
        println!("C\t{k}\t{n}");
    }
    assert_eq!(
        counts.get("car not in the reference"),
        None,
        "every car is in the reference"
    );
    assert_eq!(counts.get("GENERIC_CAR row differs"), None);
    assert_eq!(counts.get("description.names differs"), None);
    assert_eq!(counts.get("rows: shared rows' SHA-256 equal false"), None);

    let cat = data::catalog(&built.iter().map(|b| &b.car).collect::<Vec<_>>(), &disc);
    let ce = entries(&v, Kind::Catalog);
    let rc: Catalog = decode_blocks(&record(&v, ce["catalog"][&0].2), "catalog").expect("reference catalog");
    let same = cat.cars.iter().zip(&rc.cars).filter(|(a, b)| a == b).count();
    let ids_same = cat.cars.iter().map(|c| &c.id).eq(rc.cars.iter().map(|c| &c.id));
    println!(
        "catalog: {} car lines (reference {}, same IDs in order: {ids_same}), {same} identical; courses {} (reference {})",
        cat.cars.len(),
        rc.cars.len(),
        cat.courses.len(),
        rc.courses.len()
    );
    assert!(ids_same);
}
