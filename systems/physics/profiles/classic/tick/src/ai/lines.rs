//! The course's AI lines and the queries the driver makes on them: the
//! segment holding a course distance (`80035BF4`), the point of a line at a distance (`80035D14`, straights and
//! arcs), the pit lane's point (`8003610C`), the side selector (`80036074`), the passing-line choices (`80036778`,
//! `800367B4`, `800367F0`, `8003683C`) and the fallback line (`8003588C`).
//!
//! The lines are course data: task VS-12 builds them from the course file (with the node fill `80038D4C`); the slice
//! takes them from the race's RAM.

use crate::classic::ClassicTables;
use crate::components::race::AiLine;
use classic_core::units::{CourseDistanceQ, PhysLen};

use super::marks::{Branch, reach};
use classic_core::math::{mul12_32, q12_mul};

/// One node of an AI line (0x28 bytes in the course file): the segment from this node to the next is a straight
/// or an arc of the node's radius.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AiNode {
    pub kind: NodeKind,
    /// Position in the physics frame (world x, world -z; the car's `position.x`, `position.y`).
    pub x: PhysLen,
    pub z: PhysLen,
    pub height: PhysLen,
    pub section: i16,
    /// Surface class (indexes the car's surface grip; signed in GT2).
    pub surface: i8,
    pub shade: u8,
    /// Course distance of the node (filled at course load).
    pub distance: CourseDistanceQ,
    /// Arc radius (physics length; negative = the other hand).
    pub radius: i32,
    /// Pitch, bank and heading (4096 a turn; GT2 masks with 4095 where it reads them).
    pub pitch: i32,
    pub bank: i32,
    pub heading: i32,
}

/// A node's segment kind (node +0x00): 0 straight to the next node, 1 and 2 arcs (2 has a negative radius on every
/// line seen; 1 a positive one with one exception per line). Other values are kept as read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NodeKind {
    #[default]
    Straight,
    Arc1,
    Arc2,
    Other(u8),
}

impl NodeKind {
    pub const fn from_code(v: u8) -> NodeKind {
        match v {
            0 => NodeKind::Straight,
            1 => NodeKind::Arc1,
            2 => NodeKind::Arc2,
            v => NodeKind::Other(v),
        }
    }
    pub const fn code(self) -> u8 {
        match self {
            NodeKind::Straight => 0,
            NodeKind::Arc1 => 1,
            NodeKind::Arc2 => 2,
            NodeKind::Other(v) => v,
        }
    }
}

/// One line: its `count` nodes, plus the node after the last when the block has its bytes (GT2 reads node `count`
/// at the end of a lap: the following bytes of the block).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiLineData {
    pub count: usize,
    pub nodes: Vec<AiNode>,
}

impl AiLineData {
    pub fn node(&self, i: usize) -> &AiNode {
        if i >= self.count {
            reach(Branch::NodePastEnd);
        }
        &self.nodes[i]
    }

    /// The node a car at course distance `d` is put on the line with: the first at or past it, else the last (as
    /// `80038FEC` looks for it). Never the node kept after the last: it is the block's next bytes, and no section stands
    /// where it has one. None: a line without nodes.
    pub fn node_at(&self, d: i32) -> Option<usize> {
        let nodes = self.nodes.get(..self.count)?;
        nodes.iter().position(|n| n.distance.0 >= d).or(self.count.checked_sub(1))
    }
}

/// The course's AI line block: up to seven lines by kind 0..6 (`None` = the course has no such line).
#[derive(Clone, Default, PartialEq)]
pub struct AiLines {
    pub lines: [Option<AiLineData>; 7],
    /// The course length (course distance of one lap), which the line queries wrap by.
    pub course_length: CourseDistanceQ,
    /// GT3-SPEC-AI: the course's own node hints (an imported course's source carries them: GT3), None for GT2's
    /// courses. Host data, not guest RAM: left out of the `Debug` form (the typed-state hash and its schema).
    pub hints: Option<std::sync::Arc<CourseHints>>,
}

impl std::fmt::Debug for AiLines {
    /// The derived form of the two guest-RAM fields (the typed-state hash's text, unchanged by [`AiLines::hints`]).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiLines")
            .field("lines", &self.lines)
            .field("course_length", &self.course_length)
            .finish()
    }
}

/// One node's hints (GT3-SPEC-AI; engine-contract `driver::NodeHint`): the braking distance to the node x
/// `max(0.1, 1 + brake_pct / 100)`, `speed_kmh` added to the corner speed of the arc starting at the node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NodeHint {
    pub brake_pct: i8,
    pub speed_kmh: i8,
}

