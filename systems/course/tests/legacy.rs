//! The presenter against legacy's: every GT1, GT3 and GT4 course of GT_Legacy's installed OVols
//! (`~/.cache/gt-legacy/ovol/{gt1,gt3,gt4}`, read only) presented as the race's course ([`course::present::present`],
//! default options) and written as the text legacy-ref's `courses` subcommand writes for legacy's own presentation
//! (`tools/legacy-ref/src/courses.rs`, run on legacy's data folder into `~/.cache/gt-legacy/g5/legacy-ref-course`).
//! Compared by content ID: equal, differ (the first differing line, and whether the two Physics records differ:
//! `physics/<id>.txt` on both sides), or missing on either side. The game's texts go to
//! `~/.cache/gt-legacy/g5/course-ours`.
//!
//! `cargo test --release -p course --test legacy -- --ignored --nocapture` (`GTL_LEGACY_COURSES`, `GTL_OVOL_ROOT`
//! name other folders; `GTL_COURSE_OURS` another name or an absolute folder for the game's output). Two things of the
//! game's own are left
//! out, because they differ by design: the road's lighting row, and of GT1's courses what [`GT1_OWN`] lists. With `GTL_OVOL_ROOT` at the v2 conversion of
//! legacy's own OVol (`~/.cache/gt-legacy/ovol-v2-1203b`, phase 1), the presenter gets legacy's records as they were.

use std::fmt::Write as _;
use std::path::PathBuf;

use course::present::{PresentOptions, Presented, present};
use course::surface::CodeMap;
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::course::Physics;
use sha2::{Digest, Sha256};

fn sha<T: std::fmt::Debug>(v: &T) -> String {
    Sha256::digest(format!("{v:?}").as_bytes())
        .iter()
        .take(12)
        .fold(String::new(), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        })
}

/// legacy-ref's `course_text`, from GT_Legacy's types (the same lines).
fn course_text(id: &str, pr: &Presented) -> String {
    let course = &pr.course;
    let mut s = String::new();
    let r = &pr.report;
    let _ = writeln!(
        s,
        "id {id}\nscale {:?}\norigin_m {:?}\nwide {}\nfar_m {:?}",
        pr.scale, pr.origin_m, pr.wide, pr.far_m
    );
    let _ = writeln!(
        s,
        "point_to_point {}\ndirt {}\nlookup {:?}",
        course.point_to_point, course.dirt, course.lookup
    );
    let _ = writeln!(
        s,
        "grid_filled {}\noutside_layout {} lost {}\nroute_line {}",
        pr.grid_filled, pr.outside_layout, pr.lost, pr.route_line
    );
    let _ = writeln!(
        s,
        "line_source {:?}\nstage {:?}\nai_ok {}",
        pr.line_source, pr.stage, pr.ai_lines.ai
    );
    let _ = writeln!(
        s,
        "report faces {} triangles {} unplaced {} turned {} pit_faces {} walls {} walls_kept {} walls_turned {} walls_no_road {} walls_unplaced {} max_section_vertices {} max_error_m {:?}",
        r.faces,
        r.triangles,
        r.unplaced,
        r.turned,
        r.pit_faces,
        r.walls,
        r.walls_kept,
        r.walls_turned,
        r.walls_no_road,
        r.walls_unplaced,
        r.max_section_vertices,
        r.max_error_m
    );
    let _ = writeln!(
        s,
        "length {}\nsplits {:?}\ngrid_heading {}\ngrid_slots {:?}",
        course.length, course.splits, course.grid_heading, course.grid_slots
    );
    for (k, l) in course.ai_lines.iter().enumerate() {
        let _ = writeln!(s, "ai_line {k} {l:?}");
    }
    let _ = writeln!(s, "sections {}", course.sections.len());
    for (i, c) in course.sections.iter().enumerate() {
        let _ = writeln!(
            s,
            "section {i} prev {} next {} distance {} fa {} fb {} plane_point {:?} plane_normal {:?} centre {:?} v {} f {} w {} vertices {} faces {} grid {} walls {}",
            c.prev,
            c.next,
            c.distance,
            c.fa,
            c.fb,
            c.plane_point,
            c.plane_normal,
            c.centre,
            c.vertices.len(),
            c.faces.len(),
            c.walls.len(),
            sha(&c.vertices),
            sha(&c.faces),
            sha(&c.grid),
            sha(&c.walls)
        );
    }
    s
}

