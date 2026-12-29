//! GT3's installer step 4 (drawing records) on the player's disc, compared with a converted OVol (run with
//! `--ignored`; needs the disc image and the OVol, both read only): `GT3_DISC`, `GT3_OVOL` as in `data.rs`,
//! `GT3_CARS` (a comma list of model codes, to try a few), `GT3_REPORT` (a file for the full report).
//!
//! `cargo test --release -p title-gt3 --test draw -- --ignored --nocapture`
//!
//! The installed folder's step 4 tests are in `installed.rs`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::io::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::texture::TexSet;
use title_gt3::data;
use title_gt3::draw::car::{self, CarDrawing};
use title_gt3::draw::view::{Axle, Hull};
use title_gt3::parts;
use title_gt3::vol::{Gt3Disc, Inflated};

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

fn record<T: Codec>(v: &Volume, id: &str, kind: Kind) -> Option<T> {
    let k = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    };
    let u = v.unpacked(&k)?.ok()?;
    decode_blocks::<T>(&u, id).ok()
}

/// The first line where two records' pretty `Debug` text differs, with its field path.
fn first_diff(a: &str, b: &str) -> String {
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let n = la.iter().zip(&lb).take_while(|(x, y)| x == y).count();
    let mut path = Vec::new();
    let mut depth = usize::MAX;
    for l in la[..n].iter().rev() {
        let d = l.len() - l.trim_start().len();
        if d < depth && l.trim_end().ends_with(['{', '[', '(']) {
            path.push(l.trim());
            depth = d;
        }
    }
    path.reverse();
    format!(
        "line {n}: {} | got {:?} want {:?}",
        path.join(" > "),
        la.get(n).map(|s| s.trim()),
        lb.get(n).map(|s| s.trim())
    )
}

fn enc<T: Codec>(x: &T) -> Vec<u8> {
    encode_blocks(x).unwrap_or_default()
}

/// The parts of a car's drawing that differ from the reference's (by encoded bytes), each with its first
/// differing `Debug` line.
fn differing(
    g: &CarDrawing,
    rows: &[ovol::models::records::model::RowRef],
    want: &Car,
    tex: &TexSet,
) -> Vec<(&'static str, String)> {
    // the reflection passes are tagged with their GS state since the reference
    let legacy = car::with_legacy_reflection_passes(&g.visual);
    let (a, w) = (&legacy, &want.visual);
    let mut v = Vec::new();
    let mut check = |name: &'static str, same: bool, got: String, want: String| {
        if !same {
            v.push((name, first_diff(&got, &want)));
        }
    };
    check(
        "lods",
        enc(&a.lods) == enc(&w.lods),
        format!("{:#?}", a.lods),
        format!("{:#?}", w.lods),
    );
    check(
        "body.meshes",
        enc(&a.body.meshes) == enc(&w.body.meshes),
        format!("{:#?}", a.body.meshes),
        format!("{:#?}", w.body.meshes),
    );
    check(
        "body.materials",
        enc(&a.body.materials) == enc(&w.body.materials),
        format!("{:#?}", a.body.materials),
        format!("{:#?}", w.body.materials),
    );
    check(
        "body.parts",
        enc(&a.body.parts) == enc(&w.body.parts),
        format!("{:#?}", a.body.parts),
        format!("{:#?}", w.body.parts),
    );
    let night = |n: &Option<ovol::models::records::car::MeshSet>, k: usize| -> (Vec<u8>, String) {
        match n {
            None => (Vec::new(), "None".into()),
            Some(s) => match k {
                0 => (enc(&s.meshes), format!("{:#?}", s.meshes)),
                1 => (enc(&s.materials), format!("{:#?}", s.materials)),
                _ => (enc(&s.parts), format!("{:#?}", s.parts)),
            },
        }
    };
    for (k, name) in ["night.meshes", "night.materials", "night.parts"]
        .into_iter()
        .enumerate()
    {
        let (x, y) = (night(&a.night, k), night(&w.night, k));
        check(name, x.0 == y.0, x.1, y.1);
    }
    check(
        "paints",
        enc(&a.paints) == enc(&w.paints),
        format!("{:#?}", a.paints),
        format!("{:#?}", w.paints),
    );
    check(
        "wheels",
        enc(&a.wheels) == enc(&w.wheels),
        format!("{:#?}", a.wheels),
        format!("{:#?}", w.wheels),
    );
    check(
        "lights",
        enc(&a.lights) == enc(&w.lights),
        format!("{:#?}", a.lights),
        format!("{:#?}", w.lights),
    );
    check(
        "placement",
        a.placement == w.placement,
        format!("{:#?}", a.placement),
        format!("{:#?}", w.placement),
    );
    check(
        "rows",
        enc(&rows.to_vec()) == enc(&want.rows),
        format!("{rows:#?}"),
        format!("{:#?}", want.rows),
    );
    check(
        "textures",
        enc(&g.textures) == enc(tex),
        format!("{:#?}", g.textures),
        format!("{tex:#?}"),
    );
    v
}

