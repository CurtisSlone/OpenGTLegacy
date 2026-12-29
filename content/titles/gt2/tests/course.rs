//! GT2's courses built straight from the disc, compared with a converted OVol per record kind.
//!
//! `cargo test -p title-gt2 --test course -- --ignored --nocapture`. `GT2_DISC` (the disc image), `GT2_OVOL` (the
//! converted OVol, default `~/.cache/gt-legacy/ovol-v2-1203b`), `GT2_COURSES` (comma-separated stems), `GT2_REPORT`
//! (a file for the full report).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::{Cell, Course, Physics};
use ovol::models::records::material::Material;
use ovol::models::records::texture::{Pixels, TexRef, TexSet};
use title_gt2::course;
use title_gt2::vol::Gt2Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn disc_path() -> PathBuf {
    std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image")
}

fn ovol_path() -> PathBuf {
    std::env::var_os("GT2_OVOL")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/ovol-v2-1203b"))
}

fn record<T: Codec>(o: &Ovol, id: &str, kind: Kind, sub: u32) -> Option<T> {
    let k = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub,
    };
    let u = o.unpacked(&k)?.ok()?;
    decode_blocks::<T>(&u, id).ok()
}

/// The first line where two records' pretty `Debug` text differs, with the lines that open a field above it.
fn first_diff(a: &str, b: &str) -> String {
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let n = la.iter().zip(&lb).take_while(|(x, y)| x == y).count();
    let mut path = Vec::new();
    let mut depth = usize::MAX;
    for l in la[..n].iter().rev() {
        let d = l.len() - l.trim_start().len();
        if d < depth && l.trim_end().ends_with(['{', '[', '(']) {
            path.push(l.trim().to_string());
            depth = d;
        }
    }
    path.reverse();
    format!(
        "line {n}: {} | got {:?} want {:?}",
        path.join(" "),
        la.get(n).map(|s| s.trim()),
        lb.get(n).map(|s| s.trim())
    )
}

/// The oracle's GT2 ids of `kind`.
fn oracle_ids(o: &Ovol, kind: Kind) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (_, v) in &o.volumes {
        for i in 0..v.index.len() {
            let r = v.index.row(i);
            let id = v.index.id(r.id);
            if r.kind == kind.tag() && id.starts_with("gt2-") {
                out.insert(id.to_string());
            }
        }
    }
    out
}

#[derive(Default)]
struct Tally {
    same: usize,
    /// Identical once the OVol record's ID is lowercased (its key was, its body kept the disc's capitals).
    id_case: usize,
    differ: usize,
    failed: usize,
    lines: Vec<String>,
}

impl Tally {
    /// Compares `got` with the OVol's record; `id` reaches the record's ID (lowercased on the OVol's side when only
    /// its case differs).
    fn compare<T: Codec + std::fmt::Debug>(
        &mut self,
        stem: &str,
        got: Result<T, String>,
        want: Option<T>,
        id: impl Fn(&mut T) -> Option<&mut String>,
    ) {
        match (got, want) {
            (Err(e), _) => {
                self.failed += 1;
                self.lines.push(format!("{stem}: {e}"));
            }
            (_, None) => {
                self.failed += 1;
                self.lines.push(format!("{stem}: not in the OVol"));
            }
            (Ok(g), Some(mut w)) => {
                let mut cased = false;
                if let Some(i) = id(&mut w) {
                    let lower = i.to_ascii_lowercase();
                    cased = *i != lower;
                    *i = lower;
                }
                if encode_blocks(&g).ok() == encode_blocks(&w).ok() {
                    if cased {
                        self.id_case += 1;
                    } else {
                        self.same += 1;
                    }
                } else {
                    self.differ += 1;
                    self.lines.push(format!(
                        "{stem}: {}",
                        first_diff(&format!("{g:#?}"), &format!("{w:#?}"))
                    ));
                }
            }
        }
    }
    fn head(&self, kind: &str) -> String {
        format!(
            "{kind}: {} identical, {} identical but for the OVol's ID case, {} differing, {} failed\n",
            self.same, self.id_case, self.differ, self.failed
        )
    }
}

