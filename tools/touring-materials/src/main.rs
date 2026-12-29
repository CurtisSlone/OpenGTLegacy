//! touring-materials: the touring map's material library, read from the installed OVols.
//!
//! ```text
//! touring-materials [--root DIR] [--out DIR] [--title gtN].. [--only ID].. [--texcat DIR] [--no-sheets]
//!
//!   --root DIR     the folder holding one install per title: DIR/gt1 .. DIR/gt4, each an OVol root
//!                  (default ~/.cache/gt-legacy/ovol)
//!   --out DIR      where the catalog and sheets go (default ~/.cache/gt-legacy/touring/materials)
//!   --title gtN    only these titles (repeatable; default all four that are installed)
//!   --only ID      only these courses (repeatable; for trials)
//!   --texcat DIR   legacy's GT2 texture catalogue, to map its entries to the new names
//!                  (default ~/.cache/ow/texcat when present)
//!   --no-sheets    no contact sheets
//! ```
//!
//! Writes `catalog.json` (every entry: class and how it was found, surface, layer, use counts, a texture reference
//! by OVol key and texture number), `summary.txt`, `texcat-map.json` and `sheets/` (PNG contact sheets with
//! `sheets.json`). It reads OVol only through the ovol crate and writes nothing into it. The catalog holds no pixels;
//! the sheets do and stay local (never commit them).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use ovol::models::records::course::Ground;
use serde_json::{Value, json};

mod class;
mod pix;
mod road;
mod scan;
mod sheet;

use pix::Rgba;
use scan::Use;

pub type Res<T> = Result<T, String>;

struct Args {
    root: PathBuf,
    out: PathBuf,
    titles: Vec<String>,
    only: Vec<String>,
    texcat: Option<PathBuf>,
    sheets: bool,
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn args() -> Res<Args> {
    let mut a = Args {
        root: home().join(".cache/gt-legacy/ovol"),
        out: home().join(".cache/gt-legacy/touring/materials"),
        titles: Vec::new(),
        only: Vec::new(),
        texcat: Some(home().join(".cache/ow/texcat")).filter(|p| p.join("catalogue.json").is_file()),
        sheets: true,
    };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{x} needs a value"));
        match x.as_str() {
            "--root" => a.root = PathBuf::from(val()?),
            "--out" => a.out = PathBuf::from(val()?),
            "--title" => a.titles.push(val()?),
            "--only" => a.only.push(val()?),
            "--texcat" => a.texcat = Some(PathBuf::from(val()?)),
            "--no-sheets" => a.sheets = false,
            "-h" | "--help" => {
                return Err(
                    "usage: touring-materials [--root DIR] [--out DIR] [--title gtN].. [--only ID].. \
                            [--texcat DIR] [--no-sheets]"
                        .into(),
                );
            }
            _ => return Err(format!("unknown argument {x}")),
        }
    }
    if a.titles.is_empty() {
        a.titles = ["gt1", "gt2", "gt3", "gt4"]
            .iter()
            .filter(|t| a.root.join(t).is_dir())
            .map(|t| t.to_string())
            .collect();
    }
    Ok(a)
}

/// GT2's surface codes (ovl0's per-surface tables;read from the code):
/// 0 tarmac, 1 kerb, 2 grass, 3 gravel or sand, 4 off road, 5 dirt, 6 out of bounds. GT1's codes are read the same
/// way, as a lead only ("a lead only").
fn gt2_ground(code: u8) -> Option<Ground> {
    Some(match code {
        0 => Ground::Tarmac,
        1 => Ground::Kerb,
        2 => Ground::Grass,
        3 => Ground::Gravel,
        4 => Ground::Offroad,
        5 => Ground::Dirt,
        6 => Ground::OutOfBounds,
        _ => return None,
    })
}

/// One place an entry is used: the course's TexSet entry, the texture and palette, the texel rectangle.
#[derive(Clone, Debug)]
struct Ref {
    course: String,
    material: String,
    texture: u32,
    palette: u16,
    rect: [u32; 4],
}