/// A course's node hints by line kind (index = the line's node index) and whether its driver sets' braking factor
/// below 1 shortens the braking distance (GT3's law; GT2's code reads only a factor above 1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CourseHints {
    pub lines: [Option<Vec<NodeHint>>; 7],
    pub brake_factor_below_one: bool,
    /// The way into the pits is one between walls that GT2's driver must look less far ahead on (an imported course's).
    pub narrow_lane: bool,
    /// One car at a time on that way in: a car that comes to it while another is still before the lane's mouth stays out a
    /// lap more (modern physics on GT2's own narrow mouths, [`AiLines::earlier_way_in`]).
    pub in_turn: bool,
    /// A car that has come to stand with its nose on the wall before that mouth races on, and comes again next lap: the way
    /// to the pits is through the wall there, so it backs off half a meter and drives into it again. GT2's own nine lanes.
    pub wall_ends_it: bool,
    /// How far ahead a car looks at most on such a way in, m (0: by its speed alone; [`AiLines::tight_way_in`]).
    pub way_in_look_m: u8,
}

impl CourseHints {
    pub fn node(&self, line: crate::components::race::AiLine, i: usize) -> NodeHint {
        self.lines[line as usize]
            .as_ref()
            .and_then(|v| v.get(i))
            .copied()
            .unwrap_or_default()
    }
    /// The corner speed's added term (speed Q12: GT2's 1138 per km/h, as its corner offset).
    pub fn speed_add(&self, line: crate::components::race::AiLine, i: usize) -> i32 {
        self.node(line, i).speed_kmh as i32 * 1138
    }
    /// The braking distance's factor (Q12), at least 0.1 (410).
    pub fn brake_q12(&self, line: crate::components::race::AiLine, i: usize) -> i32 {
        (4096 + self.node(line, i).brake_pct as i32 * 4096 / 100).max(410)
    }
}

/// Which segment holds a distance (`80035BF4`'s result).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Segment {
    /// Before the first node: from node `count - 1` (wrapped) to node 0.
    BeforeFirst {
        from: usize,
    },
    /// At or past the last node: from node `count - 1` to node 0 of the next lap.
    PastLast {
        from: usize,
    },
    Inside {
        from: usize,
        to: usize,
    },
    Missed,
}

/// GT2's own pit lanes whose way in begins where line 3 is already swinging over to the pits, 15 to 100 m before a wall: a car
/// that comes at racing speed is still meters beside the line there, and meets the wall of the lane's mouth. How much
/// earlier it begins for them, m, and whether cars go in one at a time ([`CourseHints::in_turn`]): on Grindelwald the end of the
/// wall stands beside the racing line, and a car hit from behind lands on it.
pub const EARLIER: &[(&str, i32, bool)] = &[
    ("gt2-grindel", 150, true),
    ("gt2-gtest", 150, true),
    ("gt2-rev_mountain", 100, false),
    ("gt2-rev_roma", 100, false),
    ("gt2-rev_roma_short", 100, false),
    ("gt2-rev_testline", 150, false),
    ("gt2-s_speed", 100, false),
    ("gt2-seattle_r", 100, false),
    ("gt2-speed2p", 100, false),
];

/// Imported ways into the pits with a bend of 20 m between walls at the mouth: at 60 km/h and steering for a point 16 m ahead a car cut
/// it by 2 m and met the corner of the wall.
pub const TIGHT: &[&str] = &["gt4-r-paris-tarmac"];

impl AiLines {
    /// The lanes of [`EARLIER`] begin earlier, and are driven as an imported course's ([`CourseHints::narrow_lane`]). Whether course
    /// `id` is one; a mod's copy goes as the course. Not GT2's: modern physics only, by the recording's `gt2-lanes`.
    pub fn earlier_way_in(&mut self, id: &str) -> bool {
        let id = id.split('~').next().unwrap_or(id);
        let half = self.half_length();
        let Some(&(_, by, in_turn)) = EARLIER.iter().find(|e| e.0 == id) else { return false };
        let Some([first, one, two, first_box, ..]) = self.lines[AiLine::PitLane as usize].as_mut().map(|l| &mut l.nodes[..]) else {
            return false;
        };
        // (GT2 counts the lane from the half lap on)
        first.distance.0 = (first.distance.0 - (by << 16)).max(half + (5 << 16)).min(first.distance.0);
        // (at mark 2 a car that missed the mouth goes on racing: before any car turns to its box, 25 m ahead of it. On
        // Grindelwald it lay after that for the first box, whose car then stopped on the circuit's side of the wall, for good)
        two.distance.0 = two.distance.0.min(first_box.distance.0 - (30 << 16)).max(one.distance.0 + (1 << 16));
        self.hints = Some(std::sync::Arc::new(CourseHints { narrow_lane: true, in_turn, wall_ends_it: true, ..Default::default() }));
        true
    }

