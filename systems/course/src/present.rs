//! An imported course presented to GT2 from its physics record alone (GT4-ALL, the
//! runtime adapter honed on every GT4 course): GT2's typed course ([`Course`]) with the
//! frame (the section chain, distances, grid, AI line definitions, the open / closed rule) made from the record
//! instead of a `.tro`, and the road and walls of [`crate::native::build_offset`]. Nothing here knows which game the
//! record came from: it reads the record's route sections, grid, AI lines and road.
//!
//! **The rebase** (GT2's limits): GT2's camera placement and the GTE
//! matrix apply saturate beyond +-2,048 m of the course origin, its vertices are s16 steps of 1/64 m from a section
//! origin (+-512 m), and it sorts depth in 4,096 slots of 0.125 m (512 m). A game's own origin need not be near its
//! course (GT4's are anywhere in a 6 km square), so the strategy moves the course so the middle of its road's box is
//! at GT2's origin, in whole 64 m steps (the section origins' grid: the quantized road is the same, only moved).
//! The record is unchanged: the move is the presentation's. [`DrawFrame`] is that move, for drawing the record's
//! own cells under the car.
//!
//! **The race's course** ([`present`]): legacy's runtime presented a course ([`present_at`] at the item's scale,
//! [`fit_scale`]), wrote the frame into a `.tro` (gt2-ovol `present_tro`), and the race read that `.tro` back and laid
//! the record's road over it again (psx-host `course_canon.rs`, `build_offset` at the presentation's origin). What
//! that round trip changes is applied here directly: no pit line and pit lane (AI lines 3 and 4: no pit stops on a
//! presented course), the grid as GT2's 16 slots (cut, or filled with zeros), at most 8 splits; the dirt and
//! point-to-point flags are the catalog's (the same rules). BIG-COURSES' wide math is on for a course whose road
//! reaches past [`WIDE_FROM_M`] (by the catalog line's `wide`).
//!
//! Legacy's environment knobs are [`PresentOptions`] with legacy's defaults: `PSX_PRESENT_SCALE` (`scale`, 1.2),
//! `PSX_COURSE_RANGE` (`range`), `PSX_PRESENT_SHIFT_M` (`shift_m`, which also turns on gate T's `test_aid_files`
//! form), `PSX_LAP_WRAP` (`lap_wrap_fixed`), `PSX_AI_LINES` (`ai_lines`), `PSX_SPLITS_CAP` (`splits_cap`),
//! `PSX_AI_WIDE_ARCS` (`wide_arcs_straight`), `PSX_STAGE_ROUTE` (`stage_route`).
//!
//! Not carried from legacy (the `.tro` and its boot catalog are gone): `catalog_line` and `CatalogLine` (the boot's
//! line; its refusals are [`present`]'s errors), `list_facts` (Arcade's list facts: whether AI may race is
//! [`Presented::ai_lines`]`.ai`, the page lengths need the HUD, G7), `cap_tro_splits` (a library track's `.tro`), the
//! `.tro`, `.trp` and minimap files of `present_tro` (its TV cameras: G8; the minimap's frame: G7).
use ovol::models::records::course::{Physics, RouteSection};

use crate::course::{AiNodeDef, Course, CoursePoint, CourseSection, Lookup};
use crate::native::{Report, build_offset};
use crate::race_lines::RaceLines;
use crate::stage_route::{LineSource, StageNote, StageRouteMode};

/// Course units per meter.
const UNITS: f64 = 65536.0;
/// GT2's AI node frame: 4,096 to the meter (course / 16).
const AI_UNITS: f64 = 4096.0;
/// The rebase step (meters): the section origins' grid (`centre & 0xFFC0_0000`).
pub const REBASE_STEP_M: f64 = 64.0;
/// GT2's coordinate limit (meters from the course origin): the GTE apply and the camera placement.
pub const GT2_RANGE_M: f64 = 2048.0;
/// GT2's depth range (meters): 4,096 sort slots of 0.125 m.
pub const GT2_DEPTH_M: f64 = 512.0;
/// BIG-COURSES: a course is raced with the port's wide math (gt2-world `range`)
/// when a road point lies farther than this from GT2's origin (meters, the distance in 3D: the split product's
/// clamp is a sphere of 2,048 m; two 64 m steps of margin for cars off the road and cameras beside it).
pub const WIDE_FROM_M: f64 = 2048.0 - 2.0 * REBASE_STEP_M;
/// The port's own bound with wide math: the farthest road point (s32 course units hold +-32,768 m; the margin
/// keeps the difference of two positions in range).
pub const WIDE_RANGE_M: f64 = 30_000.0;
/// The longest course GT2's course-distance math holds (meters): it compares `d + length / 2` with another distance
/// in s32 course units (65,536 a meter) for a distance `d` up to the length (`8003C6B8` lap lines, `8003F1AC` the
/// distance blend, the race-state and pit step `80036C50`), so `1.5 x length` must stay under
/// 32,768 m: 21,845 m, less a margin. A longer course is presented at the largest scale that fits ([`fit_scale`]).
/// (The plan's 32,000 m was the s32 bound alone; Nurburgring at 1.2, 24,900 m, counted a lap every tick.)
pub const WIDE_LENGTH_M: f64 = 21_800.0;

/// AUTUMNLAP: the record with its route sections in route order, as the presentation reads them (section `i + 1`
/// follows section `i`). GT3's and GT4's records and most of GT1's are stored that way. GT1's and GT2's own files
/// link their sections by `prev` / `next` and need not store them in that order: the reverse courses store them
/// backward, and the test course, Test Course II, Grand Valley East (shortway), the max speed course and their 2P,
/// Arcade, hi-fi and license copies store some sections out of place (gt1-2p-testline: section 0 starts at
/// 2,725.6 m, section 1 at 374.4 m). Read in index order, such a route jumped about the course: the race counted a
/// lap many times a second and took the course for a point-to-point one. Here the sections are put in chain order
/// from the one with the lowest start (the first past the lap line), their links and the road's and walls'
/// section numbers renumbered to match. A record already in index order, or whose chain does not visit every
/// section once, is returned as it is.
pub fn in_route_order(p: &Physics) -> std::borrow::Cow<'_, Physics> {
    use std::borrow::Cow;
    let n = p.sections.len();
    if n < 2 || (0..n - 1).all(|i| usize::from(p.sections[i].next) == i + 1) {
        return Cow::Borrowed(p);
    }
    let Some(first) = (0..n).min_by(|&a, &b| p.sections[a].start_m.total_cmp(&p.sections[b].start_m)) else {
        return Cow::Borrowed(p);
    };
    // the chain from `first`: every section once, back to `first` (closed) or ending on a self link (open)
    let mut order = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    let mut k = first;
    loop {
        if k >= n || seen[k] {
            break;
        }
        seen[k] = true;
        order.push(k);
        k = usize::from(p.sections[k].next);
    }
    if order.len() != n {
        return Cow::Borrowed(p);
    }
    let mut new_of = vec![0u16; n];
    for (new, &old) in order.iter().enumerate() {
        new_of[old] = new as u16;
    }
    let renumber = |s: u16| new_of.get(usize::from(s)).copied().unwrap_or(s);
    let mut q = p.clone();
    q.sections = order
        .iter()
        .map(|&old| {
            let s = &p.sections[old];
            RouteSection {
                prev: renumber(s.prev),
                next: renumber(s.next),
                ..s.clone()
            }
        })
        .collect();
    q.road_section.iter_mut().for_each(|s| *s = renumber(*s));
    q.walls.iter_mut().for_each(|w| w.section = renumber(w.section));
    Cow::Owned(q)
}

/// The scale a course is presented at: `scale`, or less when the course would be longer than [`WIDE_LENGTH_M`]
/// (not with [`CourseRange::Gt2`], where GT2's +-2,048 m refusal comes first).
pub fn fit_scale(p: &Physics, scale: f64, range: CourseRange) -> f64 {
    if range == CourseRange::Gt2 || p.length_m * scale < WIDE_LENGTH_M || p.length_m <= 0.0 {
        return scale;
    }
    // two decimals, rounded down
    ((WIDE_LENGTH_M / p.length_m) * 100.0).floor() / 100.0
}

/// How far a presented course may reach (BIG-COURSES).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CourseRange {
    /// `gt2`: GT2's +-2,048 m (a course past it is refused, wide math never on: the behavior before BIG-COURSES).
    Gt2,
    /// `wide` (the default): a course past [`WIDE_FROM_M`] races with wide math, up to the port's bounds.
    #[default]
    Wide,
    /// `force`: wide math on every course, GT2's own included (the identity gate only).
    Force,
}

/// Why a presented course is refused for its reach (`reach_box`: the road box's farthest x or z from the origin,
/// `far`: the farthest road point in 3D, meters; `length_m` at the scale) under `mode`, None = offered.
pub fn range_refusal(mode: CourseRange, reach_box: f64, far: f64, length_m: f64) -> Option<String> {
    match mode {
        CourseRange::Gt2 if reach_box > GT2_RANGE_M => Some(format!(
            "its road reaches {reach_box:.0} m from GT2's origin after the rebase, past GT2's +-{GT2_RANGE_M} m (car start and camera; PSX_COURSE_RANGE=gt2)"
        )),
        CourseRange::Gt2 => None,
        _ if far >= WIDE_RANGE_M => Some(format!(
            "its road reaches {far:.0} m from the origin after the rebase, past the port's {WIDE_RANGE_M} m"
        )),
        _ if length_m >= WIDE_LENGTH_M => Some(format!(
            "its length {length_m:.0} m is past the {WIDE_LENGTH_M} m GT2's course-distance math holds (present it at a smaller scale)"
        )),
        _ => None,
    }
}

