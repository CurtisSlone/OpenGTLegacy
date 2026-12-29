//! The imported courses themselves: each one raced by the AI, and each racing line as GT2's
//! loader reads it.

use std::fmt::Write as _;
use std::path::Path;

use course::present::{PresentOptions, present};
use game::mixed::data::Profile;
use game::race::{DriveRequest, RaceMode};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use ovol::models::records::{course::Physics, origin::Origin};

use crate::titles::{Driven, controls, drive};
use crate::{Ctx, Res};

/// The imported courses' records, by ID. `only`: those whose ID has the word.
pub(crate) fn records(c: &Ctx, only: Option<&str>) -> Res<Vec<(String, Physics)>> {
    let mut out = Vec::new();
    for r in c.roots.iter().skip(1) {
        let o = Ovol::open(r).map_err(|e| format!("{}: {e}", r.display()))?;
        for (_, v) in &o.volumes {
            for row in (0..v.index.len()).map(|k| v.index.row(k)).filter(|r| r.kind == Kind::Physics.tag()) {
                let id = v.index.id(row.id).to_string();
                if only.is_none_or(|o| id.contains(o)) {
                    let p = v.read_record_row(&row).map_err(|e| format!("{id}: {e}"))?;
                    out.push((id, p));
                }
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    Ok(out)
}

/// Every imported course the rivals may be raced on, Arcade's Single Race of two laps with six AI cars: a slow and a
/// fast player's car with the rivals GT2 picks for it, on both physics.
pub fn courses(c: &Ctx, out: &Path, only: Option<&str>) -> Res<()> {
    const CARS: [&str; 2] = ["gt2-fp26n", "gt2-dvpgn"];
    let ids: Vec<String> = records(c, only)?.into_iter().map(|(id, _)| id).collect();
    let work: Vec<(&str, &str, Profile)> =
        ids.iter().flat_map(|id| CARS.iter().flat_map(move |car| Profile::ALL.map(|p| (id.as_str(), *car, p)))).collect();
    let rows = c.each(&work, |_, (id, car, p)| -> Res<Driven> {
        let req = DriveRequest {
            course: Some(id.to_string()),
            car: Some(car.to_string()),
            mode: RaceMode::Single { laps: 2, level: race::field::Level::Normal, seed: 1 },
            ..DriveRequest::default()
        };
        let mut s = c.race(&req, &controls(*p, false))?;
        Ok(drive(&mut s, 40))
    })?;
    let mut t = String::from("course\tcar\tprofile\tfinished\ttimes_s\tstood\tput_back\thit_after\ttoo_fast\n");
    for ((id, car, p), r) in work.iter().zip(rows) {
        let line = match r {
            Ok(d) => {
                let times = &d.times;
                let n = times.iter().flatten().count();
                if n < times.len() {
                    println!("{id} {car} {}: {n} of {} cars finished", p.name(), times.len());
                }
                let t = |t: &Option<u32>| t.map_or("-".into(), |t| format!("{:.1}", f64::from(t) / 1000.0));
                format!("{n}/{}\t{}\t{}", times.len(), times.iter().map(t).collect::<Vec<_>>().join(" "), d.counts())
            }
            Err(x) => format!("-\t{x}"),
        };
        let _ = writeln!(t, "{id}\t{car}\t{}\t{line}", p.name());
    }
    println!("{} courses", ids.len());
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// Each racing, passing and pit line as the opponents have it, in three dimensions, GT2's own courses beside the others': the
/// line walked in two-meter steps from the grid's road on as a car's own section, distance and height follow it
/// ([`course::pits::walk`]), and against that the distance GT2's loader gave each node. A line that went on on the wrong
/// road where two cross, or a section that has the other road's height, shows as a node whose distance is not a car's, as a step
/// in the height or as a wall.
pub fn lines(c: &Ctx, only: Option<&str>) -> Res<()> {
    let t = &c.data.tables;
    let mut all: Vec<(String, course::Course)> = Vec::new();
    for (id, p) in records(c, only)? {
        match present(&p, &PresentOptions { pit_lane: true, ..PresentOptions::default() }) {
            Ok(pr) if pr.ai_lines.ai => all.push((id, pr.course)),
            _ => {}
        }
    }
    let key = Key { id: CATALOG_ID.into(), kind: Kind::Catalog.tag(), sub: 0 };
    for (_, cat) in c.gt2.read_each::<Catalog>(&key) {
        for l in cat.map_err(|e| e.to_string())?.courses {
            if only.is_none_or(|o| l.id.contains(o)) {
                let stem = l.id.trim_start_matches("gt2-");
                all.push((l.id.clone(), profile_classic::load::read_course(&c.gt2, stem).map_err(|e| e.0)?));
            }
        }
    }
    let mut sums: std::collections::BTreeMap<&str, [usize; 6]> = Default::default();
    for (id, course) in &all {
        let read = profile_classic::ai::lines::build_from_course(course, &t.line_fallback, &t.classic, [0; 10]);
        let len = f64::from(course.length) / 65536.0;
        let walls = course::line_check::WallIndex::new(course);
        for kind in [6usize, 0, 1, 2, 3] {
            let (Some(l), Some(def)) = (&read.lines[kind], &course.ai_lines[kind]) else { continue };
            let sum = sums.entry(&id[..3]).or_default();
            sum[0] += 1;
            let Some(way) = course::pits::walk(course, &walls, def) else {
                println!("{id} line {kind}: does not pass the grid");
                sum[1] += 1;
                continue;
            };
            // (an open route's line does not go on from its last node)
            let way = match course.point_to_point {
                true => &way[..way.iter().position(|s| s.node + 1 == def.len()).unwrap_or(way.len())],
                false => &way[..],
            };
            let (mut off, mut worst, mut last) = (0, 0f64, usize::MAX);
            for s in way {
                if s.node != last {
                    last = s.node;
                    let d = s.d - f64::from(l.nodes[last].distance.0) / 65536.0;
                    let d = (d + len * 1.5).rem_euclid(len) - len / 2.0;
                    off += usize::from(d.abs() > 5.0);
                    worst = worst.max(d.abs());
                }
            }
            let jumps = way.windows(2).filter(|w| w[0].road && w[1].road && (w[1].height - w[0].height).abs() > 1.0).count();
            let at = way.iter().find(|s| s.wall || !s.road).map_or(0.0, |s| s.d.rem_euclid(len));
            let walls = way.iter().filter(|s| s.wall).count();
            let no_road = way.iter().filter(|s| !s.road).count();
            let back = (1..l.count).filter(|&j| l.nodes[j].distance.0 < l.nodes[j - 1].distance.0).count();
            for (a, b) in sum[2..].iter_mut().zip([off, jumps, walls, no_road]) {
                *a += usize::from(b > 0);
            }
            if off + jumps + walls + no_road + back > 0 {
                println!(
                    "{id} line {kind}: {off} of {} nodes off a car's distance (at most {worst:.0} m), {back} steps back, {jumps} \
                     steps in height, {walls} walls, {no_road} of {} points without road (from {at:.0} m on)",
                    l.count,
                    way.len()
                );
                if let Some(p) = course.pit_nodes.as_ref().filter(|_| kind == 3) {
                    let m = |n: Option<&(u16, i32)>| n.map_or(0.0, |n| f64::from(n.1) / 65536.0);
                    println!("    (its lane runs from {:.0} to {:.0} m)", m(p.at[1].first()), m(p.at[1].last()));
                }
            }
        }
    }
    for (t, [n, grid, off, jumps, walls, road]) in sums {
        println!(
            "{t}: {n} lines; {grid} do not pass the grid, {off} have nodes off a car's distance, {jumps} steps in height, \
             {walls} walls, {road} points without road"
        );
    }
    Ok(())
}

/// One line a course: what its finished lines have been given against the disc's ([`course::race_lines::row`]).
pub fn record(c: &Ctx, out: &Path) -> Res<()> {
    use course::race_lines::{COLUMNS, RULES, RaceLines, row};
    let mut t = format!(
        "# The racing lines of every GT1, GT3 and GT4 course as raced, and what was done to the disc's: counts, meters and\n\
         # checksums. Written by `mixed-cars record` from fresh installs, held by systems/course/tests/race_lines.rs; the\n\
         # columns are explained at course::race_lines::row. Rules version {RULES}.\n"
    );
    let mut rows = String::new();
    let mut n = 0;
    for r in c.roots.iter().skip(1) {
        let title = r.file_name().unwrap_or_default().to_string_lossy();
        let o = Ovol::open(r).map_err(|e| format!("{}: {e}", r.display()))?;
        for (k, (id, p)) in records(c, Some(&format!("{title}-")))?.into_iter().enumerate() {
            let key = |kind: Kind| Key { id: id.clone(), kind: kind.tag(), sub: 0 };
            if k == 0 {
                let of: Origin = o.read_record(&key(Kind::Origin)).ok_or("no origin")?.map_err(|e| format!("{id}: {e}"))?;
                let disc = of.found_on.first().ok_or("an origin without a disc")?;
                let _ = writeln!(t, "# {title} disc: {}", disc.disc);
            }
            let l: RaceLines = o
                .read_record(&key(Kind::RaceLines))
                .ok_or_else(|| format!("{id}: no racing lines in this install"))?
                .map_err(|e| format!("{id}: {e}"))?;
            let _ = writeln!(rows, "{}", row(&p, &l)?);
            n += 1;
        }
    }
    println!("{n} courses");
    std::fs::write(out, format!("{t}{COLUMNS}\n{rows}")).map_err(|e| format!("{}: {e}", out.display()))
}
