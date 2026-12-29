//! An installed GT2 volume (`ovol-install`) compared with a converted OVol record by record (run
//! with `--ignored`; reads both folders only, no disc):
//!
//! * `GT2_INSTALLED`: the installed OVol (default `~/.cache/gt-legacy/ovol/gt2`);
//! * `GT2_OVOL`: the converted OVol (default `~/.cache/gt-legacy/ovol-v2-1203b`);
//! * `GT2_REPORT`: a file for the full report.
//!
//! Every record of `base.ovf`, of every `cars/` and `courses/` file and the catalog is compared by kind: identical
//! bytes first, then the known differences, each counted on its own:
//!
//! * **ID case**: a course head or physics whose ID kept the disc stem's capitals in the converted OVol (IDs
//!   inside records are lowercase like their keys);
//! * **filled**: a car filled from the car database and the name files where the converted OVol's car holds no
//!   description, spec or rows (its visual identical but for the paint names `.cclatain` gives);
//! * **origin**: an item's origin is made by the installer and found on the disc where the converted OVol's names a
//!   data folder; it starts with the converted OVol's inputs by name (the installer writes no SHA-256: the disc
//!   parts' source entries hold each file's), then names every other file its build
//!   reads: a car the car database (when it has a row), the executable (wheel templates) and `crstim.arc`
//!   (reflection maps); a course the `.crsinfo`, its sky's `.bso` and `.bsp`, and `crstim.arc` (the glow flare);
//! * **install origin**: `gt2-install` is made by the installer's disc and item steps from the files the disc's
//!   identity is made from (`SYSTEM.CNF`, the volume's index and directory) and found on the disc, where the
//!   converted OVol's names its data folder's manifest;
//! * **catalog**: a line equal once the converted OVol's ID is lowercased and its region (unknown to it) taken
//!   from the game's own, or a car line differing only by the filled values.
//!
//! Anything else fails the test, as does a record in a different file than the converted OVol keeps it in.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use ovol::io::Ovol;
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::VolumeName;
use ovol::models::records::car::{Car, Description};
use ovol::models::records::catalog::{CATALOG_ID, CarLine, Catalog};
use ovol::models::records::course::{Course, Physics};
use ovol::models::records::origin::Input;
use ovol::models::records::origin::Origin;
use ovol::models::records::spec::CarSpec;
use title_gt2::install::{CARDB_INPUT, INSTALL_ID, TOOL, VERSION};
use title_gt2::parts;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn path(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(default))
}

fn gt2(root: &Path) -> Volume {
    let o = Ovol::open(root).expect("OVol");
    o.volumes
        .into_iter()
        .find(|(n, _)| *n == VolumeName::Gt2)
        .map(|(_, v)| v)
        .expect("a GT2 volume")
}

/// Every item record of the volume (disc parts left out): key -> its content file.
fn keys(v: &Volume) -> BTreeMap<Key, String> {
    let files = v.index.files();
    let mut out = BTreeMap::new();
    for i in 0..v.index.len() {
        let r = v.index.row(i);
        let id = v.index.id(r.id);
        if id.starts_with("gt2-disc-") {
            continue;
        }
        let file = files.get(r.file as usize).map(|f| f.path.clone()).unwrap_or_default();
        out.insert(
            Key {
                id: id.to_string(),
                kind: r.kind,
                sub: r.sub,
            },
            file,
        );
    }
    out
}

fn get(v: &Volume, k: &Key) -> Option<Vec<u8>> {
    v.unpacked(k)?.ok()
}

fn dec<T: Codec>(b: &[u8], id: &str) -> Option<T> {
    decode_blocks::<T>(b, id).ok()
}

fn same<T: Codec>(a: &T, b: &T) -> bool {
    encode_blocks(a).ok() == encode_blocks(b).ok()
}

#[derive(Default)]
struct Tally {
    identical: usize,
    /// Accepted differences by name.
    accepted: BTreeMap<&'static str, usize>,
    differ: Vec<String>,
}

/// The first line where two values' pretty `Debug` text differs.
fn first_diff(a: &str, b: &str) -> String {
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let n = la.iter().zip(&lb).take_while(|(x, y)| x == y).count();
    // the nearest field name above it, for context
    let field = la[..n.min(la.len())]
        .iter()
        .rev()
        .map(|s| s.trim())
        .find(|s| s.ends_with(": [") || s.ends_with(": {") || s.ends_with(": Some("));
    format!(
        "line {n} (in {:?}): got {:?} want {:?}",
        field,
        la.get(n).map(|s| s.trim()),
        lb.get(n).map(|s| s.trim())
    )
}