/// A catalog entry being gathered.
struct Entry {
    title: String,
    hash: Option<u64>,
    size: [u32; 2],
    thumb: Option<Rgba>,
    clear: f64,
    mean: [u8; 3],
    first: Option<Ref>,
    refs: u64,
    courses: BTreeSet<String>,
    alpha: BTreeMap<&'static str, u64>,
    sum: Use,
}

fn merge(a: &mut Use, b: &Use) {
    a.tris += b.tris;
    a.area += b.area;
    a.up += b.up;
    a.vertical += b.vertical;
    a.sloped += b.sloped;
    for (k, v) in &b.on_road {
        *a.on_road.entry(k.clone()).or_default() += v;
    }
    for (k, v) in &b.codes {
        *a.codes.entry(*k).or_default() += v;
    }
    for (k, v) in &b.bands {
        *a.bands.entry(k).or_default() += v;
    }
    for (k, v) in &b.layers {
        *a.layers.entry(k.clone()).or_default() += v;
    }
    for (k, v) in &b.placements {
        *a.placements.entry(k.clone()).or_default() += v;
    }
    a.mpt.0 += b.mpt.0;
    a.mpt.1 += b.mpt.1;
}

/// A GT2 use, kept for the legacy texcat mapping: course, material name, island rectangle, entry number.
struct PageUse {
    course: String,
    material: String,
    rect: [f64; 4],
    entry: usize,
}

struct TitleOut {
    entries: Vec<Entry>,
    page_uses: Vec<PageUse>,
    courses: usize,
    errors: Vec<String>,
    road_tested: u64,
    road_hit: u64,
}