    /// The way into the pits of [`TIGHT`] is driven by a nearer point of the line. Whether course `id` is one; a mod's copy goes as the
    /// course. Modern physics only, for recordings with the Difficulty row.
    pub fn tight_way_in(&mut self, id: &str) -> bool {
        let is = TIGHT.contains(&id.split('~').next().unwrap_or(id));
        if is {
            std::sync::Arc::make_mut(self.hints.get_or_insert_default()).way_in_look_m = 10;
        }
        is
    }

    pub fn get(&self, line: AiLine) -> Option<&AiLineData> {
        self.lines[line as usize].as_ref()
    }

    pub fn has(&self, line: AiLine) -> bool {
        self.get(line).is_some()
    }

    fn line(&self, line: AiLine) -> &AiLineData {
        self.get(line).expect("the car's AI line exists")
    }

    fn len(&self) -> i32 {
        self.course_length.0
    }

    /// Half the course length, rounded toward zero (the "first half of the lap" tests).
    pub fn half_length(&self) -> i32 {
        let l = self.len();
        (l + (l < 0) as i32) >> 1
    }

    /// `80035BF4`: the segment of `line` holding course distance `p`, searching outward from node `hint`.
    fn search(&self, line: AiLine, hint: usize, p: i32) -> Segment {
        let l = self.line(line);
        let n = l.count as i32;
        let d = |i: i32| l.nodes[i as usize].distance.0;
        if p < d(0) {
            return Segment::BeforeFirst { from: (n - 1) as usize };
        }
        if p >= d(n - 1) {
            return Segment::PastLast { from: (n - 1) as usize };
        }
        let mut t = 0;
        let mut p1 = hint as i32;
        while n >= t {
            p1 = if t & 1 == 0 { p1 - t } else { p1 + t };
            let mut a0 = p1;
            if p1 < 0 {
                a0 += n;
            } else if p1 >= n {
                a0 -= n;
            }
            if a0 != 0 {
                let mut t0 = a0 - 1;
                if t0 < 0 {
                    t0 += n;
                }
                if p >= d(t0) && p < d(a0) {
                    return Segment::Inside {
                        from: t0 as usize,
                        to: a0 as usize,
                    };
                }
            }
            t += 1;
        }
        reach(Branch::SegmentMissed);
        Segment::Missed
    }

    /// `80035D14`: the point of `line` at course distance `p` (wrapped into one lap): along the straight, or along
    /// the arc of the segment's first node. `None` when the search misses.
    pub fn point(&self, t: &ClassicTables, line: AiLine, hint: usize, mut p: i32) -> Option<(i32, i32)> {
        let len = self.len();
        if p < 0 {
            p += len;
        } else if p >= len {
            p -= len;
        }
        let nd = &self.line(line).nodes;
        let (from, to, a, b) = match self.search(line, hint, p) {
            Segment::BeforeFirst { from } => (
                from,
                0,
                p + len - nd[from].distance.0,
                nd[0].distance.0 + len - nd[from].distance.0,
            ),
            Segment::PastLast { from } => (
                from,
                0,
                p - nd[from].distance.0,
                nd[0].distance.0 + len - nd[from].distance.0,
            ),
            Segment::Inside { from, to } => (
                from,
                to,
                p - nd[from].distance.0,
                nd[to].distance.0 - nd[from].distance.0,
            ),
            Segment::Missed => return None,
        };
        let lo = (((a as i64) << 12) / b as i64) as i32;
        let (x1, y1, x0, y0) = (nd[from].x.0, nd[from].z.0, nd[to].x.0, nd[to].z.0);
        if nd[from].kind == NodeKind::Straight {
            return Some((q12_mul(lo, x0 - x1) + x1, q12_mul(lo, y0 - y1) + y1));
        }
        reach(Branch::PointOnArc);
        let mut r = nd[from].radius;
        let k = nd[from].heading & 0xFFF;
        let cx = x1 - q12_mul(t.cos(k), r);
        let cy = y1 + q12_mul(-t.sin(k), r);
        let mut a_ = t.atan2s(cx - x1, y1 - cy);
        let mut b_ = t.atan2s(cx - x0, y0 - cy);
        if r > 0 {
            if b_ < a_ {
                b_ += 4096;
            }
        } else {
            r = -r;
            if a_ < b_ {
                a_ += 4096;
            }
        }
        a_ += mul12_32(lo, b_ - a_);
        Some((cx - q12_mul(t.sin(a_), r), cy + q12_mul(t.cos(a_), r)))
    }