/// The farthest road point from the origin `o` after the rebase (meters, 3D: the heights as the record has them).
pub fn farthest_road_point(p: &Physics, scale: f64, o: [f64; 3]) -> f64 {
    p.road_points.iter().fold(0f64, |m, q| {
        let d: f64 = (0..3)
            .map(|k| (q[k] as f64 * p.unit_m * scale - o[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        m.max(d)
    })
}

/// Where the presentation puts the record.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Rebase {
    /// The record's own origin.
    None,
    /// The middle of the road's box at GT2's origin (whole [`REBASE_STEP_M`] steps).
    #[default]
    Centre,
}

/// A course presented to GT2.
#[derive(Clone, Debug)]
pub struct Presented {
    /// The course ([`present_at`]: legacy's presentation; [`present`]: the race's course).
    pub course: Course,
    /// The scale the record is presented at (after [`fit_scale`] in [`present`]).
    pub scale: f64,
    /// BIG-COURSES: the farthest road point from GT2's origin after the rebase (meters, 3D) and whether the race
    /// runs with wide math (`profile_classic::load::RaceBuild::wide_math`).
    pub far_m: f64,
    pub wide: bool,
    pub report: Report,
    /// Grid slots the presentation added (the record has fewer than GT2's 16: [`fill_grid`]).
    pub grid_filled: usize,
    /// The record's point that became GT2's origin (meters at the scale).
    pub origin_m: [f64; 3],
    /// The road's box after the move (meters): min, max.
    pub box_m: ([f64; 3], [f64; 3]),
    /// The route does not close on itself (a special stage, a hill climb): GT2's point-to-point flag.
    pub point_to_point: bool,
    /// The record's triangles not placed that lie farther than [`OUTSIDE_M`] from every section of this layout (a
    /// short layout on its full course's road mesh: GT4's east / west / short layouts), and the rest (a loss).
    pub outside_layout: usize,
    pub lost: usize,
    /// The racing line was made from the route (the record has none).
    pub route_line: bool,
    /// AI-STAGES: where the racing line comes from (the record's, the route's, or a route and line made from the
    /// walled road: `stage_route`), and what the made route found.
    pub line_source: LineSource,
    pub stage: Option<StageNote>,
    /// AI-FIX E: the racing lines checked against the road and walls and repaired (gt2-world `ai::line_check`); its
    /// `ai` false = the main line still fails: one car only. Empty (and `ai` true) with [`AiLinesMode::Off`].
    pub ai_lines: crate::line_check::CourseLines,
    /// What else was done to the racing lines (0 on given ones).
    pub work: LineWork,
    /// The pit lane, or why the course is raced without one.
    pub pits: Result<crate::pits::Lane, String>,
}

/// Counted for the record of every course's fixes ([`crate::race_lines`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineWork {
    /// Lines that start at another of their nodes, the first past the lap line.
    pub turned: usize,
    /// Hairpins opened ([`open_hairpins`]).
    pub opened: usize,
}

impl Presented {
    /// The transform between the record's frame and the physics frame ([`DrawFrame`]).
    pub fn draw_frame(&self) -> DrawFrame {
        DrawFrame {
            scale: self.scale,
            origin_m: self.origin_m,
        }
    }
}

/// AI-FIX E: `Off` (the lines as the record has them, AI offered: the build before AI-FIX),
/// `Repair` (checked and repaired, AI offered whatever the result), `On` (the default: checked and repaired; a
/// course whose main line still fails is one car only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiLinesMode {
    Off,
    Repair,
    #[default]
    On,
}

/// The scale a presented course takes when nothing names one (1.2:
/// GT4 courses feel GT2 size).
pub const DEFAULT_SCALE: f64 = 1.2;

/// How a course is presented.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresentOptions {
    /// The item's scale ([`DEFAULT_SCALE`]); [`present`] fits it ([`fit_scale`]).
    pub scale: f64,
    pub range: CourseRange,
    pub rebase: Rebase,
    /// Gate T (a test aid): every presented course moved by (X, Z) meters from
    /// the rebase, rounded to whole [`REBASE_STEP_M`] steps; `Some` (even of zeros) also turns on the gate's
    /// rounding form ([`PresentOptions::test_aid`]). None: legacy's default.
    pub shift_m: Option<[f64; 2]>,
    /// BIGCOURSE-AI (default `fixed`): see [`subdivided_with`] and [`lap_order`].
    pub lap_wrap_fixed: bool,
    /// The lap line inside any section of a closed route, not only its last (GT1's Grand Valley, Special
    /// Stage Route 5): that section's parts wrap too ([`subdivided_with`]). Off: they run
    /// backward through the lap and the AI's cars never leave the start.
    pub wrap_inside: bool,
    /// The racing lines as GT2's loader walks them: checked from the grid's section
    /// ([`crate::line_check::check`]), each from its first node past the lap line, and with a node more where the loader's
    /// step would lose the route ([`walkable`]).
    pub line_walk: bool,
    /// The racing lines' arcs as the disc has them, its own heading and turn ([`disc_arcs`]). Off:
    /// each arc guessed from its nodes as the short way round, which takes the line straight over the middle where the
    /// disc's arc is more than half a turn (the roundabout of GT4's reverse Paris rally course).
    pub disc_arcs: bool,
    /// The record is one of GT4's and its section planes are to stand as GT4's installer made them before data version
    /// 20, square to the way to the next section's point, not across the road ([`planes_to_next`]). Only for
    /// recordings from then.
    pub planes_to_next: bool,
    /// GT3's and GT4's grid headings are read the way their discs give them ([`stored_heading`]). Off: as GT2's, as before
    /// input generation 5.
    pub grid_along: bool,
    /// The cars stand behind their grid places ([`Course::grid_back`]). Off: as GT2 moves them, as in recordings without
    /// `grid-back`.
    pub grid_back: bool,
    pub ai_lines: AiLinesMode,
    /// SPLITS: the most splits a lap keeps, [`GT2_MAX_SPLITS`] (8 with `off`).
    pub splits_cap: usize,
    /// BIGCOURSE-AI (default `straight`): arcs wider than [`AI_ARC_MAX_M`] as straights.
    pub wide_arcs_straight: bool,
    pub stage_route: StageRouteMode,
    /// The course keeps its pit lane where it has one GT2's rules can run on ([`crate::pits`]).
    pub pit_lane: bool,
}

impl Default for PresentOptions {
    fn default() -> Self {
        PresentOptions {
            scale: DEFAULT_SCALE,
            range: CourseRange::Wide,
            rebase: Rebase::Centre,
            shift_m: None,
            lap_wrap_fixed: true,
            wrap_inside: true,
            line_walk: true,
            disc_arcs: true,
            planes_to_next: false,
            grid_along: true,
            grid_back: true,
            ai_lines: AiLinesMode::On,
            splits_cap: GT2_MAX_SPLITS,
            wide_arcs_straight: true,
            stage_route: StageRouteMode::On,
            pit_lane: false,
        }
    }
}

impl PresentOptions {
    /// Legacy's `test_aid_files` (gate T's rounding form): on while a shift is given.
    pub fn test_aid(&self) -> bool {
        self.shift_m.is_some()
    }

    /// The shift in whole [`REBASE_STEP_M`] steps ((0, 0) without one).
    pub fn shift(&self) -> [f64; 2] {
        self.shift_m
            .unwrap_or([0.0; 2])
            .map(|x| (x / REBASE_STEP_M).round() * REBASE_STEP_M)
    }
}

/// A triangle this far from every section of the layout is not on its route (meters).
pub const OUTSIDE_M: f64 = 400.0;

/// The road's box (meters at `scale`).
pub fn road_box(p: &Physics, scale: f64) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for q in &p.road_points {
        for a in 0..3 {
            let m = q[a] as f64 * p.unit_m * scale;
            lo[a] = lo[a].min(m);
            hi[a] = hi[a].max(m);
        }
    }
    if p.road_points.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    (lo, hi)
}

/// The point GT2's origin is put on.
pub fn origin(p: &Physics, scale: f64, rebase: Rebase, shift: [f64; 2]) -> [f64; 3] {
    match rebase {
        Rebase::None => [0.0; 3],
        Rebase::Centre => {
            let (lo, hi) = road_box(p, scale);
            // across only (x, z): the heights stay the record's (COURSE-NO-TRO: a course moved 64 m down started its
            // cars off the road; GT2's limits are on the ground plane's range, heights are small)
            std::array::from_fn(|a| {
                if a == 1 {
                    0.0
                } else {
                    (((lo[a] + hi[a]) / 2.0) / REBASE_STEP_M).round() * REBASE_STEP_M - shift[a / 2]
                }
            })
        }
    }
}

/// A presented coordinate in GT2's units (`k` a meter): the record's point `abs_m` (meters at the scale) less the
/// presentation's origin `origin_m`. As before: `round((abs - origin) x k)`. With `test_aid` (gate T, [`PresentOptions::test_aid`]):
/// `round(abs x k) - origin x k`, exact under a move of the origin by whole 64 m steps (the plain form rounds the
/// float difference, and a moved origin changes that rounding by one unit at a few points: 52 words of Midfield's
/// `.tro` moved by 2,560 m).
pub fn to_units(abs_m: f64, origin_m: f64, k: f64, test_aid: bool) -> i32 {
    if test_aid {
        ((abs_m * k).round() - (origin_m * k).round()) as i32
    } else {
        ((abs_m - origin_m) * k).round() as i32
    }
}

