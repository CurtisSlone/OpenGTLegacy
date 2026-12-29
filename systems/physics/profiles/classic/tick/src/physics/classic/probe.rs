//! T10 on typed data: GT2's stages C, D and E: the probe points (`800432A8`: the bump speed factor and the four
//! wheel points; its `8004315C` offsets are recomputed here, not stored: T11 owns them and the basis does not change
//! in between), the road probes (`800433FC` -> `800287BC`: [`Course::probe`]) and their results (`80043498`: the
//! wheel heights, surface and shade, the surface bumps, the section hint, the pit-lane flag and the course cut with
//! `800419D4` / `80041A64` / `80036B88`).

use classic_core::math::{len2_approx, mul12_32 as m12, mul12_floor};

use super::body::wheel_offsets_xz;
use super::marks::probe::{Branch, reach};
use crate::ai::lines::AiLines;
use crate::classic::ClassicTables;
use crate::components::car::{Ground, RigidBody};
use crate::components::race::AiLine;
use race::components::{CarRaceState, Penalty, RaceState};
use crate::components::spec::CarSpec;
use crate::components::wheel::{Surface, Suspension, WheelGround};
use crate::course::{Course, CoursePoint, ProbeHit};
use crate::resources::SurfaceTables;
use classic_core::units::{Classic, PhysLen, Vec3};

/// `800432A8`'s part per car: each wheel's bump speed factor (the patch speed x 82 >> 12, capped at 1.0) and its
/// probe point (the car position plus the wheel offset, in the course frame).
pub fn probe_points(
    spec: &CarSpec<Classic>,
    body: &RigidBody<Classic>,
    susp: &Suspension<Classic>,
    g: &mut WheelGround<Classic>,
) -> [CoursePoint; 4] {
    let xz = wheel_offsets_xz(spec, &body.basis);
    core::array::from_fn(|w| {
        let v = mul12_floor(
            len2_approx(susp.patch_velocity_long.0[w].0, susp.patch_velocity_lat.0[w].0),
            82,
        );
        g.bump_speed_factor.0[w] = (if v < 4097 { v } else { 4096 }) as i16;
        let p = body.position;
        CoursePoint::from_physics(Vec3 {
            x: PhysLen(p.x.0.wrapping_add(xz[w][0])),
            y: PhysLen(p.y.0.wrapping_add(xz[w][1])),
            z: PhysLen(p.z.0.wrapping_add(susp.offset.0[w].z.0)),
        })
    })
}

/// What the course-cut rule reads (`800419D4`: a player-driven car in race state 0, race kinds 3 and 6, not on a
/// dirt course).
#[derive(Clone, Copy, Debug)]
pub struct CutRule<'a> {
    pub applies: bool,
    /// The lap already has a penalty (car+0x726 != 0: last tick's lap state, or a hard hit raised earlier in this
    /// tick by T9, which GT2 writes before the probe).
    pub penalized: bool,
    /// The counter car+0x727 as the lap state holds it (the race flow's, cleared at the lap line).
    pub off_course_ticks: u8,
    /// Race kind 3 (license): four wheels off the road also cut.
    pub licence: bool,
    pub lines: &'a AiLines,
    pub distance: i32,
}

/// `80036B88(distance, 0)`: the distance lies inside the pit lane's cut range (node 1 .. node count-2 by course
/// distance; the lane needs at least 6 nodes).
pub fn in_pit_cut_range(lines: &AiLines, distance: i32) -> bool {
    let Some(l) = lines.get(AiLine::PitLane) else {
        return false;
    };
    let count = l.count as i32;
    if count < 6 {
        return false;
    }
    let v = lines.course_length.0;
    let mut a0 = distance;
    if a0 < v / 2 {
        a0 = a0.wrapping_add(v);
    }
    l.nodes[1].distance.0 < a0 && a0 < l.nodes[(count - 2) as usize].distance.0
}

/// What the course-cut check found (only while the rule applies and the lap has no penalty): the counter's new value
/// and whether the cut flags the lap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CutCheck {
    pub off_course_ticks: u8,
    pub penalty: Option<Penalty>,
}

