//! An imported course's racing lines and pit lane, made once and kept: [`make`] is what
//! `apps/installer` calls for every course of GT1, GT3 and GT4, and [`present_with`] what the race calls with the
//! record it finds in the install ([`RaceLines`]). The rules themselves are [`crate::present`]'s, [`crate::line_check`]'s,
//! [`crate::stage_route`]'s and [`crate::pits`]'; no other crate has any.
//!
//! **What is stored** are GT2's own integers for the one way the game presents a course ([`PresentOptions::default`]), so
//! reading them back rounds nothing. The race checks that scale, origin and length are the ones they were made for.
//!
//! **The same on every platform.** An integer is rounded from sums, products and roots, which IEEE fixes to the bit, and
//! from sines and arcs, which it does not: those come from the `libm` crate, compiled from the same source everywhere
//! (`clippy.toml` keeps the C library's out of this crate).
//!
//! **Change a rule, raise [`RULES`]**, write `data/race-lines.tsv` again (`mixed-cars record`) and raise the three titles'
//! data versions.

use ovol::models::records::course::{Physics, RouteSection};
pub use ovol::models::records::race_lines::{PitLane, PitNode, RaceLine, RaceLines, RaceNode};

use crate::course::{AiNodeDef, PitNodes};
use crate::pits::Lane;
use crate::present::{PresentOptions, Presented, present, present_lines};

/// The version of the rules, stored with the lines. 1: the first.
pub const RULES: u32 = 1;

fn stored(n: &AiNodeDef) -> Result<RaceNode, String> {
    let arc = match n.kind {
        0 => false,
        1 => true,
        k => return Err(format!("a node of kind {k}")),
    };
    Ok(RaceNode { arc, x: n.x, z: n.z, radius: n.radius, heading: n.heading })
}

/// The lines of a presented course as the record holds them.
fn of(pr: &Presented) -> Result<RaceLines, String> {
    let mut lines = Vec::new();
    for (k, l) in pr.course.ai_lines.iter().enumerate() {
        if let Some(l) = l {
            lines.push(RaceLine { kind: k as u8, nodes: l.iter().map(stored).collect::<Result<_, _>>()? });
        }
    }
    Ok(RaceLines {
        rules: RULES,
        scale: pr.scale,
        origin_m: pr.origin_m,
        length: pr.course.length,
        opponents: pr.ai_lines.ai,
        lines,
        pits: pr.course.pit_nodes.as_ref().map(|n| {
            let of = |l: &[(u16, i32)]| l.iter().map(|&(section, distance)| PitNode { section, distance }).collect();
            PitLane { line: of(&n.at[0]), marks: of(&n.at[1]), slower: n.slower.clone() }
        }),
        no_pits: pr.pits.as_ref().err().cloned().unwrap_or_default(),
    })
}

/// The one presentation of the game, with the pit lane: a race without tire wear leaves that out ([`present_with`]).
fn all() -> PresentOptions {
    PresentOptions { pit_lane: true, ..PresentOptions::default() }
}

/// The finished lines of course `p`. An error: no race can be run on it (a record without a road).
pub fn make(p: &Physics) -> Result<RaceLines, String> {
    let pr = present(p, &all())?;
    of(&pr).map_err(|e| format!("{}: {e}", p.id))
}

/// Course `p` as the race has it, on the finished lines `l` of its install, with its pit lane if it has one and
/// `pit_lane` asks for it.
pub fn present_with(p: &Physics, l: &RaceLines, pit_lane: bool) -> Result<Presented, String> {
    present_as(p, l, &PresentOptions { pit_lane, ..PresentOptions::default() })
}

