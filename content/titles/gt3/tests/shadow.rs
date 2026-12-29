//! GT3's light shadow census on the player's disc (run with `--ignored`; needs the disc image, read only):
//! `GT3_DISC` as in `draw.rs`, `GT3_CARS` (a comma list of model codes, to try a few).
//!
//! `cargo test --release -p title-gt3 --test shadow -- --ignored --nocapture`

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use title_disc::image::Image;
use title_gt3::draw::files::CarFile;
use title_gt3::draw::scene::{all_draws, packet_prim, packet_tris};
use title_gt3::draw::view::is_light_shadow_mesh;
use title_gt3::parts;
use title_gt3::vol::Gt3Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT3_DISC")
        .map(PathBuf::from)
        .expect("set GT3_DISC to the disc image")
}

#[derive(Default, Debug)]
struct Row {
    draws: usize,
    cars: BTreeSet<String>,
    tris: usize,
    alpha: (u8, u8),
    y: (f32, f32),
}

/// Every body draw of every car's day and eve files, by (set, node, chunk kind, textured, blended, every vertex black
/// at most alpha 0x80): draws, cars, triangles, vertex alpha and height ranges; the node 1 light shadows the body
/// levels leave out per level; and, in levels 0..2, the node 0 meshes the light shadow rule
/// ([`is_light_shadow_mesh`]) would find and the node 1 meshes it does not.
#[test]
#[ignore = "needs a GT3 disc image"]
fn light_shadow_census() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let only: Option<Vec<String>> = std::env::var("GT3_CARS")
        .ok()
        .map(|s| s.split(',').map(str::to_string).collect());
    let models: Vec<String> = parts::cars(&gt3)
        .into_iter()
        .filter(|m| only.as_ref().is_none_or(|o| o.contains(m)))
        .collect();
    type Key = (&'static str, usize, u8, bool, bool, bool);
    let mut rows: BTreeMap<Key, Row> = BTreeMap::new();
    let mut odd = Vec::new();
    let mut with = BTreeSet::new();
    let mut tex_hull = BTreeSet::new();
    let mut lod_tris: BTreeMap<u8, (usize, usize, usize)> = BTreeMap::new();
    for m in &models {
        for set in ["day", "eve"] {
            let Ok(bytes) = parts::contents(&gt3, &format!("cars/{set}/{m}")) else {
                continue;
            };
            if bytes.is_empty() {
                continue;
            }
            let Ok(cf) = CarFile::parse(&bytes) else {
                odd.push(format!("{m} {set}: does not parse"));
                continue;
            };
            let model = &cf.body;
            let mut seen = BTreeSet::new();
            for d in all_draws(model) {
                if !seen.insert((d.node, d.mesh, d.lod)) {
                    continue;
                }
                let Some(mesh) = model.meshes.get(d.mesh) else { continue };
                let ck = (mesh.flags & 0xFF) as u8;
                let mut textured = false;
                let mut blended = false;
                let mut black = true;
                let mut any = false;
                let mut tris = 0;
                let mut a = (u8::MAX, 0u8);
                let mut y = (f32::MAX, f32::MIN);
                for p in &mesh.packets {
                    let t = packet_tris(p);
                    if t.tris.is_empty() {
                        continue;
                    }
                    any = true;
                    tris += t.tris.len();
                    let tex = p.tex & 0x1FF;
                    textured |= tex != 0;
                    blended |= packet_prim(p).unwrap_or(0) & 0x40 != 0;
                    for v in &t.verts {
                        match v.c {
                            Some(c) => {
                                black &= c[0] == 0 && c[1] == 0 && c[2] == 0 && c[3] <= 0x80;
                                a = (a.0.min(c[3]), a.1.max(c[3]));
                            }
                            None => black = false,
                        }
                        y = (y.0.min(v.p[1]), y.1.max(v.p[1]));
                    }
                }
                if !any {
                    continue;
                }
                let hull = is_light_shadow_mesh(mesh);
                // what the body levels leave out: node 1's light shadow in levels 0..2
                if hull && d.node == 1 && d.lod.unwrap_or(0) < 3 {
                    with.insert(m.clone());
                    if textured {
                        tex_hull.insert(m.clone());
                    }
                    let e = lod_tris.entry(d.lod.unwrap_or(0)).or_default();
                    e.0 += 1;
                    e.1 += tris;
                }
                if set == "day" && d.node == 0 {
                    lod_tris.entry(d.lod.unwrap_or(0)).or_default().2 += tris;
                }
                if d.node <= 1 && d.lod.unwrap_or(0) < 3 && hull != (d.node == 1) {
                    odd.push(format!(
                        "{m} {set}: node {} mesh {} kind {ck} textured {textured} blended {blended} black {black} rule {hull}",
                        d.node, d.mesh
                    ));
                }
                let r = rows
                    .entry((set, d.node, ck, textured, blended, black))
                    .or_insert_with(|| Row {
                        alpha: (u8::MAX, 0),
                        y: (f32::MAX, f32::MIN),
                        ..Row::default()
                    });
                r.draws += 1;
                r.cars.insert(m.clone());
                r.tris += tris;
                r.alpha = (r.alpha.0.min(a.0), r.alpha.1.max(a.1));
                r.y = (r.y.0.min(y.0), r.y.1.max(y.1));
            }
        }
    }
    println!(
        "cars {}; with a node 1 light shadow left out {} (textured under the black: {tex_hull:?})",
        models.len(),
        with.len()
    );
    println!("set | node | kind | textured | blended | black a<=0x80 | draws | cars | triangles | vertex alpha | y");
    for ((set, node, ck, tx, bl, bk), r) in &rows {
        println!(
            "{set} | {node} | {ck} | {tx} | {bl} | {bk} | {} | {} | {} | {:#04x}..{:#04x} | {:.2}..{:.2}",
            r.draws,
            r.cars.len(),
            r.tris,
            r.alpha.0,
            r.alpha.1,
            r.y.0,
            r.y.1
        );
    }
    println!("per LOD (day + eve): node 1 light shadow draws, triangles; day node 0 triangles: {lod_tris:?}");
    let without: Vec<&String> = models.iter().filter(|m| !with.contains(*m)).collect();
    println!("cars without: {without:?}");
    println!("odd ({}):", odd.len());
    for l in odd.iter().take(400) {
        println!("  {l}");
    }
}

