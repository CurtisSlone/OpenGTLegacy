//! The Blender probe (step P0): what stock Blender keeps of a model it did not edit.
//!
//! `probe write <out folder> car <ovol root> <car id> ... road <ovol root> <course id> ...` writes, for each item,
//! `<out>/<id>/car.glb` with its `textures/` (or `road.glb`). The files hold disc content: never in git.
//!
//! `probe check <out folder>` reads what came back beside each sent file (`car-untouched.glb`, `car-moved.glb`,
//! `road-untouched.glb`, `road-moved.glb`) and prints the table.

use std::collections::BTreeMap;
use std::path::Path;

use modfile::edit::{CarBase, export_car};
use modfile::glb::{self, Glb, Mode};
use modfile::model;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::course::Physics;
use ovol::models::records::texture::TexSet;

fn key(id: &str, kind: Kind) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    }
}

fn put(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(out: &Path, what: &str, root: &str, id: &str) -> Result<(), String> {
    let ovol = Ovol::open(Path::new(root)).map_err(|e| format!("{root}: {e}"))?;
    let dir = out.join(id.replace('~', "_"));
    match what {
        "car" => {
            let car: Car = ovol
                .read_record(&key(id, Kind::Car))
                .ok_or(format!("{id}: no such car"))?
                .map_err(|e| format!("{id}: {e:?}"))?;
            let textures: TexSet = match ovol.read_record(&key(id, Kind::TexSet)) {
                Some(t) => t.map_err(|e| format!("{id}: {e:?}"))?,
                None => TexSet { textures: Vec::new() },
            };
            let g = model::car_glb(&car, &textures)?;
            let bytes = g.write()?;
            put(&dir.join(model::CAR_FILE), &bytes)?;
            let base = CarBase {
                car: &car,
                textures: &textures,
                rows: None,
            };
            let mut pictures = 0;
            for (name, b) in export_car(&base)? {
                if name.ends_with(".png") {
                    put(&dir.join(&name), &b)?;
                    pictures += 1;
                }
            }
            println!("{id}: car.glb {} KB, {} meshes, {} nodes, {pictures} pictures", bytes.len() / 1024, g.meshes.len(), g.nodes.len());
        }
        "road" => {
            let p: Physics = ovol
                .read_record(&key(id, Kind::Physics))
                .ok_or(format!("{id}: no such course"))?
                .map_err(|e| format!("{id}: {e:?}"))?;
            let g = model::road_glb(&p)?;
            let bytes = g.write()?;
            put(&dir.join(model::ROAD_FILE), &bytes)?;
            println!("{id}: road.glb {} KB, {} meshes, {} nodes", bytes.len() / 1024, g.meshes.len(), g.nodes.len());
        }
        other => return Err(format!("'{other}': car or road")),
    }
    Ok(())
}

/// What one file holds, by mesh name: for each vertex id, the first vertex's attributes.
struct Seen {
    verts: usize,
    with_id: usize,
    tris: usize,
    line_points: usize,
    shared: bool,
    by_id: BTreeMap<u32, Vec<(String, Vec<f32>)>>,
}

fn seen(g: &Glb) -> BTreeMap<String, Seen> {
    let mut out = BTreeMap::new();
    for m in &g.meshes {
        let mut sets: Vec<usize> = m.prims.iter().map(|p| p.verts).collect();
        sets.sort_unstable();
        sets.dedup();
        let mut s = Seen {
            verts: 0,
            with_id: 0,
            tris: 0,
            line_points: 0,
            shared: sets.len() <= 1,
            by_id: BTreeMap::new(),
        };
        for p in &m.prims {
            match p.mode {
                Mode::Triangles => s.tris += p.indices.len() / 3,
                _ => s.line_points += p.indices.len(),
            }
        }
        for set in sets {
            let Some(v) = g.verts.get(set) else { continue };
            s.verts += v.count;
            let id = v.attr("_GTL_V").or_else(|| v.attr("_GTL_W"));
            let Some(id) = id else { continue };
            for k in 0..v.count {
                let n = id.data.get(k).copied().unwrap_or(0.0).round();
                if n < 1.0 {
                    continue;
                }
                s.with_id += 1;
                s.by_id.entry(n as u32).or_insert_with(|| {
                    v.attrs
                        .iter()
                        .map(|a| (a.name.clone(), a.data[k * a.comps..(k + 1) * a.comps].to_vec()))
                        .collect()
                });
            }
        }
        // Blender names a mesh as it was named; a second user of the name gets `.001`.
        out.insert(m.name.clone(), s);
    }
    out
}

fn extras_count(g: &Glb) -> usize {
    let has = |v: &serde_json::Value| usize::from(v.get("gtl").is_some());
    has(&g.extras) + g.nodes.iter().map(|n| has(&n.extras)).sum::<usize>() + g.materials.iter().map(|m| has(&m.extras)).sum::<usize>()
}

fn compare(sent: &Glb, back: &Glb, label: &str) {
    let (a, b) = (seen(sent), seen(back));
    let total = |s: &BTreeMap<String, Seen>, f: &dyn Fn(&Seen) -> usize| s.values().map(f).sum::<usize>();
    println!("  {label}");
    println!("    meshes               sent {:>7}  back {:>7}  matched by name {}", a.len(), b.len(), a.keys().filter(|k| b.contains_key(*k)).count());
    println!("    vertices             sent {:>7}  back {:>7}", total(&a, &|s| s.verts), total(&b, &|s| s.verts));
    println!("    vertices with an id  sent {:>7}  back {:>7}", total(&a, &|s| s.with_id), total(&b, &|s| s.with_id));
    println!("    different ids        sent {:>7}  back {:>7}", total(&a, &|s| s.by_id.len()), total(&b, &|s| s.by_id.len()));
    println!("    triangles            sent {:>7}  back {:>7}  (fewer: twins deleted)", total(&a, &|s| s.tris), total(&b, &|s| s.tris));
    println!("    line points          sent {:>7}  back {:>7}  (0 back: loose edges dropped)", total(&a, &|s| s.line_points), total(&b, &|s| s.line_points));
    println!(
        "    meshes whose primitives share one vertex set: sent {} of {}, back {} of {}",
        a.values().filter(|s| s.shared).count(),
        a.len(),
        b.values().filter(|s| s.shared).count(),
        b.len()
    );
    println!("    custom properties (gtl) sent {}  back {}", extras_count(sent), extras_count(back));
    println!("    materials            sent {:>7}  back {:>7}; images sent {} back {}", sent.materials.len(), back.materials.len(), sent.images.len(), back.images.len());
    // The largest difference of each attribute over the ids both hold, and how many positions moved.
    let mut worst: BTreeMap<String, f32> = BTreeMap::new();
    let mut flipped_v: f32 = 0.0;
    let mut moved = 0usize;
    let mut lost = 0usize;
    for (name, sa) in &a {
        let Some(sb) = b.get(name) else {
            lost += sa.by_id.len();
            continue;
        };
        for (id, attrs) in &sa.by_id {
            let Some(theirs) = sb.by_id.get(id) else {
                lost += 1;
                continue;
            };
            for (attr, mine) in attrs {
                let Some((_, got)) = theirs.iter().find(|t| t.0 == *attr) else {
                    worst.insert(format!("{attr} (gone)"), f32::INFINITY);
                    continue;
                };
                let d = mine.iter().zip(got).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
                let w = worst.entry(attr.clone()).or_insert(0.0);
                *w = w.max(d);
                if attr == "POSITION" && d > 1e-5 {
                    moved += 1;
                }
                if attr == "TEXCOORD_0" && mine.len() == 2 && got.len() == 2 {
                    flipped_v = flipped_v.max((mine[1] - (1.0 - got[1])).abs());
                }
            }
        }
    }
    println!("    ids not found again  {lost}; positions moved over 0.00001: {moved}");
    for (attr, d) in &worst {
        println!("    largest difference   {attr:<14} {d:e}");
    }
    if worst.contains_key("TEXCOORD_0") {
        println!("    largest difference   TEXCOORD_0 if V is flipped {flipped_v:e}");
    }
    // Node matrices in the world, by node name.
    let (wa, wb) = (sent.world(), back.world());
    let mut worst_m: f64 = 0.0;
    let mut nodes = 0;
    for (k, n) in sent.nodes.iter().enumerate() {
        if let Some(j) = back.nodes.iter().position(|m| m.name == n.name) {
            nodes += 1;
            for c in 0..16 {
                worst_m = worst_m.max((wa[k][c] - wb[j][c]).abs());
            }
        }
    }
    println!("    nodes                sent {:>7}  back {:>7}  found by name {nodes}; largest matrix difference {worst_m:e}", sent.nodes.len(), back.nodes.len());
}

fn check(out: &Path) -> Result<(), String> {
    let mut dirs: Vec<_> = std::fs::read_dir(out)
        .map_err(|e| format!("{}: {e}", out.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    let load = |p: &Path| -> Option<Result<Glb, String>> {
        let bytes = std::fs::read(p).ok()?;
        Some(glb::read(&bytes))
    };
    for dir in dirs {
        for stem in ["car", "road"] {
            let Some(sent) = load(&dir.join(format!("{stem}.glb"))) else { continue };
            let sent = sent.map_err(|e| format!("{}: {e}", dir.display()))?;
            println!("{}/{stem}.glb", dir.display());
            for kind in ["untouched", "moved"] {
                match load(&dir.join(format!("{stem}-{kind}.glb"))) {
                    None => println!("  {stem}-{kind}.glb: not there"),
                    Some(Err(e)) => println!("  {stem}-{kind}.glb: does not read: {e}"),
                    Some(Ok(back)) => compare(&sent, &back, &format!("{stem}-{kind}.glb")),
                }
            }
        }
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("write") if a.len() >= 5 => {
            let out = Path::new(&a[1]);
            let mut k = 2;
            while k + 2 < a.len() {
                write(out, &a[k], &a[k + 1], &a[k + 2])?;
                k += 3;
            }
            Ok(())
        }
        Some("check") if a.len() == 2 => check(Path::new(&a[1])),
        _ => Err("probe write <out> car|road <ovol root> <id> ... | probe check <out>".into()),
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