/// `got` with the reference's description, spec, rows and paint names (what the installer fills where the
/// reference holds no data).
fn car_unfilled(got: &Car, want: &Car) -> Car {
    let mut g = got.clone();
    g.description = want.description.clone();
    g.spec = want.spec.clone();
    g.rows = want.rows.clone();
    // the paint names from `.carcolor` / `.cclatain` where the reference keeps the drawing's `paint N (code)`
    if g.visual.paints.len() == want.visual.paints.len() {
        for (p, w) in g.visual.paints.iter_mut().zip(&want.visual.paints) {
            p.name = w.name.clone();
        }
    }
    g
}

/// Why a car differs, if the difference is the accepted one: the game's own filled where the reference holds no data.
fn car_accepted(got: &Car, want: &Car) -> Option<&'static str> {
    let empty = same(&want.description, &Description::default())
        && same(&want.spec, &CarSpec::default())
        && want.rows.is_empty();
    let mut g = car_unfilled(got, want);
    if empty && same(&g, want) {
        return Some("filled from the car database and the name files (reference empty)");
    }
    (empty && garage_wheels(&mut g, want) && same(&g, want)).then_some(
        "filled from the car database and the name files (reference empty); GT2's garage wheels (RENDER.md 5 item 27)",
    )
}

/// Takes GT2's garage wheels back to what the reference holds, so the rest can be compared:
/// the wheel centers' and wheel instances' x (the menu x, the reference the stored x), the tread materials' faces
/// (single-sided, the reference two-sided), and the tires' black outsides (their own untextured `outside`
/// materials, meshes and parts, each after all the others). False when `got` does not have that shape.
fn garage_wheels(got: &mut Car, want: &Car) -> bool {
    use ovol::models::records::car::MeshSet;
    fn set(g: &mut MeshSet, w: &MeshSet) -> bool {
        let (nm, nx, np) = (w.materials.len(), w.meshes.len(), w.parts.len());
        let tail_ok = g.materials.len() >= nm
            && g.meshes.len() >= nx
            && g.parts.len() >= np
            && g.materials[nm..]
                .iter()
                .all(|m| m.name.ends_with(" outside") && m.texture.is_none())
            && g.meshes[nx..].iter().all(|m| m.name.ends_with(" outside"))
            && g.parts[np..]
                .iter()
                .all(|p| p.name.ends_with(" outside") && p.mesh as usize >= nx);
        if !tail_ok {
            return false;
        }
        g.materials.truncate(nm);
        g.meshes.truncate(nx);
        g.parts.truncate(np);
        for (gm, wm) in g.materials.iter_mut().zip(&w.materials) {
            if gm.name == wm.name && gm.name.contains(" tread") {
                gm.double_sided = wm.double_sided;
                gm.ps1_sort = wm.ps1_sort;
            }
        }
        for (gp, wp) in g.parts.iter_mut().zip(&w.parts) {
            if gp.name == wp.name && (gp.name.contains("tread") || gp.name == "hub") {
                gp.origin = wp.origin;
            }
        }
        true
    }
    if got.visual.wheels.len() != want.visual.wheels.len() {
        return false;
    }
    for (gw, ww) in got.visual.wheels.iter_mut().zip(&want.visual.wheels) {
        gw.centre = ww.centre;
    }
    if !set(&mut got.visual.body, &want.visual.body) {
        return false;
    }
    match (got.visual.night.as_mut(), want.visual.night.as_ref()) {
        (Some(g), Some(w)) => set(g, w),
        (None, None) => true,
        _ => false,
    }
}

/// Made by the installer's `tools` steps, found on one disc (not a layer), inputs by name only (no SHA-256).
fn made_here(o: &Origin, tools: &[(&str, u32)]) -> bool {
    o.made_by.len() == tools.len()
        && o.made_by
            .iter()
            .zip(tools)
            .all(|(s, (n, v))| s.tool.name == *n && s.tool.version == Some(*v))
        && o.found_on.len() == 1
        && !o.found_on[0].disc.starts_with("layer:")
        && o.inputs.iter().all(|i| i.sha.is_none())
}