/// Whether the route closes on itself: its last start plane within four section spacings of its first, or one long last
/// section that runs on to the first ([`Physics::last_section_closes`]).
pub fn closes(p: &Physics, scale: f64) -> bool {
    let n = p.sections.len();
    if n < 3 {
        return false;
    }
    let (a, b) = (p.sections[0].plane_point, p.sections[n - 1].plane_point);
    let gap = ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() as f64 * scale;
    let spacing = p.length_m * scale / n as f64;
    gap <= 4.0 * spacing.max(1.0) || p.last_section_closes()
}

/// The longest section the presentation keeps (meters): a longer route section is cut into equal parts by planes
/// between its start plane and the next (GT4-ALL: GT4's special stages and Le Mans have sections of 140 to 240 m,
/// whose road lies past an s16 step of 1/64 m from any section origin). The route's own sections are unchanged.
pub const MAX_SECTION_M: f64 = 32.0;

/// BIGCOURSE-AI: `PSX_LAP_WRAP` = `fixed` (default) or `old`. A closed route whose first section starts past the lap
/// line (GT4's Le Mans: 461.65 m, Nurburgring: 26.62 m; the lap line lies inside the last route section) has its last
/// section run on to the first one's start a lap later. `old` is the build before: the last section's parts were
/// spread up to the lap length only, so a long last section (cut into parts) packed its road into a few meters of
/// course distance and then jumped by the first section's start in its last part (Le Mans at 1.2: 567 m of road in
/// 105.8 m of distance, then 554 m of distance in 31 m of road). Course distance and the AI lines' node order broke
/// there, and the AI cars stayed at the start. With `fixed`, a part past the lap line gets its distance less one lap,
/// as the record's own sections do (GT2's `80028514` wraps between any two sections). A course whose last section
/// is not cut, or whose first section starts at 0, is presented as before ([`PresentOptions::lap_wrap_fixed`]).
///
/// The record's route sections at `scale` (meters), each longer than [`MAX_SECTION_M`] cut into parts: start planes
/// interpolated (point and normal), distances along (`fixed`: the lap wrap rule above for the last section of a
/// closed route; `inside`: for any section the lap line is in, [`PresentOptions::wrap_inside`]).
pub fn subdivided_with(p: &Physics, scale: f64, closed: bool, fixed: bool, inside: bool) -> Vec<RouteSection> {
    let n = p.sections.len();
    let mut out = Vec::with_capacity(n);
    // the first section's start past the lap line (meters in the record), when the route closes
    let first = p
        .sections
        .first()
        .map(|s| s.start_m)
        .filter(|&d| fixed && d > 0.0 && d < p.length_m)
        .unwrap_or(0.0);
    let lap = p.length_m * scale;
    for i in 0..n {
        let s = &p.sections[i];
        let at = |q: [f32; 3]| q.map(|x| (x as f64 * scale) as f32);
        let here = RouteSection {
            plane_point: at(s.plane_point),
            start_m: s.start_m * scale,
            ..s.clone()
        };
        // (the lap line lies inside this section, not the last: its end is a lap on)
        let inside = closed && fixed && inside;
        let next = if i + 1 < n {
            let nd = p.sections[i + 1].start_m;
            Some((&p.sections[i + 1], if inside && nd < s.start_m { nd + p.length_m } else { nd } * scale))
        } else if inside && first > s.start_m {
            Some((&p.sections[0], first * scale))
        } else if closed {
            Some((&p.sections[0], (p.length_m + first) * scale))
        } else {
            None
        };
        out.push(here.clone());
        let Some((nx, nd)) = next else { continue };
        let np = at(nx.plane_point);
        let gap = (0..3)
            .map(|a| (np[a] - here.plane_point[a]) as f64)
            .map(|d| d * d)
            .sum::<f64>()
            .sqrt();
        let k = (gap / MAX_SECTION_M).ceil() as usize;
        for j in 1..k {
            let t = j as f32 / k as f32;
            let nm: [f32; 3] = std::array::from_fn(|a| s.plane_normal[a] * (1.0 - t) + nx.plane_normal[a] * t);
            out.push(RouteSection {
                plane_point: std::array::from_fn(|a| here.plane_point[a] + (np[a] - here.plane_point[a]) * t),
                plane_normal: nm,
                start_m: {
                    let d = here.start_m + (nd - here.start_m) * t as f64;
                    if first > 0.0 && d >= lap { d - lap } else { d }
                },
                ..s.clone()
            });
        }
    }
    out
}

/// GT2's frame of the record: the section chain from its route sections (start planes, distances, centers
/// halfway to the next plane), the grid, the AI line definitions (GT2's node frame: x, -z at 4,096 to the meter),
/// the closed / point-to-point rule, the whole-course lookup. No road (see [`present_at`]).
pub fn frame(p: &Physics, scale: f64, origin_m: [f64; 3], o: &PresentOptions) -> (Course, bool) {
    frame_with(p, scale, origin_m, o.lap_wrap_fixed, o)
}

/// [`frame`] with the lap wrap rule given ([`PresentOptions::lap_wrap_fixed`]; BIGCOURSE-AI's census compares the
/// two).
pub fn frame_with(p: &Physics, scale: f64, origin_m: [f64; 3], wrap_fixed: bool, o: &PresentOptions) -> (Course, bool) {
    let test_aid = o.test_aid();
    let closed = closes(p, scale);
    let route = subdivided_with(p, scale, closed, wrap_fixed, o.wrap_inside);
    let n = route.len();
    let at = |q: [f32; 3]| -> [f64; 3] { std::array::from_fn(|a| q[a] as f64 - origin_m[a]) };
    // a record point (meters at the scale) in course units (gate T: exact under a whole-step move, `to_units`)
    let ua = |m: [f64; 3]| -> [i32; 3] { std::array::from_fn(|a| to_units(m[a], origin_m[a], UNITS, test_aid)) };
    let abs = |q: [f32; 3]| -> [f64; 3] { q.map(|x| x as f64) };
    let sections: Vec<CourseSection> = (0..n)
        .map(|i| {
            let s = &route[i];
            let pp = abs(s.plane_point);
            let next = if i + 1 < n {
                abs(route[i + 1].plane_point)
            } else if closed {
                abs(route[0].plane_point)
            } else {
                // the last section of an open route: as long as the one before
                let prev = if i > 0 { abs(route[i - 1].plane_point) } else { pp };
                std::array::from_fn(|a| 2.0 * pp[a] - prev[a])
            };
            // (the plain form: the middle of the two points less the origin, each, as before gate T's form)
            let centre_u = if test_aid {
                ua(std::array::from_fn(|a| (pp[a] + next[a]) / 2.0))
            } else {
                let (r0, r1): ([f64; 3], [f64; 3]) = (
                    std::array::from_fn(|a| pp[a] - origin_m[a]),
                    std::array::from_fn(|a| next[a] - origin_m[a]),
                );
                let next_r: [f64; 3] = if i + 1 < n || closed {
                    r1
                } else {
                    let prev = if i > 0 { at(route[i - 1].plane_point) } else { r0 };
                    std::array::from_fn(|a| 2.0 * r0[a] - prev[a])
                };
                std::array::from_fn(|a| ((r0[a] + next_r[a]) / 2.0 * UNITS).round() as i32)
            };
            let nm = s.plane_normal;
            let l = ((nm[0] * nm[0] + nm[1] * nm[1] + nm[2] * nm[2]) as f64)
                .sqrt()
                .max(1e-9);
            CourseSection {
                // a cycle on every course, as GT2's own (the track compiler links an open course's ends too: GT2's
                // section walk only stops when it comes round; a self-linked end never ends it)
                prev: ((i + n - 1) % n) as u16,
                next: ((i + 1) % n) as u16,
                distance: (s.start_m * UNITS).round() as i32,
                fa: 4095,
                fb: 4095,
                plane_point: ua(pp),
                plane_normal: nm.map(|x| (x as f64 / l * 4095.0).round() as i16),
                centre: centre_u,
                ..Default::default()
            }
        })
        .collect();
    let grid_slots: Vec<[i32; 3]> = p
        .grid
        .iter()
        .map(|g| ua(std::array::from_fn(|a| g[a] as f64 * p.grid_unit_m * scale)))
        .collect();
    let mut ai_lines: [Option<Vec<AiNodeDef>>; 7] = Default::default();
    for l in &p.ai_lines {
        let k = l.kind as usize;
        if k >= 7 || l.nodes.is_empty() {
            continue;
        }
        ai_lines[k] = Some(
            l.nodes
                .iter()
                .map(|nd| {
                    let x = nd.position_m[0] as f64 * scale;
                    let z = nd.position_m[1] as f64 * scale;
                    AiNodeDef {
                        kind: nd.arc as i32,
                        x: to_units(x, origin_m[0], AI_UNITS, test_aid),
                        z: to_units(-z, -origin_m[2], AI_UNITS, test_aid),
                        radius: (nd.radius_m as f64 * scale * AI_UNITS).round() as i32,
                        heading: 0,
                    }
                })
                .collect(),
        );
    }
    // no racing line in the record (GT4's special stages and gymkhana spirals: one car, no AI): the route's own middle
    // line as GT2's line 6 (straight nodes at the section planes' points), so GT2's line readers have one
    if ai_lines[6].is_none() && route.len() >= 2 {
        let pts: Vec<[f64; 3]> = route.iter().map(|s| abs(s.plane_point)).collect();
        ai_lines[6] = Some(
            pts.iter()
                .map(|q| AiNodeDef {
                    kind: 0,
                    x: to_units(q[0], origin_m[0], AI_UNITS, test_aid),
                    z: to_units(-q[2], -origin_m[2], AI_UNITS, test_aid),
                    radius: 0,
                    heading: 0,
                })
                .collect(),
        );
    }
    // GT2's node heading (COURSE-NO-TRO): the arc's center is the node minus the signed radius along the heading's
    // radial (gt2-trackc ai.rs `sample`), so every node needs one; made from the geometry
    if o.disc_arcs {
        disc_arcs(p, &mut ai_lines);
    }
    for l in ai_lines.iter_mut().flatten() {
        make_headings(l, closed, o);
    }
    // the splits (CONTRACT Q-C8): the source's own when the record has them, else thirds of the lap (derived); a
    // point-to-point course's last split is its finish (GT2's rule), so there the end of the route follows them
    let src: Vec<f64> = p.timing.iter().filter(|t| t.kind == 1).map(|t| t.dist_m).collect();
    let mut sp = if src.is_empty() {
        vec![p.length_m / 3.0, p.length_m * 2.0 / 3.0]
    } else {
        src.clone()
    };
    if !closed && src.is_empty() {
        sp.push(p.length_m);
    }
    // SPLITS: GT2 keeps at most 3 splits a lap (its lap record's 3 split times, its 4 sector names; every GT2 course
    // has 0 to 3): a source with more (GT4's Nurburgring 11, Le Mans 6, the test course 4) is presented with the 3
    // of its own points that cut the lap most evenly ([`pick_splits`]); a point-to-point course keeps its finish last
    let cap = o.splits_cap;
    let splits = if closed {
        pick_splits(&sp, p.length_m, cap)
    } else {
        let fin = sp.pop();
        let mut v = pick_splits(&sp, fin.unwrap_or(p.length_m), cap);
        v.extend(fin);
        v
    };
    let splits = splits
        .iter()
        .map(|d| (d * scale * UNITS).round() as i32)
        .take(8)
        .collect();
    let grid_heading = grid_heading(&sections, &grid_slots, stored_heading(p, o.grid_along));
    let c = Course {
        length: (p.length_m * scale * UNITS).round() as i32,
        sections,
        splits,
        grid_heading,
        grid_slots,
        ai_lines,
        pit_nodes: None,
        grid_back: o.grid_back,
        dirt: false,
        point_to_point: !closed,
        lookup: Lookup::Whole,
        index: Default::default(),
    };
    (c, !closed)
}