/// Per packet of every node 1 mesh (and node 0 meshes that are black and blended) of the cars in `GT3_CARS`: texture,
/// PRIM, colors seen, height range, the draw's GS state.
#[test]
#[ignore = "needs a GT3 disc image"]
fn light_shadow_detail() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let Ok(list) = std::env::var("GT3_CARS") else { return };
    for m in list.split(',') {
        let bytes = parts::contents(&gt3, &format!("cars/day/{m}")).expect("car");
        let cf = CarFile::parse(&bytes).expect("parse");
        let model = &cf.body;
        let mut seen = BTreeSet::new();
        for d in all_draws(model) {
            if d.node != 1 || !seen.insert(d.mesh) {
                continue;
            }
            let mesh = &model.meshes[d.mesh];
            println!(
                "{m} node {} mesh {} lod {:?} kind {:#x} rule {} gs alpha {:#x} zmsk {} ate {} atst {} aref {:#x} fbmsk {:#x}",
                d.node,
                d.mesh,
                d.lod,
                mesh.flags,
                is_light_shadow_mesh(mesh),
                d.gs.alpha,
                d.gs.zmsk,
                d.gs.ate,
                d.gs.atst,
                d.gs.aref,
                d.gs.fbmsk
            );
            for p in &mesh.packets {
                let t = packet_tris(p);
                let cols: BTreeSet<[u8; 4]> = t.verts.iter().filter_map(|v| v.c).collect();
                let y = t
                    .verts
                    .iter()
                    .fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v.p[1]), a.1.max(v.p[1])));
                let cs: Vec<_> = cols.iter().take(6).collect();
                println!(
                    "   tex {:#x} prim {:?} tris {} normals {} colors {} {:?} y {:.2}..{:.2}",
                    p.tex,
                    packet_prim(p),
                    t.tris.len(),
                    t.verts.iter().any(|v| v.n.is_some()),
                    cols.len(),
                    cs,
                    y.0,
                    y.1
                );
            }
        }
    }
}