fn origin_accepted(id: &str, got: &Origin, want: &Origin) -> Option<&'static str> {
    // the insert facts' step last (`assets/insert/gt2.yaml`, makers-2): the rest is judged as without it
    if got.made_by.len() > 1 && got.made_by.last().is_some_and(|s| s.tool.name == ovol::insert::TOOL) {
        let mut rest = got.clone();
        rest.made_by.pop();
        return origin_accepted(id, &rest, want).map(
            |_| "made by the installer, found on the disc, then the insert facts' step (assets/insert/gt2.yaml)",
        );
    }
    if id == INSTALL_ID {
        let names: Vec<&str> = got.inputs.iter().map(|i| i.name.as_str()).collect();
        return (made_here(got, &[(parts::TOOL, parts::VERSION), (TOOL, VERSION)])
            && names == ["SYSTEM.CNF", "vol/index.bin", "vol/directory.bin"])
        .then_some(
            "install origin: made by the installer's disc and item steps from the disc's identity files by name, \
                 found on the disc (the reference names its data folder's manifest)",
        );
    }
    if !made_here(got, &[(TOOL, VERSION)]) || got.inputs.len() < want.inputs.len() {
        return None;
    }
    let (head, extra) = got.inputs.split_at(want.inputs.len());
    // inputs by name; the SHA-256 is left to the disc parts' source entries
    let names_of = |v: &[Input]| v.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
    if names_of(head) != names_of(&want.inputs) {
        return None;
    }
    let names: Vec<&str> = extra.iter().map(|i| i.name.as_str()).collect();
    let car_tail = ["SCUS_944.88", "crstim.arc"];
    // a car: [the car database], [the string database], the `.carinfo` files, [the paint name files], then the tail
    let mut rest = names.as_slice();
    let mut took = |want: &str| match rest.split_first() {
        Some((f, r)) if *f == want => {
            rest = r;
            true
        }
        _ => false,
    };
    let db = took(CARDB_INPUT);
    took(title_gt2::names::STRINGS);
    let infos = title_gt2::names::CARINFO.iter().all(|(f, _)| took(f));
    if took(".carcolor") && !took(".cclatain") {
        return None;
    }
    if infos && rest == car_tail {
        return Some(if db {
            "made by the installer, found on the disc; inputs by name (SHA-256 left to the disc parts), then the car \
             database, the name files, the executable and crstim.arc"
        } else {
            "made by the installer, found on the disc; inputs by name (SHA-256 left to the disc parts), then the \
             name files, the executable and crstim.arc"
        });
    }
    course_origin(&names)
}

/// A course origin's extra inputs: the `.crsinfo`, the sky's `.bso` and `.bsp`, `crstim.arc`, then its map when it has
/// one.
fn course_origin(names: &[&str]) -> Option<&'static str> {
    match names {
        [crsinfo, bso, bsp, arc, map @ ..]
            if (map.is_empty() || (map.len() == 1 && map[0].starts_with("crsmap/") && map[0].ends_with(".tim.gz")))
                && crsinfo.ends_with(".crsinfo")
                && bso.starts_with("bgsobj/")
                && bso.ends_with(".bso")
                && bsp.strip_suffix(".bsp").is_some()
                && bsp.strip_suffix(".bsp") == bso.strip_suffix(".bso")
                && *arc == "crstim.arc" =>
        {
            Some(
                "made by the installer, found on the disc; inputs by name (SHA-256 left to the disc parts), then the \
                 .crsinfo, the sky's .bso and .bsp, crstim.arc and the course's map when it has one",
            )
        }
        _ => None,
    }
}

fn lower_course(mut c: Course) -> (Course, bool) {
    let l = c.id.to_ascii_lowercase();
    let cased = l != c.id;
    c.id = l;
    (c, cased)
}

fn lower_physics(mut p: Physics) -> (Physics, bool) {
    let l = p.id.to_ascii_lowercase();
    let cased = l != p.id;
    p.id = l;
    (p, cased)
}

/// Accepted: the same value, with bytes in the reference's older layout (fields added since it was made, or an
/// older kind version, read by today's types: `#[codec(added)]`).
const OLDER_LAYOUT: &str = "same value, the reference's older byte layout";