/// The most splits a lap GT2 holds (SPLITS): its lap record keeps 3 split times and it names 4 sectors; GT2's own 125
/// courses have 0 to 3.
pub const GT2_MAX_SPLITS: usize = 3;

/// SPLITS: `max` of the split points `sp` (ascending, inside a lap of `length_m`), as they are when there are no more
/// than `max`; else the `max` that make the longest sector shortest (the first such set in the points' order when
/// several tie). A source's own points either way, only fewer of them.
pub fn pick_splits(sp: &[f64], length_m: f64, max: usize) -> Vec<f64> {
    if sp.len() <= max {
        return sp.to_vec();
    }
    let worst = |pick: &[usize]| {
        let mut prev = 0.0;
        let mut w: f64 = 0.0;
        for &k in pick {
            w = w.max(sp[k] - prev);
            prev = sp[k];
        }
        w.max(length_m - prev)
    };
    // every rising choice of `max` indices (n <= a few dozen on any course: at most C(n, 3) sets)
    let mut best: Option<(f64, Vec<usize>)> = None;
    let mut pick: Vec<usize> = (0..max).collect();
    loop {
        let w = worst(&pick);
        if best.as_ref().is_none_or(|b| w < b.0) {
            best = Some((w, pick.clone()));
        }
        // the next combination
        let mut i = max;
        while i > 0 && pick[i - 1] == sp.len() - max + i - 1 {
            i -= 1;
        }
        if i == 0 {
            break;
        }
        pick[i - 1] += 1;
        for j in i..max {
            pick[j] = pick[j - 1] + 1;
        }
    }
    best.map(|b| b.1.into_iter().map(|k| sp[k]).collect())
        .unwrap_or_default()
}

/// BIGCOURSE-AI (`PSX_LAP_WRAP=fixed`, [`lap_wrap_fixed`]): GT2's line queries (`80035BF4`, `800362EC`) take a line's
/// nodes in course-distance order from node 0, the first node past the lap line, to the last before it. A record's
/// line can start anywhere on the lap (GT4's special stages: 10 m to 50 m past the line, the last nodes behind it). A
/// closed course's line (not the pit lane, line 4, whose distances GT2 unwraps itself) whose node distances drop by
/// more than half a lap once inside the list, at node k, is turned to start at node k; the headings are made again
/// ([`headings`]). The nodes and their segments are the same. Only a line the lap wrap fix put out of order is turned:
/// `before` is the same course framed with `PSX_LAP_WRAP=old` (with the same lines), and a line that already drops
/// there is left as it is (GT1 and GT2 records whose lines start before the lap line: their order is an open point,
/// BIGCOURSE-AI's census). Returns the lines turned.
pub fn lap_order(c: &mut Course, before: &Course, headings: &dyn Fn(&mut [AiNodeDef], bool)) -> usize {
    let half = c.length / 2;
    let drops = |c: &Course, l: &[AiNodeDef]| -> Vec<usize> {
        let d: Vec<i32> = l
            .iter()
            .map(|nd| {
                let pt = CoursePoint {
                    x: nd.x << 4,
                    y: 0,
                    z: (nd.z << 4).wrapping_neg(),
                };
                c.track_distance(c.nearest_section(pt), pt).0
            })
            .collect();
        (1..d.len()).filter(|&j| d[j - 1].saturating_sub(d[j]) > half).collect()
    };
    let mut turned = 0;
    for k in 0..7 {
        if k == 4 {
            continue;
        }
        let Some(l) = c.ai_lines[k].as_ref() else { continue };
        if before.ai_lines[k].as_ref().is_none_or(|b| !drops(before, b).is_empty()) {
            continue;
        }
        let [j] = drops(c, l)[..] else { continue };
        let mut v = l.clone();
        v.rotate_left(j);
        headings(&mut v, true);
        c.ai_lines[k] = Some(v);
        turned += 1;
    }
    turned
}

/// The steps `800386A0` takes from a line's node to the next ([`AiNodeDef`] frame): 20 m on a straight, 15 degrees on an
/// arc, at least one, the last on the next node.
fn loader_steps(a: &AiNodeDef, b: &AiNodeDef) -> Vec<[f64; 2]> {
    let (p0, p1) = ([f64::from(a.x), f64::from(a.z)], [f64::from(b.x), f64::from(b.z)]);
    let (dx, dz) = (p1[0] - p0[0], p1[1] - p0[1]);
    if a.kind == 0 || a.radius == 0 {
        let n = ((libm::hypot(dx, dz) / (20.0 * AI_UNITS)) as usize).max(1);
        return (1..=n).map(|i| i as f64 / n as f64).map(|t| [p0[0] + dx * t, p0[1] + dz * t]).collect();
    }
    let r = f64::from(a.radius);
    let h = f64::from(a.heading) / 4096.0 * std::f64::consts::TAU;
    let c = [p0[0] - libm::cos(h) * r, p0[1] - libm::sin(h) * r];
    let angle = |p: [f64; 2]| libm::atan2(p[1] - c[1], p[0] - c[0]);
    let a0 = angle(p0);
    let turn = (angle(p1) - a0) * r.signum();
    let sweep = turn.rem_euclid(std::f64::consts::TAU) * r.signum();
    let n = ((sweep.abs() / std::f64::consts::TAU * 4096.0 / 170.0) as usize).max(1);
    let at = |i: usize| a0 + sweep * i as f64 / n as f64;
    (1..n).map(|i| [c[0] + r.abs() * libm::cos(at(i)), c[1] + r.abs() * libm::sin(at(i))]).chain([p1]).collect()
}

/// The middle of the span from `a` to `b`, as a node of the same kind.
fn middle(a: &AiNodeDef, b: &AiNodeDef) -> AiNodeDef {
    let pair = [*a, *b];
    let v: Vec<[f64; 2]> = crate::line_check::sample(&pair, false).iter().map(|s| s.p).collect();
    // (the samples run up to `b`'s own)
    let p = match v.len() {
        n if n > 2 => v[n / 2],
        _ => std::array::from_fn(|k| (v[0][k] + v[v.len() - 1][k]) / 2.0),
    };
    AiNodeDef {
        x: (p[0] * AI_UNITS).round() as i32,
        z: (p[1] * AI_UNITS).round() as i32,
        heading: a.heading_at(p.map(|m| m * AI_UNITS)),
        ..*a
    }
}

/// Arcs tighter than this are opened ([`open_hairpins`]), meters as raced: GT2's own race courses have none under
/// about 12 m (Laguna Seca Raceway 11.9, the kart course 12.7 and up).
pub const HAIRPIN_M: f64 = 12.5;
/// To this radius, where the road has the room.
pub const HAIRPIN_OPEN_M: f64 = 16.0;
/// An arc of the same turn next to a hairpin is moved with it up to this radius.
const HAIRPIN_WITH_M: f64 = 50.0;
/// The wall clearance an opened hairpin must keep, meters.
const HAIRPIN_CLEAR_M: f64 = 2.0;

