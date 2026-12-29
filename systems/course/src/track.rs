//! One interface over a loaded course for everything outside the classic tick:
//! the
//! sweep's fall-through check, the game's drawing, later the AI and the camera crates. The classic tick keeps
//! calling [`Course`] directly, in GT2's integers.
//!
//! Two implementations:
//!
//! * [`Gt2Exact`]: a GT2 course from its classic block ([`crate::gt2::from_block`]): GT2's rule (the located section
//!   and up to 8 sections each way), drawn in its own frame;
//! * [`WholeCourse`]: an imported course presented from its record ([`crate::present::present`]): the whole-course
//!   lookup ([`crate::whole`]), drawn through its [`DrawFrame`].
//!
//! Points are in the physics frame in meters, as `physics::CarState::position` holds them: x, y across (GT2's course
//! z negated), z up. A probe from a point looks for the road under it at that height (the whole-course rule picks
//! the level nearest it; GT2's rule has no levels).

use std::sync::Arc;

use crate::course::{Course, CoursePoint, Lookup};
use crate::present::{DrawFrame, Presented};

/// Course units per meter.
const UNITS: f64 = 65536.0;
/// GT2's AI node units per meter (course / 16).
const NODE_UNITS: f64 = 4096.0;
/// GT2's probe miss.
const MISS: i32 = 0x7FFF_FFFF;

/// The road under a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// The road's height (meters, physics z).
    pub height_m: f64,
    /// GT2's surface code (0 tarmac, 1 kerb, 2 grass, 3 gravel, 4 off road, 5 dirt, 6 out of bounds).
    pub surface: u8,
    /// The face is on the pit lane (zone bit 1).
    pub pit: bool,
    /// The section the point was located in (the next query's hint).
    pub section: u16,
}

/// A wall near a point: its two ends (meters, physics x and y) and its feet's height band (meters).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallNear {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub low_m: f64,
    pub high_m: f64,
}

/// A grid slot: the place (meters, physics frame) and the heading (radians; the car faces (sin h, cos h) in x, y).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSlot {
    pub position_m: [f64; 3],
    pub heading_rad: f64,
}

/// A loaded course as the systems outside the classic tick read it.
pub trait Track {
    /// GT2's typed course (the classic tick's input, in GT2's integers).
    fn course(&self) -> &Arc<Course>;
    /// The transform from the course's drawables (its OVol `Course` cells) to the physics frame.
    fn draw_frame(&self) -> DrawFrame;
    /// How the road and walls near a point are searched.
    fn lookup(&self) -> Lookup {
        self.course().lookup
    }
    /// The lap's length (meters).
    fn length_m(&self) -> f64 {
        f64::from(self.course().length) / UNITS
    }
    /// The section holding `p`, searched from `hint` (GT2's start-plane walk).
    fn locate(&self, hint: u16, p: [f64; 3]) -> u16 {
        self.course().locate(hint, course_point(p))
    }
    /// The road under `p` (None: no road face there).
    fn probe(&self, hint: u16, p: [f64; 3]) -> Option<Ground> {
        let h = self.course().probe(hint, course_point(p));
        (h.height != MISS).then(|| Ground {
            height_m: f64::from(h.height) / UNITS,
            surface: h.surface,
            pit: h.zone & 2 != 0,
            section: h.section,
        })
    }
    /// The distance along the lap of `p` (meters, wrapped at the lap).
    fn distance_m(&self, hint: u16, p: [f64; 3]) -> f64 {
        f64::from(self.course().track_distance(hint, course_point(p)).0) / UNITS
    }
    /// The walls within `radius_m` of `p` (across, by their boxes) that a car at `p`'s height can meet.
    fn walls_near(&self, hint: u16, p: [f64; 3], radius_m: f64) -> Vec<WallNear>;
    /// The sector split distances along the lap (meters); the lap line is at 0.
    fn splits_m(&self) -> Vec<f64> {
        self.course().splits.iter().map(|&d| f64::from(d) / UNITS).collect()
    }
    /// The grid slots in GT2's order.
    fn grid(&self) -> Vec<GridSlot> {
        let c = self.course();
        let h = f64::from(c.grid_heading) / 4096.0 * std::f64::consts::TAU;
        c.grid_slots
            .iter()
            .map(|g| GridSlot {
                position_m: [
                    f64::from(g[0]) / UNITS,
                    -f64::from(g[2]) / UNITS,
                    f64::from(g[1]) / UNITS,
                ],
                heading_rad: h,
            })
            .collect()
    }
    /// AI line `kind`'s nodes (meters, physics x and y), as the course stores them (0..6; 6 the racing line).
    fn ai_line(&self, kind: usize) -> Option<Vec<[f64; 2]>> {
        let l = self.course().ai_lines.get(kind)?.as_ref()?;
        Some(
            l.iter()
                .map(|n| [f64::from(n.x) / NODE_UNITS, f64::from(n.z) / NODE_UNITS])
                .collect(),
        )
    }
}

