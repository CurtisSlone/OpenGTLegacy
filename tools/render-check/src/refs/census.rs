//! The texture reach census: for every car and course of the installs, each texture key
//! (texture and palette) its drawn faces reference, whether the install holds it, whether a texture reaches the GPU
//! for those faces (what `draw` hands the renderer, seen through [`Probe`]), and which faces the alpha rule
//! makes see-through. Every loss gets one cause; causes are ranked by faces.
//!
//! The walk follows the adapter's own output: a car's parts map to their items, a course's instances to the
//! items of their resident group or cell (in order). Each record range is matched to the created mesh's range by its
//! first index and count (the adapter keeps both), so a range the look leaves out is seen as missing.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use engine_render::Renderer;
use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::course::{Cell, Course};
use ovol::models::records::material::Material;
use ovol::models::records::mesh::{Indices, Mesh, Positions};
use ovol::models::records::model::{Instance, SHARED};
use ovol::models::records::texture::{Pixels, TexRef, TexSet};
use draw::{CarOptions, CourseOptions, Drawable};

use crate::common::{Item, NAME, What, load_car, load_course, on_threads, read};
use crate::probe::{AlphaRule, MeshSum, Probe, RangeSum};
use crate::refs::install::Install;

/// Why faces of a key do not draw as the record says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cause {
    NoTexSet,
    TexturePast,
    NotDecoded,
    NotBound,
    PalettePast,
    ClearTexture,
    ClipCut,
    BlendZero,
    LeftOut,
    Partly,
}

/// How a cause counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// No texture on the faces (they draw untextured or not at all).
    Missing,
    /// The texture is there but nothing of the face draws.
    SeeThrough,
    /// Drawn with other colors than the record names.
    Wrong,
    /// Not a loss: by design (the look leaves it out) or only partly.
    Info,
}

impl Cause {
    pub fn class(self) -> Class {
        match self {
            Cause::NoTexSet | Cause::TexturePast | Cause::NotDecoded | Cause::NotBound => Class::Missing,
            Cause::ClearTexture | Cause::ClipCut | Cause::BlendZero => Class::SeeThrough,
            Cause::PalettePast => Class::Wrong,
            Cause::LeftOut | Cause::Partly => Class::Info,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Cause::NoTexSet => "not installed: the item has no TexSet (faces draw untextured)",
            Cause::TexturePast => "not installed: texture index past the TexSet (faces draw untextured)",
            Cause::NotDecoded => "installed but not decoded (faces draw untextured)",
            Cause::NotBound => "decoded but no texture bound on the GPU (faces draw untextured)",
            Cause::PalettePast => "palette past the texture's palettes: palette 0 drawn (wrong colors)",
            Cause::ClearTexture => "see-through: the bound texture is clear (alpha 0) in every texel",
            Cause::ClipCut => "see-through: the alpha clip drops every sampled texel of the face",
            Cause::BlendZero => "see-through: blended, alpha 0 at every sampled texel of the face",
            Cause::LeftOut => "left out by the title's look (by design, not a loss)",
            Cause::Partly => "partly see-through: over half the face's samples dropped (not counted as a loss)",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Cause::NoTexSet => "no-texset",
            Cause::TexturePast => "texture-past",
            Cause::NotDecoded => "not-decoded",
            Cause::NotBound => "not-bound",
            Cause::PalettePast => "palette-past",
            Cause::ClearTexture => "clear-texture",
            Cause::ClipCut => "clip-cut",
            Cause::BlendZero => "blend-zero",
            Cause::LeftOut => "left-out",
            Cause::Partly => "partly",
        }
    }
}

/// One (item, texture key) row.
#[derive(Clone, Debug, Default)]
pub struct KeyRow {
    pub key: String,
    /// The install holds the texture (and its palette).
    pub installed: bool,
    pub ref_faces: u64,
    /// Faces drawn with a texture bound.
    pub gpu_faces: u64,
    pub causes: BTreeMap<Cause, u64>,
}

/// One item's result.
#[derive(Clone, Debug, Default)]
pub struct ItemRow {
    pub title: String,
    pub what: String,
    pub id: String,
    pub error: Option<String>,
    pub keys: Vec<KeyRow>,
    /// Faces of drawn ranges whose material names no texture.
    pub untextured_faces: u64,
}

impl ItemRow {
    pub fn faces(&self, class: Class) -> u64 {
        self.keys
            .iter()
            .flat_map(|k| &k.causes)
            .filter(|(c, _)| c.class() == class)
            .map(|(_, n)| n)
            .sum()
    }