/// The racing lines' hairpins opened to the outside of the road. GT2's AI aims at least 10 m
/// ahead on its line, and 40 m with a wall in between once the line's way has turned from the car's by more than
/// about 80 degrees (state 4, "recover"): in a hairpin of 7 m radius (GT4's Capri) both points lie across the inner
/// wall. Its own courses have no such bend. So the arcs of a turn with a radius under [`HAIRPIN_M`] move out by one
/// distance together (each keeps its center), toward [`HAIRPIN_OPEN_M`], as far as the line keeps
/// [`HAIRPIN_CLEAR_M`] from the walls. Returns (line, first node, meters moved) for each.
pub fn open_hairpins(
    c: &mut Course,
    closed: bool,
    headings: &dyn Fn(&mut [AiNodeDef], bool),
) -> Vec<(usize, usize, f64)> {
    let mut done = Vec::new();
    let walls = crate::line_check::WallIndex::new(c);
    for k in [6usize, 0, 1, 2] {
        let Some(mut l) = c.ai_lines[k].clone() else { continue };
        let n = l.len();
        let r = |l: &[AiNodeDef], j: usize| if l[j].kind == 0 { 0.0 } else { f64::from(l[j].radius) / AI_UNITS };
        let mut j = 0;
        while j < n {
            // the arcs from `j` on that make one turn
            let with = |i: usize| i < n && r(&l, i) * r(&l, j) > 0.0 && r(&l, i).abs() < HAIRPIN_WITH_M;
            let end = (j..).find(|&i| !with(i)).unwrap_or(j);
            let least = (j..end).map(|i| r(&l, i).abs()).fold(f64::MAX, f64::min);
            if least >= HAIRPIN_M || end >= n {
                j = end.max(j + 1);
                continue;
            }
            let mut out = HAIRPIN_OPEN_M - least;
            while out > 0.4 {
                let mut v = l.clone();
                for i in j..=end {
                    // (the turn's end: the place on the last arc's circle)
                    let a = l[i.min(end - 1)];
                    let h = match i == end {
                        true => a.heading_at([f64::from(l[i].x), f64::from(l[i].z)]),
                        false => a.heading,
                    };
                    let h = f64::from(h) / 4096.0 * std::f64::consts::TAU;
                    let d = out * AI_UNITS * f64::from(a.radius.signum());
                    v[i].x += (libm::cos(h) * d).round() as i32;
                    v[i].z += (libm::sin(h) * d).round() as i32;
                    if i < end {
                        v[i].radius += (d).round() as i32;
                    }
                }
                headings(&mut v, closed);
                if crate::line_check::keeps_clear(c, &walls, &v, closed, (j, end), HAIRPIN_CLEAR_M) {
                    l = v;
                    done.push((k, j, out));
                    break;
                }
                out -= 0.5;
            }
            j = end;
        }
        if done.iter().any(|d| d.0 == k) {
            c.ai_lines[k] = Some(l);
        }
    }
    done
}

/// What [`walkable`] did to a line: (line, whether it was turned, nodes added).
pub type Walked = (usize, bool, usize);

/// GT2's loader (`80038D4C`) finds a line node's section, and from it its course distance, by walking the route along
/// the line from the grid, in the steps of [`loader_steps`]. Its own courses are made for that; an imported one need
/// not be, and a node given a wrong distance puts the AI's cars off the line from there on. So, on every racing line:
///
/// * a closed line starts at its first node past the lap line ([`lap_order`] turns only those its own fix put out of
///   order: GT4's test course has passing lines that start 200 m before it);
/// * where the loader's step from a node to the next loses the route (GT4's reverse Grand Canyon: 75 m in one step out
///   of a hairpin, back over its first plane), a node is added in the middle of the span, on the same straight or
///   arc, until it does not. The truth is the same walk in steps of two meters.
///
/// A line GT2 reads rightly is not touched. Returns what was done.
pub fn walkable(c: &mut Course, closed: bool, headings: &dyn Fn(&mut [AiNodeDef], bool)) -> Vec<Walked> {
    let mut done = Vec::new();
    let Some(&[x, y, z]) = c.grid_slots.first() else { return done };
    let grid = c.nearest_section(CoursePoint { x, y, z });
    let point = |p: [f64; 2]| CoursePoint {
        x: (p[0] * 16.0).round() as i32,
        y: 0,
        z: (-p[1] * 16.0).round() as i32,
    };
    for k in [6usize, 0, 1, 2] {
        let Some(mut l) = c.ai_lines[k].clone().filter(|l| l.len() > 1) else { continue };
        // each node's section by the fine walk
        let fine = |l: &[AiNodeDef], from: u16| -> Vec<u16> {
            let mut at = vec![from; l.len()];
            let (mut hint, mut last) = (from, usize::MAX);
            for s in crate::line_check::sample(l, closed) {
                hint = c.locate(hint, point(s.p.map(|m| m * AI_UNITS)));
                if s.node != last {
                    (at[s.node], last) = (hint, s.node);
                }
            }
            at
        };
        let node = |n: &AiNodeDef| point([f64::from(n.x), f64::from(n.z)]);
        // (a walk that does not come round to one place has no truth to hold the line to)
        let Some(start) = crate::line_check::route_start(c, &crate::line_check::sample(&l, closed), closed) else {
            continue;
        };
        let mut truth = fine(&l, start);
        let mut turned = false;
        if closed {
            let d: Vec<i32> = l.iter().zip(&truth).map(|(n, s)| c.track_distance(*s, node(n)).0).collect();
            let drops: Vec<usize> = (1..d.len()).filter(|&j| d[j - 1].saturating_sub(d[j]) > c.length / 2).collect();
            if let [j] = drops[..] {
                l.rotate_left(j);
                truth.rotate_left(j);
                turned = true;
            }
        }
        // (the loader's own first step, from the grid, must find the first node: nothing here can help that)
        if c.locate(grid, node(&l[0])) != truth[0] {
            continue;
        }
        let mut added = 0;
        let mut j = 0;
        while j + 1 < l.len() && l.len() < crate::line_check::MAX_NODES {
            let walked = loader_steps(&l[j], &l[j + 1]).into_iter().fold(truth[j], |h, p| c.locate(h, point(p)));
            let m = middle(&l[j], &l[j + 1]);
            let wide = libm::hypot(f64::from(l[j + 1].x - l[j].x), f64::from(l[j + 1].z - l[j].z)) > 2.0 * AI_UNITS;
            if walked == truth[j + 1] || !wide {
                j += 1;
                continue;
            }
            let at = fine(&[l[j], m, l[j + 1]], truth[j]);
            l.insert(j + 1, m);
            truth.insert(j + 1, at[1]);
            added += 1;
        }
        if turned || added > 0 {
            headings(&mut l, closed);
            c.ai_lines[k] = Some(l);
            done.push((k, turned, added));
        }
    }
    done
}

/// The record's section planes as GT4's installer made them before data version 20: square to the way from the
/// section's point to the next one's. The points have not changed, and this is the installer's own arithmetic, so
/// the planes are those of the old record bit for bit.
pub fn planes_to_next(p: &Physics) -> Physics {
    let mut q = p.clone();
    let n = p.sections.len();
    for (i, s) in q.sections.iter_mut().enumerate() {
        let (a, b) = (p.sections[i].plane_point, p.sections[(i + 1) % n].plane_point);
        let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
        let l = (dx * dx + dz * dz).sqrt().max(1e-6);
        s.plane_normal = [dx / l, 0.0, dz / l];
    }
    q
}

/// The largest turn between the record's grid heading and the route at the grid that the presentation keeps (GT2's
/// heading units, 4,096 to a turn: 45 degrees).
pub const GRID_HEADING_KEPT: i32 = 512;

/// The grid heading of course `p`'s record in GT2's terms. GT3's and GT4's discs give the angle the other way round from GT2's:
/// half a turn less it (`grid_along`). Read as GT2's it is wrong by twice what the road is off the axes: 43 degrees on both
/// Midfields, where the cars stood across the road.
fn stored_heading(p: &Physics, grid_along: bool) -> i32 {
    let other_way = p.id.starts_with("gt3-") || p.id.starts_with("gt4-");
    if grid_along && other_way { (2048 - p.grid_heading_raw).rem_euclid(4096) } else { p.grid_heading_raw }
}

/// GT2's grid heading (the car faces (sin h, cos h) in the physics frame x, -z: ovl0 `80012CD4`) for the
/// route at the first grid slot: the record's own when it is within [`GRID_HEADING_KEPT`] of the route's
/// direction there, else the route's (COURSE-NO-TRO: GT4's grid headings measured off the route on 50 of 93 courses
/// with a racing line, some by half a turn).
pub fn grid_heading(sections: &[CourseSection], slots: &[[i32; 3]], stored: i32) -> i32 {
    let (Some(g), true) = (slots.first(), sections.len() >= 2) else {
        return stored;
    };
    let d = |s: &CourseSection| {
        (s.plane_point[0] as f64 - g[0] as f64).powi(2) + (s.plane_point[2] as f64 - g[2] as f64).powi(2)
    };
    let k = (0..sections.len())
        .min_by(|&a, &b| d(&sections[a]).total_cmp(&d(&sections[b])))
        .unwrap_or(0);
    let (a, b) = (&sections[k], &sections[sections[k].next as usize]);
    let (dx, dz) = (
        (b.plane_point[0] - a.plane_point[0]) as f64,
        (b.plane_point[2] - a.plane_point[2]) as f64,
    );
    let route = (libm::atan2(dx, -dz) / std::f64::consts::TAU * 4096.0).round() as i32;
    let off = (stored - route + 2048).rem_euclid(4096) - 2048;
    if off.abs() <= GRID_HEADING_KEPT {
        stored
    } else {
        route.rem_euclid(4096)
    }
}

