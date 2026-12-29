//! Installer step 4 on the disc image (run with `--ignored`; `GT1_IMAGE`, `GT1_REFERENCE` as in disc.rs): every
//! GT1 car built whole from the disc, compared with the converted OVol (ovol-v2-1203b) record by record and part by
//! part (encoded bytes). `GT1_REPORT`: a file for the per-car report.
//!
//! The drawing (visual and textures) must be identical on every car. The data parts differ where the readers fill
//! more than the earlier port's records held (the spec and the price from CARINF); the test prints
//! the counts and asserts what is known.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use title_disc::disc::{DiscFiles, InMemory};
use title_disc::image::Image;
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::catalog::Catalog;
use ovol::models::records::origin::Origin;
use ovol::models::records::texture::TexSet;
use title_gt1::cars::{CarItem, Slot, Sources};
use title_gt1::disc::Gt1Disc;
use title_gt1::parts;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn env_or(key: &str, default: PathBuf) -> PathBuf {
    std::env::var_os(key).map(PathBuf::from).unwrap_or(default)
}

fn count(m: &mut BTreeMap<String, usize>, k: impl Into<String>) {
    *m.entry(k.into()).or_default() += 1;
}

fn record<T: Codec>(vol: &Volume, id: &str, kind: Kind) -> Option<T> {
    let b = vol
        .unpacked(&Key {
            id: id.into(),
            kind: kind.tag(),
            sub: 0,
        })?
        .ok()?;
    decode_blocks(&b, id).ok()
}

fn enc<T: Codec>(v: &T) -> Vec<u8> {
    encode_blocks(v).unwrap_or_default()
}

/// The parts of a car that differ from the reference's (encoded bytes).
fn parts_differing(got: &CarItem, want: &Car, tex: &TexSet) -> Vec<&'static str> {
    let (g, w) = (&got.car.visual, &want.visual);
    let pairs: Vec<(&'static str, Vec<u8>, Vec<u8>)> = vec![
        ("visual.lods", enc(&g.lods), enc(&w.lods)),
        ("visual.body.meshes", enc(&g.body.meshes), enc(&w.body.meshes)),
        ("visual.body.materials", enc(&g.body.materials), enc(&w.body.materials)),
        ("visual.body.parts", enc(&g.body.parts), enc(&w.body.parts)),
        ("visual.night", enc(&g.night), enc(&w.night)),
        ("visual.paints", enc(&g.paints), enc(&w.paints)),
        ("visual.wheels", enc(&g.wheels), enc(&w.wheels)),
        ("textures", enc(&got.textures), enc(tex)),
        (
            "description.names",
            enc(&got.car.description.names),
            enc(&want.description.names),
        ),
        (
            "description (other fields)",
            enc(&got.car.description),
            enc(&want.description),
        ),
        ("spec", enc(&got.car.spec), enc(&want.spec)),
        ("rows", enc(&got.car.rows), enc(&want.rows)),
        (
            "visual.lights+placement, tuning, engine_sound",
            [
                enc(&g.lights),
                enc(&g.placement),
                enc(&got.car.tuning),
                enc(&got.car.engine_sound),
            ]
            .concat(),
            [
                enc(&w.lights),
                enc(&w.placement),
                enc(&want.tuning),
                enc(&want.engine_sound),
            ]
            .concat(),
        ),
    ];
    let mut v: Vec<&'static str> = pairs
        .into_iter()
        .filter(|(_, a, b)| a != b)
        .map(|(n, _, _)| n)
        .collect();
    // "description (other fields)" counts only when something but the names differs
    if v.contains(&"description (other fields)") {
        let mut a = got.car.description.clone();
        a.names = want.description.names.clone();
        if a == want.description {
            v.retain(|x| *x != "description (other fields)");
        }
    }
    v
}

/// What differs between two spec values lists (`ovol::models::records::spec::values_of` names).
fn spec_fields(got: &Car, want: &Car, fields: &mut BTreeMap<String, usize>) {
    let mine = ovol::models::records::spec::values_of(&got.spec);
    let theirs = ovol::models::records::spec::values_of(&want.spec);
    for (n, v, _) in &theirs {
        let what = match mine.iter().find(|x| &x.0 == n) {
            Some(x) if x.1.to_bits() == v.to_bits() => "same",
            Some(_) => "differs",
            None => "reference only",
        };
        count(fields, format!("spec {n}: {what}"));
    }
    for (n, _, _) in mine.iter().filter(|x| !theirs.iter().any(|t| t.0 == x.0)) {
        count(fields, format!("spec {n}: built only"));
    }
}