    /// `8003610C(4, ...)`: the point of the pit-lane line at distance `p` (distances unwrapped past the lap line).
    pub fn pit_point(&self, mut p: i32) -> Option<(i32, i32)> {
        let l = self.line(AiLine::PitLane);
        let (nd, n) = (&l.nodes, l.count);
        let len = self.len();
        if p < 0 {
            p += len;
        } else if p >= len {
            p -= len;
        }
        if p < self.half_length() {
            p += len;
        }
        if p < nd[0].distance.0 || p >= nd[n - 1].distance.0 {
            reach(Branch::PitPointOutside);
            return None;
        }
        let (mut s0, mut s2, mut s3) = (0, 0, 0);
        for v in 0..n - 1 {
            let d0 = nd[v].distance.0;
            s2 = v;
            s0 = v + 1;
            if p < d0 {
                continue;
            }
            let d1 = nd[v + 1].distance.0;
            if p < d1 {
                s3 = ((((p - d0) as i64) << 12) / (d1 - d0) as i64) as i32;
                break;
            }
        }
        let x = q12_mul(s3, nd[s0].x.0 - nd[s2].x.0) + nd[s2].x.0;
        let z = q12_mul(s3, nd[s0].z.0 - nd[s2].z.0) + nd[s2].z.0;
        Some((x, z))
    }

    /// `80036074`: whether the side selector line's segment at distance `d` is an arc (it swaps which passing line
    /// is "A"); false when the course has no selector or the search misses.
    pub fn selector(&self, mut hint: usize, d: i32) -> bool {
        let Some(l) = self.get(AiLine::SideSelector) else {
            reach(Branch::NoSideSelector);
            return false;
        };
        if l.count < hint {
            hint = 0;
        }
        match self.search(AiLine::SideSelector, hint, d) {
            Segment::BeforeFirst { from } | Segment::PastLast { from } | Segment::Inside { from, .. } => {
                l.nodes[from].kind != NodeKind::Straight
            }
            Segment::Missed => false,
        }
    }

    /// `80036778`: from the main line or passing line 1, passing line 2 (if the course has it).
    pub fn to_passing2(&self, from: AiLine) -> Option<AiLine> {
        (matches!(from, AiLine::Passing1 | AiLine::Main) && self.has(AiLine::Passing2)).then_some(AiLine::Passing2)
    }

    /// `800367B4`: from the main line or passing line 2, passing line 1.
    pub fn to_passing1(&self, from: AiLine) -> Option<AiLine> {
        (matches!(from, AiLine::Passing2 | AiLine::Main) && self.has(AiLine::Passing1)).then_some(AiLine::Passing1)
    }

    /// `800367F0`: passing choice "A" (the selector swaps the two).
    pub fn pass_a(&self, from: AiLine, hint: usize, d: i32) -> Option<AiLine> {
        if self.selector(hint, d) {
            self.to_passing1(from)
        } else {
            self.to_passing2(from)
        }
    }

    /// `8003683C`: passing choice "B".
    pub fn pass_b(&self, from: AiLine, hint: usize, d: i32) -> Option<AiLine> {
        if self.selector(hint, d) {
            self.to_passing2(from)
        } else {
            self.to_passing1(from)
        }
    }
}

/// The fallback order of lines (the race overlay's `80046CF4`, s8[7][5]; row 6 = 6, 0, 1, 2, 3 in the US Sim
/// overlay): game data read at load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineFallback(pub [[i8; 5]; 7]);

/// `8003588C`: the first line of fallback row `k` that the course has. `None` when the row ends (a negative
/// entry: GT2 then tests the block's eighth word, outside the slice's paths).
pub fn first_line(lines: &AiLines, fallback: &LineFallback, k: usize) -> Option<AiLine> {
    for &v in &fallback.0[k.min(6)] {
        if v < 0 {
            reach(Branch::FallbackRowEnded);
            return None;
        }
        let line = AiLine::from_code(v as u8).expect("a line kind 0..6");
        if lines.has(line) {
            return Some(line);
        }
        reach(Branch::FallbackNextLine);
    }
    reach(Branch::FallbackRowEnded);
    None
}