/// GT2's heading word of a unit direction in the node frame (gt2-trackc `ai::heading_word`): the node's travel
/// direction is (-sin m, cos m) for straights and arcs of either sign.
pub fn heading_word(t: [f64; 2]) -> f64 {
    libm::atan2(-t[0], t[1]) / std::f64::consts::TAU * 4096.0
}

/// The arc span from `a` to `b` with radius `r` (node units, unsigned) whose start direction is nearest `t_in`: the
/// minor arc on the left (counter-clockwise, GT2's positive radius) or on the right. Returns (signed radius, start
/// direction, end direction); None when the chord is longer than the diameter (no such arc).
pub fn arc_span(a: [f64; 2], b: [f64; 2], r: f64, t_in: [f64; 2]) -> Option<(f64, [f64; 2], [f64; 2])> {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let d = (dx * dx + dz * dz).sqrt();
    if r <= 0.0 || d < 1e-9 || d > 2.0 * r * (1.0 + 1e-6) {
        return None;
    }
    let h = (r * r - d * d / 4.0).max(0.0).sqrt();
    let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let left = [-dz / d, dx / d];
    let mut best: Option<(f64, f64, [f64; 2], [f64; 2])> = None;
    for side in [1.0f64, -1.0] {
        let c = [m[0] + side * h * left[0], m[1] + side * h * left[1]];
        // the travel direction at a point p: the radial turned a quarter (left of travel for the center on the left)
        let tan = |p: [f64; 2]| {
            let (rx, rz) = ((p[0] - c[0]) / r, (p[1] - c[1]) / r);
            if side > 0.0 { [-rz, rx] } else { [rz, -rx] }
        };
        let (t0, t1) = (tan(a), tan(b));
        let score = t0[0] * t_in[0] + t0[1] * t_in[1];
        if best.is_none_or(|x| score > x.0) {
            best = Some((score, side * r, t0, t1));
        }
    }
    best.map(|(_, rs, t0, t1)| (rs, t0, t1))
}

/// BIGCOURSE-AI: an AI line arc wider than this (meters) is presented as a straight. GT2's corner speed (`800358F4`)
/// takes `(radius x grip) >> 12` in 32 bits (resident `80075B04`); with a car's AI grip of about 58,000 that wraps past
/// a radius of about 36,900 m, and a wrapped (negative) product gives the 20 km/h floor: the AI brakes to a crawl for
/// a bend that is straight in all but name (GT4's Nurburgring line node 47: 190,676 m at scale 1.05, where three AI
/// cars stopped and stuck). At 32,768 m the radius is 2^27 node units, so the product stays in 32 bits for any AI grip
/// under 65,536 (GT2's cars: about 58,000 to 60,000). GT2's own lines reach about 8,300 m. Over a node spacing of a
/// few hundred meters such an arc is within a few centimeters of its chord.
pub const AI_ARC_MAX_M: f64 = 32768.0;

/// The widest arc a line keeps with [`PresentOptions::disc_arcs`], meters as raced: the widest of GT2's own lines. GT2
/// finds a point on an arc with its angle in whole 4,096ths of a turn (`8003610C`), so on a wider one the AI's aim
/// stands still and then jumps: 48 m at a time on the arc of 26 km (31 as raced) that follows a bend of GT4's Paris
/// rally course, where every car then ran into the wall, and 32 m on one of Seattle's. Of the discs' 126 such arcs none
/// is more than 1.4 m from its chord, most within 0.2 m.
pub const AI_ARC_AIM_M: f64 = 8300.0;

/// Every node's heading (and an arc's radius sign) from the line's geometry: a straight heads at the next node; an
/// arc is the minor arc to the next node whose start continues the span before it (GT2's lines are tangent-
/// continuous). Headings are kept continuous (not masked), as in GT2's files.
/// `wide_arcs_straight` (default on): arcs wider than [`AI_ARC_MAX_M`] become straights.
pub fn headings(l: &mut [AiNodeDef], closed: bool, wide_arcs_straight: bool) {
    headings_from(l, closed, wide_arcs_straight, false);
}

/// [`headings`]; `stated`: an arc whose node has a heading already is that arc ([`stated_arc`]).
fn headings_from(l: &mut [AiNodeDef], closed: bool, wide_arcs_straight: bool, stated: bool) {
    let n = l.len();
    if n < 2 {
        return;
    }
    let p = |k: usize| [l[k].x as f64, l[k].z as f64];
    let unit = |v: [f64; 2]| {
        let d = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-9);
        [v[0] / d, v[1] / d]
    };
    // two passes: the first node's incoming direction is the last span's end (closed) or its own chord
    let mut t_in = unit([p(1)[0] - p(0)[0], p(1)[1] - p(0)[1]]);
    let mut out: Vec<(i32, i32, [f64; 2])> = vec![(0, 0, [0.0; 2]); n];
    for pass in 0..2 {
        for k in 0..n {
            let last = k + 1 == n;
            let nb = if last { if closed { 0 } else { break } } else { k + 1 };
            let (a, b) = (p(k), p(nb));
            let chord = unit([b[0] - a[0], b[1] - a[1]]);
            let r = (l[k].radius as f64).abs();
            let widest = if stated { AI_ARC_AIM_M } else { AI_ARC_MAX_M };
            let wide = wide_arcs_straight && r > widest * AI_UNITS;
            match (l[k].kind != 0 && r > 0.0 && !wide)
                .then(|| match stated && l[k].heading != NO_HEADING {
                    true => stated_arc(&l[k], b),
                    false => arc_span(a, b, r, t_in),
                })
                .flatten()
            {
                Some((rs, t0, t1)) => {
                    out[k] = (1, rs.round() as i32, t0);
                    t_in = t1;
                }
                None => {
                    out[k] = (0, 0, chord);
                    t_in = chord;
                }
            }
        }
        if !closed || pass == 1 {
            break;
        }
    }
    // an open line's last node heads on as the span before it
    if !closed {
        out[n - 1] = (0, 0, out[n.saturating_sub(2)].2);
    }
    let mut prev: Option<f64> = None;
    for k in 0..n {
        let (kind, rs, t) = out[k];
        let raw = heading_word(t);
        let a = match prev {
            Some(q) => {
                q + ((raw - q) / 4096.0 * std::f64::consts::TAU + std::f64::consts::PI)
                    .rem_euclid(std::f64::consts::TAU)
                    / std::f64::consts::TAU
                    * 4096.0
                    - 2048.0
            }
            None => raw,
        };
        prev = Some(a);
        l[k].kind = kind;
        l[k].radius = rs;
        l[k].heading = a.round() as i32;
    }
}

/// A node's heading not known from the disc ([`disc_arcs`]).
const NO_HEADING: i32 = i32::MIN;

/// Gives the arcs' nodes the disc's own headings and turns ([`AiLine::arcs`](ovol::models::records::course::AiLine::arcs)).
fn disc_arcs(p: &Physics, lines: &mut [Option<Vec<AiNodeDef>>; 7]) {
    for l in &p.ai_lines {
        let Some(Some(nodes)) = lines.get_mut(l.kind as usize) else { continue };
        for (n, a) in nodes.iter_mut().zip(l.arcs()) {
            n.heading = a.map_or(NO_HEADING, |a| (a.radial / std::f64::consts::TAU * 4096.0).round() as i32);
            if let Some(a) = a {
                // wrapping: a straight's radius can be `i32::MIN` (Motegi East), which has no positive
                n.radius = n.radius.wrapping_abs().wrapping_mul(a.radius_m.signum() as i32);
            }
        }
    }
}

/// The arc a node states by its heading and its radius' sign, made to end on `b` ([`arc_span`]'s answer): the same turn,
/// the short way round or the long way. A chord a moved node has made a little longer than the diameter widens it.
fn stated_arc(a: &AiNodeDef, b: [f64; 2]) -> Option<(f64, [f64; 2], [f64; 2])> {
    let side = f64::from(a.radius.signum());
    let (dx, dz) = (b[0] - f64::from(a.x), b[1] - f64::from(a.z));
    let d = libm::hypot(dx, dz);
    let r = f64::from(a.radius.wrapping_abs()).max(if d < f64::from(a.radius.wrapping_abs()) * 3.0 { d / 2.0 } else { 0.0 });
    if r <= 0.0 || d < 1e-9 || d > 2.0 * r * (1.0 + 1e-6) {
        return None;
    }
    // from the stated direction to the chord, in the turn's sense: half the turn
    let h = f64::from(a.heading) / 4096.0 * std::f64::consts::TAU;
    let t = [-libm::sin(h), libm::cos(h)];
    let half = side * libm::atan2(t[0] * dz - t[1] * dx, t[0] * dx + t[1] * dz);
    let long = half > std::f64::consts::FRAC_PI_2;
    let turn = libm::asin((d / (2.0 * r)).min(1.0));
    let turn = side * if long { std::f64::consts::PI - turn } else { turn };
    // the chord's direction turned back and on by half the turn
    let by = |q: f64| [(dx * libm::cos(q) - dz * libm::sin(q)) / d, (dx * libm::sin(q) + dz * libm::cos(q)) / d];
    Some((side * r, by(-turn), by(turn)))
}

/// [`headings`] as the options ask.
fn make_headings(l: &mut [AiNodeDef], closed: bool, o: &PresentOptions) {
    headings_from(l, closed, o.wide_arcs_straight, o.disc_arcs);
}