/// [`present_with`] with the other options given (a recording's of a build with other rules than today's).
pub fn present_as(p: &Physics, l: &RaceLines, o: &PresentOptions) -> Result<Presented, String> {
    let pr = present_lines(p, o, Some(l))?;
    let bits = |s: f64, o: [f64; 3]| [s, o[0], o[1], o[2]].map(f64::to_bits);
    if bits(pr.scale, pr.origin_m) != bits(l.scale, l.origin_m) || pr.course.length != l.length {
        return Err(format!("{}: its racing lines in this install were made for another course", p.id));
    }
    Ok(pr)
}

/// The lines as a presented course carries them.
pub(crate) fn nodes(l: &RaceLines) -> [Option<Vec<AiNodeDef>>; 7] {
    let mut out: [Option<Vec<AiNodeDef>>; 7] = Default::default();
    for l in &l.lines {
        if let Some(o) = out.get_mut(usize::from(l.kind)) {
            let node = |n: &RaceNode| AiNodeDef {
                kind: i32::from(n.arc),
                x: n.x,
                z: n.z,
                radius: n.radius,
                heading: n.heading,
            };
            *o = Some(l.nodes.iter().map(node).collect());
        }
    }
    out
}

/// The pit lane of the record for GT2's loader, and where its marks are; or why there is none.
pub(crate) fn pits(l: &RaceLines) -> Result<(PitNodes, Lane), String> {
    let p = l.pits.as_ref().ok_or_else(|| l.no_pits.clone())?;
    let of = |l: &[PitNode]| l.iter().map(|n| (n.section, n.distance)).collect::<Vec<_>>();
    let lap = f64::from(l.length);
    let mut at_m: Vec<f64> = Vec::new();
    for n in &p.marks {
        let d = f64::from(n.distance);
        // (past the lap line the marks count on)
        let on = at_m.last().is_some_and(|b| d / 65536.0 < b - lap / 65536.0 / 2.0);
        at_m.push((d + if on { lap } else { 0.0 }) / 65536.0);
    }
    Ok((PitNodes { at: [of(&p.line), of(&p.marks)], slower: p.slower.clone() }, Lane { at_m, ..Lane::default() }))
}

/// The columns of [`row`], as `data/race-lines.tsv` has them.
pub const COLUMNS: &str = "course\trecord\tfrom\tlines\tnodes\tleft_out\tturned\tmoved\tmost_moved_m\tadded\thairpins\tstraightened\tplanes\tcrossings_before\tcrossings\topponents\tpit_lane\tpit_marks_moved\tsum";

/// The first half of a SHA-256, in hex.
fn sum(b: &[u8]) -> String {
    ovol::format::sha256(b)[..8].iter().map(|x| format!("{x:02x}")).collect()
}

/// The checksum of the course's own record: two installs with the same one have the same road, walls and disc lines.
pub fn record_sum(p: &Physics) -> Result<String, String> {
    ovol::format::codec::encode_blocks(p).map(|b| sum(&b)).map_err(|e| format!("{}: {}", p.id, e.0))
}

/// The checksum of the lines as raced.
pub fn lines_sum(l: &RaceLines) -> String {
    let mut w = vec![i32::from(l.opponents), l.length];
    for r in &l.lines {
        w.extend([i32::from(r.kind), r.nodes.len() as i32]);
        w.extend(r.nodes.iter().flat_map(|n| [i32::from(n.arc), n.x, n.z, n.radius, n.heading]));
    }
    if let Some(p) = &l.pits {
        w.extend(p.line.iter().chain(&p.marks).flat_map(|n| [i32::from(n.section), n.distance]));
        w.extend(p.slower.iter().map(|&s| i32::from(s)));
    }
    sum(&w.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())
}