/// `80043498`'s part per car: the probe hits into the wheels (heights, surface, shade, bumps), the section hint
/// (wheel 0's located section), the pit-lane flag and the course cut. Returns the cut check when it ran (the race
/// flow folds the counter and the penalty at T12).
#[allow(clippy::too_many_arguments)]
pub fn probe_results(
    hits: &[ProbeHit; 4],
    points: &[CoursePoint; 4],
    surfaces: &SurfaceTables,
    t: &ClassicTables,
    pit_lane_kind: bool,
    cut: &CutRule,
    ground: &mut Ground<Classic>,
    g: &mut WheelGround<Classic>,
) -> Option<CutCheck> {
    ground.section_hint = hits[0].section as i16;
    let (mut no_road, mut pit, mut off) = (0, 0, 0);
    for w in 0..4 {
        let h = &hits[w];
        if h.height == 0x7FFF_FFFF {
            reach(Branch::NoFace);
            no_road += 1;
            g.bump_height.0[w] = 0;
            continue;
        }
        let old = g.probe_height.0[w].0;
        g.probe_height.0[w] = PhysLen(h.height);
        g.ground_height.0[w] = PhysLen(h.height.wrapping_add(old) >> 5);
        g.surface.0[w] = Surface(h.surface);
        g.surface_attr.0[w] = h.shade;
        if h.zone & 2 != 0 {
            reach(Branch::PitZone);
            pit += 1;
        }
        if h.surface >= 2 {
            off += 1;
        }
        if h.surface == 6 {
            reach(Branch::OutOfBounds);
            g.surface.0[w] = Surface(5);
            no_road += 1;
        }
        let s = g.surface.0[w].0 as usize & 7;
        let amp = surfaces.bump_amplitude[s] as i32;
        if amp == 0 {
            g.bump_height.0[w] = 0;
            continue;
        }
        reach(Branch::Bump);
        let f = surfaces.bump_frequency[s] as i32;
        let a = mul12_floor(f, points[w].x);
        let b = mul12_floor(f, points[w].z.wrapping_neg());
        let mut v = t.sin(a) + t.cos(b);
        if surfaces.off_road[s] != 0 {
            reach(Branch::BumpSpeedScaled);
            v = m12(v, g.bump_speed_factor.0[w] as i32);
        }
        g.bump_height.0[w] = (v.wrapping_mul(amp) >> 12) as i16;
    }
    ground.in_pit_lane = pit != 0 && pit_lane_kind;
    if !cut.applies || cut.penalized {
        return None;
    }
    reach(Branch::CutChecked);
    let ticks = if no_road == 4 {
        reach(Branch::CutOutOfBounds);
        255
    } else if (pit == 4 && in_pit_cut_range(cut.lines, cut.distance)) || (cut.licence && off == 4) {
        reach(Branch::CutOffRoad);
        cut.off_course_ticks.wrapping_add(1)
    } else {
        return Some(CutCheck {
            off_course_ticks: 0,
            penalty: None,
        });
    };
    if ticks == 0 {
        // 255 + 1 wraps: counted, not flagged
        return Some(CutCheck {
            off_course_ticks: 0,
            penalty: None,
        });
    }
    reach(Branch::CutPenalty);
    Some(CutCheck {
        off_course_ticks: ticks,
        penalty: Some(Penalty::CourseCut),
    })
}

/// `800419D4`'s rule.
pub fn cut_applies(player_code: bool, race_state: &CarRaceState, kind: u8, dirt: bool) -> bool {
    player_code && race_state.state == RaceState::Racing && (kind == 3 || kind == 6) && !dirt
}

/// `80041A64`: the pit-lane flag is kept in every race kind but 3 and 6.
pub fn pit_lane_kind(kind: u8) -> bool {
    kind != 6 && kind != 3
}

/// The probes of one car (`800433FC`, 4 calls of `800287BC`), from the section hint.
pub fn probe_car(course: &Course, hint: i16, points: &[CoursePoint; 4]) -> [ProbeHit; 4] {
    core::array::from_fn(|w| course.probe(hint as u16, points[w]))
}