/// Compares one record; returns None when identical, Some(Ok(why)) when accepted, Some(Err(line)) otherwise.
fn compare(kind: Option<Kind>, id: &str, got: &[u8], want: &[u8]) -> Option<Result<&'static str, String>> {
    if got == want {
        return None;
    }
    let undecoded = || Err(format!("{kind:?}: differs (bytes), not decoded"));
    Some(match kind {
        Some(Kind::Car) => match (dec::<Car>(got, id), dec::<Car>(want, id)) {
            (Some(g), Some(w)) => {
                car_accepted(&g, &w).ok_or_else(|| {
                    // the first difference left after the accepted ones
                    let mut n = car_unfilled(&g, &w);
                    garage_wheels(&mut n, &w);
                    first_diff(&format!("{n:#?}"), &format!("{w:#?}"))
                })
            }
            _ => undecoded(),
        },
        Some(Kind::Origin) => match (dec::<Origin>(got, id), dec::<Origin>(want, id)) {
            (Some(g), Some(w)) => {
                origin_accepted(id, &g, &w).ok_or_else(|| first_diff(&format!("{g:#?}"), &format!("{w:#?}")))
            }
            _ => undecoded(),
        },
        Some(Kind::Course) => match (dec::<Course>(got, id), dec::<Course>(want, id)) {
            (Some(g), Some(w)) => {
                if same(&g, &w) {
                    return Some(Ok(OLDER_LAYOUT));
                }
                let (mut w, cased) = lower_course(w);
                if cased && same(&g, &w) {
                    return Some(Ok("ID case (the reference kept the stem's capitals)"));
                }
                // the display name from the .crsinfo, where the reference has none
                let named = w.names.is_empty() && !g.names.is_empty();
                if named {
                    w.names = g.names.clone();
                }
                if named && same(&g, &w) {
                    Ok("names from the .crsinfo (none in the reference); ID case where the reference kept capitals")
                } else {
                    Err(first_diff(&format!("{g:#?}"), &format!("{w:#?}")))
                }
            }
            _ => undecoded(),
        },
        Some(Kind::Physics) => match (dec::<Physics>(got, id), dec::<Physics>(want, id)) {
            (Some(g), Some(w)) => {
                if same(&g, &w) {
                    return Some(Ok(OLDER_LAYOUT));
                }
                let (w, cased) = lower_physics(w);
                if cased && same(&g, &w) {
                    Ok("ID case (the reference kept the stem's capitals)")
                } else {
                    Err(first_diff(&format!("{g:#?}"), &format!("{w:#?}")))
                }
            }
            _ => undecoded(),
        },
        _ => undecoded(),
    })
}

/// The catalog, line by line.
fn catalog(got: &Catalog, want: &Catalog, t: &mut Tally) {
    let wc: BTreeMap<String, CarLine> = want
        .cars
        .iter()
        .map(|l| (l.id.to_ascii_lowercase(), l.clone()))
        .collect();
    for l in &got.cars {
        let Some(mut w) = wc.get(&l.id).cloned() else {
            t.differ
                .push(format!("catalog car line {}: not in the reference", l.id));
            continue;
        };
        if same(l, &w) {
            t.identical += 1;
            continue;
        }
        w.id = w.id.to_ascii_lowercase();
        if w.source.region.is_none() {
            w.source.region = l.source.region;
        }
        let mut g = l.clone();
        let filled = !same(&g.description, &w.description) || g.power_w != w.power_w || g.mass_kg != w.mass_kg;
        if same(&g, &w) {
            *t.accepted
                .entry("catalog car line: region (unknown to the reference)")
                .or_default() += 1;
            continue;
        }
        // the filled values: taken from the reference, the rest must be equal
        g.description = w.description.clone();
        g.power_w = w.power_w;
        g.torque_nm = w.torque_nm;
        g.mass_kg = w.mass_kg;
        g.length_m = w.length_m;
        g.displacement_cc = w.displacement_cc;
        g.layout = w.layout;
        if filled && same(&g, &w) && same(&w.description, &Description::default()) {
            *t.accepted.entry("catalog car line: filled values, region").or_default() += 1;
        } else {
            t.differ.push(format!(
                "catalog car line {}: {}",
                l.id,
                first_diff(&format!("{l:#?}"), &format!("{w:#?}"))
            ));
        }
    }
    let wk: BTreeMap<String, _> = want
        .courses
        .iter()
        .map(|l| (l.id.to_ascii_lowercase(), l.clone()))
        .collect();
    for l in &got.courses {
        let Some(mut w) = wk.get(&l.id).cloned() else {
            t.differ
                .push(format!("catalog course line {}: not in the reference", l.id));
            continue;
        };
        if same(l, &w) {
            t.identical += 1;
            continue;
        }
        w.id = w.id.to_ascii_lowercase();
        if w.source.region.is_none() {
            w.source.region = l.source.region;
        }
        if same(l, &w) {
            *t.accepted.entry("catalog course line: ID case, region").or_default() += 1;
            continue;
        }
        // names, layout and reverse from the .crsinfo, where the reference has none
        if w.names.is_empty() && w.layout.is_none() && w.reverse_of.is_none() && !l.names.is_empty() {
            w.names = l.names.clone();
            w.layout = l.layout;
            w.reverse_of = l.reverse_of.clone();
        }
        if same(l, &w) {
            *t.accepted
                .entry("catalog course line: names, layout and reverse from the .crsinfo (none in the reference)")
                .or_default() += 1;
        } else {
            t.differ.push(format!(
                "catalog course line {}: {}",
                l.id,
                first_diff(&format!("{l:#?}"), &format!("{w:#?}"))
            ));
        }
    }
    let ids: BTreeSet<&str> = got
        .cars
        .iter()
        .map(|l| l.id.as_str())
        .chain(got.courses.iter().map(|l| l.id.as_str()))
        .collect();
    let missing: Vec<String> = want
        .cars
        .iter()
        .map(|l| l.id.to_ascii_lowercase())
        .chain(want.courses.iter().map(|l| l.id.to_ascii_lowercase()))
        .filter(|i| !ids.contains(i.as_str()))
        .collect();
    let aspec = missing.iter().filter(|i| i.ends_with("~aspec")).count();
    *t.accepted
        .entry("catalog: reference ~aspec lines (another disc)")
        .or_default() += aspec;
    for m in missing.iter().filter(|i| !i.ends_with("~aspec")) {
        t.differ.push(format!("catalog line {m}: only in the reference"));
    }
}