/// GT2's grid slots: the race places its cars on all 16 (a single-car run's player too, on a slot past the
/// first: COURSE-FIX, Capri's 2 slots put the car on an unused slot's (0, 0, 0), the middle of the road's box).
pub const GT2_GRID_SLOTS: usize = 16;
/// The distance between two rows of derived slots (meters).
pub const GRID_ROW_M: f64 = 8.0;

/// Fills the grid to [`GT2_GRID_SLOTS`] slots when the record has fewer (derived): slot k repeats slot k mod n moved
/// back by k / n rows of [`GRID_ROW_M`] (the n slots one row), against the grid heading, onto the road found there
/// within 3 m of its height; where none is, the slot repeats the one it comes from. Returns how many were made.
pub fn fill_grid(c: &mut Course) -> usize {
    let n = c.grid_slots.len();
    if n == 0 || n >= GT2_GRID_SLOTS {
        return 0;
    }
    // the car faces (sin h, cos h) in the physics frame (x, -z): in the course frame (sin h, -cos h)
    let h = c.grid_heading as f64 / 4096.0 * std::f64::consts::TAU;
    let back = [-libm::sin(h), libm::cos(h)];
    let row = GRID_ROW_M * (n as f64 / 2.0).ceil().max(1.0);
    for k in n..GT2_GRID_SLOTS {
        let b = c.grid_slots[k % n];
        let d = (k / n) as f64 * row * UNITS;
        let (x, z) = (b[0] + (back[0] * d).round() as i32, b[2] + (back[1] * d).round() as i32);
        let up = (3.0 * UNITS) as i32;
        let pt = CoursePoint {
            x,
            y: b[1].saturating_add(up),
            z,
        };
        let hit = c.probe(c.nearest_section(pt), pt);
        let slot = if hit.height != 0x7FFF_FFFF && (hit.height - b[1]).abs() <= up {
            [x, hit.height, z]
        } else {
            b
        };
        c.grid_slots.push(slot);
    }
    GT2_GRID_SLOTS - n
}

/// Moves grid place `slot` `right_m` to its right as a car stands on it, onto the road there: for a place whose car would stand
/// with two wheels on the bank beside the road. False: no such place, or no road within 1 m of its height there.
pub fn move_grid_place(c: &mut Course, slot: usize, right_m: f64) -> bool {
    let Some(&b) = c.grid_slots.get(slot) else { return false };
    let h = c.grid_heading as f64 / 4096.0 * std::f64::consts::TAU;
    let d = right_m * UNITS;
    // (the car faces (sin h, -cos h) in x and z)
    let (x, z) = (b[0] + (libm::cos(h) * d).round() as i32, b[2] + (libm::sin(h) * d).round() as i32);
    let pt = CoursePoint { x, y: b[1].saturating_add(UNITS as i32), z };
    let hit = c.probe(c.nearest_section(pt), pt);
    if hit.height == 0x7FFF_FFFF || (hit.height - b[1]).abs() > UNITS as i32 {
        return false;
    }
    c.grid_slots[slot] = [x, hit.height, z];
    true
}

/// A car behind its grid place, from the place (m): its wheels' half track and how far back its front and rear ones are, with a little
/// to spare for the widest and the longest.
const SEAT_M: (f64, [f64; 3]) = (0.95, [0.6, 2.2, 3.9]);
/// How far to the side or forward a grid place is moved for road under all four wheels, in steps of [`SEAT_STEP_M`].
const SEAT_STEPS: i32 = 12;
const SEAT_STEP_M: f64 = 0.25;

/// Moves every grid place where a car ([`Course::grid_back`]) would have a wheel on no road, to the side or forward by the least that
/// puts all four on it, and not onto another place. A place with no such road near it stays. Returns how many were
/// moved.
pub fn seat_grid(c: &mut Course) -> usize {
    let h = f64::from(c.grid_heading) / 4096.0 * std::f64::consts::TAU;
    let (sin, cos) = (libm::sin(h), libm::cos(h));
    // (`r` to the right and `f` ahead of `g` as a car there faces)
    let at = |g: [i32; 3], r: f64, f: f64| [g[0] + ((cos * r + sin * f) * UNITS).round() as i32, g[2] + ((sin * r - cos * f) * UNITS).round() as i32];
    let road = |c: &Course, [x, z]: [i32; 2], y: i32| {
        let p = CoursePoint { x, y: y.saturating_add(UNITS as i32), z };
        let hit = c.probe(c.nearest_section(p), p);
        (hit.height != 0x7FFF_FFFF).then_some(hit.height)
    };
    // the road's height at a place whose car has road under it, all of one level
    let seat = |c: &Course, g: [i32; 3]| {
        let y = road(c, at(g, 0.0, 0.0), g[1])?;
        let (half, back) = SEAT_M;
        let held = back.iter().all(|b| {
            [-half, 0.0, half].iter().all(|r| road(c, at(g, *r, -b), y).is_some_and(|w| (w - y).abs() < UNITS as i32))
        });
        held.then_some(y)
    };
    let apart = |a: [i32; 3], b: [i32; 3]| libm::hypot(f64::from(a[0]) - f64::from(b[0]), f64::from(a[2]) - f64::from(b[2])) / UNITS;
    // (the nearest first, to the side before forward)
    let mut steps: Vec<(i32, i32)> = (-SEAT_STEPS..=SEAT_STEPS).flat_map(|r| (0..=SEAT_STEPS).map(move |f| (r, f))).collect();
    steps.sort_by_key(|&(r, f)| (r * r + f * f, f, -r));
    let mut moved = 0;
    for k in 0..c.grid_slots.len() {
        let g = c.grid_slots[k];
        if g == [0; 3] || seat(c, g).is_some() {
            continue;
        }
        let free = |to: [i32; 3]| {
            c.grid_slots.iter().enumerate().all(|(i, o)| i == k || *o == [0; 3] || apart(to, *o) >= apart(g, *o).min(3.0))
        };
        let found = steps.iter().find_map(|&(r, f)| {
            let [x, z] = at(g, f64::from(r) * SEAT_STEP_M, f64::from(f) * SEAT_STEP_M);
            let y = seat(c, [x, g[1], z])?;
            free([x, y, z]).then_some([x, y, z])
        });
        if let Some(to) = found {
            c.grid_slots[k] = to;
            moved += 1;
        }
    }
    moved
}

/// GT2's dirt course flag (`.crsinfo` 4) from the record alone (COURSE-LAZY: the course catalog's line at boot, and
/// the presentation): the road's loose area (GT2's kind 5: rally, snow, ice) larger than its paved area (kinds 0, 1),
/// areas seen from above. Counting the presentation's placed faces
/// gives the same flag on 249 installed courses (30 dirt courses), and only this rule needs no placement (GT3's Smokey
/// Mountain North has more paved than loose triangles, most loose by area).
pub fn record_dirt(p: &Physics) -> bool {
    let kinds = crate::surface::CodeMap::of(p).gt2;
    let (mut paved, mut loose) = (0f64, 0f64);
    for (i, t) in p.road_tris.iter().enumerate() {
        let Some(q) = t
            .iter()
            .map(|&k| p.road_points.get(k as usize).map(|v| v.map(|x| x as f64)))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let area = ((q[1][0] - q[0][0]) * (q[2][2] - q[0][2]) - (q[1][2] - q[0][2]) * (q[2][0] - q[0][0])).abs();
        match kinds[p.road_surface.get(i).copied().unwrap_or(0) as usize] {
            0 | 1 => paved += area,
            5 => loose += area,
            _ => {}
        }
    }
    loose > paved
}

/// The record presented to GT2 at `scale` (legacy `present(p, scale, rebase)`): [`frame`] at the rebase's origin
/// with the record's road and walls ([`build_offset`]: every triangle with its surface and pit zone, the walls facing
/// the road), the grid filled, the AI lines checked and repaired, each closed line from the lap line, the dirt flag.
/// `o.scale` is not read (the scale is given).
pub fn present_at(p: &Physics, scale: f64, o: &PresentOptions) -> Presented {
    present_at_with(p, scale, o, None)
}