    pub fn ref_faces(&self) -> u64 {
        self.keys.iter().map(|k| k.ref_faces).sum()
    }

    pub fn gpu_faces(&self) -> u64 {
        self.keys.iter().map(|k| k.gpu_faces).sum()
    }

    fn reached_keys(&self) -> usize {
        self.keys.iter().filter(|k| k.gpu_faces > 0).count()
    }

    fn installed_keys(&self) -> usize {
        self.keys.iter().filter(|k| k.installed).count()
    }

    /// The keys with a loss (missing, see-through or wrong faces), worst first: "key cause faces".
    fn worst_keys(&self, n: usize) -> String {
        let mut v: Vec<(u64, String)> = self
            .keys
            .iter()
            .flat_map(|k| {
                k.causes
                    .iter()
                    .filter(|(c, _)| c.class() != Class::Info)
                    .map(move |(c, f)| (*f, format!("{} {} {f}", k.key, c.short())))
            })
            .collect();
        v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        v.into_iter().take(n).map(|x| x.1).collect::<Vec<_>>().join("; ")
    }
}

/// The texture an instance's range draws (the adapter's rule): variant k >= 1 takes `variants[k - 1]`, else (or past
/// them) the base.
fn pick(mat: &Material, variant: u32) -> Option<TexRef> {
    if variant >= 1
        && let Some(t) = mat.variants.get(variant as usize - 1)
    {
        return Some(*t);
    }
    mat.texture
}

fn vertex_count(m: &Mesh) -> usize {
    match &m.positions {
        Positions::F32(v) => v.len(),
        Positions::Q16 { data, .. } => data.len(),
    }
}

fn index_count(m: &Mesh) -> usize {
    match &m.indices {
        Indices::U16(v) => v.len(),
        Indices::U32(v) => v.len(),
    }
}

/// Whether created mesh `s` is record mesh `m` (same vertices and indices, every created range one of the record's).
fn same_mesh(s: &MeshSum, m: &Mesh) -> bool {
    s.vertices == vertex_count(m)
        && s.indices == index_count(m)
        && s.ranges
            .iter()
            .all(|r| m.ranges.iter().any(|d| d.first == r.first && d.count == r.count))
}

fn bump(row: &mut KeyRow, c: Cause, n: u64) {
    if n > 0 {
        *row.causes.entry(c).or_default() += n;
    }
}

struct Walk<'a> {
    texset: Option<&'a TexSet>,
    keys: BTreeMap<(u32, u16), KeyRow>,
    untextured: u64,
    /// Decode results per key (only asked when a texture did not reach the GPU).
    decoded: HashMap<(u32, u16), bool>,
}

impl<'a> Walk<'a> {
    fn new(texset: Option<&'a TexSet>) -> Self {
        Walk {
            texset,
            keys: BTreeMap::new(),
            untextured: 0,
            decoded: HashMap::new(),
        }
    }

    fn key_name(&self, tex: u32, pal: u16) -> String {
        let name = self
            .texset
            .and_then(|s| s.textures.get(tex as usize))
            .map(|t| t.name.as_str())
            .unwrap_or("?");
        format!("t{tex}:{name}/p{pal}")
    }

