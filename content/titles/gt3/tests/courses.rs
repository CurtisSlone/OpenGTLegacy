//! GT3's installer step 4 for courses on the player's disc, compared with a converted OVol (run with `--ignored`;
//! needs the disc image and the OVol, both read only): `GT3_DISC`, `GT3_OVOL` as in `draw.rs`, `GT3_COURSES` (a
//! comma list of course file names, to try a few), `GT3_REPORT` (a file for the full report).
//!
//! `cargo test --release -p title-gt3 --test courses -- --ignored --nocapture`
//!
//! The installed folder's step 4 tests are in `installed.rs`.
//!
//! Every course record is compared with the reference's by kind (Course, TexSet, Physics, each Cell, Origin), by
//! encoded bytes, and each course's catalog surface (the main ground of its physics, `data::main_ground`) with the
//! reference catalog's line. The accepted differences are listed in [`ACCEPTED`] with their reasons; anything else fails.
//! Physics `sector_sets` is new since the reference (which reads it as empty): it is checked against the reference's
//! route marks (the same markers) and left out of the byte comparison.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::io::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use ovol::models::records::course::{Cell, Course, Physics};
use ovol::models::records::origin::Origin;
use ovol::models::records::texture::TexSet;
use title_gt3::course;
use title_gt3::data;
use title_gt3::install;
use title_gt3::parts;
use title_gt3::vol::Gt3Disc;

/// The kinds whose difference from the reference is by design, and why.
const ACCEPTED: &[(&str, &str)] = &[
    (
        "Origin",
        "made by this installer (`ovol-install gt3data` 1, not `gt3-ovol 10`); its input is the course file by name, \
         with no SHA-256 (user, 2026-12-04), not the legacy list of every course file with its hash",
    ),
    (
        "Course (lit)",
        "a course with lit packets (VIF kind 1, D52 course look): each lit packet's triangles under a material of its \
         own (the name marked `@L<material>`), so the material list and the resident meshes' ranges differ",
    ),
    (
        "Cell (lit)",
        "a course with lit packets: the cell meshes carry the lit packets' vertex normals and their own material \
         ranges (D52 course look)",
    ),
    (
        "Source",
        "not written with the course: step 2 stores every course file once, in the `course-files` disc part (the \
         reference keeps them again in each course's file)",
    ),
];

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

fn record<T: Codec>(v: &Volume, id: &str, kind: Kind, sub: u32) -> Option<T> {
    let k = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub,
    };
    let u = v.unpacked(&k)?.ok()?;
    decode_blocks::<T>(&u, id).ok()
}