/// legacy-ref's `physics_text`, from GT_Legacy's record and code map.
fn physics_text(p: &Physics) -> String {
    let m = CodeMap::of(p);
    let mut s = String::new();
    let _ = writeln!(
        s,
        "id {}\nlength_m {:?}\nlength_raw {}\nunit_m {:?}",
        p.id, p.length_m, p.length_raw, p.unit_m
    );
    let _ = writeln!(s, "road_points {} {}", p.road_points.len(), sha(&p.road_points));
    let _ = writeln!(s, "road_tris {} {}", p.road_tris.len(), sha(&p.road_tris));
    let _ = writeln!(s, "road_surface {} {}", p.road_surface.len(), sha(&p.road_surface));
    let _ = writeln!(s, "road_flags {} {}", p.road_flags.len(), sha(&p.road_flags));
    let _ = writeln!(s, "road_section {} {}", p.road_section.len(), sha(&p.road_section));
    let walls: Vec<_> = p.walls.iter().map(|w| (w.a, w.b, w.normal, w.section)).collect();
    let _ = writeln!(s, "walls {} {}", walls.len(), sha(&walls));
    let secs: Vec<_> = p
        .sections
        .iter()
        .map(|x| (x.prev, x.next, x.start_m, x.dist_raw, x.plane_point, x.plane_normal))
        .collect();
    let _ = writeln!(s, "sections {} {}", secs.len(), sha(&secs));
    let timing: Vec<_> = p.timing.iter().map(|t| (t.kind, t.dist_m, t.raw)).collect();
    let _ = writeln!(s, "timing {timing:?}");
    let _ = writeln!(
        s,
        "grid {:?}\ngrid_unit_m {:?}\ngrid_heading_raw {}",
        p.grid, p.grid_unit_m, p.grid_heading_raw
    );
    for l in &p.ai_lines {
        let nodes: Vec<_> = l.nodes.iter().map(|n| (n.arc, n.position_m, n.radius_m)).collect();
        let _ = writeln!(s, "ai_line {} {} {}", l.kind, nodes.len(), sha(&nodes));
    }
    let _ = writeln!(s, "code_map {:?}\npit_mask {:#x}", &m.gt2[..32], u32::from(m.pit_mask));
    s
}

/// The lines of a GT1 course that differ by decisions made since: vertices at 1/256 m (the reference: 1/64 m; which
/// also moves
/// what is worked out from them), a test course's oval closed into a circuit, GT2's driving lines for GT1's courses and
/// the grid's facing on a reversed one.
const GT1_OWN: &[&str] = &[
    "far_m",
    "point_to_point",
    "report",
    "splits",
    "grid_heading",
    "grid_slots",
    "ai_line",
    "sections",
    "section",
];

/// What of a course's text is compared: all of it, for a GT1 record of the game's own (`gt1_own`) without [`GT1_OWN`].
fn compared(gt1_own: bool, text: &str) -> String {
    let own = |l: &str| GT1_OWN.contains(&l.split(' ').next().unwrap_or_default());
    text.lines()
        .filter(|l| !(gt1_own && own(l)))
        .map(|l| format!("{}\n", stage_length(l)))
        .collect()
}