    /// One instance's mesh: its record ranges against the created mesh (None: the instance drew nothing).
    fn instance(&mut self, mats: &[Material], mesh: &Mesh, variant: u32, made: Option<&MeshSum>) {
        let mut used = vec![false; made.map(|m| m.ranges.len()).unwrap_or(0)];
        for dr in &mesh.ranges {
            let faces = u64::from(dr.count / 3);
            let Some(mat) = mats.get(dr.material as usize) else {
                continue;
            };
            let got: Option<&RangeSum> = made.and_then(|m| {
                let k = m
                    .ranges
                    .iter()
                    .enumerate()
                    .position(|(k, r)| !used[k] && r.first == dr.first && r.count == dr.count)?;
                used[k] = true;
                m.ranges.get(k)
            });
            let Some(t) = pick(mat, variant) else {
                if got.is_some() {
                    self.untextured += faces;
                }
                continue;
            };
            let pal = t.palette.saturating_add(dr.band);
            let tex = self.texset.and_then(|s| s.textures.get(t.texture as usize));
            let pal_past = matches!(
                tex.map(|x| &x.pixels),
                Some(Pixels::Palette { palettes, .. }) if palettes.len() <= pal as usize
            );
            let name = self.key_name(t.texture, pal);
            let decodes = match (got, tex) {
                (Some(r), Some(x)) if !r.textured => *self
                    .decoded
                    .entry((t.texture, pal))
                    .or_insert_with(|| draw::texture_image(x, pal).is_ok()),
                _ => true,
            };
            let row = self.keys.entry((t.texture, pal)).or_insert_with(|| KeyRow {
                key: name,
                installed: tex.is_some() && !pal_past,
                ..KeyRow::default()
            });
            row.ref_faces += faces;
            let Some(r) = got else {
                bump(row, Cause::LeftOut, faces);
                continue;
            };
            if !r.textured {
                let c = if self.texset.is_none() {
                    Cause::NoTexSet
                } else if tex.is_none() {
                    Cause::TexturePast
                } else if !decodes {
                    Cause::NotDecoded
                } else {
                    Cause::NotBound
                };
                bump(row, c, faces);
                continue;
            }
            row.gpu_faces += faces;
            if pal_past {
                bump(row, Cause::PalettePast, faces);
            }
            let see = u64::from(r.see_through);
            let cause = if r.clear_texture {
                Cause::ClearTexture
            } else if matches!(r.rule, AlphaRule::Clip(_)) {
                Cause::ClipCut
            } else {
                Cause::BlendZero
            };
            bump(row, cause, see);
            bump(row, Cause::Partly, u64::from(r.partly));
        }
    }

    fn finish(self, title: &str, what: What, id: &str) -> ItemRow {
        ItemRow {
            title: title.into(),
            what: what.name().into(),
            id: id.into(),
            error: None,
            keys: self.keys.into_values().collect(),
            untextured_faces: self.untextured,
        }
    }
}

fn census_car(p: &mut Probe, o: &Ovol, it: &Item) -> Result<ItemRow, String> {
    let c = load_car(p, o, &it.id, &CarOptions::default())?;
    let car: Car = read(o, &it.id, Kind::Car, 0)?.ok_or("no Car record")?;
    let texset: Option<TexSet> = read(o, &it.id, Kind::TexSet, 0)?;
    let set = &car.visual.body;
    let mut w = Walk::new(texset.as_ref());
    for (k, inst) in set.parts.iter().enumerate() {
        if inst.lod.is_some_and(|l| l != c.level) || inst.mesh & SHARED != 0 {
            continue;
        }
        let Some(mesh) = set.meshes.get(inst.mesh as usize) else {
            continue;
        };
        let made = c
            .parts
            .get(k)
            .and_then(|pt| pt.item)
            .and_then(|i| c.base.items.get(i))
            .and_then(|di| p.mesh(di.mesh));
        w.instance(&set.materials, mesh, inst.variant, made);
    }
    Ok(w.finish(&it.title, What::Car, &it.id))
}

/// Instances against the items the adapter made for them, in order (an instance that drew nothing has no item).
#[allow(clippy::too_many_arguments)]
fn join_instances(
    w: &mut Walk<'_>,
    p: &Probe,
    d: &Drawable,
    course: &Course,
    own: &[Mesh],
    instances: &[Instance],
    items: &[usize],
    level: u8,
) {
    let mut at = 0;
    for inst in instances {
        if inst.lod.is_some_and(|l| l != level) {
            continue;
        }
        let mesh = if inst.mesh & SHARED != 0 {
            course.shared.get((inst.mesh & !SHARED) as usize)
        } else {
            own.get(inst.mesh as usize)
        };
        let Some(mesh) = mesh else { continue };
        let made = items
            .get(at)
            .and_then(|&i| d.items.get(i))
            .and_then(|di| p.mesh(di.mesh))
            .filter(|s| same_mesh(s, mesh));
        if made.is_some() {
            at += 1;
        }
        w.instance(&course.materials, mesh, inst.variant, made);
    }
}

fn census_course(p: &mut Probe, o: &Ovol, it: &Item) -> Result<ItemRow, String> {
    let c = load_course(p, o, &it.id, &CourseOptions::default())?;
    let course: Course = read(o, &it.id, Kind::Course, 0)?.ok_or("no Course record")?;
    let texset: Option<TexSet> = read(o, &it.id, Kind::TexSet, 0)?;
    let mut w = Walk::new(texset.as_ref());
    for (g, group) in course.resident.iter().enumerate() {
        let items = c.resident.get(g).map(|x| x.items.as_slice()).unwrap_or(&[]);
        join_instances(
            &mut w,
            p,
            &c.base,
            &course,
            &group.meshes,
            &group.instances,
            items,
            c.level,
        );
    }
    for ci in &c.cells {
        let cell: Cell = match read(o, &it.id, Kind::Cell, ci.cell)? {
            Some(x) => x,
            None => continue,
        };
        join_instances(
            &mut w,
            p,
            &c.base,
            &course,
            &cell.meshes,
            &cell.instances,
            &ci.items,
            c.level,
        );
    }
    Ok(w.finish(&it.title, What::Course, &it.id))
}

