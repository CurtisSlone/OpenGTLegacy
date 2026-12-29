//! AUTUMNLAP: every installed imported course presented as the race's course, then its record's route walked along
//! its own chain (`next` links, from the section with the lowest start) and located on the presented course at a
//! quarter, half and three quarters of each section. The course distance must rise along the chain: no step back,
//! at most one lap wrap. Before the route order fix 28 of GT1's 59 courses failed (the High Speed Ring, Deep Forest,
//! Clubman Stage R5 and Test Course files, their copies and every reverse course: laps counted many times a second).
//!
//! `cargo test --release -p course --test route_order -- --ignored --nocapture` (`GTL_OVOL_ROOT` names another
//! folder holding `gt1`, `gt3`, `gt4`). GT1 and GT3 must pass whole. GT4's results are printed only: its special
//! stages and gymkhanas are raced on made routes (stage_route) and its records are stored in route order already, so
//! the walk's small steps back there are not this fault (30 courses; since GT4 data version 20, with the
//! planes square to the road, 12, all photo stages).

use std::path::PathBuf;

use course::course::CoursePoint;
use course::present::{PresentOptions, present};
use ovol::io::read::Volume;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::Physics;

/// One course's walk: (chain length, sections, wraps, steps back, the largest step back in meters).
fn walk(p: &Physics) -> Result<(usize, usize, u32, u32, f64), String> {
    let pr = present(p, &PresentOptions::default())?;
    let c = &pr.course;
    let n = p.sections.len();
    let mut k = (0..n)
        .min_by(|&a, &b| p.sections[a].start_m.total_cmp(&p.sections[b].start_m))
        .unwrap_or(0);
    let mut chain = Vec::new();
    for _ in 0..n {
        chain.push(k);
        k = usize::from(p.sections[k].next);
        if k >= n || chain.contains(&k) {
            break;
        }
    }
    let u = |m: f32, o: f64| ((f64::from(m) * pr.scale - o) * 65536.0).round() as i32;
    let len = i64::from(c.length);
    let (mut wraps, mut backs, mut worst, mut prev) = (0u32, 0u32, 0i64, None::<i64>);
    // (and from the last section back to the first, where the lap line is)
    let ends = chain.last().zip(chain.first()).map(|(a, b)| [*a, *b]).filter(|_| !pr.point_to_point);
    for w in chain.windows(2).map(|w| [w[0], w[1]]).chain(ends) {
        let (a, b) = (&p.sections[w[0]], &p.sections[w[1]]);
        for f in [0.25f32, 0.5, 0.75] {
            let q: [f32; 3] = std::array::from_fn(|x| a.plane_point[x] + (b.plane_point[x] - a.plane_point[x]) * f);
            let pt = CoursePoint {
                x: u(q[0], pr.origin_m[0]),
                y: u(q[1], pr.origin_m[1]),
                z: u(q[2], pr.origin_m[2]),
            };
            let d = i64::from(c.track_distance(c.nearest_section(pt), pt).0);
            if let Some(pv) = prev {
                if d < pv && pv - d > len / 2 {
                    wraps += 1;
                } else if d < pv {
                    backs += 1;
                    worst = worst.max(pv - d);
                } else if d - pv > len / 2 {
                    backs += 1;
                    worst = worst.max(len - (d - pv));
                }
            }
            prev = Some(d);
        }
    }
    Ok((chain.len(), n, wraps, backs, worst as f64 / 65536.0))
}

#[test]
#[ignore = "needs the installed GT1, GT3 and GT4 OVols"]
fn installed_courses_rise_along_their_routes() {
    let root = std::env::var_os("GTL_OVOL_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol"));
    let mut failed = Vec::new();
    for title in ["gt1", "gt3", "gt4"] {
        let vol = Volume::open(&root.join(title).join(title)).expect("installed volume");
        let (mut total, mut bad) = (0, 0);
        for i in 0..vol.index.len() {
            let r = vol.index.row(i);
            if r.kind != Kind::Physics.tag() {
                continue;
            }
            let id = vol.index.id(r.id).to_string();
            let p: Physics = vol.read_record_row(&r).expect("physics record");
            total += 1;
            let ok = match walk(&p) {
                Ok((chain, n, wraps, backs, worst)) => {
                    let ok = chain == n && wraps <= 1 && backs == 0;
                    if !ok {
                        println!(
                            "{id}: chain {chain} of {n}, wraps {wraps}, steps back {backs} (largest {worst:.1} m)"
                        );
                    }
                    ok
                }
                Err(e) => {
                    println!("{id}: refused: {e}");
                    true
                }
            };
            if !ok {
                bad += 1;
                if title != "gt4" {
                    failed.push(id);
                }
            }
        }
        println!("{title}: {total} courses, {bad} do not rise along their routes");
    }
    assert!(failed.is_empty(), "{failed:?}");
}