/// The RGBA texels `r` names in `set` (empty when it names nothing there).
fn texels(set: &TexSet, r: TexRef) -> Vec<u8> {
    let Some(t) = set.textures.get(r.texture as usize) else {
        return Vec::new();
    };
    match &t.pixels {
        Pixels::Rgba8(p) => p.clone(),
        Pixels::Palette {
            bits,
            indices,
            palettes,
        } => {
            let Some(pal) = palettes.get(usize::from(r.palette)) else {
                return Vec::new();
            };
            let stride = (t.width as usize * usize::from(*bits)).div_ceil(8);
            let mut out = Vec::with_capacity((t.width * t.height * 4) as usize);
            for y in 0..t.height as usize {
                for x in 0..t.width as usize {
                    let b = indices[y * stride + x * usize::from(*bits) / 8];
                    let i = if *bits == 8 { b } else { (b >> ((x & 1) * 4)) & 15 };
                    out.extend(pal.get(usize::from(i)).copied().unwrap_or([0; 4]));
                }
            }
            out
        }
        Pixels::Bc { .. } => Vec::new(),
    }
}

/// A material with its texture reference set aside: (the rest, the texels it names in `set`).
fn split_material(m: &Material, set: &TexSet) -> (Material, Option<Vec<u8>>) {
    let mut rest = m.clone();
    let tex = rest.texture.take().map(|r| texels(set, r));
    (rest, tex)
}

