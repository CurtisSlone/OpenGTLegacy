//! `layout-check`: checks of the titles' layout files. A layout file (JSON) names every field of
//! one structure of one title: where it is, its type, its rule (scale, offset, enum), its status and evidence. This
//! tool checks it against byte samples of every item:
//!
//! * **coverage:** every bit of the structure is claimed by exactly one field (gaps and overlaps are listed);
//! * **round trip:** each field's raw value through its rule to the typed value and back gives the same raw value,
//!   on every sample;
//! * **census:** per field, the count, distinct values, min, max and the most common values;
//! * **enums:** every value has a name;
//! * **type text:** the Rust struct of the layout, with the role, unit, status and evidence as doc comments.
//!
//! The binary: `layout-check check <layout.json>...` checks layouts (exit 1 on any failure);
//! `layout-check summary <layout.json>...` prints the worklist: per structure, bits by status, ranked by open bits.
//! The library also generates each layout's reader ([`generate`], used by the title crates' build scripts).
//!
//! Layout file:
//! ```json
//! {"title": "gt4", "name": "SpecdbChassis", "size": 64, "samples": "samples/chassis",
//!  "fields": [{"name": "mass", "at": 0, "ty": "u16", "scale": 1.0, "unit": "kg", "path": "body.mass_kg",
//!              "status": "decoded", "evidence": "0012a3c0 reads +0 as kg", "role": "curb mass"}]}
//! ```
//! `samples` (relative to the layout file, or `$GTL_SAMPLES/...` under the folder that variable names; samples are
//! game data and never in the repository) is a directory of files, each holding one or more whole instances
//! (length a multiple of `size`); the file name is the item. Types: `u8 i8 u16 i16 u32 i32 f32` (little endian) or
//! `bytes` (`len` bytes, census only). `bits: [first, count]` takes a bit range of an integer field (fields may
//! share bytes when their bits do not overlap). Status: `decoded`, `p` (role known, unit or rule not proved),
//! `unread` (proved unread by the title's code), `open`.
//!
//! Joins and fills (the generated fill: decoded values reach the shared records with no per-title code):
//! * `"path"`: a record path (`layout-check paths`), `title.<...>`, or `.<...>` relative to a link's base;
//! * `"key": "<field>"` on the layout: the field holding the row's key, which links find rows by (a layout with
//!   no key is keyed by the row's index in its table);
//! * `"root": "car" | "course" | "physics"` on the layout: an instance is the item's own row;
//! * `"link": {"to": "<layout>", "base": "<path>", "none": [..]}` on a field: its raw value is a row key of
//!   `to`, whose relative paths fill under `base` (`none`: values meaning no row);
//! * `"link": {"to": "<layout>", "at": true, "count": "<field>", "list": true, "base": "<list path>"}`: the raw
//!   value is a byte offset in the item's file (a course file, a runway), where `count` instances of `to` sit back
//!   to back (`count`: an expression of this structure's fields, `"width * height / 2"`; default 1); with `list`,
//!   instance i fills under `<base>.<i>`; `"from": "self"` counts the offset from the start of this structure's
//!   instance instead of the file's; `"after": true` puts the instances right after this structure (the field's
//!   raw value is then not an offset, only checked against `none`; a count field carries such a link);
//! * `"fill": "<expr>"` on a field: the value its path gets when the rule needs other fields ([`expr`]);
//! * `"when": "<expr>"` on a field: it fills only when the expression holds (a list item past a count field:
//!   `"n_gears > 3"`; a value meaning none: `"raw(center_split) != 255"`);
//! * `"also": [{"path": "<path>", "fill": "<expr>"}]` on a field: more paths it fills (one byte the game reads as
//!   several values: GT3 yaw inertia -> pitch, roll = yaw / 2), each with its own fill (default: the field's);
//! * `"invert": true` on a field: the bytes are stored inverted (each bit flipped, GT3's sealed saves store ~value):
//!   read gives `!raw` over the field's whole width (its bits, its bytes for `bytes`, the f32's bits), write
//!   inverts back, and the census, round trip and fill see the real value;
//! * `"tables": ["CHASSIS", ...]` on the layout: the title's tables whose rows are this structure (the row source
//!   reads the generated `TABLES`; a link names one with `"table"` when the structure serves several).
//!
//! The generated code has, per structure, `read`, `write`, `fill(base, ctx)` and `key()`; and `read_all`,
//! `key_of`, `fill` and `ROOTS` by structure name. A title supplies the [`Fill`]-trait context: rows by
//! (structure, key) from its containers, and where values are written.

pub mod expr;
pub mod gt2_rows;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ovol::models::records::paths::{Leaf, known, registry};
use serde_json::Value as J;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ty {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    U64,
    F32,
    Bytes,
}

impl Ty {
    fn parse(t: &str) -> Result<Self, String> {
        Ok(match t {
            "u8" => Self::U8,
            "i8" => Self::I8,
            "u16" => Self::U16,
            "i16" => Self::I16,
            "u32" => Self::U32,
            "u64" => Self::U64,
            "i32" => Self::I32,
            "f32" => Self::F32,
            "bytes" => Self::Bytes,
            o => return Err(format!("type {o:?}")),
        })
    }

    fn width(self) -> usize {
        match self {
            Self::U8 | Self::I8 => 1,
            Self::U16 | Self::I16 => 2,
            Self::U32 | Self::I32 | Self::F32 => 4,
            Self::U64 => 8,
            Self::Bytes => 0,
        }
    }