#[test]
#[ignore = "needs an installed GT2 OVol and a converted OVol"]
fn installed_items_match_the_converted_ovol() {
    let ours = gt2(&path("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2"));
    let refv = gt2(&path("GT2_OVOL", ".cache/gt-legacy/ovol-v2-1203b"));
    let (ok, rk) = (keys(&ours), keys(&refv));
    let mut by_kind: BTreeMap<String, Tally> = BTreeMap::new();
    let mut misplaced = Vec::new();
    let mut only_ours = Vec::new();
    for (k, file) in &ok {
        let kind = Kind::from_tag(k.kind);
        let name = kind.map_or_else(|| format!("tag {:08x}", k.kind), |k| format!("{k:?}"));
        let t = by_kind.entry(name).or_default();
        let Some(want_file) = rk.get(k) else {
            // the 2D art (`gt2-ui2d` and the course maps;`gt2-menu`) is newer than the reference
            let art = kind == Some(Kind::Ui2d)
                || (kind == Some(Kind::Origin) && [title_gt2::ui2d::ID, "gt2-menu"].contains(&k.id.as_str()));
            // GT2's classic race data (the tables, car rows and models, demos, event records and each course's
            // classic block) is newer than the reference too
            let classic = kind == Some(Kind::Gt2Classic)
                || (kind == Some(Kind::Origin) && k.id.starts_with(ovol::models::records::gt2_classic::TABLES_ID));
            if art {
                *t.accepted
                    .entry("2D art (D57, D58): newer than the reference")
                    .or_default() += 1;
            } else if classic {
                *t.accepted
                    .entry("GT2 classic race data (D61): newer than the reference")
                    .or_default() += 1;
            } else {
                only_ours.push(format!("{} {kind:?} {}", k.id, k.sub));
            }
            continue;
        };
        if want_file != file {
            misplaced.push(format!(
                "{} {kind:?} {}: in {file}, the reference's in {want_file}",
                k.id, k.sub
            ));
        }
        let (Some(g), Some(w)) = (get(&ours, k), get(&refv, k)) else {
            t.differ.push(format!("{} {kind:?} {}: unreadable", k.id, k.sub));
            continue;
        };
        if k.id == CATALOG_ID && kind == Some(Kind::Catalog) {
            match (dec::<Catalog>(&g, &k.id), dec::<Catalog>(&w, &k.id)) {
                (Some(g), Some(w)) => catalog(&g, &w, t),
                _ => t.differ.push("catalog: not decoded".into()),
            }
            continue;
        }
        match compare(kind, &k.id, &g, &w) {
            None => t.identical += 1,
            Some(Ok(why)) => *t.accepted.entry(why).or_default() += 1,
            Some(Err(line)) => t.differ.push(format!("{} {kind:?} {}: {line}", k.id, k.sub)),
        }
    }
    // what the reference holds that the install does not: ~aspec cars (another disc), items found on a layer (the
    // player's own content, not a disc); anything else is unexplained
    let from_layer = |id: &str| {
        let k = Key {
            id: id.to_string(),
            kind: Kind::Origin.tag(),
            sub: 0,
        };
        get(&refv, &k)
            .and_then(|b| dec::<Origin>(&b, id))
            .is_some_and(|o| !o.found_on.is_empty() && o.found_on.iter().all(|f| f.disc.starts_with("layer:")))
    };
    let mut only_ref: BTreeMap<String, usize> = BTreeMap::new();
    let mut only_ref_items: BTreeMap<String, &'static str> = BTreeMap::new();
    let mut unexplained = Vec::new();
    for k in rk.keys().filter(|k| !ok.contains_key(*k)) {
        let what = if k.id.ends_with("~aspec") {
            "~aspec (another disc)"
        } else if from_layer(&k.id) {
            "found on a layer, not a disc"
        } else {
            unexplained.push(format!(
                "{} {:?} {}: only in the reference",
                k.id,
                Kind::from_tag(k.kind),
                k.sub
            ));
            "unexplained"
        };
        *only_ref
            .entry(format!(
                "{what}: {}",
                Kind::from_tag(k.kind).map_or_else(String::new, |k| format!("{k:?}"))
            ))
            .or_default() += 1;
        if !k.id.ends_with("~aspec") {
            only_ref_items.insert(k.id.clone(), what);
        }
    }
    // their catalog lines are explained with them
    if let Some(t) = by_kind.get_mut("Catalog") {
        let before = t.differ.len();
        t.differ.retain(|l| {
            !only_ref_items
                .iter()
                .any(|(id, why)| *why != "unexplained" && *l == format!("catalog line {id}: only in the reference"))
        });
        let n = before - t.differ.len();
        if n > 0 {
            *t.accepted
                .entry("catalog: reference lines of items found on a layer")
                .or_default() += n;
        }
    }
    let files: BTreeSet<&String> = ok.values().collect();
    let mut out = format!(
        "installed: {} item records in {} files; reference: {} item records\n",
        ok.len(),
        files.len(),
        rk.len()
    );
    let mut bad = misplaced.len() + only_ours.len() + unexplained.len();
    let mut lines = Vec::new();
    for (k, t) in &by_kind {
        out += &format!("{k}: {} identical, {} differing", t.identical, t.differ.len());
        for (why, n) in &t.accepted {
            out += &format!(", {n} accepted: {why}");
        }
        out += "\n";
        bad += t.differ.len();
        lines.extend(t.differ.iter().cloned());
    }
    out += &format!("only in the reference: {only_ref:?}\n");
    out += &format!("items only in the reference (not ~aspec): {only_ref_items:?}\n");
    out += &format!(
        "only installed: {}; in another file than the reference's: {}\n",
        only_ours.len(),
        misplaced.len()
    );
    lines.extend(unexplained);
    lines.extend(only_ours);
    lines.extend(misplaced);
    if let Some(p) = std::env::var_os("GT2_REPORT") {
        std::fs::write(p, format!("{out}{}\n", lines.join("\n"))).expect("report");
    }
    println!("{out}{}", lines.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    assert_eq!(bad, 0, "{out}");
}

/// Every record of the installed OVol read through the typed read (kind and kind version checked;
/// `Volume::verify_records`, `Ovol::read_record`, `Ovol::read_each`): no errors.
#[test]
#[ignore = "needs an installed GT2 OVol"]
fn every_record_reads_typed() {
    use ovol::io::Ovol;
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    use ovol::models::records::RecordError;
    use ovol::models::records::car::Car;
    use ovol::models::records::catalog::{CATALOG_ID, Catalog};

    let root = std::env::var_os("GT2_INSTALLED").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".cache/gt-legacy/ovol/gt2")
    });
    let o = Ovol::open(&root).expect("OVol");
    assert!(o.incomplete.is_empty(), "install incomplete: {:?}", o.incomplete);
    let mut errors = Vec::new();
    let mut cars = 0;
    for (name, v) in &o.volumes {
        let (counts, bad) = v.verify_records();
        let line: Vec<String> = counts.iter().map(|(k, n)| format!("{} {n}", k.name())).collect();
        eprintln!("{}: {}; {} errors", name.dir(), line.join(", "), bad.len());
        errors.extend(bad.into_iter().map(|(k, e)| format!("{} {k:?}: {e}", name.dir())));
        for i in 0..v.index.len() {
            let r = v.index.row(i);
            if r.kind == Kind::Car.tag() {
                let key = v.index.entry(&r).key;
                cars += 1;
                if let Some(Err(e)) = o.read_record::<Car>(&key) {
                    errors.push(format!("OVol {}: {e}", key.id));
                }
            }
        }
    }
    let ck = Key {
        id: CATALOG_ID.into(),
        kind: Kind::Catalog.tag(),
        sub: 0,
    };
    let each = o.read_each::<Catalog>(&ck);
    assert!(!each.is_empty(), "no catalog");
    for (name, c) in &each {
        if let Err(e) = c {
            errors.push(format!("{} catalog: {e}", name.dir()));
        }
    }
    assert!(
        matches!(o.read_record::<Catalog>(&ck), Some(Err(RecordError::PerVolume { .. }))),
        "the catalog is per volume"
    );
    eprintln!(
        "{cars} cars through Ovol::read_record, {} catalogs through Ovol::read_each",
        each.len()
    );
    assert!(
        errors.is_empty(),
        "{} typed read errors, first: {:?}",
        errors.len(),
        errors.iter().take(10).collect::<Vec<_>>()
    );
}