fn enc<T: Codec>(x: &T) -> Vec<u8> {
    encode_blocks(x).unwrap_or_default()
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

/// The parts of a record that differ (by encoded bytes), each with its first differing `Debug` line.
fn parts_differing<T: Codec + std::fmt::Debug>(
    name: &str,
    got: &[(&'static str, &T)],
    want: &[(&'static str, &T)],
) -> Vec<String> {
    let _ = name;
    got.iter()
        .zip(want)
        .filter(|((_, a), (_, b))| enc(*a) != enc(*b))
        .map(|((p, a), (_, b))| format!("{p}: {}", first_diff(&format!("{a:#?}"), &format!("{b:#?}"))))
        .collect()
}

fn course_diff(a: &Course, b: &Course) -> Vec<String> {
    let mut v = Vec::new();
    let mut check = |p: &str, same: bool, x: String, y: String| {
        if !same {
            v.push(format!("{p}: {}", first_diff(&x, &y)));
        }
    };
    check(
        "cells",
        enc(&a.cells) == enc(&b.cells),
        format!("{:#?}", a.cells),
        format!("{:#?}", b.cells),
    );
    check(
        "materials",
        enc(&a.materials) == enc(&b.materials),
        format!("{:#?}", a.materials),
        format!("{:#?}", b.materials),
    );
    check(
        "shared",
        enc(&a.shared) == enc(&b.shared),
        format!("{:#?}", a.shared),
        format!("{:#?}", b.shared),
    );
    check(
        "resident",
        enc(&a.resident) == enc(&b.resident),
        format!("{:#?}", a.resident),
        format!("{:#?}", b.resident),
    );
    let rest = |c: &Course| {
        (
            c.id.clone(),
            c.names.clone(),
            c.length_m,
            c.lods.clone(),
            c.scene.clone(),
        )
    };
    check(
        "head",
        format!("{:?}", rest(a)) == format!("{:?}", rest(b)),
        format!("{:#?}", rest(a)),
        format!("{:#?}", rest(b)),
    );
    // the lighting is new since the reference (None there)
    if a.lighting.is_none() {
        v.push("no lighting".into());
    }
    // the lighting and the look are new since the reference (None there)
    let bare = |c: &Course| Course {
        lighting: None,
        time: None,
        look: None,
        resident_draw: Vec::new(),
        sky_light: None,
        ..c.clone()
    };
    if v.is_empty() && enc(&bare(a)) != enc(&bare(b)) {
        v.push("encoded bytes".into());
    }
    v
}

/// The markers the sector sets hold, as (type, key, f32 bits), sorted.
fn sector_marks(p: &Physics) -> Vec<(u16, u16, u32)> {
    let mut v: Vec<(u16, u16, u32)> = p
        .sector_sets
        .iter()
        .flat_map(|s| s.lines.iter().map(move |l| (s.tag[0], s.tag[1], l.raw)))
        .collect();
    v.sort_unstable();
    v
}

/// The same from the route marks (v1's form: the key as `side`, 0xFFFF as None; the distance as an f64).
fn route_marks(p: &Physics) -> Vec<(u16, u16, u32)> {
    let mut v: Vec<(u16, u16, u32)> = p
        .route_marks
        .iter()
        .flat_map(|r| &r.marks)
        .map(|m| (m.kind, m.side.unwrap_or(0xFFFF), (m.dist_m as f32).to_bits()))
        .collect();
    v.sort_unstable();
    v
}

/// The physics without its sector sets (the reference was written before them).
fn without_sectors(p: &Physics) -> Physics {
    Physics {
        sector_sets: Vec::new(),
        road_shade: Vec::new(),
        snow: false,
        ..p.clone()
    }
}

fn physics_diff(a: &Physics, b: &Physics) -> Vec<String> {
    let mut v = Vec::new();
    if sector_marks(a) != route_marks(b) {
        v.push("sector_sets: not the reference's route marks".into());
    }
    let (a, b) = (&without_sectors(a), &without_sectors(b));
    let mut check = |p: &str, x: String, y: String| {
        if x != y {
            v.push(format!("{p}: {}", first_diff(&x, &y)));
        }
    };
    check(
        "length",
        format!("{:?}", (a.length_m, a.length_raw, a.unit_m)),
        format!("{:?}", (b.length_m, b.length_raw, b.unit_m)),
    );
    check(
        "road_points",
        format!("{:#?}", a.road_points),
        format!("{:#?}", b.road_points),
    );
    check(
        "road_tris",
        format!("{:#?}", a.road_tris),
        format!("{:#?}", b.road_tris),
    );
    check(
        "road_surface",
        format!("{:?}", (&a.road_surface, &a.road_flags)),
        format!("{:?}", (&b.road_surface, &b.road_flags)),
    );
    check(
        "road_section",
        format!("{:#?}", a.road_section),
        format!("{:#?}", b.road_section),
    );
    check("walls", format!("{:#?}", a.walls), format!("{:#?}", b.walls));
    check("sections", format!("{:#?}", a.sections), format!("{:#?}", b.sections));
    check("timing", format!("{:#?}", a.timing), format!("{:#?}", b.timing));
    check(
        "grid",
        format!("{:#?}", (&a.grid, &a.starts, a.grid_unit_m, a.grid_heading_raw)),
        format!("{:#?}", (&b.grid, &b.starts, b.grid_unit_m, b.grid_heading_raw)),
    );
    check("ai_lines", format!("{:#?}", a.ai_lines), format!("{:#?}", b.ai_lines));
    check(
        "typed",
        format!("{:#?}", (&a.surfaces, &a.route_marks, &a.pit_lines, &a.ai_file)),
        format!("{:#?}", (&b.surfaces, &b.route_marks, &b.pit_lines, &b.ai_file)),
    );
    if v.is_empty() && enc(a) != enc(b) {
        v.push("encoded bytes".into());
    }
    v
}

/// Per kind: (identical, accepted, differing).
type Tally = BTreeMap<&'static str, [usize; 3]>;

/// Step 4, courses: every course's records built from the disc against the reference's, by kind. Fails unless
/// every record is identical or an accepted difference.
#[test]
#[ignore = "needs a GT3 disc image and a converted OVol"]
fn step4_courses_against_the_converted_ovol() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let disc = parts::identity(&gt3).expect("identity");
    let v = reference();
    let only: Option<Vec<String>> = std::env::var("GT3_COURSES")
        .ok()
        .map(|s| s.split(',').map(str::to_string).collect());
    let names: Vec<String> = parts::courses(&gt3)
        .into_iter()
        .filter(|m| only.as_ref().is_none_or(|o| o.contains(m)))
        .collect();
    let mut tally: Tally = BTreeMap::new();
    let mut lines = String::new();
    let mut failed = 0;
    let ref_cat: Catalog = record(&v, CATALOG_ID, Kind::Catalog, 0).expect("the reference's catalog");
    // courses by main ground: (the game's own, the reference's catalog line)
    let mut grounds: BTreeMap<String, [usize; 2]> = BTreeMap::new();
    let note = |tally: &mut Tally, kind: &'static str, same: bool, lines: &mut String, what: String| {
        let accepted = ACCEPTED.iter().any(|(k, _)| *k == kind);
        let e = tally.entry(kind).or_default();
        if same {
            e[0] += 1;
        } else if accepted {
            e[1] += 1;
        } else {
            e[2] += 1;
            *lines += &what;
        }
    };
    for n in &names {
        let id = data::course_id(n);
        let file = parts::contents(&gt3, &format!("courses/EU/{n}")).expect("course file");
        let got = match course::course(&id, file) {
            Ok(g) => g,
            Err(e) => {
                failed += 1;
                lines += &format!("{n}: {}\n", e.0);
                continue;
            }
        };
        let want_course: Course =
            record(&v, &id, Kind::Course, 0).unwrap_or_else(|| panic!("{id}: no reference course"));
        let d = course_diff(&got.course, &want_course);
        // a course with lit packets: its own materials and normals (accepted); the rest must match
        let lit = got.course.look.as_ref().is_some_and(|l| {
            l.materials
                .iter()
                .any(|m| matches!(m, ovol::models::records::course::MaterialLight::Lit(_)))
        });
        note(
            &mut tally,
            if lit { "Course (lit)" } else { "Course" },
            d.is_empty(),
            &mut lines,
            d.iter().map(|l| format!("{n} Course {l}\n")).collect(),
        );
        let want_tex: TexSet = record(&v, &id, Kind::TexSet, 0).unwrap_or_default();
        let same = enc(&got.tex) == enc(&want_tex);
        let what = if same {
            String::new()
        } else {
            let k = got
                .tex
                .textures
                .iter()
                .zip(&want_tex.textures)
                .position(|(a, b)| enc(a) != enc(b));
            format!(
                "{n} TexSet: {} textures, want {}; first differing {k:?}: {}\n",
                got.tex.textures.len(),
                want_tex.textures.len(),
                k.map(|k| first_diff(
                    &format!("{:#?}", got.tex.textures[k]),
                    &format!("{:#?}", want_tex.textures[k])
                ))
                .unwrap_or_default()
            )
        };
        note(&mut tally, "TexSet", same, &mut lines, what);
        let want_phys: Physics =
            record(&v, &id, Kind::Physics, 0).unwrap_or_else(|| panic!("{id}: no reference physics"));
        let d = physics_diff(&got.physics, &want_phys);
        note(
            &mut tally,
            "Physics",
            d.is_empty(),
            &mut lines,
            d.iter().map(|l| format!("{n} Physics {l}\n")).collect(),
        );
        // the catalog line's surface: the main ground of the built physics against the reference's line
        let ours = data::main_ground(&got.physics);
        let theirs = ref_cat.courses.iter().find(|l| l.id == id).and_then(|l| l.surface);
        grounds.entry(format!("{ours:?}")).or_default()[0] += 1;
        grounds.entry(format!("{theirs:?}")).or_default()[1] += 1;
        note(
            &mut tally,
            "Surface",
            ours == theirs,
            &mut lines,
            format!("{n} catalog surface {ours:?}, reference {theirs:?}\n"),
        );
        let ncells = want_course.cells.len().max(got.cells.len());
        for k in 0..ncells as u32 {
            let want: Option<Cell> = record(&v, &id, Kind::Cell, k);
            let have = got.cells.iter().find(|c| c.index == k);
            let (same, what) = match (have, &want) {
                (Some(a), Some(b)) if enc(a) == enc(b) => (true, String::new()),
                (Some(a), Some(b)) => {
                    let p = parts_differing("cell", &[("meshes", &a.meshes)], &[("meshes", &b.meshes)]);
                    let q = parts_differing("cell", &[("instances", &a.instances)], &[("instances", &b.instances)]);
                    (
                        false,
                        format!(
                            "{n} Cell {k}: {}\n",
                            p.into_iter().chain(q).collect::<Vec<_>>().join("; ")
                        ),
                    )
                }
                (a, b) => (
                    false,
                    format!("{n} Cell {k}: built {}, reference {}\n", a.is_some(), b.is_some()),
                ),
            };
            note(
                &mut tally,
                if lit { "Cell (lit)" } else { "Cell" },
                same,
                &mut lines,
                what,
            );
        }
        // the origin: made here, the course file by name
        let want_origin: Origin =
            record(&v, &id, Kind::Origin, 0).unwrap_or_else(|| panic!("{id}: no reference origin"));
        let o = install::course_origin(&disc, n);
        note(
            &mut tally,
            "Origin",
            enc(&o) == enc(&want_origin),
            &mut lines,
            String::new(),
        );
        // the reference's source entries: none written here
        let mut k = 0;
        while v
            .find(&Key {
                id: id.clone(),
                kind: Kind::Source.tag(),
                sub: k,
            })
            .is_some()
        {
            note(&mut tally, "Source", false, &mut lines, String::new());
            k += 1;
        }
    }
    let mut report = format!(
        "courses: {} built, {failed} failed\nkind      identical  accepted  differing\n",
        names.len()
    );
    for (k, t) in &tally {
        report += &format!("{k:<9} {:>9} {:>9} {:>10}\n", t[0], t[1], t[2]);
    }
    report += "catalog surface  ours  reference\n";
    for (g, [a, b]) in &grounds {
        report += &format!("{g:<16} {a:>4} {b:>10}\n");
    }
    for (k, why) in ACCEPTED {
        report += &format!("accepted {k}: {why}\n");
    }
    report += &lines;
    if let Some(p) = std::env::var_os("GT3_REPORT") {
        std::fs::write(p, &report).expect("report");
    }
    println!("{}", report.lines().take(200).collect::<Vec<_>>().join("\n"));
    let differing: usize = tally.values().map(|t| t[2]).sum();
    assert_eq!((failed, differing), (0, 0), "course records differ from the reference");
}
