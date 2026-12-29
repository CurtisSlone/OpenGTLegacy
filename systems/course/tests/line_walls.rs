//! Every racing line of every installed course against the walls and the road: where it
//! crosses a wall or leaves the road, how far outside it goes, and its smallest clearance against half a car's width.
//! Three forms: as the disc's record has it, as the race gets it ([`present`]), and with straight runs from node to
//! node. GT2's own courses are the control.
//!
//! `cargo test --release -p course --test line_walls -- --ignored --nocapture` (`GTL_OVOL_ROOT` names another folder
//! holding `gt1` to `gt4`; `LINE_WALLS_OUT` writes a row per line and form).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use course::course::{AiNodeDef, Course};
use course::line_check::{WallIndex, check};
use course::present::{AiLinesMode, PresentOptions, present};
use ovol::io::read::Volume;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::Physics;

/// Half the width of a wide car, meters (a car's own, the record's scale).
const HALF_CAR_M: f64 = 0.95;
/// The lines a car races on (GT2's kinds): the racing line, the first lines and the passing lines.
const KINDS: [usize; 4] = [6, 0, 1, 2];

/// One line against its course.
#[derive(Clone, Copy, Debug, Default)]
struct Found {
    crossings: usize,
    /// The farthest a point beyond a crossed wall is from a wall, meters.
    outside_m: f64,
    off_road: usize,
    clear_m: f64,
}

impl Found {
    /// Inside the walls and on the road.
    fn inside(&self) -> bool {
        self.crossings == 0 && self.off_road == 0
    }
}

fn measure(c: &Course, w: &WallIndex, l: &[AiNodeDef], closed: bool, scale: f64) -> Found {
    let r = check(c, w, l, closed, true);
    // past a crossing the line is on the wall's far side until it crosses back; the outside is the shorter side
    let (mut out, mut far, mut n, mut scratch) = (0, [0.0f64; 2], [0usize; 2], Vec::new());
    for (i, s) in r.samples.iter().enumerate() {
        if i > 0 && w.crosses(r.samples[i - 1].p, s.p, r.at[i - 1].1, &mut scratch) {
            out = 1 - out;
        }
        n[out] += 1;
        far[out] = far[out].max(w.clearance(s.p, r.at[i].1, 50.0, &mut scratch));
    }
    let far = if r.crossings == 0 { 0.0 } else { far[usize::from(n[1] <= n[0])] };
    Found { crossings: r.crossings, outside_m: far / scale, off_road: r.off_road, clear_m: r.min_clear_m / scale }
}

#[test]
#[ignore = "needs the installed OVols"]
fn racing_lines_stay_inside_the_walls() {
    let root = std::env::var("GTL_OVOL_ROOT").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("HOME").expect("HOME")).join(".cache/gt-legacy/ovol")
    });
    let mut tsv = String::from("course\tline\tform\tnodes\tcrossings\toutside_m\toff_road\tclear_m\traced\n");
    let mut wrong = Vec::new();
    for t in ["gt2", "gt1", "gt3", "gt4"] {
        let path = root.join(t).join(t);
        let Ok(vol) = Volume::open(&path) else {
            println!("{t}: not installed at {}", path.display());
            continue;
        };
        // per form: lines, lines with a crossing, off the road, closer than half a car, the farthest outside
        let mut sum: BTreeMap<&str, (usize, usize, usize, usize, f64)> = BTreeMap::new();
        for row in (0..vol.index.len()).map(|i| vol.index.row(i)).filter(|r| r.kind == Kind::Physics.tag()) {
            let id = vol.index.id(row.id).to_string();
            let p: Physics = vol.read_record_row(&row).unwrap_or_else(|e| panic!("{id}: {e:?}"));
            let raw = PresentOptions { ai_lines: AiLinesMode::Off, line_walk: false, ..PresentOptions::default() };
            let (Ok(raw), Ok(raced)) = (present(&p, &raw), present(&p, &PresentOptions::default())) else {
                println!("{id}: not presented");
                continue;
            };
            let closed = !raced.point_to_point;
            let walls = [WallIndex::new(&raw.course), WallIndex::new(&raced.course)];
            for k in KINDS {
                let chords = raw.course.ai_lines[k].clone().map(|mut l| {
                    l.iter_mut().for_each(|n| (n.kind, n.radius) = (0, 0));
                    l
                });
                let forms = [
                    ("disc", &raw, &walls[0], raw.course.ai_lines[k].as_ref()),
                    ("raced", &raced, &walls[1], raced.course.ai_lines[k].as_ref()),
                    ("chords", &raw, &walls[0], chords.as_ref()),
                ];
                for (form, pr, w, l) in forms {
                    let Some(l) = l.filter(|l| l.len() > 1) else { continue };
                    let f = measure(&pr.course, w, l, closed, pr.scale);
                    let ai = raced.ai_lines.ai;
                    let _ = writeln!(
                        tsv,
                        "{id}\t{k}\t{form}\t{}\t{}\t{:.2}\t{}\t{:.2}\t{}",
                        l.len(), f.crossings, f.outside_m, f.off_road, f.clear_m, u8::from(ai)
                    );
                    let s = sum.entry(form).or_default();
                    s.0 += 1;
                    s.1 += usize::from(f.crossings > 0);
                    s.2 += usize::from(f.off_road > 0);
                    s.3 += usize::from(f.clear_m < HALF_CAR_M);
                    s.4 = s.4.max(f.outside_m);
                    if form == "raced" && ai && !f.inside() {
                        wrong.push(format!("{id} line {k}: {f:?}"));
                    }
                }
            }
        }
        for (form, (n, x, off, near, far)) in &sum {
            println!(
                "{t} {form}: {n} lines, {x} cross a wall (at most {far:.1} m outside), {off} leave the road, {near} closer than {HALF_CAR_M} m"
            );
        }
    }
    if let Ok(out) = std::env::var("LINE_WALLS_OUT") {
        std::fs::write(&out, tsv).expect("write");
    }
    assert!(wrong.is_empty(), "raced lines outside: {wrong:#?}");
}