/// The AI lines from the course file: GT2's loader `80038D4C`, line kinds in the order 6, 0, 1, 2, 5,
/// 3, 4 (`80046D18`): per node the section (located along the line from the grid's first slot: straights in
/// 20 m steps, arcs in 15-degree steps, `800386A0`; the pit lane's nodes from the main line's sections,
/// `80038C34`), the course distance (`80028514`; the pit lane's unwrapped past the line), and the road height,
/// pitch, bank, surface and shade from five probes (`8003898C`; not on the side selector). The arcs' kinds become
/// 1 or 2 by the radius sign (2 negative; the side selector's always 1). `after_block`: the ten words after the
/// block's last line (the bytes GT2 finds past its last node in RAM: the course file's end is followed by the
/// `.trp` loaded there before), or zeros.
pub fn build_from_course(
    course: &crate::course::Course,
    fallback: &LineFallback,
    t: &ClassicTables,
    after_block: [i32; 10],
) -> AiLines {
    let raw = build_raw_m(course, fallback, t, &mut ());
    let w = course.length;
    // the typed lines, each with the node after its last: the block's next bytes (the next line's count and first
    // node), or the words after the block for the last line
    // (a line with no node is no line: six of GT2's developer courses have one, and GT2 reads the 0x28 bytes before it
    // as its node -1)
    let present: Vec<usize> = (0..7).filter(|&k| raw[k].as_ref().is_some_and(|l| !l.is_empty())).collect();
    let mut lines: [Option<AiLineData>; 7] = Default::default();
    for (pi, &k) in present.iter().enumerate() {
        let nodes = raw[k].as_ref().unwrap();
        let tail: [i32; 10] = match present.get(pi + 1) {
            Some(&nk) => {
                let nn = raw[nk].as_ref().unwrap();
                let mut v = [0i32; 10];
                v[0] = nn.len() as i32;
                if let Some(f) = nn.first() {
                    v[1..].copy_from_slice(&f[..9]);
                }
                v
            }
            None => after_block,
        };
        let typed = |r: &[i32; 10]| AiNode {
            kind: NodeKind::from_code(r[0] as u8),
            x: PhysLen(r[1]),
            z: PhysLen(r[2]),
            height: PhysLen(r[3]),
            section: r[4] as i16,
            surface: (r[4] >> 16) as i8,
            shade: (r[4] >> 24) as u8,
            distance: CourseDistanceQ(r[5]),
            radius: r[6],
            pitch: r[7],
            bank: r[8],
            heading: r[9],
        };
        let mut v: Vec<AiNode> = nodes.iter().map(typed).collect();
        v.push(typed(&tail));
        lines[k] = Some(AiLineData {
            count: nodes.len(),
            nodes: v,
        });
    }
    // (an imported course's pit lane has bends GT2's speeds are too high for)
    let hints = course.pit_nodes.as_ref().map(|p| {
        let slower = |s: &u8| NodeHint { speed_kmh: -(*s.min(&100) as i8), ..Default::default() };
        let mut h = CourseHints { narrow_lane: true, ..Default::default() };
        h.lines[AiLine::PitLine as usize] = Some(p.slower.iter().map(slower).collect());
        std::sync::Arc::new(h)
    });
    AiLines {
        lines,
        course_length: CourseDistanceQ(w),
        hints,
    }
}

