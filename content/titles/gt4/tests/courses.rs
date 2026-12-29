//! GT4's course records built from the disc image, compared with the converted OVol (run with `--ignored`; needs the
//! player's disc and the OVol, both read only):
//!
//! * `GT4_DISC`: the disc image (the NTSC-U image);
//! * `GT4_REF`: the converted OVol's `gt4` volume (default `~/.cache/gt-legacy/ovol-v2-1203b/gt4`);
//! * `GT4_COURSES`: only these course names (comma separated); `GT4_SHOW`: differing courses shown per part
//!   (default 3).
//!
//! Each course's records are compared part by part in their encoded form: the `Course` head (length, cells,
//! materials, shared meshes, resident groups, levels, the rest), the `Physics` (road, walls, sections, timing, grid,
//! AI lines, surfaces, the rest), every `Cell`, the `TexSet` and the `Origin`. A part is identical, accepted (it
//! differs from the reference by design; the reasons are listed in [`accepted`]) or differing; the test fails on
//! any differing part or any course not built.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::{Cell, Course, Physics};
use ovol::models::records::origin::Origin;
use ovol::models::records::texture::TexSet;
use title_gt4::course;
use title_gt4::install;
use title_gt4::vol::Gt4Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image")
}

fn reference() -> Volume {
    let p = std::env::var_os("GT4_REF").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".cache/gt-legacy/ovol-v2-1203b/gt4")
    });
    Volume::open(&p).expect("reference volume")
}

fn record<T: Codec>(v: &Volume, id: &str, kind: Kind, sub: u32) -> Option<T> {
    let k = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub,
    };
    let u = v.unpacked(&k)?.ok()?;
    decode_blocks::<T>(&u, id).ok()
}

fn enc<T: Codec>(v: &T) -> Vec<u8> {
    encode_blocks(v).unwrap_or_default()
}

/// The first line where two pretty `Debug` texts differ, with the field path above it.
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

/// How a part compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    Identical,
    Accepted,
    Differs,
}

/// The accepted differences, by part: (part, reason).
fn accepted() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "origin",
            "made by `ovol-install gt4data` 1 (the converted OVol: the legacy adapter), inputs by name with no SHA-256 \
             (user, 2026-12-04), the course file and its `.ad` only",
        ),
        (
            "course.materials (look)",
            "the course look's scenes (backdrop, after-cars set, billboards; D52) add materials after the reference's",
        ),
    ]
}

/// A part's first difference, made on demand.
type Diff<'a> = Box<dyn Fn() -> String + 'a>;
/// A compared part: (name, identical, accepted when it differs, its first difference).
type Part<'a> = (String, bool, bool, Diff<'a>);

/// Whether `got` encodes as `want` does, and the first differing line of their `Debug` texts (made on demand).
fn part<'a, T: Codec + std::fmt::Debug>(got: &'a T, want: &'a T) -> (bool, Diff<'a>) {
    let eq = enc(got) == enc(want);
    (
        eq,
        Box::new(move || first_diff(&format!("{got:#?}"), &format!("{want:#?}"))),
    )
}