#[test]
#[ignore = "needs a GT2 disc image and a converted OVol"]
fn courses_match_the_converted_ovol() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let o = Ovol::open(&ovol_path()).expect("OVol");
    let only: Option<Vec<String>> = std::env::var("GT2_COURSES")
        .ok()
        .map(|s| s.split(',').map(str::to_string).collect());
    let stems: Vec<String> = course::stems(&gt2)
        .into_iter()
        .filter(|c| only.as_ref().is_none_or(|o| o.contains(c)))
        .collect();
    let mut kinds: BTreeMap<&str, Tally> = BTreeMap::new();
    for stem in &stems {
        let id = course::id(stem);
        let tro = course::tro(&gt2, stem).map_err(|e| e.0);
        let phys = tro
            .as_ref()
            .map(|t| course::physics::physics(&id, t))
            .map_err(Clone::clone);
        kinds
            .entry("physics")
            .or_default()
            .compare(stem, phys, record::<Physics>(&o, &id, Kind::Physics, 0), |p| {
                Some(&mut p.id)
            });
        let Ok(t) = &tro else { continue };
        let view = course::view::view(t);
        let route = course::cells::split(t, &view);
        let head = record::<Course>(&o, &id, Kind::Course, 0);
        kinds.entry("course cell infos").or_default().compare(
            stem,
            Ok(route.infos.clone()),
            head.as_ref().map(|h| h.cells.clone()),
            |_| None,
        );
        kinds.entry("course length").or_default().compare(
            stem,
            Ok(Some(route.length_m)),
            head.as_ref().map(|h| h.length_m),
            |_| None,
        );
        kinds.entry("course shared meshes").or_default().compare(
            stem,
            Ok(route.shared.clone()),
            head.as_ref().map(|h| h.shared.clone()),
            |_| None,
        );
        // The view's materials and the pages they draw with: each material as the OVol's head holds it (its
        // first ones), its texture compared texel by texel (where the page sits in the set waits for the groups).
        let trp = course::file(&gt2, stem, "trp")
            .and_then(|d| course::tex::Vram::of_trp(&d))
            .map_err(|e| e.0);
        let tex = record::<TexSet>(&o, &id, Kind::TexSet, 0);
        match (&trp, &head, &tex) {
            (Ok(vram), Some(h), Some(want_set)) => {
                let images = course::head::view_images(vram, &view);
                let (textures, map) = course::tex::textures(&images);
                let got_set = TexSet { textures };
                let t = kinds.entry("course view materials").or_default();
                for (k, m) in view.materials.iter().enumerate() {
                    let got = split_material(&course::head::material(m, &map), &got_set);
                    let want = h.materials.get(k).map(|w| split_material(w, want_set));
                    let same = want.as_ref().is_some_and(|w| w.0 == got.0 && w.1 == got.1);
                    if same {
                        t.same += 1;
                    } else {
                        t.differ += 1;
                        let why = match &want {
                            None => "not in the OVol".to_string(),
                            Some(w) if w.0 != got.0 => first_diff(&format!("{:#?}", got.0), &format!("{:#?}", w.0)),
                            Some(_) => "texels differ".to_string(),
                        };
                        t.lines.push(format!("{stem} material {k}: {why}"));
                    }
                }
            }
            (Err(e), _, _) => {
                kinds
                    .entry("course view materials")
                    .or_default()
                    .compare::<Course>(stem, Err(e.clone()), None, |_| None)
            }
            _ => kinds.entry("course view materials").or_default().compare::<Course>(
                stem,
                Err("no head or texture set in the OVol".into()),
                None,
                |_| None,
            ),
        }
        // The whole head and texture set (step 4), with its parts reported on their own.
        match course::head::build(&gt2, stem) {
            Ok(d) => {
                if let Some(h) = &head {
                    for (k, g) in d.course.resident.iter().enumerate() {
                        kinds.entry("course resident groups").or_default().compare(
                            &format!("{stem} {}", g.name),
                            Ok(g.clone()),
                            h.resident.get(k).cloned(),
                            |_| None,
                        );
                    }
                    kinds.entry("course scenes").or_default().compare(
                        stem,
                        Ok(d.course.scene.clone()),
                        Some(h.scene.clone()),
                        |_| None,
                    );
                    kinds.entry("course materials").or_default().compare(
                        stem,
                        Ok(d.course.materials.clone()),
                        Some(h.materials.clone()),
                        |_| None,
                    );
                }
                kinds
                    .entry("course heads")
                    .or_default()
                    .compare(stem, Ok(d.course), head.clone(), |c| Some(&mut c.id));
                kinds
                    .entry("texture sets")
                    .or_default()
                    .compare(stem, Ok(d.textures), tex.clone(), |_| None);
            }
            Err(e) => {
                kinds
                    .entry("course heads")
                    .or_default()
                    .compare::<Course>(stem, Err(e.0.clone()), None, |_| None);
                kinds
                    .entry("texture sets")
                    .or_default()
                    .compare::<TexSet>(stem, Err(e.0), None, |_| None);
            }
        }
        let n = route.cells.len() as u32;
        for c in route.cells {
            let want = record::<Cell>(&o, &id, Kind::Cell, c.index);
            kinds
                .entry("cells")
                .or_default()
                .compare(&format!("{stem} cell {}", c.index), Ok(c), want, |_| None);
        }
        if record::<Cell>(&o, &id, Kind::Cell, n).is_some() {
            kinds.entry("cells").or_default().compare::<Cell>(
                &format!("{stem} cell {n}"),
                Err("the OVol has more cells".into()),
                None,
                |_| None,
            );
        }
    }
    let built: BTreeSet<String> = stems.iter().map(|s| course::id(s)).collect();
    let not_built: Vec<String> = oracle_ids(&o, Kind::Physics).difference(&built).cloned().collect();
    let mut head = format!("courses: {} on the disc\n", stems.len());
    let mut report = String::new();
    for (k, t) in &kinds {
        head += &t.head(k);
        for l in &t.lines {
            report += &format!("{k} {l}\n");
        }
    }
    if only.is_none() {
        head += &format!("in the OVol, not built: {not_built:?}\n");
    }
    if let Some(p) = std::env::var_os("GT2_REPORT") {
        std::fs::write(p, format!("{head}{report}")).expect("report");
    }
    print!("{head}{}", report.lines().take(40).collect::<Vec<_>>().join("\n"));
    println!();
    let bad: usize = kinds.values().map(|t| t.differ + t.failed).sum();
    assert_eq!(bad, 0, "{head}");
}