/// The node records `80038D4C` leaves, by line kind: per node the ten words of GT2's 0x28-byte
/// record (kind, x, z, height, section | surface << 16 | shade << 24, distance, radius, pitch, bank, heading), from
/// the course's line definitions. `m` meters what GT2's loader does on the way ([`crate::course::CourseMeter`]): the
/// port's bridge writes these records where GT2's loader would and charges the game its time.
pub fn build_raw_m(
    course: &crate::course::Course,
    fallback: &LineFallback,
    t: &ClassicTables,
    m: &mut impl crate::course::CourseMeter,
) -> [Option<Vec<[i32; 10]>>; 7] {
    use crate::course::CoursePoint;
    // 80038D4C's entry
    m.enter(1);
    let w = course.length;
    let half = w / 2;
    // the nodes as GT2's 0x28-byte records: kind, x, z, height, section | surface << 16 | shade << 24, distance,
    // radius, pitch, bank, heading
    let mut raw: [Option<Vec<[i32; 10]>>; 7] = Default::default();
    for (k, l) in course.ai_lines.iter().enumerate() {
        raw[k] = l.as_ref().map(|nodes| {
            nodes
                .iter()
                .map(|n| [n.kind, n.x, n.z, 0, 0, 0, n.radius, 0, 0, n.heading])
                .collect()
        });
    }
    let grid0 = course.grid_slots.first().copied().unwrap_or_default();
    let grid0 = CoursePoint {
        x: grid0[0],
        y: grid0[1],
        z: grid0[2],
    };
    // 80028768: the section of a physics point (its own entry, then 80028320)
    fn locate(
        course: &crate::course::Course,
        hint: u16,
        x: i32,
        z: i32,
        m: &mut impl crate::course::CourseMeter,
    ) -> u16 {
        m.enter(1);
        course.locate_m(
            hint,
            CoursePoint {
                x: x << 4,
                y: 0,
                z: (z << 4).wrapping_neg(),
            },
            m,
        )
    }
    let order: [usize; 7] = [6, 0, 1, 2, 5, 3, 4];
    for &k in &order {
        // a pass of the loop over the line kinds (each poll point at its own place: GT2's `__divdi3` runs as the
        // disc's code and takes an interrupt that falls inside it, so a poll point moved across one moves the
        // interrupt)
        m.poll(1);
        let Some(mut nodes) = raw[k].take() else { continue };
        m.line(k);
        let mut tex = course.nearest_section_m(grid0, m);
        for j in 0..nodes.len() {
            // a pass of the loop over the line's nodes
            m.poll(1);
            let (x, z) = (nodes[j][1], nodes[j][2]);
            if k != 4 {
                if j == 0 {
                    tex = locate(course, tex, x, z, m);
                } else {
                    // 800386A0: along the segment from node j - 1
                    let p = j - 1;
                    let prev = nodes[p];
                    let seg = SegmentStart {
                        kind: prev[0],
                        x: prev[1],
                        z: prev[2],
                        radius: prev[6],
                        heading: prev[9],
                    };
                    tex = segment_walk_m(course, t, seg, x, z, tex, k, m, |m, kind| {
                        m.store(k, p, 0, 4, kind);
                    });
                    if let Some(kind) = seg.new_kind(k) {
                        nodes[p][0] = kind;
                    }
                }
            } else {
                // 80038C34: the first main-line node whose section finds a road under this point
                let main = first_line_raw(&raw, fallback, 6).and_then(|k| raw[k].as_ref());
                let sections: Vec<i16> = main
                    .map(|ml| ml.iter().map(|mn| mn[4] as i16).collect())
                    .unwrap_or_default();
                if let Some(s) = pit_node_section_m(course, main.is_some(), &sections, x, z, m) {
                    tex = s.section;
                }
            }
            // (an imported course's pit lane knows where it is)
            let given = course.pit_nodes.as_ref().filter(|_| k == 3 || k == 4).and_then(|p| p.at[k - 3].get(j)).copied();
            tex = given.map_or(tex, |g| g.0);
            m.store(k, j, 0x10, 2, tex as i32);
            // 80028BF8, then 80028514
            m.enter(1);
            let dist = course
                .track_distance_m(
                    tex,
                    CoursePoint {
                        x: x << 4,
                        y: 0,
                        z: (z << 4).wrapping_neg(),
                    },
                    m,
                )
                .0;
            let dist = given.map_or(dist, |g| g.1);
            let node = &mut nodes[j];
            node[3] = 0;
            node[4] = tex as i32 & 0xFFFF;
            node[5] = dist;
            node[7] = 0;
            node[8] = 0;
            m.store(k, j, 0x14, 4, dist);
            for (o, n) in [(0x0C, 4), (0x1C, 4), (0x20, 4), (0x12, 1), (0x13, 1)] {
                m.store(k, j, o, n, 0);
            }
            if k != 5 {
                if let Some(pr) = node_probe(course, t, x, z, node[9], tex, m) {
                    node[3] = pr.0;
                    node[7] = pr.1;
                    node[8] = pr.2;
                    node[4] = (tex as i32 & 0xFFFF) | (pr.3 as i32) << 16 | (pr.4 as i32) << 24;
                    for (o, n, v) in [
                        (0x0C, 4, pr.0),
                        (0x1C, 4, pr.1),
                        (0x20, 4, pr.2),
                        (0x12, 1, pr.3 as i32),
                        (0x13, 1, pr.4 as i32),
                    ] {
                        m.store(k, j, o, n, v);
                    }
                }
            }
            if k == 4 && node[5] < half {
                node[5] = node[5].wrapping_add(w);
                m.store(k, j, 0x14, 4, node[5]);
            }
        }
        raw[k] = Some(nodes);
    }
    raw
}

/// The node a segment of an AI line starts from (`800386A0` reads it from the node before: kind word, x, z, radius,
/// heading).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SegmentStart {
    pub kind: i32,
    pub x: i32,
    pub z: i32,
    pub radius: i32,
    pub heading: i32,
}

impl SegmentStart {
    /// The kind word `800386A0` stores into the start node of an arc on line `line`: 1 (radius > 0, and always on
    /// line 5) or 2. `None` for a straight (kind word 0), which keeps its word.
    pub fn new_kind(&self, line: usize) -> Option<i32> {
        (self.kind != 0).then_some(if line == 5 || self.radius > 0 { 1 } else { 2 })
    }
}

/// `80038660(x, z, hint)` -> `80028768`: the section of a physics point, walked from `hint` (both entries, then
/// `80028320`).
pub fn locate_xz_m(
    course: &crate::course::Course,
    hint: u16,
    x: i32,
    z: i32,
    m: &mut impl crate::course::CourseMeter,
) -> u16 {
    m.enter(2);
    course.locate_m(
        hint,
        crate::course::CoursePoint {
            x: x << 4,
            y: 0,
            z: (z << 4).wrapping_neg(),
        },
        m,
    )
}

/// `8007596C` metered (its entry).
fn q12_metered(a: i32, b: i32, m: &mut impl crate::course::CourseMeter) -> i32 {
    m.enter(1);
    q12_mul(a, b)
}

/// `80081A00` (and the `80082D24` it calls), metered with the GTE's leading-bit count it leaves.
fn atan2s_metered(t: &ClassicTables, a0: i32, a1: i32, m: &mut impl crate::course::CourseMeter) -> i32 {
    m.enter(2);
    m.lzc(((a1 ^ (a1 >> 31)) | (a0 ^ (a0 >> 31))) as u32);
    t.atan2s(a0, a1)
}