#[test]
#[ignore = "needs a GT1 disc image and a converted OVol"]
fn cars_match_the_converted_ovol() {
    let p = std::env::var_os("GT1_IMAGE")
        .map(PathBuf::from)
        .expect("set GT1_IMAGE to the disc image");
    let img = Image::open(&p).expect("image");
    let gt1 = Gt1Disc::open(&img).expect("GT1 disc");
    let identity = parts::identity(&gt1);
    // the files the cars read, in memory once
    let mut files = BTreeMap::new();
    for f in ["CAR.DAT", "CARCADE.DAT", "SYSTEM.DAT", "CARINF.DAT"] {
        files.insert(f.to_string(), gt1.file(f).expect(f));
    }
    let decided = assets::repository_decided().expect("the game volume");
    let src = Sources::read(&InMemory(files), &identity, &decided).expect("car sources");
    let slots = src.slots().expect("slots");

    let reference = env_or("GT1_REFERENCE", home().join(".cache/gt-legacy/ovol-v2-1203b/gt1"));
    let vol = Volume::open(&reference).expect("reference volume");
    let (mut tally, mut by_part, mut fields) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut report = String::new();
    let mut lines = Vec::new();
    let mut built = std::collections::BTreeSet::new();
    for slot in &slots {
        let id = slot.id();
        let got = match src.car(*slot) {
            Ok(g) => g,
            Err(e) => {
                count(&mut tally, "cars failed");
                report += &format!("{id}: failed: {}\n", e.0);
                continue;
            }
        };
        count(&mut tally, "cars built");
        built.insert(id.clone());
        lines.push(title_gt1::cars::car_line(&got.car, &got.origin));
        let (Some(want), Some(tex)) = (
            record::<Car>(&vol, &id, Kind::Car),
            record::<TexSet>(&vol, &id, Kind::TexSet),
        ) else {
            count(&mut tally, "cars not in the reference");
            continue;
        };
        let diff = parts_differing(&got, &want, &tex);
        let drawing_same = !diff.iter().any(|d| d.starts_with("visual") || *d == "textures");
        count(
            &mut tally,
            if drawing_same {
                "drawing (visual + textures) identical"
            } else {
                "drawing differs"
            },
        );
        count(
            &mut tally,
            if enc(&got.car) == enc(&want) {
                "car record identical"
            } else {
                "car record differs"
            },
        );
        for d in &diff {
            count(&mut by_part, *d);
        }
        let has_spec = got.car.rows.iter().any(|r| r.table == "SPEC");
        let race = got.car.description.kind.is_some();
        let arcade = matches!(slot, Slot::Arcade(_));
        // the accepted differences: the CARINF fill (spec, price), the race bodies' kind and
        // road car, the arcade cars' names and rows from the body they copy
        let accepted = |d: &&str| match *d {
            "spec" => has_spec,
            "description.names" | "rows" => arcade,
            "description (other fields)" => {
                let mut a = got.car.description.clone();
                a.names = want.description.names.clone();
                if race {
                    a.kind = None;
                }
                if race || arcade {
                    a.variant_of = None;
                }
                if has_spec {
                    a.price = want.description.price;
                }
                a == want.description
            }
            _ => false,
        };
        for d in diff.iter().filter(|d| !accepted(d)) {
            count(&mut tally, format!("unexpected difference: {d}"));
        }
        if race {
            count(&mut tally, "race bodies (kind: Race)");
            if got.car.description.variant_of.is_some() {
                count(&mut tally, "race bodies with a road car (variant_of)");
            }
        }
        if arcade && !got.car.description.names.is_empty() {
            count(&mut tally, "arcade cars named from their body");
        }
        if arcade && got.car.description.variant_of.is_some() {
            count(&mut tally, "arcade cars with variant_of their body");
        }
        count(
            &mut tally,
            if has_spec {
                "cars with a SPEC row"
            } else {
                "cars with no SPEC row"
            },
        );
        if !has_spec && diff.contains(&"spec") {
            count(&mut tally, "cars with no SPEC row whose spec differs");
        }
        spec_fields(&got.car, &want, &mut fields);
        if want.description.price.is_none() && got.car.description.price.is_some() {
            count(&mut fields, "description.price: built only");
        }
        if let Some(o) = record::<Origin>(&vol, &id, Kind::Origin) {
            let names = |o: &Origin| o.inputs.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
            count(
                &mut tally,
                if o.found_on == got.origin.found_on {
                    "origin found_on identical"
                } else {
                    "origin found_on differs"
                },
            );
            let (a, b) = (names(&got.origin), names(&o));
            let pairs_same = a
                .iter()
                .filter(|n| n.contains('#'))
                .eq(b.iter().filter(|n| n.contains('#')));
            count(
                &mut tally,
                if pairs_same {
                    "origin pair inputs identical"
                } else {
                    "origin pair inputs differ"
                },
            );
            let pair_parts = |o: &Origin| {
                o.parts
                    .iter()
                    .filter(|p| p.role.contains('#'))
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let same = pair_parts(&got.origin) == pair_parts(&o);
            count(
                &mut tally,
                if same {
                    "origin pair identity parts identical"
                } else {
                    "origin pair identity parts differ"
                },
            );
            // inputs by name only: the reference's carry a SHA-256, the game's own none (accepted)
            let sha_none = got.origin.inputs.iter().all(|i| i.sha.is_none());
            count(
                &mut tally,
                if sha_none {
                    "origin inputs by name only (accepted: the reference has SHA-256)"
                } else {
                    "origin inputs with a SHA-256"
                },
            );
            if report.len() < 4000 && !pairs_same {
                report += &format!("{id}: origin inputs {a:?} reference {b:?}\n");
            }
        }
        if !diff.is_empty() {
            report += &format!("{id}: differs in {diff:?}\n");
        }
    }
    // reference cars no slot builds
    let ref_ids: Vec<String> = (0..vol.index.len())
        .map(|i| vol.index.row(i))
        .filter(|r| r.kind == Kind::Car.tag())
        .map(|r| vol.index.id(r.id).to_string())
        .collect();
    let missing = ref_ids.iter().filter(|i| !built.contains(*i)).count();
    println!("reference cars: {}, not built: {missing}", ref_ids.len());

    // the catalog's car lines
    let cat = title_gt1::cars::catalog(lines);
    if let Some(want) = record::<Catalog>(&vol, "catalog", Kind::Catalog) {
        for l in &cat.cars {
            match want.cars.iter().find(|w| w.id == l.id) {
                Some(w) if w == l => count(&mut tally, "catalog car line identical"),
                Some(w) if w.description.names == l.description.names => count(
                    &mut tally,
                    "catalog car line differs (values, price, kind only; names identical)",
                ),
                Some(_) => count(&mut tally, "catalog car line differs (names too: arcade cars)"),
                None => count(&mut tally, "catalog car line not in the reference"),
            }
        }
        println!(
            "reference catalog: {} car lines, {} course lines (built: {} car lines, 0 course lines)",
            want.cars.len(),
            want.courses.len(),
            cat.cars.len()
        );
    }
    let head = format!("{tally:#?}\nparts differing: {by_part:#?}\nspec fields: {fields:#?}\n");
    if let Some(p) = std::env::var_os("GT1_REPORT") {
        std::fs::write(p, format!("{head}{report}")).expect("report");
    }
    println!("{head}{}", report.lines().take(30).collect::<Vec<_>>().join("\n"));
    assert_eq!(tally.get("cars failed"), None, "{head}");
    assert_eq!(missing, 0, "reference cars not built");
    assert_eq!(tally.get("drawing differs"), None, "{head}");
    // on the US v1.1 disc: what differs is accepted (CARINF fill, race kind, arcade names and rows) and nothing else
    assert!(tally.keys().all(|k| !k.starts_with("unexpected difference")), "{head}");
    assert_eq!(tally.get("origin inputs with a SHA-256"), None, "{head}");
    assert_eq!(tally.get("cars with no SPEC row whose spec differs"), None, "{head}");
    assert_eq!(tally.get("arcade cars named from their body"), Some(&40), "{head}");
    assert_eq!(tally.get("arcade cars with variant_of their body"), Some(&40), "{head}");
}