/// What was done to course `p`'s racing lines to get `l`, a line of [`COLUMNS`]: counts, distances and checksums, nothing
/// of the disc's.
///
/// * `record` [`record_sum`], `sum` [`lines_sum`].
/// * `from`: `disc`, or `route` and `made` where the disc has no line to race on and one is laid along the route, or along
///   the road between the walls.
/// * `lines`, `nodes` as raced; `left_out` passing lines that no repair kept off the walls; `turned` lines that start at
///   another node, the first past the lap line.
/// * `moved` the disc's nodes that are not where they were, the farthest by `most_moved_m` meters as raced; `added` nodes.
/// * `hairpins` opened; `straightened` arcs too wide for GT2's arithmetic, as straights.
/// * `planes` (GT4) the route sections whose plane the installer sets across the road, where the one square to the way to the
///   next section would be off by more than a degree.
/// * `crossings` of a wall on the lines: the disc's, its arcs as stored, and as raced.
pub fn row(p: &Physics, l: &RaceLines) -> Result<String, String> {
    use crate::line_check::{WallIndex, check};
    use crate::present::{AI_ARC_AIM_M, AiLinesMode, planes_to_next};
    use crate::stage_route::LineSource;

    const KINDS: [usize; 4] = [6, 0, 1, 2];
    let bare = PresentOptions { ai_lines: AiLinesMode::Off, line_walk: false, ..PresentOptions::default() };
    let disc = present(p, &bare)?;
    // (the same rules again for what they count)
    let now = present(p, &all())?;
    let (raced, closed) = (nodes(l), !disc.point_to_point);
    let walls = WallIndex::new(&disc.course);
    let crossings = |l: &[AiNodeDef]| check(&disc.course, &walls, l, closed, true).crossings;
    let (mut left_out, mut moved, mut most, mut added, mut before, mut after) = (0, 0, 0f64, 0, 0, 0);
    for k in KINDS {
        let Some(d) = &disc.course.ai_lines[k] else { continue };
        before += crossings(d);
        let Some(r) = &raced[k] else {
            left_out += 1;
            continue;
        };
        after += crossings(r);
        added += r.len().saturating_sub(d.len());
        for n in d {
            let far = |q: &AiNodeDef| libm::hypot(f64::from(q.x) - f64::from(n.x), f64::from(q.z) - f64::from(n.z));
            let m = r.iter().map(far).fold(f64::MAX, f64::min) / 4096.0;
            moved += usize::from(m > 0.0);
            most = most.max(m);
        }
    }
    let own = disc.line_source == LineSource::Record;
    let racing = p.ai_lines.iter().filter(|l| own && KINDS.contains(&usize::from(l.kind)));
    let wide = racing.flat_map(|l| &l.nodes).filter(|n| n.arc && f64::from(n.radius_m).abs() * disc.scale > AI_ARC_AIM_M);
    let turned = |(a, b): &(&RouteSection, &RouteSection)| {
        let dot: f32 = (0..3).map(|k| a.plane_normal[k] * b.plane_normal[k]).sum();
        f64::from(dot) < libm::cos(1f64.to_radians())
    };
    let planes = match p.id.starts_with("gt4-") {
        true => p.sections.iter().zip(&planes_to_next(p).sections).filter(turned).count(),
        false => 0,
    };
    Ok(format!(
        "{}\t{}\t{}\t{}\t{}\t{left_out}\t{}\t{moved}\t{most:.2}\t{added}\t{}\t{}\t{planes}\t{before}\t{after}\t{}\t{}\t{}",
        p.id,
        record_sum(p)?,
        match disc.line_source {
            LineSource::Record => "disc",
            LineSource::Route => "route",
            LineSource::StageLoop => "made",
        },
        l.lines.len(),
        l.lines.iter().map(|l| l.nodes.len()).sum::<usize>(),
        now.work.turned,
        now.work.opened,
        wide.count(),
        if l.opponents { "yes" } else { "no" },
        match &now.pits {
            Ok(lane) => {
                let moved = [lane.entry_moved_m].iter().chain(&lane.moved_m).filter(|&&m| m > 0.0).count();
                format!("{}\t{moved}", if lane.spliced { "with the racing line" } else { "own" })
            }
            Err(_) => "none\t0".into(),
        },
        lines_sum(l),
    ))
}