    fn signed(self) -> bool {
        matches!(self, Self::I8 | Self::I16 | Self::I32)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Status {
    Decoded,
    P,
    Unread,
    Open,
}

impl Status {
    fn parse(t: &str) -> Result<Self, String> {
        Ok(match t {
            "decoded" => Self::Decoded,
            "p" => Self::P,
            "unread" => Self::Unread,
            "open" => Self::Open,
            o => return Err(format!("status {o:?}")),
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Decoded => "decoded",
            Self::P => "p",
            Self::Unread => "unread",
            Self::Open => "open",
        }
    }
}

pub struct Field {
    pub name: String,
    pub at: usize,
    pub ty: Ty,
    pub len: usize,
    pub bits: Option<(u32, u32)>,
    pub scale: Option<f64>,
    pub offset: f64,
    pub enums: BTreeMap<i64, String>,
    pub unit: String,
    pub path: String,
    pub status: Status,
    pub evidence: String,
    pub role: String,
    /// The raw value is a row key of another structure, which fills under `base` (paths starting with `.` in that
    /// structure are relative to it).
    pub link: Option<Link>,
    /// The value the path gets, when the rule is more than scale and offset ([`expr`]).
    pub fill: Option<expr::Expr>,
    /// The field fills only when this holds.
    pub when: Option<expr::Expr>,
    /// More paths it fills, each with its own fill (None: the field's).
    pub also: Vec<(String, Option<expr::Expr>)>,
    /// A `bytes` field that is a fixed array of this element layout (read as `Vec<Element>`, every element gated).
    pub elem: Option<String>,
    /// The bytes are stored inverted (`"invert": true`): the value is `!raw` over the field's width.
    pub invert: bool,
}

/// A field's link to another structure.
#[derive(Clone, Debug)]
pub struct Link {
    /// The structure (a layout name of the same title).
    pub to: String,
    /// The path the linked row's relative paths fill under.
    pub base: String,
    /// Raw values that mean "no row".
    pub none: Vec<i64>,
    /// The table the row is in, when the structure serves several (default: the structure's name).
    pub table: Option<String>,
    /// The raw value is a byte offset in the item's file, not a row key.
    pub at: bool,
    /// With `at`: how many instances (an expression of the structure's fields; None: 1).
    pub count: Option<expr::Expr>,
    /// Instance i fills under `<base>.<i>` (a list path).
    pub list: bool,
    /// With `at`: the offset counts from this structure's instance, not the file's start (`"from": "self"`).
    pub from_self: bool,
    /// With `at`: the instances follow this structure directly (its file offset plus its size).
    pub after: bool,
}

impl Field {
    fn clone_plain(&self) -> Self {
        Field {
            name: self.name.clone(),
            at: self.at,
            ty: self.ty,
            len: self.len,
            bits: self.bits,
            scale: self.scale,
            offset: self.offset,
            enums: self.enums.clone(),
            unit: self.unit.clone(),
            path: self.path.clone(),
            status: self.status,
            evidence: self.evidence.clone(),
            role: self.role.clone(),
            link: self.link.clone(),
            fill: self.fill.clone(),
            when: self.when.clone(),
            also: self.also.clone(),
            elem: self.elem.clone(),
            invert: self.invert,
        }
    }

    /// The bit range it claims in the structure: (first bit, count).
    fn span(&self) -> (usize, usize) {
        match (self.ty, self.bits) {
            (Ty::Bytes, _) => (self.at * 8, self.len * 8),
            (_, Some((first, count))) => (self.at * 8 + first as usize, count as usize),
            (t, None) => (self.at * 8, t.width() * 8),
        }
    }

    /// The raw integer at this field in `b` (bit range applied, sign extended for signed types).
    fn raw(&self, b: &[u8]) -> i64 {
        let w = self.ty.width();
        let mut u: u64 = 0;
        for (i, x) in b[self.at..self.at + w].iter().enumerate() {
            u |= u64::from(if self.invert { !*x } else { *x }) << (8 * i);
        }
        let bits = (w * 8) as u32;
        let (first, count) = self.bits.unwrap_or((0, bits));
        let v = (u >> first) & if count == 64 { u64::MAX } else { (1u64 << count) - 1 };
        if self.ty.signed() && count < 64 && v >> (count - 1) & 1 == 1 {
            (v as i64) - (1i64 << count)
        } else {
            v as i64
        }
    }
}

pub struct Layout {
    pub title: String,
    pub name: String,
    pub size: usize,
    pub samples: PathBuf,
    pub fields: Vec<Field>,
    /// The field holding this structure's row key (other structures link to it by that key).
    pub key: Option<String>,
    /// The record an instance fills when it is the item's own row (`car`, `course`, `physics`).
    pub root: Option<String>,
    /// The title's tables whose rows are instances of this structure (the row source stores each table's rows
    /// under its name; links name one with `"table"` when there are several).
    pub tables: Vec<String>,
}

fn s(j: &J, k: &str) -> String {
    j.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

pub fn load(path: &Path) -> Result<Layout, String> {
    let t = std::fs::read(path).map_err(|e| e.to_string())?;
    let j: J = serde_json::from_slice(&t).map_err(|e| e.to_string())?;
    let size = j.get("size").and_then(J::as_u64).ok_or("size")? as usize;
    let mut fields = Vec::new();
    for f in j.get("fields").and_then(J::as_array).ok_or("fields")? {
        let name = s(f, "name");
        let bad = |w: &str| format!("field {name:?}: {w}");
        let ty = Ty::parse(&s(f, "ty")).map_err(|e| bad(&e))?;
        let bits = match f.get("bits") {
            Some(b) => {
                let b = b
                    .as_array()
                    .filter(|b| b.len() == 2)
                    .ok_or(bad("bits: [first, count]"))?;
                let n = |i: usize| b[i].as_u64().map(|x| x as u32).ok_or(bad("bits"));
                let (first, count) = (n(0)?, n(1)?);
                if count == 0 || first + count > (ty.width() * 8) as u32 || ty == Ty::F32 {
                    return Err(bad("bits outside the type"));
                }
                Some((first, count))
            }
            None => None,
        };
        let mut enums = BTreeMap::new();
        if let Some(e) = f.get("enum").and_then(J::as_object) {
            for (k, v) in e {
                enums.insert(
                    k.parse::<i64>().map_err(|_| bad("enum key"))?,
                    v.as_str().unwrap_or("").to_string(),
                );
            }
        }
        let link =
            f.get("link")
                .map(|k| -> Result<Link, String> {
                    Ok(Link {
                        to: s(k, "to"),
                        base: s(k, "base"),
                        none: k
                            .get("none")
                            .and_then(J::as_array)
                            .map(|a| a.iter().filter_map(J::as_i64).collect())
                            .unwrap_or_default(),
                        table: k.get("table").and_then(J::as_str).map(str::to_string),
                        at: k.get("at").and_then(J::as_bool).unwrap_or(false),
                        count: match k.get("count") {
                            None => None,
                            Some(c) => Some(match c.as_u64() {
                                Some(n) => expr::Expr::Num(n as f64),
                                None => expr::parse(c.as_str().unwrap_or_default())
                                    .map_err(|e| bad(&format!("count: {e}")))?,
                            }),
                        },
                        list: k.get("list").and_then(J::as_bool).unwrap_or(false),
                        from_self: match k.get("from").and_then(J::as_str) {
                            None | Some("file") => false,
                            Some("self") => true,
                            Some(o) => return Err(bad(&format!("link from {o:?}: \"file\" or \"self\""))),
                        },
                        after: k.get("after").and_then(J::as_bool).unwrap_or(false),
                    })
                })
                .transpose()?;
        let fill = match f.get("fill").and_then(J::as_str) {
            Some(t) => Some(expr::parse(t).map_err(|e| bad(&format!("fill: {e}")))?),
            None => None,
        };
        let when = match f.get("when").and_then(J::as_str) {
            Some(t) => Some(expr::parse(t).map_err(|e| bad(&format!("when: {e}")))?),
            None => None,
        };
        let mut also = Vec::new();
        for a in f
            .get("also")
            .and_then(J::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let path = a.get("path").and_then(J::as_str).ok_or(bad("also: path"))?.to_string();
            let fill = match a.get("fill").and_then(J::as_str) {
                Some(t) => Some(expr::parse(t).map_err(|e| bad(&format!("also fill: {e}")))?),
                None => None,
            };
            also.push((path, fill));
        }
        let elem = match f.get("elem") {
            None => None,
            Some(J::String(t)) => Some(t.clone()),
            Some(J::Array(a)) => Some(a.first().map(|e| s(e, "to")).ok_or(bad("elem: empty"))?),
            Some(_) => return Err(bad("elem: a layout name or [{\"to\": ...}]")),
        };
        let field = Field {
            link,
            fill,
            when,
            also,
            elem,
            invert: f.get("invert").and_then(J::as_bool).unwrap_or(false),
            at: f.get("at").and_then(J::as_u64).ok_or(bad("at"))? as usize,
            ty,
            len: f.get("len").and_then(J::as_u64).unwrap_or(0) as usize,
            bits,
            scale: f.get("scale").and_then(J::as_f64),
            offset: f.get("offset").and_then(J::as_f64).unwrap_or(0.0),
            enums,
            unit: s(f, "unit"),
            path: s(f, "path"),
            status: Status::parse(&s(f, "status")).map_err(|e| bad(&e))?,
            evidence: s(f, "evidence"),
            role: s(f, "role"),
            name,
        };
        if field.ty == Ty::Bytes && field.len == 0 {
            return Err(format!("field {:?}: bytes needs len", field.name));
        }
        let (a, n) = field.span();
        if a + n > size * 8 {
            return Err(format!("field {:?}: past the structure's end", field.name));
        }
        if fields.iter().any(|g: &Field| g.name == field.name) {
            return Err(format!("field {:?}: named twice", field.name));
        }
        fields.push(field);
    }
    Ok(Layout {
        title: s(&j, "title"),
        name: s(&j, "name"),
        size,
        samples: samples_dir(path, &s(&j, "samples")),
        fields,
        key: j.get("key").and_then(J::as_str).map(str::to_string),
        root: j.get("root").and_then(J::as_str).map(str::to_string),
        tables: j
            .get("tables")
            .and_then(J::as_array)
            .map(|a| a.iter().filter_map(J::as_str).map(str::to_string).collect())
            .unwrap_or_default(),
    })
}

/// A layout's samples folder: `$GTL_SAMPLES/...` under that variable's folder (none set: a folder that is not there,
/// so the layout's samples are missing), otherwise relative to the layout file.
fn samples_dir(layout: &Path, named: &str) -> PathBuf {
    match named.strip_prefix("$GTL_SAMPLES/") {
        Some(rest) => {
            std::env::var_os("GTL_SAMPLES").map_or_else(|| PathBuf::from(named), |d| PathBuf::from(d).join(rest))
        }
        None => layout.parent().unwrap_or(Path::new(".")).join(named),
    }
}

/// (item, instance bytes) for every instance in the samples directory.
fn samples(l: &Layout) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(&l.samples)
        .map_err(|e| format!("samples {}: {e}", l.samples.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();
    names.sort();
    let mut out = Vec::new();
    for p in names {
        let b = std::fs::read(&p).map_err(|e| e.to_string())?;
        if l.size == 0 || b.len() % l.size != 0 {
            return Err(format!(
                "{}: {} bytes, not a multiple of {}",
                p.display(),
                b.len(),
                l.size
            ));
        }
        let item = p.file_name().and_then(|x| x.to_str()).unwrap_or("?").to_string();
        for (i, c) in b.chunks(l.size).enumerate() {
            out.push((format!("{item}#{i}"), c.to_vec()));
        }
    }
    Ok(out)
}

/// Bits by status, the unclaimed bit ranges (first, count), and the overlaps.
type Coverage = (BTreeMap<Status, usize>, Vec<(usize, usize)>, Vec<String>);

/// Bits by status, and the bits no field claims.
fn coverage(l: &Layout) -> Coverage {
    let mut owner: Vec<Option<usize>> = vec![None; l.size * 8];
    let mut overlaps = Vec::new();
    for (i, f) in l.fields.iter().enumerate() {
        let (a, n) = f.span();
        for (b, o) in owner.iter_mut().enumerate().skip(a).take(n) {
            if let Some(j) = *o {
                overlaps.push(format!(
                    "bit {b} (byte {:#x}): {} and {}",
                    b / 8,
                    l.fields[j].name,
                    f.name
                ));
            }
            *o = Some(i);
        }
    }
    overlaps.dedup();
    let mut by = BTreeMap::new();
    let mut gaps: Vec<(usize, usize)> = Vec::new();
    for (b, o) in owner.iter().enumerate() {
        match o {
            Some(i) => *by.entry(l.fields[*i].status).or_default() += 1,
            None => match gaps.last_mut() {
                Some((start, n)) if *start + *n == b => *n += 1,
                _ => gaps.push((b, 1)),
            },
        }
    }
    (by, gaps, overlaps)
}

fn rust_type(f: &Field) -> String {
    if f.ty == Ty::Bytes {
        return format!("[u8; {}]", f.len);
    }
    if f.scale.is_some() || f.offset != 0.0 || f.ty == Ty::F32 {
        return "Option<f64>".into();
    }
    if !f.enums.is_empty() {
        return format!("Option</* enum */ {}>", camel(&f.name));
    }
    let t = match f.ty {
        Ty::U8 => "u8",
        Ty::I8 => "i8",
        Ty::U16 => "u16",
        Ty::I16 => "i16",
        Ty::U32 => "u32",
        Ty::U64 => "u64",
        _ => "i32",
    };
    format!("Option<{t}>")
}

fn camel(n: &str) -> String {
    n.split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|x| x.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect()
}

/// Why a field's `path` is not a target it can fill (None: it can). Paths are `car.`, `course.`, `physics.` (the
/// shared records' registry, `ovol::models::records::paths`) or `title.<...>` (the title's own data).
pub fn path_problem(l: &Layout, f: &Field, reg: &[(String, Leaf)], bases: &[String]) -> Option<String> {
    for (path, fill) in &f.also {
        let g = Field {
            path: path.clone(),
            fill: fill.clone().or_else(|| f.fill.clone()),
            also: Vec::new(),
            ..f.clone_plain()
        };
        if path.is_empty() || path.starts_with("title.") {
            return Some(format!("{}: an also path must be a record path, not {path:?}", f.name));
        }
        if let Some(p) = path_problem(l, &g, reg, bases) {
            return Some(format!("{p} (also)"));
        }
    }
    if f.path.is_empty() || f.path.starts_with("title.") {
        return None;
    }
    if let Some(rel) = f.path.strip_prefix('.') {
        if bases.is_empty() {
            return Some(format!(
                "{}: relative path {:?}, but no structure links here",
                f.name, f.path
            ));
        }
        return bases.iter().find_map(|b| {
            let mut g = Field {
                path: format!("{b}.{rel}"),
                link: None,
                fill: f.fill.clone(),
                also: Vec::new(),
                ..f.clone_plain()
            };
            g.name = f.name.clone();
            path_problem(l, &g, reg, &[]).map(|p| format!("{p} (through base {b:?})"))
        });
    }
    let Some(leaf) = known(&f.path, reg) else {
        return Some(format!("{}: path {:?} is not a record path", f.name, f.path));
    };
    if f.status == Status::P && matches!(leaf, Leaf::Number) {
        return Some(format!(
            "{}: p (unit not proved) cannot fill the number {:?}: use title.",
            f.name, f.path
        ));
    }
    if matches!(f.status, Status::Open | Status::Unread) {
        return Some(format!("{}: an {} field fills nothing", f.name, f.status.name()));
    }
    let shape = if f.fill.is_some() {
        Shape::Scaled(1.0, 0.0)
    } else {
        shape(l, f)
    };
    let ok = match leaf {
        Leaf::Number => !matches!(shape, Shape::Enum(_) | Shape::Bytes),
        Leaf::Int => matches!(shape, Shape::Raw) || f.fill.is_some(),
        Leaf::Bool => matches!(shape, Shape::Raw),
        Leaf::Text => matches!(shape, Shape::Bytes),
        Leaf::Enum(names) => matches!(shape, Shape::Enum(_)) && f.enums.values().all(|n| names.contains(&n.as_str())),
        Leaf::List => false,
    };
    (!ok).then(|| format!("{}: path {:?} ({leaf:?}) does not fit the field's rule", f.name, f.path))
}

/// The bases other structures of the same title link `l` under (from the layouts beside `path`).
pub fn bases_of(dir: &Path, name: &str) -> Vec<String> {
    let mut out: Vec<String> = load_dir(dir)
        .unwrap_or_default()
        .iter()
        .flat_map(|o| o.fields.iter().filter_map(|f| f.link.as_ref()))
        .filter(|k| k.to == name)
        .map(|k| {
            if k.list {
                format!("{}.0", k.base)
            } else {
                k.base.clone()
            }
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Problems with a layout's links, key and fill expressions (against the layouts beside it).
pub fn link_problems(l: &Layout, dir: &Path) -> Vec<String> {
    let all = load_dir(dir).unwrap_or_default();
    let mut out = Vec::new();
    let names: Vec<&str> = l.fields.iter().map(|f| f.name.as_str()).collect();
    if let Some(k) = &l.key {
        match l.fields.iter().find(|f| &f.name == k) {
            Some(f) if f.ty != Ty::Bytes && f.ty != Ty::F32 => {}
            _ => out.push(format!("key {k:?}: not an integer field")),
        }
    }
    if let Some(r) = &l.root
        && !["car", "course", "physics"].contains(&r.as_str())
    {
        out.push(format!("root {r:?}: not car, course or physics"));
    }
    for f in &l.fields {
        if let Some(e) = &f.elem {
            match all.iter().find(|o| &o.name == e) {
                None => out.push(format!("{}: elem {e:?}, no such layout", f.name)),
                Some(_) if f.ty != Ty::Bytes => out.push(format!("{}: elem needs a bytes field", f.name)),
                Some(o) if o.size == 0 || f.len % o.size != 0 => out.push(format!(
                    "{}: {} bytes are not whole {e} elements ({} bytes)",
                    f.name, f.len, o.size
                )),
                Some(_) => {}
            }
        }
        if let Some(k) = &f.link {
            if !all.iter().any(|o| o.name == k.to) {
                out.push(format!("{}: links to {:?}, no such layout", f.name, k.to));
            }
            if matches!(f.ty, Ty::Bytes | Ty::F32) || f.scale.is_some() || !f.enums.is_empty() {
                out.push(format!("{}: a link must be a plain integer", f.name));
            }
            if k.base.starts_with('.') || k.base.is_empty() {
                out.push(format!("{}: link base {:?} must be a full path", f.name, k.base));
            }
            if (k.count.is_some() || k.list || k.from_self || k.after) && !k.at {
                out.push(format!(
                    "{}: count, list, from and after need an offset link (\"at\": true)",
                    f.name
                ));
            }
            if k.from_self && k.after {
                out.push(format!(
                    "{}: from \"self\" and after are two ways to place the run; use one",
                    f.name
                ));
            }
            if let Some(c) = &k.count {
                let mut used = Vec::new();
                expr::names(c, &mut used);
                for n in used {
                    match l.fields.iter().find(|g| g.name == n) {
                        Some(g) if g.ty != Ty::Bytes => {}
                        _ => out.push(format!("{}: count names {n:?}, not a number field", f.name)),
                    }
                }
            }
        }
        let exprs = f
            .fill
            .iter()
            .chain(&f.when)
            .chain(f.also.iter().filter_map(|a| a.1.as_ref()));
        for e in exprs {
            let mut used = Vec::new();
            expr::names(e, &mut used);
            for n in used {
                match l.fields.iter().find(|g| g.name == n) {
                    Some(g) if g.ty == Ty::Bytes => out.push(format!("{}: fill reads bytes field {n:?}", f.name)),
                    Some(_) => {}
                    None => out.push(format!(
                        "{}: fill names {n:?}, not a field (fields: {})",
                        f.name,
                        names.len()
                    )),
                }
            }
        }
    }
    out
}

/// The record paths, one per line with what each holds.
pub fn print_paths() {
    for (p, leaf) in registry() {
        println!("{p}\t{leaf:?}");
    }
}

pub fn check(path: &Path) -> Result<bool, String> {
    let l = load(path)?;
    let smp = samples(&l)?;
    let mut ok = true;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# {} {} ({} bytes, {} samples)",
        l.title,
        l.name,
        l.size,
        smp.len()
    );
    let (by, gaps, overlaps) = coverage(&l);
    let total = l.size * 8;
    let _ = writeln!(
        out,
        "bits: {total}; {}",
        [Status::Decoded, Status::P, Status::Unread, Status::Open]
            .iter()
            .map(|st| format!("{} {}", st.name(), by.get(st).copied().unwrap_or(0)))
            .collect::<Vec<_>>()
            .join(", ")
            + &format!(", unclaimed {}", gaps.iter().map(|g| g.1).sum::<usize>())
    );
    for (a, n) in &gaps {
        let _ = writeln!(
            out,
            "GAP bits {a}..{} (bytes {:#x}..{:#x})",
            a + n,
            a / 8,
            (a + n).div_ceil(8)
        );
    }
    for o in &overlaps {
        ok = false;
        let _ = writeln!(out, "OVERLAP {o}");
    }
    let reg = registry();
    let strict = std::env::var("LAYOUT_STRICT_PATHS").is_ok_and(|v| v == "1");
    let dir = path.parent().unwrap_or(Path::new("."));
    for p in link_problems(&l, dir) {
        ok = false;
        let _ = writeln!(out, "LINK {p}");
    }
    let bases = bases_of(dir, &l.name);
    for f in &l.fields {
        if let Some(p) = path_problem(&l, f, &reg, &bases) {
            ok &= !strict;
            let _ = writeln!(out, "PATH {p}");
        }
    }
    for f in &l.fields {
        if f.ty == Ty::Bytes {
            let mut distinct: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
            for (_, b) in &smp {
                let v: Vec<u8> = b[f.at..f.at + f.len]
                    .iter()
                    .map(|x| if f.invert { !*x } else { *x })
                    .collect();
                *distinct.entry(v).or_default() += 1;
            }
            let _ = writeln!(
                out,
                "{:#06x} {} bytes[{}]: {} distinct",
                f.at,
                f.name,
                f.len,
                distinct.len()
            );
            continue;
        }
        let mut hist: BTreeMap<i64, usize> = BTreeMap::new();
        let mut trip_fail = Vec::new();
        let mut enum_miss: BTreeMap<i64, usize> = BTreeMap::new();
        for (item, b) in &smp {
            let r = f.raw(b);
            *hist.entry(r).or_default() += 1;
            if f.ty == Ty::F32 {
                let v = f64::from(f32::from_bits(r as u32));
                if (v as f32).to_bits() != r as u32 && !v.is_nan() {
                    trip_fail.push(item.clone());
                }
            } else if let Some(sc) = f.scale {
                let v = r as f64 * sc + f.offset;
                if ((v - f.offset) / sc).round() as i64 != r {
                    trip_fail.push(item.clone());
                }
            }
            if !f.enums.is_empty() && !f.enums.contains_key(&r) {
                *enum_miss.entry(r).or_default() += 1;
            }
        }
        let mut top: Vec<(i64, usize)> = hist.iter().map(|(k, v)| (*k, *v)).collect();
        top.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
        let show = |r: i64| {
            if f.ty == Ty::F32 {
                format!("{}", f32::from_bits(r as u32))
            } else {
                match f.scale {
                    Some(sc) => format!("{r}={}", r as f64 * sc + f.offset),
                    None => r.to_string(),
                }
            }
        };
        let _ = writeln!(
            out,
            "{:#06x}{} {} [{}] {}: distinct {}, min {}, max {}, top {}",
            f.at,
            f.bits.map(|(a, n)| format!(".{a}+{n}")).unwrap_or_default(),
            f.name,
            f.status.name(),
            f.unit,
            hist.len(),
            hist.keys().next().map(|r| show(*r)).unwrap_or_default(),
            hist.keys().last().map(|r| show(*r)).unwrap_or_default(),
            top.iter()
                .take(5)
                .map(|(r, n)| format!("{}x{n}", show(*r)))
                .collect::<Vec<_>>()
                .join(" ")
        );
        if !trip_fail.is_empty() {
            ok = false;
            let _ = writeln!(
                out,
                "  ROUND TRIP FAILS on {} samples (first {})",
                trip_fail.len(),
                trip_fail[0]
            );
        }
        if !enum_miss.is_empty() {
            ok = false;
            let _ = writeln!(out, "  ENUM has no name for {enum_miss:?}");
        }
    }
    let _ = writeln!(
        out,
        "\n```rust\n/// {} {} (layout-check).\npub struct {} {{",
        l.title, l.name, l.name
    );
    for f in &l.fields {
        if f.status == Status::Unread {
            continue;
        }
        let _ = writeln!(
            out,
            "    /// {}{} [{}; {:#x}{}] {}\n    pub {}: {},",
            f.role,
            if f.unit.is_empty() {
                String::new()
            } else {
                format!(", {}", f.unit)
            },
            f.status.name(),
            f.at,
            f.bits.map(|(a, n)| format!(" bits {a}+{n}")).unwrap_or_default(),
            if f.path.is_empty() {
                f.evidence.clone()
            } else {
                format!("-> {}; {}", f.path, f.evidence)
            },
            f.name,
            rust_type(f)
        );
    }
    let _ = writeln!(out, "}}\n```");
    print!("{out}");
    println!("{}", if ok { "PASS" } else { "FAIL" });
    Ok(ok)
}

pub fn summary(paths: &[String]) -> bool {
    let mut rows = Vec::new();
    let mut ok = true;
    for p in paths {
        match load(Path::new(p)) {
            Ok(l) => {
                let n = samples(&l).map(|x| x.len()).unwrap_or(0);
                let (by, gaps, _) = coverage(&l);
                let g = |s: Status| by.get(&s).copied().unwrap_or(0);
                let unclaimed: usize = gaps.iter().map(|x| x.1).sum();
                let reg = registry();
                let bases = bases_of(Path::new(p).parent().unwrap_or(Path::new(".")), &l.name);
                let bad_paths = l
                    .fields
                    .iter()
                    .filter(|f| path_problem(&l, f, &reg, &bases).is_some())
                    .count();
                rows.push((
                    g(Status::Open) + unclaimed,
                    format!(
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        l.title,
                        l.name,
                        n,
                        g(Status::Decoded),
                        g(Status::P),
                        g(Status::Unread),
                        g(Status::Open),
                        unclaimed,
                        bad_paths
                    ),
                ));
            }
            Err(e) => {
                eprintln!("{p}: {e}");
                ok = false;
            }
        }
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    println!(
        "title\tstructure\tsamples\tdecoded\tp\tunread\topen\tunclaimed\tbad paths (bits; ranked by open + unclaimed)"
    );
    for (_, r) in rows {
        println!("{r}");
    }
    ok
}

const KEYWORDS: &[&str] = &[
    "as", "async", "await", "box", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false",
    "fn", "for", "gen", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "unsafe", "use", "where", "while",
    "yield", "abstract", "become", "do", "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "Self",
];

fn ident(n: &str) -> String {
    // a trailing underscore, not a raw identifier (`self` cannot be one)
    if KEYWORDS.contains(&n) {
        format!("{n}_")
    } else {
        n.to_string()
    }
}

fn variant(n: &str) -> String {
    let c = camel(
        &n.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>(),
    );
    match c.chars().next() {
        Some(x) if x.is_ascii_alphabetic() => c,
        _ => format!("V{c}"),
    }
}

/// The raw integer type of a field.
fn raw_type(t: Ty) -> &'static str {
    match t {
        Ty::U8 => "u8",
        Ty::I8 => "i8",
        Ty::U16 => "u16",
        Ty::I16 => "i16",
        Ty::U32 => "u32",
        Ty::U64 => "u64",
        _ => "i32",
    }
}

enum Shape {
    Bytes,
    F32,
    Scaled(f64, f64),
    Enum(String),
    Raw,
}

fn shape(l: &Layout, f: &Field) -> Shape {
    match f.ty {
        Ty::Bytes => Shape::Bytes,
        Ty::F32 => Shape::F32,
        _ if f.scale.is_some() || f.offset != 0.0 => Shape::Scaled(f.scale.unwrap_or(1.0), f.offset),
        _ if !f.enums.is_empty() => Shape::Enum(format!("{}{}", l.name, camel(&f.name))),
        _ => Shape::Raw,
    }
}

fn doc(f: &Field) -> String {
    let mut d = f.role.clone();
    if !f.unit.is_empty() {
        let _ = write!(d, " ({})", f.unit);
    }
    let _ = write!(d, " [{}; +{:#x}", f.status.name(), f.at);
    if let Some((a, n)) = f.bits {
        let _ = write!(d, " bits {a}+{n}");
    }
    if f.invert {
        d.push_str("; stored inverted");
    }
    if let Some(sc) = f.scale {
        let _ = write!(d, "; raw x {sc}");
    }
    if f.offset != 0.0 {
        let _ = write!(d, " + {}", f.offset);
    }
    d.push(']');
    if !f.path.is_empty() {
        let _ = write!(d, " -> {}", f.path);
    }
    if !f.evidence.is_empty() {
        let _ = write!(d, ". {}", f.evidence);
    }
    format!("{:?}", d.trim())
}

/// The Rust readers for `layouts` (one struct per layout, with `SIZE`, `read` and `write`; `read` checks that
/// `write` gives the same bytes back, so a value the layout's rule cannot hold is an error, never a silent change).
/// Every bit of every layout must be claimed by exactly one field.
pub fn generate(layouts: &[Layout]) -> Result<String, String> {
    let mut o = String::new();
    o.push_str(
        "// Generated by layout-check from the title's layout files. Do not edit: change the layout.\n\n\
         /// A structure's bytes did not read back exactly.\n\
         #[derive(Clone, Debug, PartialEq, Eq)]\n\
         pub struct ReadError(pub String);\n\n\
         fn get(b: &[u8], at: usize, w: usize) -> u64 {\n    \
         b[at..at + w].iter().rev().fold(0u64, |v, x| v << 8 | u64::from(*x))\n}\n\n\
         fn put(b: &mut [u8], at: usize, w: usize, v: u64) {\n    \
         for (i, x) in b[at..at + w].iter_mut().enumerate() {\n        *x = (v >> (8 * i)) as u8;\n    }\n}\n\n\
         fn field(b: &[u8], at: usize, w: usize, first: u32, count: u32, signed: bool) -> i64 {\n    \
         let v = (get(b, at, w) >> first) & if count == 64 { u64::MAX } else { (1u64 << count) - 1 };\n    \
         if signed && count < 64 && (v >> (count - 1)) & 1 == 1 { v as i64 - (1i64 << count) } else { v as i64 }\n}\n\n\
         /// A field stored inverted (`\"invert\": true`): its bits flipped before the rule.\n\
         #[allow(dead_code)]\n\
         fn field_inv(b: &[u8], at: usize, w: usize, first: u32, count: u32, signed: bool) -> i64 {\n    \
         let n: Vec<u8> = b[at..at + w].iter().map(|x| !x).collect();\n    field(&n, 0, w, first, count, signed)\n}\n\n\
         /// The shared records' value type.\n\
         pub use ::ovol::models::records::value::Value;\n\n\
         /// A fill could not be done (a missing row, a value its target refuses).\n\
         #[derive(Clone, Debug, PartialEq, Eq)]\n\
         pub struct FillError(pub String);\n\n\
         /// Where a fill reads linked rows and writes values: the title's install code.\n\
         pub trait Fill {\n    \
         /// The row of `table` (a structure's name unless the layout names a table) whose key is `key`.\n    \
         fn row(&mut self, table: &str, key: i64) -> Result<Option<Vec<u8>>, FillError>;\n    \
         /// Writes `v` at `path` (a record path, or `title.<...>` for the title's own data).\n    \
         fn set(&mut self, path: &str, v: Value) -> Result<(), FillError>;\n    \
         /// `len` bytes at `offset` in the item's file, for offset links (None: past its end, or no file).\n    \
         fn bytes_at(&mut self, offset: usize, len: usize) -> Result<Option<Vec<u8>>, FillError> {\n        \
         let _ = (offset, len);\n        Ok(None)\n    }\n    \
         /// The file offset of the instance being filled (None: a row fill, no file).\n    \
         fn here(&self) -> Option<usize> {\n        None\n    }\n    \
         /// An offset link starts filling the instance at `at`.\n    \
         fn enter(&mut self, at: usize) {\n        let _ = at;\n    }\n    \
         /// That instance's fill is done.\n    \
         fn leave(&mut self) {}\n}\n\n\
         fn at(base: &str, path: &str) -> String {\n    \
         match path.strip_prefix('.') {\n        Some(r) => format!(\"{base}.{r}\"),\n        None => path.to_string(),\n    }\n}\n\n\
         fn text(b: &[u8]) -> String {\n    \
         let end = b.iter().position(|x| *x == 0).unwrap_or(b.len());\n    \
         b[..end].iter().map(|x| char::from(*x)).collect()\n}\n\n\
         fn set(b: &mut [u8], at: usize, w: usize, first: u32, count: u32, v: i64) {\n    \
         let mask = if count == 64 { u64::MAX } else { ((1u64 << count) - 1) << first };\n    \
         let word = (get(b, at, w) & !mask) | (((v as u64) << first) & mask);\n    put(b, at, w, word);\n}\n",
    );
    let mut names = std::collections::BTreeSet::new();
    for l in layouts {
        if !names.insert(l.name.clone()) {
            return Err(format!("{}: two layouts named so", l.name));
        }
        let (_, gaps, overlaps) = coverage(l);
        if !gaps.is_empty() || !overlaps.is_empty() {
            return Err(format!("{} {}: bits unclaimed or claimed twice", l.title, l.name));
        }
        // enums
        for f in &l.fields {
            if let Shape::Enum(e) = shape(l, f) {
                let _ = writeln!(
                    o,
                    "\n/// {} `{}` values.\n#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub enum {e} {{",
                    l.name, f.name
                );
                let mut seen = std::collections::BTreeSet::new();
                for (v, n) in &f.enums {
                    let mut name = variant(n);
                    if !seen.insert(name.clone()) {
                        name = format!("{name}{}", v.unsigned_abs());
                        seen.insert(name.clone());
                    }
                    let _ = writeln!(o, "    /// {v}: {n}\n    {name},");
                }
                let _ = writeln!(
                    o,
                    "    /// A value the layout names no meaning for.\n    Other(i64),\n}}"
                );
                let _ = writeln!(o, "\nimpl {e} {{\n    fn of(r: i64) -> Self {{\n        match r {{");
                let mut seen = std::collections::BTreeSet::new();
                let mut back = String::new();
                let mut names_arm = String::new();
                for (v, n) in &f.enums {
                    let mut name = variant(n);
                    if !seen.insert(name.clone()) {
                        name = format!("{name}{}", v.unsigned_abs());
                        seen.insert(name.clone());
                    }
                    let _ = writeln!(o, "            {v} => Self::{name},");
                    let _ = writeln!(back, "            Self::{name} => {v},");
                    let _ = writeln!(names_arm, "            Self::{name} => Some({n:?}),");
                }
                let _ = writeln!(
                    o,
                    "            r => Self::Other(r),\n        }}\n    }}\n\n    fn raw(self) -> i64 {{\n        match self {{\n{back}            Self::Other(r) => r,\n        }}\n    }}\n\n    \
                     /// The layout's name for the value (None: a value it names no meaning for).\n    \
                     pub fn name(self) -> Option<&'static str> {{\n        match self {{\n{names_arm}            Self::Other(_) => None,\n        }}\n    }}\n}}"
                );
            }
        }
        let _ = writeln!(
            o,
            "\n/// {} {} ({} bytes).\n#[derive(Clone, Debug, PartialEq)]\npub struct {} {{",
            l.title, l.name, l.size, l.name
        );
        for f in &l.fields {
            let t = match shape(l, f) {
                Shape::Bytes if f.elem.is_some() => format!("Vec<{}>", f.elem.as_deref().unwrap_or_default()),
                Shape::Bytes => format!("[u8; {}]", f.len),
                Shape::F32 => "f32".into(),
                Shape::Scaled(..) => "f64".into(),
                Shape::Enum(e) => e,
                Shape::Raw => raw_type(f.ty).into(),
            };
            let _ = writeln!(o, "    #[doc = {}]\n    pub {}: {t},", doc(f), ident(&f.name));
        }
        let _ = writeln!(
            o,
            "}}\n\nimpl {} {{\n    /// The structure's size, bytes.\n    pub const SIZE: usize = {};\n",
            l.name, l.size
        );
        // read
        let _ = writeln!(
            o,
            "    /// Reads one instance; the bytes must read back exactly.\n    pub fn read(b: &[u8]) -> Result<Self, ReadError> {{\n        \
             if b.len() != Self::SIZE {{\n            return Err(ReadError(format!(\"{}: {{}} bytes, not {{}}\", b.len(), Self::SIZE)));\n        }}\n        let s = Self {{",
            l.name
        );
        for f in &l.fields {
            let w = f.ty.width();
            let (first, count) = f.bits.unwrap_or((0, (w * 8) as u32));
            let raw = format!(
                "{}(b, {}, {w}, {first}, {count}, {})",
                if f.invert { "field_inv" } else { "field" },
                f.at,
                f.ty.signed()
            );
            // an inverted field's bytes, flipped back (bytes and elem fields)
            let src = if f.invert {
                format!(
                    "&b[{}..{}].iter().map(|x| !x).collect::<Vec<u8>>()[..]",
                    f.at,
                    f.at + f.len
                )
            } else {
                format!("&b[{}..{}]", f.at, f.at + f.len)
            };
            let v = match shape(l, f) {
                Shape::Bytes if f.elem.is_some() => format!(
                    "({src}).chunks({e}::SIZE).map({e}::read).collect::<Result<Vec<_>, _>>()?",
                    e = f.elem.as_deref().unwrap_or_default()
                ),
                Shape::Bytes => format!(
                    "<[u8; {}]>::try_from({src}).map_err(|_| ReadError(\"bytes\".into()))?",
                    f.len
                ),
                Shape::F32 if f.invert => format!("f32::from_bits(!(get(b, {}, 4) as u32))", f.at),
                Shape::F32 => format!("f32::from_bits(get(b, {}, 4) as u32)", f.at),
                Shape::Scaled(sc, off) => format!("{raw} as f64 * {sc:?} + {off:?}"),
                Shape::Enum(e) => format!("{e}::of({raw})"),
                Shape::Raw => format!("{raw} as {}", raw_type(f.ty)),
            };
            let _ = writeln!(o, "            {}: {v},", ident(&f.name));
        }
        let _ = writeln!(
            o,
            "        }};\n        if s.write() != b {{\n            return Err(ReadError(\"{}: does not read back exactly\".into()));\n        }}\n        Ok(s)\n    }}\n",
            l.name
        );
        // write
        let _ = writeln!(
            o,
            "    /// The instance's bytes.\n    pub fn write(&self) -> Vec<u8> {{\n        let mut b = vec![0u8; Self::SIZE];"
        );
        for f in &l.fields {
            let w = f.ty.width();
            let (first, count) = f.bits.unwrap_or((0, (w * 8) as u32));
            let n = ident(&f.name);
            // an inverted field stores !value: integers flip before `set` (which keeps only the field's bits)
            let inv = if f.invert { "!" } else { "" };
            let line = match shape(l, f) {
                Shape::Bytes if f.elem.is_some() => format!(
                    "for (i, e) in self.{n}.iter().enumerate().take({len} / {e}::SIZE) {{ let w = e.write(); b[{at} + i * {e}::SIZE..{at} + (i + 1) * {e}::SIZE].copy_from_slice(&w); }}",
                    len = f.len,
                    at = f.at,
                    e = f.elem.as_deref().unwrap_or_default()
                ),
                Shape::Bytes => format!("b[{}..{}].copy_from_slice(&self.{n});", f.at, f.at + f.len),
                Shape::F32 => format!("put(&mut b, {}, 4, u64::from({inv}self.{n}.to_bits()));", f.at),
                Shape::Scaled(sc, off) => format!(
                    "set(&mut b, {}, {w}, {first}, {count}, {inv}(((self.{n} - {off:?}) / {sc:?}).round() as i64));",
                    f.at
                ),
                Shape::Enum(_) => format!("set(&mut b, {}, {w}, {first}, {count}, {inv}self.{n}.raw());", f.at),
                Shape::Raw => format!("set(&mut b, {}, {w}, {first}, {count}, {inv}(self.{n} as i64));", f.at),
            };
            let line = if f.invert && f.ty == Ty::Bytes {
                format!("{line} for x in &mut b[{}..{}] {{ *x = !*x; }}", f.at, f.at + f.len)
            } else {
                line
            };
            let _ = writeln!(o, "        {line}");
        }
        let _ = writeln!(o, "        b\n    }}\n");
        // fill
        let access = |n: &str, raw: bool| -> String {
            let Some(g) = l.fields.iter().find(|g| g.name == n) else {
                return "f64::NAN".into();
            };
            let id = ident(&g.name);
            match shape(l, g) {
                Shape::Scaled(sc, off) if raw => format!("((self.{id} - {off:?}) / {sc:?}).round()"),
                Shape::Scaled(..) => format!("self.{id}"),
                Shape::F32 => format!("f64::from(self.{id})"),
                Shape::Enum(_) => format!("(self.{id}.raw() as f64)"),
                _ => format!("(self.{id} as f64)"),
            }
        };
        let _ = writeln!(
            o,
            "    /// Fills the shared records through `ctx`: each decoded field at its path (`.` paths under `base`), \
             then each linked row.\n    pub fn fill(&self, base: &str, ctx: &mut dyn Fill) -> Result<(), FillError> {{"
        );
        let _ = writeln!(o, "        let _ = (base, &ctx);");
        for f in &l.fields {
            if f.path.is_empty() || matches!(f.status, Status::Open | Status::Unread) {
                continue;
            }
            let id = ident(&f.name);
            let v = match (&f.fill, shape(l, f)) {
                (Some(e), _) => format!("Value::Number({})", expr::rust(e, &access)),
                (None, Shape::Bytes) if f.elem.is_some() => {
                    format!("Value::Text(text(&self.{id}.iter().flat_map(|e| e.write()).collect::<Vec<u8>>()))")
                }
                (None, Shape::Bytes) => format!("Value::Text(text(&self.{id}))"),
                (None, Shape::F32) => format!("Value::Number(f64::from(self.{id}))"),
                (None, Shape::Scaled(..)) => format!("Value::Number(self.{id})"),
                (None, Shape::Enum(_)) => format!(
                    "match self.{id}.name() {{ Some(n) => Value::Text(n.into()), None => Value::Int(self.{id}.raw()) }}"
                ),
                (None, Shape::Raw) => format!("Value::Int(self.{id} as i64)"),
            };
            let mut sets = vec![format!("ctx.set(&at(base, {:?}), {v})?;", f.path)];
            for (path, fill) in &f.also {
                let v = match fill.as_ref().or(f.fill.as_ref()) {
                    Some(e) => format!("Value::Number({})", expr::rust(e, &access)),
                    None => v.clone(),
                };
                sets.push(format!("ctx.set(&at(base, {path:?}), {v})?;"));
            }
            match &f.when {
                Some(w) => {
                    let _ = writeln!(o, "        if {} != 0.0 {{", expr::rust(w, &access));
                    for x in sets {
                        let _ = writeln!(o, "            {x}");
                    }
                    let _ = writeln!(o, "        }}");
                }
                None => {
                    for x in sets {
                        let _ = writeln!(o, "        {x}");
                    }
                }
            }
        }
        for f in &l.fields {
            let Some(k) = &f.link else { continue };
            let id = ident(&f.name);
            if k.at {
                let count = match &k.count {
                    None => "1".to_string(),
                    Some(c) => format!(
                        "{{ let n = {}; if !(n >= 0.0 && n <= 16_777_216.0) {{ return Err(FillError(format!(\"{}.{}: count {{n}}\"))); }} n as usize }}",
                        expr::rust(c, &access),
                        l.name,
                        f.name
                    ),
                };
                let base = if k.list {
                    format!("&format!(\"{}.{{i}}\")", k.base)
                } else {
                    format!("{:?}", k.base)
                };
                let origin = if k.from_self || k.after {
                    format!(
                        "ctx.here().ok_or_else(|| FillError(\"{}.{}: the structure's file offset is not known\".into()))?",
                        l.name, f.name
                    )
                } else {
                    "0usize".to_string()
                };
                let start = if k.after {
                    "origin + Self::SIZE".to_string()
                } else {
                    format!(
                        "origin + usize::try_from(k).map_err(|_| FillError(format!(\"{}.{}: offset {{k}}\")))?",
                        l.name, f.name
                    )
                };
                let _ = writeln!(
                    o,
                    "        let k = self.{id} as i64;\n        if !{none:?}.contains(&k) {{\n            \
                     let origin: usize = {origin};\n            let start: usize = {start};\n            \
                     let n: usize = {count};\n            for i in 0..n {{\n                \
                     let p = start + i * {to}::SIZE;\n                \
                     match ctx.bytes_at(p, {to}::SIZE)? {{\n                    \
                     Some(b) => {{\n                        ctx.enter(p);\n                        \
                     {to}::read(&b).map_err(|e| FillError(e.0))?.fill({base}, ctx)?;\n                        ctx.leave();\n                    }}\n                    \
                     None => return Err(FillError(format!(\"{name}.{fname}: no {to} at {{p:#x}}\"))),\n                }}\n            }}\n        }}",
                    none = k.none,
                    to = k.to,
                    name = l.name,
                    fname = f.name
                );
                continue;
            }
            let _ = writeln!(
                o,
                "        let k = self.{id} as i64;\n        if !{none:?}.contains(&k) {{\n            \
                 match ctx.row({table:?}, k)? {{\n                \
                 Some(b) => {to}::read(&b).map_err(|e| FillError(e.0))?.fill({base:?}, ctx)?,\n                \
                 None => return Err(FillError(format!(\"{name}.{fname}: no {to} row {{k}}\"))),\n            }}\n        }}",
                none = k.none,
                table = k.table.as_deref().unwrap_or(&k.to),
                to = k.to,
                base = k.base,
                name = l.name,
                fname = f.name
            );
        }
        let _ = writeln!(o, "        Ok(())\n    }}");
        if let Some(key) = &l.key {
            let _ = writeln!(
                o,
                "\n    /// The row's key (links find it by this).\n    pub fn key(&self) -> i64 {{\n        self.{} as i64\n    }}",
                ident(key)
            );
        }
        let _ = writeln!(o, "}}");
    }
    let _ = writeln!(
        o,
        "\n/// Reads every instance in `b` as the structure named `name` (None: no such structure).\n\
         pub fn read_all(name: &str, b: &[u8]) -> Option<Result<usize, ReadError>> {{\n    \
         fn each<T>(b: &[u8], size: usize, read: fn(&[u8]) -> Result<T, ReadError>) -> Result<usize, ReadError> {{\n        \
         if size == 0 || b.len() % size != 0 {{\n            return Err(ReadError(\"not whole instances\".into()));\n        }}\n        \
         b.chunks(size).try_for_each(|c| read(c).map(|_| ()))?;\n        Ok(b.len() / size)\n    }}\n    Some(match name {{"
    );
    for l in layouts {
        let _ = writeln!(o, "        {:?} => each(b, {n}::SIZE, {n}::read),", l.name, n = l.name);
    }
    let _ = writeln!(o, "        _ => return None,\n    }})\n}}");
    let _ = writeln!(
        o,
        "\n/// The size of one instance of the structure named `name` (None: no such structure).\npub fn size_of(name: &str) -> Option<usize> {{\n    Some(match name {{"
    );
    for l in layouts {
        let _ = writeln!(o, "        {:?} => {n}::SIZE,", l.name, n = l.name);
    }
    let _ = writeln!(o, "        _ => return None,\n    }})\n}}");
    let _ = writeln!(
        o,
        "\n/// The key of a row of the structure named `name` (None: no such structure, or it has no key).\n\
         pub fn key_of(name: &str, b: &[u8]) -> Option<Result<i64, ReadError>> {{\n    Some(match name {{"
    );
    for l in layouts.iter().filter(|l| l.key.is_some()) {
        let _ = writeln!(o, "        {:?} => {n}::read(b).map(|r| r.key()),", l.name, n = l.name);
    }
    let _ = writeln!(o, "        _ => return None,\n    }})\n}}");
    let _ = writeln!(
        o,
        "\n/// Reads one instance of the structure named `name` and fills from it (None: no such structure).\n\
         pub fn fill(name: &str, b: &[u8], base: &str, ctx: &mut dyn Fill) -> Option<Result<(), FillError>> {{\n    \
         Some(match name {{"
    );
    for l in layouts {
        let _ = writeln!(
            o,
            "        {:?} => {n}::read(b).map_err(|e| FillError(e.0)).and_then(|r| r.fill(base, ctx)),",
            l.name,
            n = l.name
        );
    }
    let _ = writeln!(o, "        _ => return None,\n    }})\n}}");
    o.push_str(
        "\n/// Rows by (structure, key) for fills: a structure with a key field is keyed by it, one without by the \
         row's index in what was added.\n\
         #[derive(Clone, Debug, Default)]\n\
         pub struct Rows {\n    \
         rows: std::collections::BTreeMap<(String, i64), Vec<u8>>,\n    \
         /// Keys seen more than once (the first row is kept): (table, key).\n    \
         pub repeated: Vec<(String, i64)>,\n}\n\n\
         impl Rows {\n    \
         /// Adds every instance in `b` (whole instances of `structure`, back to back) as the rows of `table`;\n    \
         /// returns how many.\n    \
         pub fn add(&mut self, table: &str, structure: &str, b: &[u8]) -> Result<usize, ReadError> {\n        \
         let n = read_all(structure, b).ok_or_else(|| ReadError(format!(\"{structure}: no such structure\")))??;\n        \
         let size = if n == 0 { 0 } else { b.len() / n };\n        \
         for (i, c) in b.chunks(size.max(1)).take(n).enumerate() {\n            \
         let k = match key_of(structure, c) {\n                Some(k) => k?,\n                None => i as i64,\n            };\n            \
         let e = self.rows.entry((table.to_string(), k));\n            \
         match e {\n                std::collections::btree_map::Entry::Vacant(v) => {\n                    v.insert(c.to_vec());\n                }\n                \
         std::collections::btree_map::Entry::Occupied(_) => self.repeated.push((table.to_string(), k)),\n            }\n        }\n        Ok(n)\n    }\n\n    \
         /// Adds one row of `structure` to `table` under `key` (a key the container gives, not a field).\n    \
         pub fn insert(&mut self, table: &str, structure: &str, key: i64, b: &[u8]) -> Result<(), ReadError> {\n        \
         read_all(structure, b).ok_or_else(|| ReadError(format!(\"{structure}: no such structure\")))??;\n        \
         if self.rows.insert((table.to_string(), key), b.to_vec()).is_some() {\n            \
         self.repeated.push((table.to_string(), key));\n        }\n        Ok(())\n    }\n\n    \
         /// The row of `table` keyed `key`.\n    \
         pub fn get(&self, table: &str, key: i64) -> Option<&[u8]> {\n        \
         self.rows.get(&(table.to_string(), key)).map(Vec::as_slice)\n    }\n}\n\n\
         /// A fill reading `rows` and writing into `sink` (the shared records and the title's own data).\n\
         pub struct Ctx<'a, 'b> {\n    /// The title's rows.\n    pub rows: &'a Rows,\n    /// Where values go.\n    \
         pub sink: &'a mut ::ovol::models::records::paths::Sink<'b>,\n}\n\n\
         impl Fill for Ctx<'_, '_> {\n    \
         fn row(&mut self, table: &str, key: i64) -> Result<Option<Vec<u8>>, FillError> {\n        \
         Ok(self.rows.get(table, key).map(<[u8]>::to_vec))\n    }\n    \
         fn set(&mut self, path: &str, v: Value) -> Result<(), FillError> {\n        \
         self.sink.set(path, v).map_err(|e| FillError(format!(\"{path}: {}\", e.0)))\n    }\n}\n\n\
         /// A fill over one file (a course file, a runway): offset links read `file`; rows and values as [`Ctx`].\n\
         pub struct FileCtx<'a, 'b> {\n    /// The title's rows.\n    pub rows: &'a Rows,\n    /// Where values go.\n    \
         pub sink: &'a mut ::ovol::models::records::paths::Sink<'b>,\n    /// The item's file.\n    pub file: &'a [u8],\n    \
         /// The file offsets of the instances being filled, innermost last.\n    pub here: Vec<usize>,\n}\n\n\
         impl Fill for FileCtx<'_, '_> {\n    \
         fn row(&mut self, table: &str, key: i64) -> Result<Option<Vec<u8>>, FillError> {\n        \
         Ok(self.rows.get(table, key).map(<[u8]>::to_vec))\n    }\n    \
         fn set(&mut self, path: &str, v: Value) -> Result<(), FillError> {\n        \
         self.sink.set(path, v).map_err(|e| FillError(format!(\"{path}: {}\", e.0)))\n    }\n    \
         fn bytes_at(&mut self, offset: usize, len: usize) -> Result<Option<Vec<u8>>, FillError> {\n        \
         Ok(offset.checked_add(len).and_then(|e| self.file.get(offset..e)).map(<[u8]>::to_vec))\n    }\n    \
         fn here(&self) -> Option<usize> {\n        self.here.last().copied()\n    }\n    \
         fn enter(&mut self, at: usize) {\n        self.here.push(at);\n    }\n    \
         fn leave(&mut self) {\n        self.here.pop();\n    }\n}\n",
    );
    o.push_str(
        "\n/// Fills from root structures in an item's own files (a course's header in its course file): each root reads\n\
         /// at its offset and its offset links reach within its file.\n\
         pub fn fill_in_files(\n    roots: &[::title_disc::disc::Root],\n    rows: &Rows,\n    \
         sink: &mut ::ovol::models::records::paths::Sink<'_>,\n) -> Result<(), FillError> {\n    \
         for r in roots {\n        \
         let n = size_of(&r.structure).ok_or_else(|| FillError(format!(\"{}: no such structure\", r.structure)))?;\n        \
         let b = r.at.checked_add(n).and_then(|e| r.file.get(r.at..e)).ok_or_else(|| FillError(format!(\"{} at {:#x}: past its file\", r.structure, r.at)))?;\n        \
         let mut ctx = FileCtx { rows, sink: &mut *sink, file: &r.file, here: vec![r.at] };\n        \
         fill(&r.structure, b, \"\", &mut ctx).ok_or_else(|| FillError(format!(\"{}: no such structure\", r.structure)))??;\n    }\n    Ok(())\n}\n",
    );
    let _ = writeln!(
        o,
        "\n/// The structures whose instance is an item's own row: (structure, record).\npub const ROOTS: &[(&str, &str)] = &["
    );
    for l in layouts {
        if let Some(r) = &l.root {
            let _ = writeln!(o, "    ({:?}, {r:?}),", l.name);
        }
    }
    let _ = writeln!(o, "];");
    let _ = writeln!(
        o,
        "\n/// The title's tables and the structure each holds: (table, structure).\npub const TABLES: &[(&str, &str)] = &["
    );
    let mut seen = std::collections::BTreeSet::new();
    for l in layouts {
        for t in &l.tables {
            if !seen.insert(t.clone()) {
                return Err(format!("table {t:?}: named by two layouts"));
            }
            let _ = writeln!(o, "    ({t:?}, {:?}),", l.name);
        }
    }
    let _ = writeln!(o, "];");
    Ok(o)
}

/// Every layout file in `dir` (sorted by name), loaded.
pub fn load_dir(dir: &Path) -> Result<Vec<Layout>, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| load(p).map_err(|e| format!("{}: {e}", p.display())))
        .collect()
}