/// The census of one item; a load error is the row's error.
pub fn census_item(p: &mut Probe, o: &Ovol, it: &Item) -> ItemRow {
    let r = match it.what {
        What::Car => census_car(p, o, it),
        What::Course => census_course(p, o, it),
    };
    p.clear_resources();
    r.unwrap_or_else(|e| ItemRow {
        title: it.title.clone(),
        what: it.what.name().into(),
        id: it.id.clone(),
        error: Some(e),
        ..ItemRow::default()
    })
}

/// Census filters.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub titles: Vec<String>,
    pub what: Option<What>,
    pub only: Vec<String>,
}

impl Filter {
    pub fn keeps(&self, it: &Item) -> bool {
        (self.titles.is_empty() || self.titles.contains(&it.title))
            && self.what.is_none_or(|w| w == it.what)
            && (self.only.is_empty() || self.only.contains(&it.id))
    }
}

/// Every kept item of every install, on `threads` threads.
pub fn run(installs: &[Install], f: &Filter, threads: usize, progress: bool) -> Vec<ItemRow> {
    let work: Vec<(&Ovol, &Item)> = installs
        .iter()
        .flat_map(|i| i.items.iter().filter(|it| f.keeps(it)).map(move |it| (&i.ovol, it)))
        .collect();
    let mut v = on_threads(&work, threads, |p, k, (o, it)| {
        let row = census_item(p, o, it);
        if progress && (k + 1).is_multiple_of(200) {
            eprintln!("{NAME}: census {} / {}", k + 1, work.len());
        }
        row
    });
    v.sort_by(|a, b| (&a.title, &a.what, &a.id).cmp(&(&b.title, &b.what, &b.id)));
    v
}

/// The per-item numbers the baseline keeps: missing, see-through and wrong faces, and whether it failed to load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    pub missing: u64,
    pub see_through: u64,
    pub wrong: u64,
    pub error: bool,
}

impl Faults {
    pub fn of(r: &ItemRow) -> Faults {
        Faults {
            missing: r.faces(Class::Missing),
            see_through: r.faces(Class::SeeThrough),
            wrong: r.faces(Class::Wrong),
            error: r.error.is_some(),
        }
    }

    pub fn any(&self) -> bool {
        self.missing + self.see_through + self.wrong > 0 || self.error
    }
}

pub const ITEMS_HEADER: &str = "title\twhat\tid\terror\tref_keys\tinstalled_keys\tgpu_keys\tref_faces\tgpu_faces\
 \tuntextured_faces\tmissing_faces\tsee_through_faces\twrong_faces\tleft_out_faces\tpartly_faces\tworst";

/// Writes items.tsv, keys.tsv and causes.tsv into `dir`.
pub fn write(dir: &Path, rows: &[ItemRow]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut items = String::from(ITEMS_HEADER);
    items.push('\n');
    let mut keys = String::from("title\twhat\tid\tkey\tinstalled\tref_faces\tgpu_faces\tcauses\n");
    for r in rows {
        let f = Faults::of(r);
        let cause_faces = |c: Cause| -> u64 { r.keys.iter().filter_map(|k| k.causes.get(&c)).sum() };
        let _ = writeln!(
            items,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.title,
            r.what,
            r.id,
            r.error.as_deref().unwrap_or("").replace(['\t', '\n'], " "),
            r.keys.len(),
            r.installed_keys(),
            r.reached_keys(),
            r.ref_faces(),
            r.gpu_faces(),
            r.untextured_faces,
            f.missing,
            f.see_through,
            f.wrong,
            cause_faces(Cause::LeftOut),
            cause_faces(Cause::Partly),
            r.worst_keys(4)
        );
        for k in &r.keys {
            let causes: Vec<String> = k.causes.iter().map(|(c, n)| format!("{}={n}", c.short())).collect();
            let _ = writeln!(
                keys,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                r.title,
                r.what,
                r.id,
                k.key,
                u8::from(k.installed),
                k.ref_faces,
                k.gpu_faces,
                causes.join(",")
            );
        }
    }
    let w = |name: &str, s: &str| std::fs::write(dir.join(name), s).map_err(|e| format!("{name}: {e}"));
    w("items.tsv", &items)?;
    w("keys.tsv", &keys)?;
    w("causes.tsv", &causes_tsv(rows))?;
    Ok(())
}

