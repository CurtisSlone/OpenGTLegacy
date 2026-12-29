//! The draw census: what the draw system draws of every car and course against what its record holds. It
//! changes nothing.
//!
//! ```text
//! render-check audit <out dir> <ovol root>.. [--threads N] [--what cars|courses] [--only ID,..]
//! ```
//!
//! Every item is loaded through the draw system's adapter with default options on a renderer that draws nothing
//! ([`Probe`]), and its record is walked beside it. Written to `<out dir>`:
//!
//! * `items.tsv`: one row an item: triangles in the record (every level), at the level drawn, drawn; parts at that
//!   level and parts left out; degenerate and out-of-range triangles; ranges naming no material; texture references
//!   and those past the texture set; lit triangles and those over a baked (non-white) vertex color; triangles in
//!   decal / inner / lamp layers and with a draw layer; emissive and reflective triangles; triangles coplanar with
//!   another material's (cars: per mesh, 5 mm planes);
//! * `notes.tsv`: the adapter's report notes per title and kind: items carrying the note and its count.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::course::{Cell, Course};
use ovol::models::records::material::{LayerKind, Material, VertexColor};
use ovol::models::records::mesh::{Colors, Indices, Mesh, Positions};
use ovol::models::records::model::{Instance, SHARED};
use ovol::models::records::texture::{TexRef, TexSet};
use draw::{CarOptions, CourseOptions, Report};

use crate::common::{Item, NAME, Res, What, Words, items, load_car, load_course, on_threads, open_root, read};
use crate::probe::Probe;

const USAGE: &str = "render-check audit <out dir> <ovol root>.. [--threads N] [--what cars|courses] [--only ID,..]";

/// A plane: its normal in steps of 0.02 and its distance in 5 mm steps.
type PlaneKey = (i32, i32, i32, i32);
/// A triangle on a plane: its material, bounds and sorted corners.
type PlaneTri = (u32, [f32; 3], [f32; 3], [u32; 3]);

#[derive(Clone, Debug, Default)]
struct Row {
    title: String,
    what: &'static str,
    id: String,
    error: String,
    rec_all: u64,
    rec_level: u64,
    drawn: u64,
    parts_level: u64,
    parts_drawn: u64,
    degenerate: u64,
    out_of_range: u64,
    no_material: u64,
    tex_refs: u64,
    tex_past: u64,
    lit: u64,
    lit_baked: u64,
    layer_decal: u64,
    draw_layer: u64,
    emissive: u64,
    reflective: u64,
    coplanar: u64,
    coplanar_same: u64,
    report: Report,
}

const HEADER: &str = "title\twhat\tid\terror\trec_all\trec_level\tdrawn\tparts_level\tparts_drawn\tdegenerate\t\
out_of_range\tno_material\ttex_refs\ttex_past\tlit\tlit_baked\tlayer_decal\tdraw_layer\temissive\treflective\t\
coplanar\tcoplanar_same\tnotes";

fn positions(p: &Positions) -> Vec<[f32; 3]> {
    match p {
        Positions::F32(v) => v.clone(),
        Positions::Q16 { offset, scale, data } => data
            .iter()
            .map(|q| {
                [
                    offset[0] + scale[0] * f32::from(q[0]),
                    offset[1] + scale[1] * f32::from(q[1]),
                    offset[2] + scale[2] * f32::from(q[2]),
                ]
            })
            .collect(),
    }
}

fn indices(i: &Indices) -> Vec<u32> {
    match i {
        Indices::U16(v) => v.iter().map(|&x| u32::from(x)).collect(),
        Indices::U32(v) => v.clone(),
    }
}