/// Step 4, cars: every car's drawing records (visual and texture set) and row references built from the disc
/// against the reference's, part by part (encoded bytes). Fails unless every car is identical in every part.
#[test]
#[ignore = "needs a GT3 disc image and a converted OVol"]
fn step4_cars_against_the_converted_ovol() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let files = Inflated(&gt3);
    let dbs = data::paramdbs(&files).expect("paramdbs");
    let v = reference();
    let only: Option<Vec<String>> = std::env::var("GT3_CARS")
        .ok()
        .map(|s| s.split(',').map(str::to_string).collect());
    let models: Vec<String> = parts::cars(&gt3)
        .into_iter()
        .filter(|m| only.as_ref().is_none_or(|o| o.contains(m)))
        .collect();
    let mut report = String::new();
    let (mut same, mut failed) = (0, 0);
    let mut by_part: BTreeMap<&str, usize> = BTreeMap::new();
    let mut lines = String::new();
    for m in &models {
        let id = data::car_id(m);
        let day = parts::contents(&gt3, &format!("cars/day/{m}")).unwrap_or_default();
        let eve = parts::contents(&gt3, &format!("cars/eve/{m}")).ok();
        // the earlier port's records: the hub on the half tread, the body's lowest point on the ground, the light
        // shadow kept
        let legacy = data::axles(&dbs, m).map(|(f, r)| (Axle { inset: 0.0, ..f }, Axle { inset: 0.0, ..r }));
        let got = car::car_with(&day, eve.as_deref(), legacy, None, Hull::Kept);
        let rows = data::row_refs(&dbs, m);
        let (Some(want), tex) = (
            record::<Car>(&v, &id, Kind::Car),
            record::<TexSet>(&v, &id, Kind::TexSet),
        ) else {
            panic!("{id}: not in the reference");
        };
        let g = match got {
            Ok(g) => g,
            Err(e) => {
                failed += 1;
                lines += &format!(
                    "{m}: {} (reference: {} body meshes)\n",
                    e.0,
                    want.visual.body.meshes.len()
                );
                continue;
            }
        };
        let d = differing(&g, &rows, &want, &tex.unwrap_or_default());
        if d.is_empty() {
            same += 1;
        }
        for (p, l) in &d {
            *by_part.entry(p).or_default() += 1;
            lines += &format!("{m} {p}: {l}\n");
        }
    }
    report += &format!(
        "cars: {} built, {same} identical in every part, {failed} failed; differing parts {by_part:?}\n",
        models.len()
    );
    report += &lines;
    if let Some(p) = std::env::var_os("GT3_REPORT") {
        std::fs::write(p, &report).expect("report");
    }
    println!("{}", report.lines().take(200).collect::<Vec<_>>().join("\n"));
    assert_eq!((same, failed), (models.len(), 0), "cars not identical to the reference");
}