#[test]
#[ignore = "needs a GT4 disc image and the converted OVol"]
fn course_records_match_the_reference() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let refv = reference();
    let disc = title_gt4::parts::identity(&gt4).expect("identity");
    let only: Option<Vec<String>> = std::env::var("GT4_COURSES")
        .ok()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    let show: usize = std::env::var("GT4_SHOW").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let mut counts: BTreeMap<(String, Outcome), usize> = BTreeMap::new();
    let mut shown: BTreeMap<String, usize> = BTreeMap::new();
    let mut failed = 0usize;
    let mut n = 0usize;
    // per (owner, kind, tag): (lines, sets, sets with lines)
    let mut sectors: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut sub_courses = 0usize;
    for name in course::names(&gt4) {
        if only.as_ref().is_some_and(|o| !o.contains(&name)) {
            continue;
        }
        n += 1;
        let id = course::course_id(&name);
        let built = match course::from_disc(&gt4, &name) {
            Ok(b) => b,
            Err(e) => {
                println!("E\t{name}\t{}", e.0);
                failed += 1;
                continue;
            }
        };
        let origin = install::course_origin(&gt4, &disc, &name);
        let (Some(rc), Some(rp), Some(rt), Some(ro)) = (
            record::<Course>(&refv, &id, Kind::Course, 0),
            record::<Physics>(&refv, &id, Kind::Physics, 0),
            record::<TexSet>(&refv, &id, Kind::TexSet, 0),
            record::<Origin>(&refv, &id, Kind::Origin, 0),
        ) else {
            println!("E\t{name}\treference has no course, physics, texset or origin");
            failed += 1;
            continue;
        };
        let (c, p) = (&built.course, &built.physics);
        let mut c_rest = c.clone();
        let mut w_rest = rc.clone();
        for x in [&mut c_rest, &mut w_rest] {
            x.cells.clear();
            x.materials.clear();
            x.shared.clear();
            x.resident.clear();
            // the look is new since the reference
            x.look = None;
            // the shade levels are new since the reference
            x.sky_light = None;
        }
        // the course look's own scenes (backdrop, after-cars set, billboards) come after the reference's
        // materials and as resident groups of their own: the reference's part must be as it was
        let own_mats = c.materials[..rc.materials.len().min(c.materials.len())].to_vec();
        let own_groups: Vec<_> = c
            .resident
            .iter()
            .filter(|g| !matches!(g.name.as_str(), "backdrop" | "after-cars" | "billboards"))
            .cloned()
            .collect();
        let mut p_rest = p.clone();
        let mut q_rest = rp.clone();
        for x in [&mut p_rest, &mut q_rest] {
            x.road_points.clear();
            x.road_tris.clear();
            x.road_surface.clear();
            x.road_flags.clear();
            x.road_section.clear();
            x.walls.clear();
            x.sections.clear();
            x.timing.clear();
            x.grid.clear();
            x.ai_lines.clear();
            x.surfaces = None;
            x.ai_file = None;
            x.sector_sets.clear();
            x.road_shade.clear();
        }
        // sector sets (new since the reference, which reads them as empty): set 0 of the course's own is the
        // timing's splits (inside the lap, ascending, once each)
        assert!(rp.sector_sets.is_empty(), "{name}: the reference has sector sets");
        let mut split0: Vec<f64> = p
            .sector_sets
            .iter()
            .find(|s| s.section.is_none() && s.tag == [0, 0])
            .map(|s| {
                s.lines
                    .iter()
                    .map(|l| l.dist_m)
                    .filter(|d| *d > 0.0 && *d < p.length_m)
                    .collect()
            })
            .unwrap_or_default();
        split0.sort_by(f64::total_cmp);
        split0.dedup();
        let timed: Vec<f64> = p.timing.iter().filter(|t| t.kind == 1).map(|t| t.dist_m).collect();
        assert!(
            timed.starts_with(&split0) && timed.len() <= split0.len() + 1,
            "{name}: set 0 is not the splits"
        );
        if p.sector_sets.iter().any(|s| s.section.is_some()) {
            sub_courses += 1;
        }
        for s in &p.sector_sets {
            let k = format!(
                "{} {:?} {:?}",
                if s.section.is_some() { "sub-course" } else { "course" },
                s.kind,
                s.tag
            );
            let e = sectors.entry(k).or_default();
            e.0 += s.lines.len();
            e.1 += 1;
            e.2 += usize::from(!s.lines.is_empty());
        }
        let road = |x: &Physics| {
            (
                x.unit_m.to_bits(),
                x.road_points.clone(),
                x.road_tris.clone(),
                x.road_surface.clone(),
                x.road_flags.clone(),
                x.road_section.clone(),
            )
        };
        let mut parts: Vec<Part> = Vec::new();
        macro_rules! add {
            ($name:expr, $part:expr, $accept:expr $(,)?) => {{
                let (eq, d) = $part;
                parts.push(($name.to_string(), eq, $accept, d));
            }};
        }
        add!("course.cells", part(&c.cells, &rc.cells), false);
        add!("course.materials", part(&own_mats, &rc.materials), false);
        add!(
            "course.materials (look)",
            (c.materials.len() == rc.materials.len(), Box::new(String::new)),
            true
        );
        add!("course.shared", part(&c.shared, &rc.shared), false);
        add!("course.resident", part(&own_groups, &rc.resident), false);
        add!("course.rest", part(&c_rest, &w_rest), false);
        let (rg, rw) = (road(p), road(&rp));
        let road_eq = rg == rw;
        add!(
            "physics.road",
            (
                road_eq,
                Box::new(move || format!(
                    "points {} / {}, tris {} / {}",
                    rg.1.len(),
                    rw.1.len(),
                    rg.2.len(),
                    rw.2.len()
                ))
            ),
            false
        );
        add!("physics.walls", part(&p.walls, &rp.walls), false);
        add!("physics.sections", part(&p.sections, &rp.sections), false);
        add!("physics.timing", part(&p.timing, &rp.timing), false);
        add!("physics.grid", part(&p.grid, &rp.grid), false);
        add!("physics.ai_lines", part(&p.ai_lines, &rp.ai_lines), false);
        add!("physics.surfaces", part(&p.surfaces, &rp.surfaces), false);
        // the `.ad` by reference: the same file (SHA-256) at the same input number (1, after the course file)
        add!("physics.ai_file", part(&p.ai_file, &rp.ai_file), false);
        add!("physics.rest", part(&p_rest, &q_rest), false);
        // cells: every reference cell against the game's own
        let ncells = rc.cells.len().max(built.cells.len());
        let mut cells_eq = true;
        let mut first_cell = String::new();
        for k in 0..ncells {
            let want = record::<Cell>(&refv, &id, Kind::Cell, k as u32);
            let got = built.cells.get(k);
            let eq = match (&want, got) {
                (Some(w), Some(g)) => enc(w) == enc(g),
                _ => false,
            };
            if !eq && first_cell.is_empty() {
                first_cell = match (&want, got) {
                    (Some(w), Some(g)) => format!("cell {k}: {}", first_diff(&format!("{g:#?}"), &format!("{w:#?}"))),
                    _ => format!("cell {k}: present {} / {}", got.is_some(), want.is_some()),
                };
            }
            cells_eq &= eq;
        }
        add!("cells", (cells_eq, Box::new(move || first_cell.clone())), false);
        let t = &built.textures;
        add!(
            "texset",
            (
                enc(t) == enc(&rt),
                Box::new(move || {
                    let names = |t: &TexSet| {
                        t.textures
                            .iter()
                            .map(|x| format!("{} {}x{} {}", x.name, x.width, x.height, x.mips))
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    let (a, b) = (names(t), names(&rt));
                    if a == b {
                        first_diff(&format!("{t:#?}"), &format!("{rt:#?}"))
                    } else {
                        first_diff(&a, &b)
                    }
                }),
            ),
            false,
        );
        let origin_ok = origin.found_on.first().map(|f| &f.code) == ro.found_on.first().map(|f| &f.code)
            && origin.inputs.iter().all(|i| {
                ro.inputs
                    .iter()
                    .any(|r| r.name.ends_with(&i.name) || i.name.ends_with(&r.name))
            });
        add!(
            "origin",
            (
                enc(&origin) == enc(&ro),
                Box::new(move || first_diff(&format!("{origin:#?}"), &format!("{ro:#?}")))
            ),
            origin_ok
        );
        for (pn, eq, accept, d) in &parts {
            let o = if *eq {
                Outcome::Identical
            } else if *accept {
                Outcome::Accepted
            } else {
                Outcome::Differs
            };
            *counts.entry((pn.clone(), o)).or_default() += 1;
            if o == Outcome::Differs {
                let s = shown.entry(pn.clone()).or_default();
                if *s < show {
                    *s += 1;
                    println!("D\t{name}\t{pn}\t{}", d());
                }
            }
        }
    }
    for ((k, o), v) in &counts {
        println!("C\t{k}\t{o:?}\t{v}");
    }
    for (p, why) in accepted() {
        println!("A\t{p}\t{why}");
    }
    for (k, (lines, sets, with)) in &sectors {
        println!("S\t{k}\t{lines} lines\t{sets} sets\t{with} with lines");
    }
    println!("{sub_courses} courses with sub-course sets");
    let differing: usize = counts
        .iter()
        .filter(|((_, o), _)| *o == Outcome::Differs)
        .map(|(_, v)| v)
        .sum();
    println!("{n} courses, {failed} not built, {differing} differing parts");
    assert!(n > 0);
    assert_eq!(failed, 0, "every course built");
    assert_eq!(differing, 0, "every part identical or an accepted difference");
}