/// GT2's stock wheels in the installed car records, with the
/// disc image (`GT2_DISC`, read only) as the reference:
///
/// * every `DbCar` row's wheel (`part_wheel` -> `DbWheel`) has id 0, so the race's set-up word 0 has no wheel key
///   past the variant bits and resident `800614F8` loads no `/carwheel` TIM (`(id & ~0x1F00) == 0`): the hub is the
///   car's own bitmap corner under the paint's sub-palette 0, the tread the paint's sub-palette 0 color 0
///   (`80028D88` -> `8006146C`, before the course's light row shading);
/// * every installed car's tread and hub ranges draw band 0 (sub-palette 0); per paint, the tread texel is that
///   color and every hub vertex's texel the bitmap corner's texel under sub-palette 0, read from the `.cdp` (the
///   tread's untextured `outside` ranges, the tire seen from outside in black, have no texture).
#[test]
#[ignore = "needs an installed GT2 OVol and the GT2 disc image"]
fn stock_wheels_are_the_cars_own() {
    use title_disc::disc::DiscFiles;
    use title_disc::image::Image;
    use ovol::models::records::car::MeshSet;
    use ovol::models::records::mesh::Indices;
    use ovol::models::records::texture::{Pixels, TexSet};
    use title_gt2::draw::cdp;
    use title_gt2::vol::Gt2Disc;

    let disc = std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image");
    let img = Image::open(&disc).expect("disc image");
    let gt2d = Gt2Disc::open(&img).expect("GT2.VOL");

    // the car database: every car row's wheel id
    let db = title_gt2::rows::gunzip(&gt2d.file(title_gt2::rows::CARDB).expect("car database")).expect("gzip");
    let blocks = title_gt2::rows::gtdt(&db).expect("GTDT");
    let (wheels, cars) = (blocks[29], blocks[30]);
    let (mut rows, mut stock) = (0usize, 0usize);
    for c in cars.chunks_exact(72) {
        rows += 1;
        let w = usize::from(u16::from_le_bytes([c[56], c[57]]));
        let id = wheels
            .get(w * 8..w * 8 + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if id == Some(0) {
            stock += 1;
        }
    }
    let tims = gt2d.paths().iter().filter(|p| p.starts_with("carwheel/")).count();
    eprintln!("car database: {rows} car rows, {stock} with wheel id 0; {tims} /carwheel TIMs on the disc");
    assert_eq!(rows, stock, "a car row with a wheel id (a /carwheel TIM in the race)");

    // the installed records against the .cdp files
    let root = path("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2");
    let o = Ovol::open(&root).expect("OVol");
    let v = gt2(&root);
    let tread_rgb = |c: u16| {
        [
            ((c & 31) << 3) as u8,
            ((c >> 5 & 31) << 3) as u8,
            ((c >> 10 & 31) << 3) as u8,
        ]
    };
    let (mut n, mut ok, mut sets) = (0usize, 0usize, 0usize);
    let mut bad: Vec<String> = Vec::new();
    for i in 0..v.index.len() {
        let r = v.index.row(i);
        if r.kind != Kind::Car.tag() {
            continue;
        }
        let key = v.index.entry(&r).key;
        let id = key.id.clone();
        n += 1;
        let car: Car = match o.read_record(&key) {
            Some(Ok(c)) => c,
            other => {
                bad.push(format!("{id}: car {:?}", other.map(|x| x.err())));
                continue;
            }
        };
        let tk = Key {
            id: id.clone(),
            kind: Kind::TexSet.tag(),
            sub: 0,
        };
        let Some(Ok(tex)) = o.read_record::<TexSet>(&tk) else {
            bad.push(format!("{id}: no texture set"));
            continue;
        };
        let code = id.trim_start_matches("gt2-");
        let mut errs = Vec::new();
        let sets_of: [(Option<&MeshSet>, &str); 2] =
            [(Some(&car.visual.body), "cdp"), (car.visual.night.as_ref(), "cnp")];
        for (set, ext) in sets_of {
            let Some(set) = set else { continue };
            let file = gt2d
                .file(&format!("carobj/{code}.{ext}.gz"))
                .and_then(|g| title_gt2::rows::gunzip(&g).ok())
                .and_then(|d| cdp::parse(&d).ok());
            let Some(t) = file else {
                errs.push(format!("no {ext}"));
                continue;
            };
            sets += 1;
            let (mut treads, mut hubs) = (0, 0);
            for m in &set.meshes {
                let (tread, hub) = (m.name.contains(" tread lod"), m.name.ends_with(" hub"));
                if !tread && !hub {
                    continue;
                }
                // the tire seen from outside: untextured black
                if m.name.ends_with(" outside") {
                    use ovol::models::records::mesh::Colors;
                    let black = match &m.colors {
                        Some(Colors::U8(c)) => !c.is_empty() && c.iter().all(|c| *c == [0, 0, 0, 255]),
                        Some(Colors::F32(c)) => !c.is_empty() && c.iter().all(|c| *c == [0.0, 0.0, 0.0, 1.0]),
                        None => false,
                    };
                    let untextured = m.ranges.iter().all(|r| {
                        set.materials
                            .get(r.material as usize)
                            .is_some_and(|x| x.texture.is_none() && x.variants.is_empty())
                    });
                    if !(black && untextured) {
                        errs.push(format!("{}: not untextured black", m.name));
                    }
                    continue;
                }
                let Some(uvs) = &m.uvs else {
                    errs.push(format!("{}: no uvs", m.name));
                    continue;
                };
                let idx: Vec<u32> = match &m.indices {
                    Indices::U16(x) => x.iter().map(|&i| u32::from(i)).collect(),
                    Indices::U32(x) => x.clone(),
                };
                for dr in &m.ranges {
                    if dr.band != 0 {
                        errs.push(format!("{}: band {}", m.name, dr.band));
                    }
                    let Some(mat) = set.materials.get(dr.material as usize) else {
                        errs.push(format!("{}: material {}", m.name, dr.material));
                        continue;
                    };
                    let refs: Vec<_> = if mat.variants.is_empty() {
                        mat.texture.iter().copied().collect()
                    } else {
                        mat.variants.clone()
                    };
                    for (paint, tr) in refs.iter().enumerate() {
                        let Some(tx) = tex.textures.get(tr.texture as usize) else {
                            errs.push(format!("{}: texture {}", m.name, tr.texture));
                            continue;
                        };
                        let Pixels::Palette {
                            bits,
                            indices,
                            palettes,
                        } = &tx.pixels
                        else {
                            errs.push(format!("{}: not a palette texture", m.name));
                            continue;
                        };
                        let stride = (tx.width as usize * usize::from(*bits)).div_ceil(8);
                        let texel = |uv: [f32; 2]| -> Option<[u8; 4]> {
                            let x = ((uv[0] * tx.width as f32) as usize).min(tx.width as usize - 1);
                            let y = ((uv[1] * tx.height as f32) as usize).min(tx.height as usize - 1);
                            let b = *indices.get(y * stride + if *bits == 8 { x } else { x / 2 })?;
                            let i = if *bits == 8 { b } else { b >> ((x & 1) * 4) & 15 };
                            palettes
                                .get(usize::from(tr.palette) + usize::from(dr.band))?
                                .get(usize::from(i))
                                .copied()
                        };
                        let Some(p) = t.paints.get(paint) else {
                            errs.push(format!("{}: paint {paint} not in the {ext}", m.name));
                            continue;
                        };
                        let tris = &idx[dr.first as usize..(dr.first + dr.count) as usize];
                        for &vi in tris {
                            let uv = uvs[vi as usize];
                            let got = texel(uv);
                            let want = if tread {
                                let c = tread_rgb(p.colors[0][0]);
                                [c[0], c[1], c[2], 255]
                            } else {
                                let x = ((uv[0] * tx.width as f32) as usize).min(47);
                                let y = ((uv[1] * tx.height as f32) as usize).min(47);
                                cdp::rgba(p.colors[0][usize::from(t.pixels[y * cdp::WIDTH + x])])
                            };
                            if got != Some(want) {
                                errs.push(format!(
                                    "{} paint {paint}: texel {got:?}, the {ext} gives {want:?}",
                                    m.name
                                ));
                                break;
                            }
                        }
                    }
                }
                if tread {
                    treads += 1;
                } else {
                    hubs += 1;
                }
            }
            if treads == 0 || hubs == 0 {
                errs.push(format!("{ext}: {treads} tread meshes, {hubs} hub meshes"));
            }
        }
        if errs.is_empty() {
            ok += 1;
        } else {
            bad.push(format!(
                "{id}: {}",
                errs.iter().take(3).cloned().collect::<Vec<_>>().join("; ")
            ));
        }
    }
    eprintln!(
        "{n} cars, {ok} with the game's stock tread color and own hub in every paint ({sets} mesh sets); {} not",
        bad.len()
    );
    assert!(n > 0 && bad.is_empty(), "{:?}", bad.iter().take(10).collect::<Vec<_>>());
}