/// [`present_at`]; `given`: the finished lines of the install, taken as they are.
fn present_at_with(p: &Physics, scale: f64, o: &PresentOptions, given: Option<&RaceLines>) -> Presented {
    // AUTUMNLAP: the route in chain order (GT1's and GT2's files need not store it in order)
    let ordered = in_route_order(p);
    let p = &*ordered;
    let test_aid = o.test_aid();
    let shift = o.shift();
    let hd = |l: &mut [AiNodeDef], closed: bool| make_headings(l, closed, o);
    // AI-STAGES: the record with a made route and line where its own give the AI nothing to drive (stage_route)
    let (pe, line_source, stage) = crate::stage_route::effective(p, scale, o.stage_route);
    let p = &*pe;
    // (a made route comes with a grid of its own, its heading as GT2 has it)
    let o = &PresentOptions { grid_along: o.grid_along && line_source != crate::stage_route::LineSource::StageLoop, ..*o };
    let org = origin(p, scale, o.rebase, shift);
    let (f, p2p) = frame(p, scale, org, o);
    let (mut course, report) = build_offset(&f, p, scale, org.map(|x| -x), test_aid);
    let grid_filled = fill_grid(&mut course);
    // AI-FIX E: the racing lines checked against this road and its walls, repaired here (the record is unchanged)
    let mut ai_lines = match (given, o.ai_lines) {
        (Some(g), _) => {
            course.ai_lines = crate::race_lines::nodes(g);
            crate::line_check::CourseLines { lines: Vec::new(), ai: g.opponents }
        }
        (None, AiLinesMode::Off) => crate::line_check::CourseLines {
            lines: Vec::new(),
            ai: true,
        },
        // gate T (a shift): the repair works in floats on the course's own place, so it is made on the unmoved
        // presentation and its lines moved by whole steps (the test is of GT2's integer paths, not the repair's float
        // rounding: one node of Nurburgring's repaired line came out 1/4,096 m off otherwise)
        (None, _) if o.rebase == Rebase::Centre && shift != [0.0; 2] => {
            let o0 = [org[0] + shift[0], org[1], org[2] + shift[1]];
            let (f0, _) = frame(p, scale, o0, o);
            let (mut c0, _) = build_offset(&f0, p, scale, o0.map(|x| -x), test_aid);
            fill_grid(&mut c0);
            let r = crate::line_check::fix_course_lines(&mut c0, !p2p, o.line_walk, &hd);
            let (dx, dz) = (
                (shift[0] * AI_UNITS).round() as i32,
                (shift[1] * AI_UNITS).round() as i32,
            );
            course.ai_lines = c0.ai_lines.map(|l| {
                l.map(|v| {
                    v.into_iter()
                        .map(|n| AiNodeDef {
                            x: n.x + dx,
                            z: n.z - dz,
                            ..n
                        })
                        .collect()
                })
            });
            r
        }
        _ => crate::line_check::fix_course_lines(&mut course, !p2p, o.line_walk, &hd),
    };
    // BIGCOURSE-AI: each closed line starts at its first node past the lap line, as GT2's lines do
    let mut work = LineWork::default();
    if given.is_none() && o.lap_wrap_fixed && !p2p {
        let (mut before, _) = frame_with(p, scale, org, false, o);
        before.ai_lines = course.ai_lines.clone();
        work.turned = lap_order(&mut course, &before, &hd);
    }
    if given.is_none() && o.line_walk {
        work.opened = open_hairpins(&mut course, !p2p, &hd).len();
        work.turned += walkable(&mut course, !p2p, &hd).iter().filter(|w| w.1).count();
    }
    // AI-STAGES: a made loop shorter than `MIN_AI_LOOP_M` is raced alone (its lap counts; six cars jam on it)
    if stage
        .as_ref()
        .is_some_and(|st| st.length_m < crate::stage_route::MIN_AI_LOOP_M)
    {
        ai_lines.ai = false;
    }
    // (after the racing lines, which are worked out from the first place: they stay as they were)
    if o.grid_back {
        seat_grid(&mut course);
    }
    // GT2's dirt course flag (`.crsinfo` 4): [`record_dirt`] (the catalog's rule, from the record alone)
    course.dirt = record_dirt(p);
    let (lo, hi) = road_box(p, scale);
    // the unplaced triangles: off this layout's route, or lost
    let centres: Vec<[f64; 3]> = course
        .sections
        .iter()
        .map(|s| s.centre.map(|x| x as f64 / UNITS))
        .collect();
    let (mut outside, mut lost) = (0, 0);
    for &t in &report.unplaced_ids {
        let Some(tri) = p.road_tris.get(t as usize) else {
            continue;
        };
        let c: [f64; 3] = std::array::from_fn(|a| {
            tri.iter()
                .map(|&k| p.road_points[k as usize][a] as f64 * p.unit_m * scale - org[a])
                .sum::<f64>()
                / 3.0
        });
        let d = centres
            .iter()
            .map(|q| ((q[0] - c[0]).powi(2) + (q[2] - c[2]).powi(2)).sqrt())
            .fold(f64::MAX, f64::min);
        if d > OUTSIDE_M { outside += 1 } else { lost += 1 }
    }
    let route_line = !p.ai_lines.iter().any(|l| l.kind == 6 && !l.nodes.is_empty());
    let far_m = farthest_road_point(p, scale, org);
    let wide = o.range == CourseRange::Force || (o.range != CourseRange::Gt2 && far_m > WIDE_FROM_M);
    Presented {
        course,
        scale,
        far_m,
        wide,
        report,
        grid_filled,
        origin_m: org,
        box_m: (
            std::array::from_fn(|a| lo[a] - org[a]),
            std::array::from_fn(|a| hi[a] - org[a]),
        ),
        point_to_point: p2p,
        outside_layout: outside,
        lost,
        route_line,
        ai_lines,
        line_source,
        stage,
        work,
        pits: Err("not asked for".into()),
    }
}

/// The AI lines GT2's `.tro` of a presented course carries: none for the pit line (3) and the pit lane (4).
pub const PIT_LINES: [usize; 2] = [3, 4];

/// The course a race runs on, from an imported course's record (the path legacy's runtime took for a course with
/// no library folder: psx-host `course_present.rs` `catalog_make` and `present_files`, `course_canon.rs`
/// `presented_course`): the scale fitted ([`fit_scale`]), the course refused where legacy's catalog refused it (no
/// road, past the range, fewer than two sections, no road placed), [`present_at`], then the `.tro` round trip's
/// changes (the module notes).
pub fn present(p: &Physics, o: &PresentOptions) -> Result<Presented, String> {
    present_lines(p, o, None)
}

/// [`present`]; `given`: the finished lines of the install ([`crate::race_lines::present_with`]).
pub(crate) fn present_lines(p: &Physics, o: &PresentOptions, given: Option<&RaceLines>) -> Result<Presented, String> {
    let then = o.planes_to_next.then(|| planes_to_next(p));
    let ordered = in_route_order(then.as_ref().unwrap_or(p));
    let p = &*ordered;
    let scale = fit_scale(p, o.scale, o.range);
    // the catalog line's refusals (on the record as the presentation takes it)
    {
        let (pe, _, _) = crate::stage_route::effective(p, scale, o.stage_route);
        let q = &*pe;
        let org = origin(q, scale, o.rebase, o.shift());
        let (lo, hi) = road_box(q, scale);
        let box_m: ([f64; 3], [f64; 3]) = (
            std::array::from_fn(|a| lo[a] - org[a]),
            std::array::from_fn(|a| hi[a] - org[a]),
        );
        let reach = box_m
            .0
            .iter()
            .chain(box_m.1.iter())
            .enumerate()
            .filter(|(k, _)| k % 3 != 1)
            .fold(0f64, |m, (_, x)| m.max(x.abs()));
        let far = farthest_road_point(q, scale, org);
        if q.road_tris.is_empty() {
            return Err(format!("{}: no road placed", p.id));
        }
        if let Some(r) = range_refusal(o.range, reach, far, q.length_m * scale) {
            return Err(format!("{}: {r}", p.id));
        }
        let (f, _) = frame(q, scale, org, o);
        if f.sections.len() < 2 {
            return Err(format!("{}: {} sections: a course needs two", p.id, f.sections.len()));
        }
    }
    let mut pr = present_at_with(p, scale, o, given);
    if pr.report.faces == 0 {
        return Err(format!("{}: no road placed", p.id));
    }
    // the `.tro`'s frame as the race reads it back (present_tro `tro_with`, gt2-course `course_from_tro`)
    let c = &mut pr.course;
    if let (true, Some(l)) = (o.pit_lane, given) {
        pr.pits = crate::race_lines::pits(l).map(|(nodes, lane)| {
            c.pit_nodes = Some(nodes);
            lane
        });
    } else if o.pit_lane && pr.ai_lines.ai {
        pr.pits = crate::pits::lane(&p.id, c, &|l: &mut [AiNodeDef], closed| headings(l, closed, o.wide_arcs_straight));
    }
    if pr.pits.is_err() {
        for k in PIT_LINES {
            c.ai_lines[k] = None;
        }
    }
    c.grid_slots.truncate(GT2_GRID_SLOTS);
    c.grid_slots.resize(GT2_GRID_SLOTS, [0, 0, 0]);
    c.splits.truncate(8);
    c.point_to_point = pr.point_to_point;
    c.index = Default::default();
    Ok(pr)
}

/// The transform between an imported course's record frame (the meters its OVol `Course` cells and `Physics`
/// points are in, y up) and the physics frame of its presented course (GT2's course frame in meters: course units
/// / 65,536; the classic car's render pose, `physics::CarState::draw_position`, is in it): `physics = scale x
/// record - origin_m`, no turn and no flip (the record's cells moved
/// as the presentation moved its road). A GT2 course's is [`DrawFrame::IDENTITY`].
///
/// The road the physics runs on is this map quantized (course units, then 1/64 m vertex steps from each section's
/// origin: within 1/128 m of it, [`crate::native::Report::max_error_m`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawFrame {
    pub scale: f64,
    pub origin_m: [f64; 3],
}

impl DrawFrame {
    pub const IDENTITY: DrawFrame = DrawFrame {
        scale: 1.0,
        origin_m: [0.0; 3],
    };

    /// A record point (meters) in the physics frame (meters).
    pub fn to_physics(&self, record_m: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|a| record_m[a] * self.scale - self.origin_m[a])
    }

    /// A physics-frame point (meters) in the record's frame (meters).
    pub fn to_record(&self, physics_m: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|a| (physics_m[a] + self.origin_m[a]) / self.scale)
    }

    /// [`DrawFrame::to_physics`] as a 4x4 matrix, column-major (`m[column][row]`, the renderer's form): a model
    /// matrix that draws the record's cells in the physics frame.
    pub fn record_to_physics(&self) -> [[f32; 4]; 4] {
        let s = self.scale as f32;
        let o = self.origin_m.map(|x| -x as f32);
        [
            [s, 0.0, 0.0, 0.0],
            [0.0, s, 0.0, 0.0],
            [0.0, 0.0, s, 0.0],
            [o[0], o[1], o[2], 1.0],
        ]
    }
}

#[cfg(test)]
mod tests;