/// One ranked cause: faces, keys and items it covers, and examples.
#[derive(Clone, Debug, Default)]
pub struct CauseSum {
    pub faces: u64,
    pub keys: u64,
    pub items: BTreeSet<String>,
    /// (faces, "item key") of the worst cases.
    pub examples: Vec<(u64, String)>,
}

/// Causes per (title, what), ranked by faces within each class.
pub fn causes(rows: &[ItemRow]) -> BTreeMap<(String, String, Cause), CauseSum> {
    let mut m: BTreeMap<(String, String, Cause), CauseSum> = BTreeMap::new();
    for r in rows {
        for k in &r.keys {
            for (c, n) in &k.causes {
                let s = m.entry((r.title.clone(), r.what.clone(), *c)).or_default();
                s.faces += n;
                s.keys += 1;
                s.items.insert(r.id.clone());
                s.examples.push((*n, format!("{} {}", r.id, k.key)));
            }
        }
    }
    for s in m.values_mut() {
        s.examples.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        s.examples.truncate(3);
    }
    m
}

fn causes_tsv(rows: &[ItemRow]) -> String {
    let mut v: Vec<_> = causes(rows).into_iter().collect();
    v.sort_by(|a, b| b.1.faces.cmp(&a.1.faces));
    let mut s = String::from("title\twhat\tcause\tclass\tfaces\tkeys\titems\texamples\n");
    for ((t, w, c), x) in v {
        let ex: Vec<String> = x.examples.iter().map(|e| format!("{} ({})", e.1, e.0)).collect();
        let _ = writeln!(
            s,
            "{t}\t{w}\t{}\t{:?}\t{}\t{}\t{}\t{}",
            c.text(),
            c.class(),
            x.faces,
            x.keys,
            x.items.len(),
            ex.join("; ")
        );
    }
    s
}

/// The baseline: per item (title, what, id) its faults, read from a saved items.tsv.
pub fn read_baseline(path: &Path) -> Result<BTreeMap<(String, String, String), Faults>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next().unwrap_or("").split('\t').collect();
    let col = |n: &str| {
        head.iter()
            .position(|h| *h == n)
            .ok_or(format!("{}: no column {n}", path.display()))
    };
    let (ct, cw, ci, ce) = (col("title")?, col("what")?, col("id")?, col("error")?);
    let (cm, cs, cr) = (col("missing_faces")?, col("see_through_faces")?, col("wrong_faces")?);
    let mut m = BTreeMap::new();
    for l in lines {
        let f: Vec<&str> = l.split('\t').collect();
        let g = |k: usize| f.get(k).copied().unwrap_or("");
        let n = |k: usize| g(k).parse::<u64>().unwrap_or(0);
        m.insert(
            (g(ct).to_string(), g(cw).to_string(), g(ci).to_string()),
            Faults {
                missing: n(cm),
                see_through: n(cs),
                wrong: n(cr),
                error: !g(ce).is_empty(),
            },
        );
    }
    Ok(m)
}

/// A new failure: an item worse than the baseline.
#[derive(Clone, Debug)]
pub struct Regression {
    pub item: String,
    pub what: String,
}

/// Items worse than `base` (more missing, see-through or wrong faces, a load error that was not there, or a new item
/// with faults). Items gone from the installs are not failures (the install changed).
pub fn compare(rows: &[ItemRow], base: &BTreeMap<(String, String, String), Faults>) -> Vec<Regression> {
    let mut out = Vec::new();
    for r in rows {
        let now = Faults::of(r);
        let key = (r.title.clone(), r.what.clone(), r.id.clone());
        let was = base.get(&key);
        let mut why = Vec::new();
        match was {
            None if now.any() => why.push(format!(
                "new item with faults (missing {}, see-through {}, wrong {}{})",
                now.missing,
                now.see_through,
                now.wrong,
                if now.error { ", load error" } else { "" }
            )),
            None => {}
            Some(b) => {
                if now.error && !b.error {
                    why.push(format!("load error: {}", r.error.as_deref().unwrap_or("")));
                }
                for (name, n, o) in [
                    ("missing", now.missing, b.missing),
                    ("see-through", now.see_through, b.see_through),
                    ("wrong", now.wrong, b.wrong),
                ] {
                    if n > o {
                        why.push(format!("{name} faces {o} -> {n}"));
                    }
                }
            }
        }
        if !why.is_empty() {
            out.push(Regression {
                item: format!("{} {} {}", r.title, r.what, r.id),
                what: why.join(", "),
            });
        }
    }
    out
}