fn run_title(a: &Args, title: &str) -> Res<TitleOut> {
    let o = Ovol::open(&a.root.join(title)).map_err(|e| format!("{title}: {e}"))?;
    let key = Key {
        id: CATALOG_ID.into(),
        kind: Kind::Catalog.tag(),
        sub: 0,
    };
    let mut ids = Vec::new();
    for (name, cat) in o.read_each::<Catalog>(&key) {
        if name.dir() != title {
            continue;
        }
        let cat = cat.map_err(|e| format!("{title} catalog: {e}"))?;
        ids.extend(cat.courses.into_iter().map(|c| c.id));
    }
    if !a.only.is_empty() {
        ids.retain(|i| a.only.contains(i));
    }
    let page = title == "gt2";
    let mut out = TitleOut {
        entries: Vec::new(),
        page_uses: Vec::new(),
        courses: 0,
        errors: Vec::new(),
        road_tested: 0,
        road_hit: 0,
    };
    let mut by_hash: HashMap<u64, usize> = HashMap::new();
    let mut untextured: BTreeMap<&'static str, usize> = BTreeMap::new();
    let t0 = Instant::now();
    for (n, id) in ids.iter().enumerate() {
        let l = match scan::load(&o, id) {
            Ok(l) => l,
            Err(e) => {
                out.errors.push(e);
                continue;
            }
        };
        let surfaces = l.physics.as_ref().and_then(|p| p.surfaces.clone());
        let ground_of = |c: u8| -> Option<Ground> {
            match &surfaces {
                Some(s) => s.codes.iter().find(|x| x.code == c).map(|x| x.ground),
                None => gt2_ground(c),
            }
        };
        let w = scan::walk(&l, page, &ground_of);
        out.courses += 1;
        out.road_tested += w.road_tested;
        out.road_hit += w.road_hit;
        let mut decoded: HashMap<(u32, u16), Rgba> = HashMap::new();
        for (k, u) in &w.uses {
            let Some(mat) = l.course.materials.get(k.material as usize) else {
                continue;
            };
            let alpha = scan::alpha_text(mat);
            let tex = mat.texture.as_ref().and_then(|t| {
                let tx = l.texset.as_ref()?.textures.get(t.texture as usize)?;
                Some((t, tx))
            });
            let ei = match tex {
                None => {
                    // untextured (vertex color): one entry per title and alpha mode
                    *untextured.entry(alpha).or_insert_with(|| {
                        out.entries.push(Entry {
                            title: title.into(),
                            hash: None,
                            size: [0, 0],
                            thumb: None,
                            clear: 0.0,
                            mean: [0, 0, 0],
                            first: None,
                            refs: 0,
                            courses: BTreeSet::new(),
                            alpha: BTreeMap::new(),
                            sum: Use::default(),
                        });
                        out.entries.len() - 1
                    })
                }
                Some((t, tx)) => {
                    let img = match decoded.get(&(t.texture, t.palette)) {
                        Some(i) => i,
                        None => match pix::decode(tx, t.palette) {
                            Ok(i) => decoded.entry((t.texture, t.palette)).or_insert(i),
                            Err(e) => {
                                out.errors.push(format!("{id}: {e}"));
                                continue;
                            }
                        },
                    };
                    let rect = [
                        u.rect[0].floor().max(0.0) as u32,
                        u.rect[1].floor().max(0.0) as u32,
                        u.rect[2].ceil().max(0.0) as u32,
                        u.rect[3].ceil().max(0.0) as u32,
                    ];
                    let region = img.crop(rect);
                    let h = region.hash();
                    let r = Ref {
                        course: id.clone(),
                        material: mat.name.clone(),
                        texture: t.texture,
                        palette: t.palette,
                        rect,
                    };
                    *by_hash.entry(h).or_insert_with(|| {
                        out.entries.push(Entry {
                            title: title.into(),
                            hash: Some(h),
                            size: [region.w, region.h],
                            thumb: Some(region.thumb(64)),
                            clear: region.clear_share(),
                            mean: region.mean(),
                            first: Some(r),
                            refs: 0,
                            courses: BTreeSet::new(),
                            alpha: BTreeMap::new(),
                            sum: Use::default(),
                        });
                        out.entries.len() - 1
                    })
                }
            };
            let e = &mut out.entries[ei];
            e.refs += 1;
            e.courses.insert(id.clone());
            *e.alpha.entry(alpha).or_default() += 1;
            merge(&mut e.sum, u);
            if title == "gt2" && tex.is_some() && mat.name.starts_with("tpage ") {
                out.page_uses.push(PageUse {
                    course: id.clone(),
                    material: mat.name.clone(),
                    rect: u.rect,
                    entry: ei,
                });
            }
        }
        eprintln!(
            "{title} {}/{} {id}: {} uses, {} entries so far, road hit {}/{} ({:.0} s)",
            n + 1,
            ids.len(),
            w.uses.len(),
            out.entries.len(),
            w.road_hit,
            w.road_tested,
            t0.elapsed().as_secs_f64()
        );
    }
    Ok(out)
}

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn shares(m: &BTreeMap<String, f64>, total: f64) -> Value {
    let mut v: Vec<(&String, &f64)> = m.iter().collect();
    v.sort_by(|a, b| b.1.total_cmp(a.1));
    Value::Object(
        v.into_iter()
            .map(|(k, x)| (k.clone(), json!(r3(x / total.max(1e-9)))))
            .collect(),
    )
}