/// The least channel of each vertex color (rgb), 0..1.
fn color_min(c: &Option<Colors>) -> Option<Vec<f32>> {
    match c.as_ref()? {
        Colors::U8(v) => Some(v.iter().map(|x| f32::from(x[0].min(x[1]).min(x[2])) / 255.0).collect()),
        Colors::F32(v) => Some(v.iter().map(|x| x[0].min(x[1]).min(x[2])).collect()),
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn tex_past(t: &TexRef, texset: Option<&TexSet>) -> bool {
    texset.is_none_or(|s| s.textures.get(t.texture as usize).is_none())
}

/// The material rules a mesh's triangles fall under, counted into `row`. `lit`: the look lights this item's
/// materials (GT3, GT4 cars). `coplanar`: count coplanar triangles of different materials.
fn walk_mesh(row: &mut Row, mats: &[Material], mesh: &Mesh, texset: Option<&TexSet>, lit: bool, coplanar: bool) {
    let p = positions(&mesh.positions);
    let ix = indices(&mesh.indices);
    let cmin = color_min(&mesh.colors);
    // (plane key) -> (material, tri bounds)
    let mut planes: HashMap<PlaneKey, Vec<PlaneTri>> = HashMap::new();
    for r in &mesh.ranges {
        let mat = mats.get(r.material as usize);
        let faces = u64::from(r.count / 3);
        let Some(mat) = mat else {
            row.no_material += faces;
            continue;
        };
        if let Some(t) = &mat.texture {
            row.tex_refs += faces;
            if tex_past(t, texset) {
                row.tex_past += faces;
            }
        }
        let decal = mat
            .layer_kind
            .is_some_and(|k| matches!(k, LayerKind::Inner | LayerKind::Decal | LayerKind::Lamp));
        if decal {
            row.layer_decal += faces;
        }
        if mat.draw_layer != 0 {
            row.draw_layer += faces;
        }
        if mat.emissive.is_some() {
            row.emissive += faces;
        }
        if mat.reflection.is_some() {
            row.reflective += faces;
        }
        let is_lit = lit && !mat.self_lit;
        if coplanar && faces > 0 {
            // the record's color rule (cars): vertex color mode, base color and the range's mean vertex color
            let vm = match mat.vertex_color {
                VertexColor::Ignore => "ignore",
                VertexColor::Modulate => "modulate",
                VertexColor::Ps1 => "double",
            };
            let mean = cmin.as_ref().map(|cm| {
                let ix2 = ix
                    .get(r.first as usize..((r.first + r.count) as usize).min(ix.len()))
                    .unwrap_or(&[]);
                let n = ix2.len().max(1) as f32;
                ix2.iter()
                    .map(|&k| cm.get(k as usize).copied().unwrap_or(1.0))
                    .sum::<f32>()
                    / n
            });
            let b = (mat.base_color[0] + mat.base_color[1] + mat.base_color[2]) / 3.0;
            *row.report
                .notes
                .entry(format!(
                    "rule: vc {vm}, vertex color min {}, base {:.1}, lit {is_lit}",
                    mean.map_or("none".to_string(), |m| format!("{:.1}", m)),
                    b
                ))
                .or_default() += faces;
        }
        let first = r.first as usize;
        let end = (r.first + r.count) as usize;
        let Some(tri) = ix.get(first..end.min(ix.len())) else {
            row.out_of_range += faces;
            continue;
        };
        if end > ix.len() {
            row.out_of_range += ((end - ix.len()) / 3) as u64;
        }
        for f in tri.chunks_exact(3) {
            let (a, b, c) = (f[0] as usize, f[1] as usize, f[2] as usize);
            if a >= p.len() || b >= p.len() || c >= p.len() {
                row.out_of_range += 1;
                continue;
            }
            let n = cross(sub(p[b], p[a]), sub(p[c], p[a]));
            let area2 = dot(n, n);
            if a == b || b == c || a == c || area2 < 1e-14 {
                row.degenerate += 1;
                continue;
            }
            if is_lit {
                row.lit += 1;
                if mat.vertex_color != VertexColor::Ignore
                    && let Some(cm) = &cmin
                {
                    let m = cm
                        .get(a)
                        .copied()
                        .unwrap_or(1.0)
                        .min(cm.get(b).copied().unwrap_or(1.0))
                        .min(cm.get(c).copied().unwrap_or(1.0));
                    if m < 0.98 {
                        row.lit_baked += 1;
                    }
                }
            }
            if coplanar {
                let l = area2.sqrt();
                let nn = [n[0] / l, n[1] / l, n[2] / l];
                // one orientation per plane
                let s = if nn[0] < -1e-6
                    || (nn[0].abs() <= 1e-6 && (nn[1] < -1e-6 || (nn[1].abs() <= 1e-6 && nn[2] < 0.0)))
                {
                    -1.0
                } else {
                    1.0
                };
                let nn = [nn[0] * s, nn[1] * s, nn[2] * s];
                let d = dot(nn, p[a]);
                let key = (
                    (nn[0] * 50.0).round() as i32,
                    (nn[1] * 50.0).round() as i32,
                    (nn[2] * 50.0).round() as i32,
                    (d / 0.005).round() as i32,
                );
                let mut lo = p[a];
                let mut hi = p[a];
                for q in [p[b], p[c]] {
                    for k in 0..3 {
                        lo[k] = lo[k].min(q[k]);
                        hi[k] = hi[k].max(q[k]);
                    }
                }
                let mut corners = [f[0], f[1], f[2]];
                corners.sort_unstable();
                planes.entry(key).or_default().push((r.material, lo, hi, corners));
            }
        }
    }
    if coplanar {
        for v in planes.values() {
            if v.len() < 2 {
                continue;
            }
            for (i, (m, lo, hi, cs)) in v.iter().enumerate() {
                let mut same = false;
                let mut over = false;
                let mut partner = None;
                for (j, (m2, lo2, hi2, cs2)) in v.iter().enumerate() {
                    if j == i || m2 == m {
                        continue;
                    }
                    if cs2 == cs || (lo == lo2 && hi == hi2) {
                        same = true;
                        continue;
                    }
                    let meet = |a: &[f32; 3], b: &[f32; 3], c: &[f32; 3], d: &[f32; 3]| {
                        (0..3).all(|k| a[k] <= d[k] - 1e-4 || (a[k] <= d[k] && b[k] - a[k] < 1e-4))
                            && (0..3).all(|k| c[k] <= b[k] - 1e-4 || (c[k] <= b[k] && d[k] - c[k] < 1e-4))
                    };
                    if meet(lo, hi, lo2, hi2) {
                        over = true;
                        partner.get_or_insert(*m2);
                    }
                }
                if over {
                    row.coplanar += 1;
                    // the two materials' draw order seeds (LAYERS: is the conflict settled by the renderer's layer?)
                    if let Some(m2) = partner {
                        let k = |m: u32| order_seed(mats.get(m as usize));
                        let (a, b) = (k(*m), k(m2));
                        let settled = draw::draw_layer(mats.get(*m as usize))
                            != draw::draw_layer(mats.get(m2 as usize));
                        *row.report
                            .notes
                            .entry(format!("coplanar: {a} over {b}, layers differ {settled}"))
                            .or_default() += 1;
                    }
                } else if same {
                    row.coplanar_same += 1;
                }
            }
        }
    }
}

/// A material's draw order seeds, for the coplanar notes: its record draw layer, layer kind and PS1 sort bias.
fn order_seed(m: Option<&Material>) -> String {
    let Some(m) = m else { return "none".into() };
    let kind = m
        .layer_kind
        .map_or("-".to_string(), |k| format!("{k:?}").to_lowercase());
    let sort = m
        .ps1_sort
        .as_ref()
        .map_or("-".to_string(), |s| format!("{:?} {}", s.rule, s.bias).to_lowercase());
    format!("[L{} {kind} {sort}]", m.draw_layer)
}

fn tris(mesh: &Mesh) -> u64 {
    mesh.ranges.iter().map(|r| u64::from(r.count / 3)).sum()
}

fn audit_car(p: &mut Probe, o: &Ovol, it: &Item) -> Res<Row> {
    let mut row = Row {
        title: it.title.clone(),
        what: "car",
        id: it.id.clone(),
        ..Row::default()
    };
    let car: Car = read(o, &it.id, Kind::Car, 0)?.ok_or("no Car record")?;
    let texset: Option<TexSet> = read(o, &it.id, Kind::TexSet, 0)?;
    let c = load_car(p, o, &it.id, &CarOptions::default())?;
    let set = &car.visual.body;
    let lit = matches!(it.title.as_str(), "gt3" | "gt4");
    for (k, inst) in set.parts.iter().enumerate() {
        let Some(mesh) = set.meshes.get(inst.mesh as usize) else {
            continue;
        };
        let t = tris(mesh);
        row.rec_all += t;
        if inst.lod.is_some_and(|l| l != c.level) {
            continue;
        }
        row.rec_level += t;
        row.parts_level += 1;
        if c.parts.get(k).and_then(|pt| pt.item).is_some() {
            row.parts_drawn += 1;
        }
        walk_mesh(&mut row, &set.materials, mesh, texset.as_ref(), lit, true);
    }
    // the extra passes' triangles at the drawn level, by role (stored, not drawn as meshes)
    if let Some(d) = &car.draw {
        for (k, inst) in d.body.extra.parts.iter().enumerate() {
            if inst.lod.is_some_and(|l| l != c.level) {
                continue;
            }
            let role = d
                .body
                .extra_parts
                .get(k)
                .map(|p| format!("{:?}", p.role))
                .unwrap_or("?".into());
            if let Some(mesh) = d.body.extra.meshes.get(inst.mesh as usize) {
                *row.report
                    .notes
                    .entry(format!("facts extra part {role}: triangles"))
                    .or_default() += tris(mesh);
            }
        }
        for (k, p) in d.body.parts.iter().enumerate() {
            if let Some(inst) = set.parts.get(k)
                && inst.lod.is_none_or(|l| l == c.level)
                && let Some(mesh) = set.meshes.get(inst.mesh as usize)
            {
                *row.report
                    .notes
                    .entry(format!("facts body part {:?}: triangles", p.role))
                    .or_default() += tris(mesh);
            }
        }
    }
    row.drawn = c.base.triangles;
    for (k, n) in c.base.report.notes {
        *row.report.notes.entry(k).or_default() += n;
    }
    Ok(row)
}

fn audit_course(p: &mut Probe, o: &Ovol, it: &Item) -> Res<Row> {
    let mut row = Row {
        title: it.title.clone(),
        what: "course",
        id: it.id.clone(),
        ..Row::default()
    };
    let course: Course = read(o, &it.id, Kind::Course, 0)?.ok_or("no Course record")?;
    let texset: Option<TexSet> = read(o, &it.id, Kind::TexSet, 0)?;
    let c = load_course(p, o, &it.id, &CourseOptions::default())?;
    let level = c.level;
    let walk = |row: &mut Row, own: &[Mesh], instances: &[Instance]| {
        for inst in instances {
            let mesh = if inst.mesh & SHARED != 0 {
                course.shared.get((inst.mesh & !SHARED) as usize)
            } else {
                own.get(inst.mesh as usize)
            };
            let Some(mesh) = mesh else { continue };
            let t = tris(mesh);
            row.rec_all += t;
            if inst.lod.is_some_and(|l| l != level) {
                continue;
            }
            row.rec_level += t;
            row.parts_level += 1;
            walk_mesh(row, &course.materials, mesh, texset.as_ref(), false, true);
        }
    };
    for g in &course.resident {
        walk(&mut row, &g.meshes, &g.instances);
    }
    for k in 0..course.cells.len() as u32 {
        let cell: Cell = match read(o, &it.id, Kind::Cell, k)? {
            Some(x) => x,
            None => continue,
        };
        walk(&mut row, &cell.meshes, &cell.instances);
    }
    row.drawn = c.base.triangles;
    row.parts_drawn = c.base.items.len() as u64;
    for (k, n) in c.base.report.notes {
        *row.report.notes.entry(k).or_default() += n;
    }
    // the course's stored car lights (GT3 / GT4 Env0): how many are on, what drawing with one light leaves out
    if let Some(l) = &course.lighting {
        let on: Vec<_> = l.car_lights.iter().filter(|c| c.on).collect();
        let mean = |v: [f32; 4]| (v[0] + v[1] + v[2]) / 3.0;
        let mut d = String::new();
        for c in &on {
            let _ = write!(
                d,
                " [toward {:.2},{:.2},{:.2} amb {:.3} dif {:.3} spec {:.3}]",
                c.toward[0],
                c.toward[1],
                c.toward[2],
                mean(c.colors[0]),
                mean(c.colors[1]),
                mean(c.colors[2])
            );
        }
        row.report.note(format!(
            "lights: {} car lights on of {}, exposure {:?}, scene lights on {}, fog {}, shadow {}:{d}",
            on.len(),
            l.car_lights.len(),
            course.exposure,
            l.scene_lights.iter().filter(|c| c.on).count(),
            l.fog.is_some(),
            l.shadow_color.is_some()
        ));
    }
    Ok(row)
}

fn line(r: &Row) -> String {
    let mut notes: Vec<(&String, &u64)> = r.report.notes.iter().collect();
    notes.sort_by(|a, b| b.1.cmp(a.1));
    let notes: Vec<String> = notes.iter().take(6).map(|(k, n)| format!("{n}x {k}")).collect();
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        r.title,
        r.what,
        r.id,
        r.error.replace('\t', " "),
        r.rec_all,
        r.rec_level,
        r.drawn,
        r.parts_level,
        r.parts_drawn,
        r.degenerate,
        r.out_of_range,
        r.no_material,
        r.tex_refs,
        r.tex_past,
        r.lit,
        r.lit_baked,
        r.layer_decal,
        r.draw_layer,
        r.emissive,
        r.reflective,
        r.coplanar,
        r.coplanar_same,
        notes.join("; ").replace('\t', " ")
    )
}

/// Runs the audit: `<out dir> <ovol root>.. [--threads N] [--what cars|courses] [--only ID,..]`.
pub fn run(args: &[String]) -> Res<()> {
    let mut it = Words::new(args, USAGE);
    let out = PathBuf::from(it.need()?);
    let mut roots = Vec::new();
    let mut threads = 2usize;
    let mut what: Option<What> = None;
    let mut only: Vec<String> = Vec::new();
    while let Some(a) = it.word() {
        match a {
            "--threads" => threads = it.parsed(a)?,
            // any word but `cars` means courses
            "--what" => what = Some(if it.value(a)? == "cars" { What::Car } else { What::Course }),
            "--only" => only = it.value(a)?.split(',').map(String::from).collect(),
            _ => roots.push(PathBuf::from(a)),
        }
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut vols = Vec::new();
    for r in &roots {
        vols.push(open_root(r)?);
    }
    let mut work: Vec<(&Ovol, Item)> = Vec::new();
    for o in &vols {
        let kept = |it: &Item| what.is_none_or(|w| w == it.what) && (only.is_empty() || only.contains(&it.id));
        work.extend(items(o)?.into_iter().filter(kept).map(|it| (o, it)));
    }
    let total = work.len();
    let mut rows = on_threads(&work, threads, |p, k, (o, it)| {
        let r = match it.what {
            What::Car => audit_car(p, o, it),
            What::Course => audit_course(p, o, it),
        };
        engine_render::Renderer::clear_resources(p);
        if k.is_multiple_of(100) {
            eprintln!("[{k}/{total}] {}", it.id);
        }
        r.unwrap_or_else(|e| Row {
            title: it.title.clone(),
            what: it.what.name(),
            id: it.id.clone(),
            error: e,
            ..Row::default()
        })
    });
    rows.sort_by(|a, b| (&a.title, a.what, &a.id).cmp(&(&b.title, b.what, &b.id)));
    let mut s = String::from(HEADER);
    s.push('\n');
    for r in &rows {
        s.push_str(&line(r));
        s.push('\n');
    }
    write(&out.join("items.tsv"), &s)?;
    // notes per (title, what)
    let mut notes: BTreeMap<(String, &str, String), (u64, u64)> = BTreeMap::new();
    for r in &rows {
        for (k, n) in &r.report.notes {
            let e = notes.entry((r.title.clone(), r.what, k.clone())).or_default();
            e.0 += 1;
            e.1 += n;
        }
    }
    let mut s = String::from("title\twhat\titems\tcount\tnote\n");
    for ((t, w, k), (i, n)) in &notes {
        let _ = writeln!(s, "{t}\t{w}\t{i}\t{n}\t{k}");
    }
    write(&out.join("notes.tsv"), &s)?;
    eprintln!("{NAME}: {} items -> {}", rows.len(), out.display());
    Ok(())
}

fn write(p: &Path, s: &str) -> Res<()> {
    std::fs::write(p, s).map_err(|e| format!("{}: {e}", p.display()))
}