/// A physics-frame point (meters) in GT2's course frame (course units: x, height, z = -y).
pub fn course_point(p: [f64; 3]) -> CoursePoint {
    let u = |m: f64| (m * UNITS).round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
    CoursePoint {
        x: u(p[0]),
        y: u(p[2]),
        z: u(-p[1]),
    }
}

/// A wall of section `s` in meters with its feet's band.
fn wall_m(c: &Course, s: u16, w: u16) -> Option<WallNear> {
    let sec = c.sections.get(s as usize)?;
    let wall = sec.walls.get(w as usize)?;
    let o = [0usize, 1, 2].map(|a| f64::from(sec.centre[a] & 0xFFC0_0000u32 as i32));
    let at = |i: u16| {
        let v = sec
            .vertices
            .get(crate::course::vertex_index(i, sec.vertices.len()))
            .copied()
            .unwrap_or_default();
        [
            (o[0] + f64::from(v.x) * 1024.0) / UNITS,
            (o[1] + f64::from(v.y) * 1024.0) / UNITS,
            (o[2] + f64::from(v.z) * 1024.0) / UNITS,
        ]
    };
    let (a, b) = (at(wall.a), at(wall.b));
    Some(WallNear {
        a: [a[0], -a[2]],
        b: [b[0], -b[2]],
        low_m: a[1].min(b[1]),
        high_m: a[1].max(b[1]),
    })
}

fn near(w: &WallNear, p: [f64; 3], r: f64) -> bool {
    let (lo, hi) = (
        [w.a[0].min(w.b[0]) - r, w.a[1].min(w.b[1]) - r],
        [w.a[0].max(w.b[0]) + r, w.a[1].max(w.b[1]) + r],
    );
    (lo[0]..=hi[0]).contains(&p[0]) && (lo[1]..=hi[1]).contains(&p[1])
}

/// A GT2 course (its classic block): GT2's lookup, drawn as it is.
#[derive(Clone, Debug)]
pub struct Gt2Exact {
    pub course: Arc<Course>,
}

impl Gt2Exact {
    pub fn new(course: Arc<Course>) -> Gt2Exact {
        Gt2Exact { course }
    }
}

impl Track for Gt2Exact {
    fn course(&self) -> &Arc<Course> {
        &self.course
    }

    fn draw_frame(&self) -> DrawFrame {
        DrawFrame::IDENTITY
    }

    /// GT2's walls have no height: the walls of the located section and up to 8 sections each way (the wall test's
    /// reach, `800288F4`).
    fn walls_near(&self, hint: u16, p: [f64; 3], radius_m: f64) -> Vec<WallNear> {
        let c = &self.course;
        let s0 = self.locate(hint, p);
        let mut secs = vec![s0];
        let (mut a, mut b) = (s0, s0);
        for _ in 0..8 {
            a = c.sections.get(a as usize).map_or(a, |s| s.prev);
            b = c.sections.get(b as usize).map_or(b, |s| s.next);
            secs.extend([a, b]);
        }
        secs.sort_unstable();
        secs.dedup();
        let mut out = Vec::new();
        for s in secs {
            let n = c.sections.get(s as usize).map_or(0, |x| x.walls.len());
            out.extend(
                (0..n as u16)
                    .filter_map(|w| wall_m(c, s, w))
                    .filter(|w| near(w, p, radius_m)),
            );
        }
        out
    }
}

/// An imported course presented from its record: the whole-course lookup, drawn through its [`DrawFrame`].
#[derive(Clone, Debug)]
pub struct WholeCourse {
    pub course: Arc<Course>,
    pub frame: DrawFrame,
}

impl WholeCourse {
    pub fn new(p: &Presented) -> WholeCourse {
        WholeCourse {
            course: Arc::new(p.course.clone()),
            frame: p.draw_frame(),
        }
    }
}

impl Track for WholeCourse {
    fn course(&self) -> &Arc<Course> {
        &self.course
    }

    fn draw_frame(&self) -> DrawFrame {
        self.frame
    }

    /// Every wall whose box meets the box around `p` and whose height band holds `p`'s height
    /// ([`crate::whole::wall_band_holds`]).
    fn walls_near(&self, _hint: u16, p: [f64; 3], radius_m: f64) -> Vec<WallNear> {
        let c = &self.course;
        let q = course_point(p);
        let r = (radius_m * UNITS) as i32;
        let mut pairs = Vec::new();
        c.whole_index().walls_in(
            [q.x.saturating_sub(r), q.z.saturating_sub(r)],
            [q.x.saturating_add(r), q.z.saturating_add(r)],
            &mut pairs,
        );
        pairs
            .into_iter()
            .filter(|&(s, w)| c.whole_index().wall_holds(s, w, q.y))
            .filter_map(|(s, w)| wall_m(c, s, w))
            .filter(|w| near(w, p, radius_m))
            .collect()
    }
}

#[cfg(test)]
mod tests;