/// A made loop's length to a thousandth of a millimeter: its sum takes the `libm` crate's roots, the same on every platform,
/// where legacy took its platform's, and the last digit of two of them differs.
fn stage_length(l: &str) -> String {
    let cut = || {
        let (head, rest) = l.strip_prefix("stage ")?.split_once("length_m: ")?;
        let (m, tail) = rest.split_once(',')?;
        Some(format!("stage {head}length_m: {:.6},{tail}", m.parse::<f64>().ok()?))
    };
    cut().unwrap_or_else(|| l.into())
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// The first line that differs (line number, the game's own, legacy's).
fn first_diff(a: &str, b: &str) -> Option<(usize, String, String)> {
    let (mut x, mut y) = (a.lines(), b.lines());
    for n in 1.. {
        match (x.next(), y.next()) {
            (None, None) => return None,
            (l, r) if l != r => {
                let cut = |s: Option<&str>| s.map_or("(none)".to_string(), |s| s.chars().take(300).collect());
                return Some((n, cut(l), cut(r)));
            }
            _ => {}
        }
    }
    None
}

/// The GT3 and GT4 courses whose walls the import puts on the road (`Physics::seat_walls`), which legacy did not: their
/// walls differ, all else is the same.
const SEATED: usize = 67;

/// A course text without what the walls' feet decide: each section's vertices and walls (a wall's points are among its
/// section's vertices, and a wall is in the sections whose road it stands on), the report's walls turned or without a
/// road, and the racing lines, which keep clear of the walls.
fn without_feet(text: &str) -> String {
    let mut out = String::new();
    for l in text.lines().filter(|l| !l.starts_with("ai_line ")) {
        let mut words = l.split(' ');
        let cut: &[&str] = if l.starts_with("section ") {
            &["v", "w", "vertices", "walls"]
        } else if l.starts_with("report ") {
            &["walls_turned", "walls_no_road"]
        } else {
            &[]
        };
        while let Some(w) = words.next() {
            out.push_str(w);
            out.push(' ');
            if cut.contains(&w) {
                words.next();
            }
        }
        out.push('\n');
    }
    out
}

#[test]
#[ignore = "needs the installed OVols and legacy-ref's course texts"]
fn presented_courses_equal_legacy() {
    let legacy = std::env::var_os("GTL_LEGACY_COURSES")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/g5/legacy-ref-course"));
    let root = std::env::var_os("GTL_OVOL_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/ovol"));
    // (`GTL_COURSE_OURS`: another name for the game's texts' folder and the report, `<name>.txt`)
    let name = std::env::var("GTL_COURSE_OURS").unwrap_or_else(|_| "course-ours".into());
    let ours_dir = home().join(".cache/gt-legacy/g5").join(&name);
    std::fs::create_dir_all(ours_dir.join("physics")).expect("our output folder");
    let (mut equal, mut seated, mut differ, mut missing_legacy, mut refused) = (0, 0, 0, 0, 0);
    let mut seen = Vec::new();
    let mut lines = Vec::new();
    // an install root holds one OVol a title (`<root>/gt3`); a converted one is one OVol (`<root>` with a volume a
    // title)
    let whole = root.join("gt1").join("index.ovi").is_file();
    for title in ["gt1", "gt3", "gt4"] {
        let o = Ovol::open(&if whole { root.clone() } else { root.join(title) }).expect("the OVol");
        let mut ids = Vec::new();
        for (_, v) in &o.volumes {
            for n in 0..v.index.ids() {
                let id = v.index.id(n as u32).to_string();
                if !id.starts_with(&format!("{title}-")) {
                    continue;
                }
                let k = Key {
                    id: id.clone(),
                    kind: Kind::Physics.tag(),
                    sub: 0,
                };
                if v.find(&k).is_some() && !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        ids.sort();
        for id in ids {
            let k = Key {
                id: id.clone(),
                kind: Kind::Physics.tag(),
                sub: 0,
            };
            let mut p: Physics = match o.read_record(&k) {
                Some(Ok(p)) => p,
                other => panic!("{id}: {:?}", other.map(|r| r.err())),
            };
            seen.push(id.clone());
            let ptext = physics_text(&p);
            std::fs::write(ours_dir.join("physics").join(format!("{id}.txt")), &ptext).expect("write");
            let gt1_own = title == "gt1" && p.unit_m < 1.0 / 128.0;
            // (the road's lighting row is the game's own: legacy's records have none and its faces hold 0)
            p.road_shade.clear();
            // (the lap line inside a section other than the last is cut right here only: 4 of GT1's)
            let ours = match present(&p, &PresentOptions {
                wrap_inside: false,
                line_walk: false,
                disc_arcs: false,
                planes_to_next: title == "gt4",
                grid_along: false,
                grid_back: false,
                ..PresentOptions::default()
            }) {
                Ok(pr) => course_text(&id, &pr),
                Err(e) => {
                    refused += 1;
                    lines.push(format!("{id}: refused here: {e}"));
                    format!("id {id}\nrefused\n")
                }
            };
            std::fs::write(ours_dir.join(format!("{id}.txt")), &ours).expect("write");
            // (the game's own course, which legacy never had)
            if id == "gt1-special-stage-city" {
                lines.push(format!("{id}: ours, not in legacy"));
                continue;
            }
            let Ok(theirs) = std::fs::read_to_string(legacy.join(format!("{id}.txt"))) else {
                missing_legacy += 1;
                lines.push(format!("{id}: missing in legacy"));
                continue;
            };
            let (a, b) = (compared(gt1_own, &ours), compared(gt1_own, &theirs));
            match first_diff(&a, &b) {
                None => equal += 1,
                Some(_) if title != "gt1" && first_diff(&without_feet(&a), &without_feet(&b)).is_none() => {
                    seated += 1;
                    lines.push(format!("{id}: equal but for the walls' feet"));
                }
                Some((n, a, b)) => {
                    differ += 1;
                    let rec = std::fs::read_to_string(legacy.join("physics").join(format!("{id}.txt")))
                        .ok()
                        .and_then(|t| first_diff(&ptext, &t));
                    lines.push(format!(
                        "{id}: differ at line {n}\n  ours:   {a}\n  legacy: {b}\n  record: {}",
                        match rec {
                            None => "equal".to_string(),
                            Some((m, x, y)) => format!("differs at line {m}: ours {x} / legacy {y}"),
                        }
                    ));
                }
            }
        }
    }
    let mut missing_ours = 0;
    if let Ok(rd) = std::fs::read_dir(&legacy) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if let Some(id) = n.strip_suffix(".txt")
                && !seen.iter().any(|s| s == id)
            {
                missing_ours += 1;
                lines.push(format!("{id}: missing here"));
            }
        }
    }
    let summary = format!(
        "presented courses: {} here; equal {equal}, walls seated {seated}, differ {differ}, refused here {refused}, missing in legacy {missing_legacy}, missing here {missing_ours}",
        seen.len()
    );
    let report = format!("{summary}\n{}\n", lines.join("\n"));
    std::fs::write(home().join(".cache/gt-legacy/g5").join(format!("{name}.txt")), &report).expect("write the report");
    println!("{report}");
    assert_eq!(differ + missing_legacy, 0, "{summary}");
    // (none on an install from before the walls were seated)
    assert!(seated == SEATED || seated == 0, "{summary}");
}