/// The census section of the report (markdown).
pub fn summary(rows: &[ItemRow], regressions: Option<&[Regression]>, top: usize) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "## Texture reach census\n");
    let _ = writeln!(
        s,
        "| Title | What | Items | Load errors | Keys referenced | Installed | On the GPU | Faces referenced | Faces \
         textured on the GPU | Missing faces | See-through faces | Wrong-palette faces | Items with faults |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    let mut groups: BTreeMap<(String, String), Vec<&ItemRow>> = BTreeMap::new();
    for r in rows {
        groups.entry((r.title.clone(), r.what.clone())).or_default().push(r);
    }
    for ((t, w), v) in &groups {
        let sum = |f: &dyn Fn(&ItemRow) -> u64| v.iter().map(|r| f(r)).sum::<u64>();
        let _ = writeln!(
            s,
            "| {t} | {w} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            v.len(),
            v.iter().filter(|r| r.error.is_some()).count(),
            sum(&|r| r.keys.len() as u64),
            sum(&|r| r.installed_keys() as u64),
            sum(&|r| r.reached_keys() as u64),
            sum(&|r| r.ref_faces()),
            sum(&|r| r.gpu_faces()),
            sum(&|r| r.faces(Class::Missing)),
            sum(&|r| r.faces(Class::SeeThrough)),
            sum(&|r| r.faces(Class::Wrong)),
            v.iter().filter(|r| Faults::of(r).any()).count()
        );
    }
    let _ = writeln!(s, "\n### Causes, ranked by faces\n");
    let _ = writeln!(
        s,
        "| # | Cause | Title | What | Faces | Keys | Items | Worst (item key, faces) |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|---|---|");
    let mut v: Vec<_> = causes(rows).into_iter().collect();
    v.sort_by(|a, b| {
        let info = |c: Cause| c.class() == Class::Info;
        info(a.0.2).cmp(&info(b.0.2)).then(b.1.faces.cmp(&a.1.faces))
    });
    for (n, ((t, w, c), x)) in v.iter().enumerate() {
        let ex: Vec<String> = x.examples.iter().map(|e| format!("`{}` ({})", e.1, e.0)).collect();
        let _ = writeln!(
            s,
            "| {} | {} | {t} | {w} | {} | {} | {} | {} |",
            n + 1,
            c.text(),
            x.faces,
            x.keys,
            x.items.len(),
            ex.join(", ")
        );
    }
    let _ = writeln!(s, "\n### Worst items (missing + see-through + wrong faces)\n");
    let mut worst: Vec<(&ItemRow, u64)> = rows
        .iter()
        .map(|r| {
            let f = Faults::of(r);
            (r, f.missing + f.see_through + f.wrong)
        })
        .filter(|x| x.1 > 0)
        .collect();
    worst.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.id.cmp(&b.0.id)));
    let _ = writeln!(
        s,
        "| Item | Faces referenced | Missing | See-through | Wrong | Worst keys |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|");
    for (r, _) in worst.iter().take(top) {
        let f = Faults::of(r);
        let _ = writeln!(
            s,
            "| `{}` | {} | {} | {} | {} | {} |",
            r.id,
            r.ref_faces(),
            f.missing,
            f.see_through,
            f.wrong,
            r.worst_keys(3)
        );
    }
    let errs: Vec<&ItemRow> = rows.iter().filter(|r| r.error.is_some()).collect();
    if !errs.is_empty() {
        let _ = writeln!(s, "\nLoad errors ({}):\n", errs.len());
        for r in errs.iter().take(top) {
            let _ = writeln!(s, "* `{}`: {}", r.id, r.error.as_deref().unwrap_or(""));
        }
    }
    match regressions {
        None => {
            let _ = writeln!(s, "\nNo census baseline to compare with.");
        }
        Some([]) => {
            let _ = writeln!(s, "\nAgainst the baseline: no new failures.");
        }
        Some(v) => {
            let _ = writeln!(s, "\n**Against the baseline: {} items with new failures.**\n", v.len());
            for r in v.iter().take(top * 2) {
                let _ = writeln!(s, "* `{}`: {}", r.item, r.what);
            }
        }
    }
    s
}
