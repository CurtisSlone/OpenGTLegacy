//! Where a course's walls let a car out: from every point of the racing line, the first wall to the left and to the
//! right, and what the road does there (a tool: it prints, it does not judge).
//!
//! `WALL_COURSES=gt3-seattle,... cargo test --release -p course --test wall_gaps -- --ignored --nocapture`

use std::path::PathBuf;

use course::line_check::{WallIndex, check};
use course::present::{PresentOptions, present};
use ovol::io::read::Volume;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::Physics;

#[test]
#[ignore = "needs the installed OVols"]
fn walls_beside_the_racing_line() {
    let root = std::env::var("GTL_OVOL_ROOT").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("HOME").expect("HOME")).join(".cache/gt-legacy/ovol")
    });
    let only = std::env::var("WALL_COURSES").unwrap_or_default();
    for t in ["gt2", "gt1", "gt3", "gt4"] {
        let Ok(vol) = Volume::open(&root.join(t).join(t)) else { continue };
        for row in (0..vol.index.len()).map(|i| vol.index.row(i)).filter(|r| r.kind == Kind::Physics.tag()) {
            let id = vol.index.id(row.id).to_string();
            if !only.is_empty() && !only.split(',').any(|o| o == id) {
                continue;
            }
            let p: Physics = vol.read_record_row(&row).unwrap_or_else(|e| panic!("{id}: {e:?}"));
            let Ok(pr) = present(&p, &PresentOptions::default()) else { continue };
            let w = WallIndex::new(&pr.course);
            let Some(l) = pr.course.ai_lines[6].as_ref().filter(|l| l.len() > 1) else { continue };
            let r = check(&pr.course, &w, l, !pr.point_to_point, true);
            let n = r.samples.len();
            let walls: usize = pr.course.sections.iter().map(|s| s.walls.len()).sum();
            let mut open = [0usize; 2];
            let mut level = 0;
            let mut scratch = Vec::new();
            let mut runs: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
            for i in 0..n {
                let (a, b) = (r.samples[i].p, r.samples[(i + 1) % n].p);
                let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                let k = (dx * dx + dz * dz).sqrt();
                if k < 1e-6 {
                    continue;
                }
                for (side, s) in [(0usize, 1.0), (1, -1.0)] {
                    let q = [a[0] - dz / k * s * 60.0, a[1] + dx / k * s * 60.0];
                    if !w.crosses(a, q, r.at[i].1, &mut scratch) {
                        open[side] += 1;
                        // a wall there at another height within a car's reach: one the height test skips
                        level += usize::from(
                            [-5.0, -4.0, -3.0, -2.0, -1.0, 1.0, 2.0, 3.0, 4.0, 5.0]
                                .iter()
                                .any(|d| w.crosses(a, q, r.at[i].1 + d, &mut scratch)),
                        );
                        match runs.last_mut() {
                            Some(x) if x.0 == side && ((x.3 - a[0]).powi(2) + (x.4 - a[1]).powi(2)).sqrt() < 12.0 => {
                                (x.3, x.4) = (a[0], a[1])
                            }
                            _ => runs.push((side, a[0], a[1], a[0], a[1])),
                        }
                    }
                }
            }
            println!("{id}: {walls} walls, {n} points, {level} skipped for height, open left {} right {}", open[0], open[1]);
            if !only.is_empty() {
                for x in &runs {
                    println!("   side {} from {:.0},{:.0} to {:.0},{:.0}", x.0, x.1, x.2, x.3, x.4);
                }
            }
        }
    }
}