/// `800386A0(nodes, j, hint, line)`: the section of node `j` (at x1, z1), walked from `hint` along the segment
/// from node `j - 1` (`seg`), locating each step (`80038660`):
///
/// * a straight (kind word 0) in `n = len2_approx(x0 - x1, z0 - z1) / 81920` steps (20 m; at least 1), step `i` at
///   `q12_mul((i << 12) / n, x1 - x0) + x0` (and z);
/// * an arc around the center `(x0 - q12_mul(cos a, r), z0 + q12_mul(-sin a, r))` from the start node's angle
///   `a0 = atan2s(cx - x0, z0 - cz)` to the end's `a1`, in `n = sweep / 170` steps (15 degrees, 4096 a turn; at
///   least 1); the start node's kind word becomes [`SegmentStart::new_kind`] (`kind_store`, at its place in the
///   time: after the two angles).
///
/// Metered as GT2's call tree (`800386A0`'s entry, `8003C30C`, the products, the loops' passes, the locates).
#[allow(clippy::too_many_arguments)]
pub fn segment_walk_m<M: crate::course::CourseMeter>(
    course: &crate::course::Course,
    t: &ClassicTables,
    seg: SegmentStart,
    x1: i32,
    z1: i32,
    hint: u16,
    line: usize,
    m: &mut M,
    mut kind_store: impl FnMut(&mut M, i32),
) -> u16 {
    m.enter(1);
    let (x0, y0, y1) = (seg.x, seg.z, z1);
    let mut tex = hint;
    if seg.kind == 0 {
        m.enter(1);
        let mut n = classic_core::math::len2_approx(x0.wrapping_sub(x1), y0.wrapping_sub(y1)) / 81920;
        if n == 0 {
            n = 1;
        }
        for i in 1..=n {
            // a pass of the loop, the two products, 80038660 and its 80028768
            m.poll(1);
            let s = (i << 12) / n;
            let px = q12_metered(s, x1.wrapping_sub(x0), m).wrapping_add(x0);
            let py = q12_metered(s, y1.wrapping_sub(y0), m).wrapping_add(y0);
            tex = locate_xz_m(course, tex, px, py, m);
        }
    } else {
        let mut r = seg.radius;
        let ma = seg.heading & 0xFFF;
        let sn = -t.sin(ma);
        let cx = x0.wrapping_sub(q12_metered(t.cos(ma), r, m));
        let cy = y0.wrapping_add(q12_metered(sn, r, m));
        let mut a0 = atan2s_metered(t, cx.wrapping_sub(x0), y0.wrapping_sub(cy), m);
        let mut a1 = atan2s_metered(t, cx.wrapping_sub(x1), y1.wrapping_sub(cy), m);
        let mut n;
        if r > 0 {
            if a1 < a0 {
                a1 += 4096;
            }
            n = (a1 - a0) / 170;
        } else {
            r = r.wrapping_neg();
            if a0 < a1 {
                a0 += 4096;
            }
            n = (a0 - a1) / 170;
        }
        if n == 0 {
            n = 1;
        }
        kind_store(m, seg.new_kind(line).unwrap_or(1));
        for i in 1..=n {
            m.poll(1);
            let a = (a0.wrapping_add(q12_metered((i << 12) / n, a1.wrapping_sub(a0), m))) & 0xFFF;
            let px = cx.wrapping_sub(q12_metered(t.sin(a), r, m));
            let py = cy.wrapping_add(q12_metered(t.cos(a), r, m));
            tex = locate_xz_m(course, tex, px, py, m);
        }
    }
    tex
}

/// What `80038C34(&section, x, z, &height)` finds: the section and the road height (physics length).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PitNode {
    pub section: u16,
    pub height: i32,
}

/// `80038C34(&section, x, z, &height)`: a pit lane node's section. The main line (`8003588C(6)`: the first of
/// lines 6, 0, 1, 2, 3 the course has; `has_main` false when none) is walked node by node (`main_sections`: each
/// node's section word); the first whose section finds a road under (x, z) from 100 m up (`8002888C`) gives the
/// section that probe located. `None`: no main line, or no road under the point from any of its nodes.
pub fn pit_node_section_m(
    course: &crate::course::Course,
    has_main: bool,
    main_sections: &[i16],
    x: i32,
    z: i32,
    m: &mut impl crate::course::CourseMeter,
) -> Option<PitNode> {
    // 80038C34's entry and 8003588C's
    m.enter(2);
    if !has_main {
        return None;
    }
    for &s in main_sections {
        m.poll(1);
        let mut hint = s as u16;
        let h = course.probe_height_m(&mut hint, x, z, m);
        if h != 0x7FFF_FFFF {
            return Some(PitNode {
                section: hint,
                height: h,
            });
        }
    }
    None
}