/// Legacy texcat: its GT2 entries matched to the new entries by course, VRAM page, palette and texel rectangle.
fn texcat_map(dir: &Path, gt2: &TitleOut, names: &[String]) -> Res<Value> {
    let read = |f: &str| -> Res<Value> {
        let p = dir.join(f);
        let s = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        serde_json::from_str(&s).map_err(|e| format!("{}: {e}", p.display()))
    };
    let cat = read("catalogue.json")?;
    let entries = cat["entries"].as_array().ok_or("texcat: no entries")?;
    // (course, tpage, clut) -> uses
    let mut idx: HashMap<(String, u32, u32), Vec<&PageUse>> = HashMap::new();
    for u in &gt2.page_uses {
        let mut parts = u.material.split_whitespace();
        let (Some("tpage"), Some(tp), Some("clut"), Some(cl)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok();
        if let (Some(tp), Some(cl)) = (hex(tp), hex(cl)) {
            idx.entry((u.course.clone(), tp & 0x1F, cl)).or_default().push(u);
        }
    }
    let mut rows = serde_json::Map::new();
    let (mut matched, mut tried) = (0, 0);
    for e in entries {
        let id = e["id"].as_str().unwrap_or("").to_string();
        let cat = e["category"].as_str().unwrap_or("");
        let src = &e["source"];
        let (Some(tp), Some(cx), Some(cy), Some(u0), Some(v0), Some(w), Some(h)) = (
            src["tpage"].as_u64(),
            src["clut_xy"][0].as_u64(),
            src["clut_xy"][1].as_u64(),
            src["u0v0"][0].as_u64(),
            src["u0v0"][1].as_u64(),
            e["size_px"][0].as_u64(),
            e["size_px"][1].as_u64(),
        ) else {
            rows.insert(
                id,
                json!({"category": cat, "match": null, "why": "no VRAM place (sky .bsp or sponsor board)"}),
            );
            continue;
        };
        tried += 1;
        let clut = ((cy << 6) | (cx >> 4)) as u32;
        let r = [u0 as f64, v0 as f64, (u0 + w) as f64, (v0 + h) as f64];
        let courses: Vec<String> = e["courses"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.as_str())
                    .map(|c| format!("gt2-{}", c.to_lowercase()))
                    .collect()
            })
            .unwrap_or_default();
        let mut best: Option<(f64, usize)> = None;
        for c in &courses {
            for u in idx
                .get(&(c.clone(), tp as u32, clut))
                .map(|v| v.as_slice())
                .unwrap_or(&[])
            {
                let ix = (r[2].min(u.rect[2]) - r[0].max(u.rect[0])).max(0.0);
                let iy = (r[3].min(u.rect[3]) - r[1].max(u.rect[1])).max(0.0);
                let inter = ix * iy;
                let a = (r[2] - r[0]) * (r[3] - r[1]);
                let b = (u.rect[2] - u.rect[0]) * (u.rect[3] - u.rect[1]);
                let iou = inter / (a + b - inter).max(1e-9);
                if best.is_none_or(|x| iou > x.0) {
                    best = Some((iou, u.entry));
                }
            }
            if best.is_some_and(|b| b.0 >= 0.5) {
                break;
            }
        }
        match best.filter(|b| b.0 > 0.05) {
            Some((iou, ei)) => {
                matched += 1;
                rows.insert(id, json!({"category": cat, "match": names[ei], "overlap": r3(iou)}));
            }
            None => {
                rows.insert(
                    id,
                    json!({"category": cat, "match": null, "why": "no use on that page and palette"}),
                );
            }
        }
    }
    // legacy overworld material names, through texcat's own pixel match
    let mut legacy = serde_json::Map::new();
    if let Ok(src) = read("sources.json")
        && let Some(m) = src["overworld_materials"]["overworld3d.glb"].as_object()
    {
        for (name, v) in m {
            let tid = v["id"].as_str().or(v["nearest_lookalike"].as_str()).unwrap_or("");
            let exact = v["id"].as_str().is_some();
            let new = rows.get(tid).and_then(|r| r["match"].as_str()).map(String::from);
            legacy.insert(
                name.clone(),
                json!({"texcat": tid, "texcat_match": v["match"], "pixels_from_gt2": exact, "new": new}),
            );
        }
    }
    Ok(json!({
        "note": "legacy ~/.cache/ow/texcat entries (GT2 TIMs) to touring-materials entries: same course, VRAM page \
                 and palette, texel rectangles overlapping (overlap = intersection over union). `legacy_materials`: \
                 legacy overworld3d.glb material names through texcat's pixel match (pixels_from_gt2 false: legacy \
                 made the texture itself; texcat names only a look-alike).",
        "tried": tried,
        "matched": matched,
        "entries": rows,
        "legacy_materials": legacy,
    }))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("touring-materials: {e}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Res<()> {
    let a = args()?;
    std::fs::create_dir_all(&a.out).map_err(|e| format!("{}: {e}", a.out.display()))?;
    let sheets_dir = a.out.join("sheets");
    if a.sheets {
        std::fs::create_dir_all(&sheets_dir).map_err(|e| format!("{}: {e}", sheets_dir.display()))?;
        // sheets of an earlier run go (their numbering would not match this catalog)
        let old = std::fs::read_dir(&sheets_dir).map_err(|e| format!("{}: {e}", sheets_dir.display()))?;
        for f in old.flatten() {
            let p = f.path();
            if p.extension().is_some_and(|x| x == "png") {
                std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
        }
    }
    let mut all = Vec::new();
    let mut summary = String::new();
    let mut counts = serde_json::Map::new();
    let mut checks = serde_json::Map::new();
    let mut sheet_index = serde_json::Map::new();
    let mut gt2_out: Option<(TitleOut, Vec<String>)> = None;
    for title in &a.titles {
        let t = run_title(&a, title)?;
        // classes, then names: <title>.<class>.<NNNN>, most used first (area, then hash for a stable order)
        let verdicts: Vec<class::Verdict> = t
            .entries
            .iter()
            .map(|e| class::classify(&e.sum, e.clear, title == "gt1"))
            .collect();
        let mut order: Vec<usize> = (0..t.entries.len()).collect();
        order.sort_by(|&x, &y| {
            let (ex, ey) = (&t.entries[x], &t.entries[y]);
            ey.sum.area.total_cmp(&ex.sum.area).then(ex.hash.cmp(&ey.hash))
        });
        let mut names = vec![String::new(); t.entries.len()];
        let mut per: BTreeMap<&str, usize> = BTreeMap::new();
        let mut per_guess: BTreeMap<&str, usize> = BTreeMap::new();
        let mut tiles: BTreeMap<&str, Vec<(usize, usize)>> = BTreeMap::new();
        for &i in &order {
            let c = verdicts[i].class;
            let n = per.entry(c).or_default();
            *n += 1;
            if verdicts[i].guessed {
                *per_guess.entry(c).or_default() += 1;
            }
            names[i] = if t.entries[i].hash.is_none() {
                format!(
                    "{title}.{c}.untextured-{}",
                    t.entries[i].alpha.keys().next().copied().unwrap_or("opaque")
                )
            } else {
                format!("{title}.{c}.{:04}", *n)
            };
            if t.entries[i].thumb.is_some() {
                tiles.entry(c).or_default().push((*n, i));
            }
        }
        for &i in &order {
            let (e, v) = (&t.entries[i], &verdicts[i]);
            let total = e.sum.area;
            let on: f64 = e.sum.on_road.values().sum();
            let mut j = json!({
                "id": names[i],
                "title": e.title,
                "class": v.class,
                "basis": v.basis,
                "guessed": v.guessed,
                "surface": {
                    "on_road_share_of_flat": r3(on / e.sum.up.max(1e-9)),
                    "grounds": shares(&e.sum.on_road, on),
                    "codes": Value::Object(e.sum.codes.iter().map(|(k, x)| (k.to_string(), json!(r3(x / on.max(1e-9))))).collect()),
                },
                "layer": shares(&e.sum.layers, total),
                "placements": e.sum.placements,
                "geometry": {
                    "flat": r3(e.sum.up / total.max(1e-9)),
                    "vertical": r3(e.sum.vertical / total.max(1e-9)),
                    "sloped": r3(e.sum.sloped / total.max(1e-9)),
                    "vertical_bands": Value::Object(e.sum.bands.iter().map(|(k, x)| (k.to_string(), json!(r3(x / e.sum.vertical.max(1e-9))))).collect()),
                    "m_per_texel": if e.sum.mpt.1 > 0.0 { json!(r3(e.sum.mpt.0 / e.sum.mpt.1)) } else { Value::Null },
                },
                "alpha": e.alpha,
                "see_through_texels": r3(e.clear),
                "mean_rgb": e.mean,
                "uses": {"courses": e.courses.len(), "draw_ranges": e.refs, "triangles": e.sum.tris, "area_m2": r3(total)},
                "courses": e.courses,
            });
            if let Some(r) = &e.first {
                j["texture"] = json!({
                    "ovol": {"id": r.course, "kind": "texset", "sub": 0},
                    "texture": r.texture,
                    "palette": r.palette,
                    "rect": r.rect,
                    "size_px": e.size,
                    "material": r.material,
                    "hash": format!("{:016x}", e.hash.unwrap_or(0)),
                });
            }
            all.push(j);
        }
        let n_total = t.entries.len();
        summary.push_str(&format!(
            "{title}: {} courses, {n_total} entries, road hit {}/{} flat triangles ({:.1} %), {} errors\n",
            t.courses,
            t.road_hit,
            t.road_tested,
            100.0 * t.road_hit as f64 / t.road_tested.max(1) as f64,
            t.errors.len()
        ));
        for e in t.errors.iter().take(20) {
            summary.push_str(&format!("  error: {e}\n"));
        }
        let mut cj = serde_json::Map::new();
        for c in class::CLASSES {
            let n = per.get(c).copied().unwrap_or(0);
            let g = per_guess.get(c).copied().unwrap_or(0);
            summary.push_str(&format!("  {c:<10} {n:>6}  (guessed {g})\n"));
            cj.insert(c.into(), json!({"entries": n, "guessed": g}));
        }
        counts.insert(title.clone(), Value::Object(cj));
        checks.insert(
            title.clone(),
            json!({"courses": t.courses, "flat_triangles_tested": t.road_tested, "on_road": t.road_hit, "errors": t.errors}),
        );
        if a.sheets {
            for (c, list) in &tiles {
                let pics: Vec<(usize, &Rgba)> = list
                    .iter()
                    .filter_map(|(n, i)| t.entries[*i].thumb.as_ref().map(|p| (*n, p)))
                    .collect();
                let files = sheet::write(&sheets_dir, &format!("{title}_{c}"), &pics)?;
                for (f, ns) in files {
                    sheet_index.insert(
                        f,
                        json!(ns.iter().map(|n| format!("{title}.{c}.{n:04}")).collect::<Vec<_>>()),
                    );
                }
            }
        }
        if title == "gt2" {
            gt2_out = Some((t, names));
        }
    }
    let cat = json!({
        "format": "touring-materials",
        "version": 1,
        "about": "The touring map's material library: course materials of the installed titles, classed from what \
                  the content says. No pixels: textures are named by OVol key and texture number.",
        "root": a.root.display().to_string(),
        "titles": a.titles,
        "classes": class::CLASSES,
        "counts": counts,
        "checks": checks,
        "entries": all,
    });
    let write = |name: &str, v: &Value| -> Res<()> {
        let p = a.out.join(name);
        let s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
        std::fs::write(&p, s).map_err(|e| format!("{}: {e}", p.display()))
    };
    write("catalog.json", &cat)?;
    if a.sheets {
        write("sheets/sheets.json", &Value::Object(sheet_index))?;
    }
    if let (Some(dir), Some((t, names))) = (&a.texcat, &gt2_out) {
        let m = texcat_map(dir, t, names)?;
        summary.push_str(&format!(
            "texcat: {} of {} GT2 entries with a VRAM place matched\n",
            m["matched"], m["tried"]
        ));
        write("texcat-map.json", &m)?;
    }
    std::fs::write(a.out.join("summary.txt"), &summary).map_err(|e| e.to_string())?;
    print!("{summary}");
    Ok(())
}