/// `8003588C` on the loader's own lines.
fn first_line_raw(raw: &[Option<Vec<[i32; 10]>>; 7], fallback: &LineFallback, k: usize) -> Option<usize> {
    fallback.0[k.min(6)]
        .iter()
        .take_while(|&&v| v >= 0)
        .map(|&v| v as usize)
        .find(|&v| v < 7 && raw[v].is_some())
}

/// `8003898C`: the road under an AI node (height, pitch and bank from the probes half a meter to each side and
/// ahead / behind, surface, shade), or `None` when the center or both of a pair miss.
fn node_probe(
    course: &crate::course::Course,
    t: &ClassicTables,
    x: i32,
    z: i32,
    heading: i32,
    hint: u16,
    m: &mut impl crate::course::CourseMeter,
) -> Option<(i32, i32, i32, u8, u8)> {
    let r = node_probe_m(course, t, x, z, heading, hint, m);
    r.found.then_some((r.centre, r.pitch, r.bank, r.surface, r.shade))
}

/// What `8003898C(&h, &pitch, &bank, &surface, &shade, &zone, x, z, heading, hint)` gives its caller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NodeProbe {
    /// The result (1): the center and at least one point of each pair found road; `centre`, `pitch` and `bank` are
    /// stored only then.
    pub found: bool,
    /// The center's height in physics length (`>> 4`), 0x7FFFFFFF when the center missed.
    pub centre: i32,
    /// `atan2s` of the height step ahead / behind and to the sides (4096 a turn).
    pub pitch: i32,
    pub bank: i32,
    /// The center's face (all three 0 when the center missed): stored on every call, before the side probes.
    pub surface: u8,
    pub shade: u8,
    /// The face's zone flags masked to bit 1 (the pit lane).
    pub zone: u8,
}

/// [`NodeProbe`] of the physics point (x, z) with the node's heading, located from section `hint` (`8003898C`):
/// the center from 100 m up (`800287BC`), then four points half a meter away (`t8 = q12_mul(sin a, 2048)`,
/// `t10 = q12_mul(cos a, 2048)`: `(x - t8, z + t10)`, `(x + t8, z - t10)`, `(x - t10, z - t8)`, `(x + t10, z + t8)`,
/// `8002888C`, each located from the one before). Metered as GT2's call tree.
pub fn node_probe_m(
    course: &crate::course::Course,
    t: &ClassicTables,
    x: i32,
    z: i32,
    heading: i32,
    hint: u16,
    m: &mut impl crate::course::CourseMeter,
) -> NodeProbe {
    use crate::course::CoursePoint;
    // 8003898C's entry and its two products
    m.enter(3);
    let t8 = q12_mul(t.sin(heading), 2048);
    let t10 = q12_mul(t.cos(heading), 2048);
    let c = course.probe_m(
        hint,
        CoursePoint {
            x: x << 4,
            y: 0x64_0000,
            z: (z << 4).wrapping_neg(),
        },
        m,
    );
    let mut h = hint;
    let (centre, surface, shade, zone) = if c.height == 0x7FFF_FFFF {
        (0x7FFF_FFFF, 0, 0, 0)
    } else {
        (c.height >> 4, c.surface, c.shade, c.zone & 2)
    };
    let t19 = course.probe_height_m(&mut h, x - t8, z + t10, m);
    let t20 = course.probe_height_m(&mut h, x + t8, z - t10, m);
    let t21 = course.probe_height_m(&mut h, x - t10, z - t8, m);
    let t22 = course.probe_height_m(&mut h, x + t10, z + t8, m);
    const MISS: i32 = 0x7FFF_FFFF;
    let miss = NodeProbe {
        found: false,
        centre,
        pitch: 0,
        bank: 0,
        surface,
        shade,
        zone,
    };
    if centre == MISS || (t19 == MISS && t20 == t19) || (t21 == MISS && t22 == t21) {
        return miss;
    }
    let mut atan = |a0: i32, a1: i32| {
        m.enter(2);
        m.lzc(((a1 ^ (a1 >> 31)) | (a0 ^ (a0 >> 31))) as u32);
        t.atan2s(a0, a1)
    };
    let pitch = if t19 == MISS {
        atan(centre.wrapping_sub(t20), 2048)
    } else if t20 == MISS {
        atan(t19.wrapping_sub(centre), 2048)
    } else {
        atan(t19.wrapping_sub(t20), 4096)
    };
    let bank = if t21 == MISS {
        atan(centre.wrapping_sub(t22), 2048)
    } else if t22 == MISS {
        atan(t21.wrapping_sub(centre), 2048)
    } else {
        atan(t21.wrapping_sub(t22), 4096)
    };
    NodeProbe {
        found: true,
        pitch,
        bank,
        ..miss
    }
}

engine_storage::keep_words!(NodeKind { Straight, Arc1, Arc2, Other(code: u8) });

#[cfg(test)]
mod tests;
