//! T9 on typed data: GT2's stage B (`8003442C`): the contact flags cleared (`800335B8`), each car's move with the
//! wall test and the wall response (`800342CC` -> `80033E18` / `80041C78` / `800288F4` / `80027F50`, `80034050`,
//! `800303D0`, the misalignment of damage class 2), the car-to-car steps (boxes `80040078`, pair contacts
//! `8004074C` / `80040424`, impulse and push-out `800408D0`, recheck `80040EDC`, side push `80041280`), the
//! proximity zones and the slipstream per pair (`800336E8` with `800335E0`) and the hit bookkeeping (impact clamp,
//! the license's hard-hit penalty, the hit timer). Ported from GT2's program.
//!
//! The GTE work of the wall test (`80027F50`'s two MVMVA per wall and segment) is written out as the integer
//! products it computes (32-bit MAC results, no shift).

use classic_core::math::{
    div_shift, len2_approx, len3_approx, mul12_32 as m12, mul12_floor, mul16_32 as m16, mulsh_32, mulsh12, mulsh16,
    q12_mul, wsum,
};

use super::marks::collisions::{Branch, reach};
use crate::classic::ClassicTables;
use crate::components::car::{Contacts, Proximity, RigidBody, Surroundings};
use crate::components::spec::CarSpec;
use crate::course::{Course, CourseMeter, CourseSection, CourseVertex, WallGte};
use classic_core::units::{Ang4096, PhysLen, Q12, SpeedQ12, Vec3};

const ORIGIN_MASK: i32 = 0xFFC0_0000u32 as i32;

/// One box record of the car-to-car step (`801C81A0[i][jj][k]`, 20 bytes): another car's corner `k` in this car's
/// frame, for the two buffers (this tick's and last tick's): its region flags (15 = far) and its coordinates along
/// and across the car.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PairBox {
    pub flags: [u8; 2],
    pub along: [i32; 2],
    pub across: [i32; 2],
}

/// The car-to-car state that lives across ticks (GT2 `801C8060` buffer, `801C81A0` boxes, `801C8068` /
/// `801C80A8` / `801C80C8` per pair: the contact fraction, the corner and the side). Indexed `[i][jj]`, `jj`
/// counting the other cars in order. Writer: `Dynamics` (T9).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PairState {
    pub buffer: u8,
    pub boxes: Vec<[PairBox; 4]>,
    pub fraction: Vec<i16>,
    pub corner: Vec<i8>,
    pub side: Vec<i8>,
    pub cars: usize,
}

impl PairState {
    pub fn new(cars: usize) -> PairState {
        let m = cars * cars.saturating_sub(1);
        PairState {
            buffer: 0,
            boxes: vec![[PairBox::default(); 4]; m],
            fraction: vec![0x1000; m],
            corner: vec![0; m],
            side: vec![0; m],
            cars,
        }
    }
    #[inline]
    pub fn at(&self, i: usize, jj: usize) -> usize {
        i * (self.cars - 1) + jj
    }
}

/// The per-car data the stage reads besides the columns it writes.
#[derive(Clone, Copy, Debug)]
pub struct CarFrame<'a> {
    pub spec: &'a CarSpec<Classic>,
    /// No car contacts: a ghost, or a car on the pit-lane line (AI line 4).
    pub no_contacts: bool,
    pub in_pit_lane: bool,
    /// GT2's control type is not the player's, or the race state is not 0 (the closing alert is kept).
    pub alert: bool,
    pub section_hint: i16,
    pub damage_class: u8,
    pub time_scale: i32,
}

use classic_core::units::Classic;

#[inline]
fn s16(v: i32) -> i32 {
    v as i16 as i32
}

#[inline]
fn half(x: i32) -> i32 {
    x.wrapping_add((x as u32 >> 31) as i32) >> 1
}

fn wrap_heading(h: i32) -> i16 {
    let mut h = s16(h);
    if h >= 0x1000 {
        h -= 0x1000;
    }
    if h < -0xFFF {
        h += 0x1000;
    }
    h as i16
}

/// `80041A94`: the box corners into the current buffer.
pub fn box_corners(spec: &CarSpec<Classic>, t: &ClassicTables, body: &RigidBody<Classic>, k: &mut Contacts<Classic>) {
    let h = body.heading.0 as i32;
    let (sn, cs) = (t.sin(h), t.cos(h));
    let g = &spec.geometry;
    let t8 = m12(g.box_half_length.0, sn).wrapping_neg();
    let t9 = m12(g.box_half_length.0, cs);
    let t13 = m12(g.box_half_width.0, sn).wrapping_neg();
    let t14 = m12(g.box_half_width.0, cs);
    let t16 = mulsh_32(s16(g.frontal_width.0), cs, 1);
    let t18 = mulsh_32(s16(g.frontal_width.0), sn, 1);
    let (px, py) = (body.position.x.0, body.position.y.0);
    let c = &mut k.box_corners[k.corner_buffer as usize & 1];
    c[0] = [
        PhysLen(px.wrapping_sub(t16).wrapping_add(t8)),
        PhysLen(py.wrapping_sub(t18).wrapping_add(t9)),
    ];
    c[1] = [
        PhysLen(px.wrapping_add(t16).wrapping_add(t8)),
        PhysLen(py.wrapping_add(t18).wrapping_add(t9)),
    ];
    c[2] = [
        PhysLen(px.wrapping_sub(t16).wrapping_sub(t13)),
        PhysLen(py.wrapping_sub(t18).wrapping_sub(t14)),
    ];
    c[3] = [
        PhysLen(px.wrapping_add(t16).wrapping_sub(t13)),
        PhysLen(py.wrapping_add(t18).wrapping_sub(t14)),
    ];
}

/// A corner's swept segment for the wall test (`80041C78`'s records, 44 bytes in GT2): from last tick's corner to
/// this tick's (course units, z negated by `800288F4`), the hit fraction and the wall's direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WallSegment {
    pub from: [i32; 2],
    pub to: [i32; 2],
    pub fraction: i32,
    pub dir: [i16; 2],
    /// `80027F50`'s local copy (s16: start x, z; end z, x) and the perpendicular (-dz, dx).
    pub local: [i16; 4],
    pub perp: [i16; 2],
}

type Segment = WallSegment;

/// `80027F50`: the segments against one section's walls (the fraction of the first hit, the wall's normal).
///
/// Metered (`80027F50`'s poll points in the port's wasm: its entry, one per wall, one per wall and segment; the
/// first loop over the four segments is unrolled there, and the division is inline).
fn walls_of_section<M: CourseMeter>(s: &CourseSection, seg: &mut [Segment; 4], m: &mut M) {
    walls_of_section_sel(s, seg, None, m)
}

/// [`walls_of_section`] on the walls `sel` lists (indices, ascending), or all of them (GT2's `80027F50`) for None:
/// the whole-course wall test ([`crate::course::Lookup::Whole`]) takes only the walls near the sweep.
fn walls_of_section_sel<M: CourseMeter>(s: &CourseSection, seg: &mut [Segment; 4], sel: Option<&[u16]>, m: &mut M) {
    m.enter(1);
    if s.walls.is_empty() || sel.is_some_and(|l| l.is_empty()) {
        return;
    }
    let (mx, mz) = (s.centre[0] & ORIGIN_MASK, s.centre[2] & ORIGIN_MASK);
    for f in seg.iter_mut() {
        let a = f.from[0].wrapping_sub(mx) >> 10;
        let b = f.from[1].wrapping_sub(mz) >> 10;
        let c = f.to[0].wrapping_sub(mx) >> 10;
        let d = f.to[1].wrapping_sub(mz) >> 10;
        let (mut dx, mut dz) = (c.wrapping_sub(a), d.wrapping_sub(b));
        f.local = [a as i16, b as i16, d as i16, c as i16];
        let out = |v: i32| !(-0x7FFF..=0x7FFF).contains(&v);
        if out(a) || out(c) || out(b) || out(d) {
            dx = 0;
            dz = 0;
        }
        f.perp = [dz.wrapping_neg() as i16, dx as i16];
    }
    let vtx = |i: u16| s.vertices.get(i as usize).copied().unwrap_or(CourseVertex::default());
    // GT2: every wall in order; the whole-course test: the listed ones (no allocation on GT2's path)
    let n = sel.map_or(s.walls.len(), |l| l.len());
    let wall_at = |k: usize| match sel {
        None => s.walls.get(k),
        Some(l) => s.walls.get(l[k] as usize),
    };
    let mut last = None;
    for w in (0..n).filter_map(wall_at) {
        last = Some(w);
        m.poll(5);
        let va = vtx(w.a);
        let vb = vtx(w.b);
        let (ax, az, bx, bz) = (va.x as i64, va.z as i64, vb.x as i64, vb.z as i64);
        // V0 = (bz - az, ax - bx) as s16 (the wall line's normal)
        let v0x = (vb.z as i32 - va.z as i32) as i16 as i64;
        let v0y = (va.x as i32 - vb.x as i32) as i16 as i64;
        for f in seg.iter_mut() {
            let (xs, zs, ze, xe) = (
                f.local[0] as i64,
                f.local[1] as i64,
                f.local[2] as i64,
                f.local[3] as i64,
            );
            // R x V0 (R11 R12 = start, R21 R22 = end, R31 R32 = vertex a)
            let mac1 = (xs * v0x + zs * v0y) as i32;
            let mac2 = (xe * v0x + ze * v0y) as i32;
            let mac3 = (ax * v0x + az * v0y) as i32;
            let (px, pz) = (f.perp[0] as i64, f.perp[1] as i64);
            // L x V1 (L11 L12 = vertex a, L21 L22 = end, L31 L32 = vertex b; V1 = the segment's perpendicular)
            let l1 = (ax * px + az * pz) as i32;
            let l2 = (xe * px + ze * pz) as i32;
            let l3 = (bx * px + bz * pz) as i32;
            let a = mac1.wrapping_sub(mac3);
            let r0 = mac2.wrapping_sub(mac3);
            let b = a.wrapping_sub(r0);
            if (a ^ r0) < 0 && (a | b) >= 0 {
                let r1 = l1.wrapping_sub(l2);
                let r0 = l3.wrapping_sub(l2);
                if (r1 ^ r0) < 0 {
                    let u = (((a as i64) << 12) / b as i64) as i32;
                    if u < f.fraction {
                        f.fraction = u;
                        f.dir = [w.normal[1], (w.normal[0] as i32).wrapping_neg() as i16];
                    }
                }
            }
        }
    }
    // the GTE as the last wall's last segment leaves it
    if let Some(w) = last {
        let pair = |lo: i16, hi: i16| lo as u16 as u32 | (hi as u16 as u32) << 16;
        let (va, vb, f) = (vtx(w.a), vtx(w.b), &seg[3]);
        m.wall_gte(&WallGte {
            vertex_a: pair(va.x, va.z),
            vertex_b: pair(vb.x, vb.z),
            normal: pair((vb.z as i32 - va.z as i32) as i16, (va.x as i32 - vb.x as i32) as i16),
            start: pair(f.local[0], f.local[1]),
            end: pair(f.local[2], f.local[3]),
            perp: pair(f.perp[0], f.perp[1]),
        });
    }
}

/// `800288F4`: the segments against the walls of the hint section and of up to 8 sections each way (until the
/// chain's length from the hint passes 0xFFFFF on that side).
fn wall_test(course: &Course, hint: i16, height: i32, seg: &mut [Segment; 4]) {
    wall_test_at_m(course, hint as u16, seg, Some(height), &mut ())
}

/// [`wall_test`] for any caller (the course reader `course_walls`), metered: `800288F4`'s entry, each
/// `80027F50` it calls, and one poll point per pass of its walk (at most 8).
pub fn wall_test_m<M: CourseMeter>(course: &Course, hint: u16, seg: &mut [WallSegment; 4], m: &mut M) {
    wall_test_at_m(course, hint, seg, None, m)
}

/// [`wall_test_m`] with the car's height (course units), which the whole-course wall test
/// ([`crate::course::Lookup::Whole`]) needs to leave out the walls of another level. `None`: the hint section's
/// center height stands in (GT2's `800288F4` is not given the car's height). GT2's rule ignores it.
pub fn wall_test_at_m<M: CourseMeter>(
    course: &Course,
    hint: u16,
    seg: &mut [WallSegment; 4],
    height: Option<i32>,
    m: &mut M,
) {
    m.enter(1);
    for f in seg.iter_mut() {
        f.fraction = 4096;
        f.from[1] = f.from[1].wrapping_neg();
        f.to[1] = f.to[1].wrapping_neg();
    }
    if course.lookup == crate::course::Lookup::Whole {
        wall_test_whole(course, hint, seg, height, m);
        for f in seg.iter_mut() {
            f.from[1] = f.from[1].wrapping_neg();
            f.to[1] = f.to[1].wrapping_neg();
            f.dir[1] = (f.dir[1] as i32).wrapping_neg() as i16;
        }
        return;
    }
    let secs = &course.sections;
    let Some(start) = secs.get(hint as usize) else { return };
    walls_of_section(start, seg, m);
    let norm = |p: &CourseSection, q: &CourseSection| {
        let mut v = [0u32; 3];
        for k in 0..3 {
            v[k] = q.plane_point[k].wrapping_sub(p.plane_point[k]).unsigned_abs();
        }
        let (mut a, mut b, mut c) = (v[0], v[1], v[2]);
        if a < b {
            core::mem::swap(&mut a, &mut b);
        }
        if a < c {
            core::mem::swap(&mut a, &mut c);
        }
        if b < c {
            core::mem::swap(&mut b, &mut c);
        }
        a.wrapping_add(b >> 1).wrapping_add(c >> 2) as i32
    };
    let (mut back, mut fwd) = (start.prev as usize, start.next as usize);
    let (mut s4, mut s3) = (0i32, 0i32);
    for _ in 0..8 {
        m.poll(1);
        let mut more = false;
        if s4 <= 0xFFFFF {
            let cur = &secs[back];
            walls_of_section(cur, seg, m);
            let nb = cur.prev as usize;
            s4 = s4.wrapping_add(norm(cur, &secs[nb]));
            back = nb;
            more = true;
        }
        if s3 <= 0xFFFFF {
            let cur = &secs[fwd];
            walls_of_section(cur, seg, m);
            let nf = cur.next as usize;
            s3 = s3.wrapping_add(norm(&secs[nf], cur));
            fwd = nf;
            more = true;
        }
        if !more {
            break;
        }
    }
    for f in seg.iter_mut() {
        f.from[1] = f.from[1].wrapping_neg();
        f.to[1] = f.to[1].wrapping_neg();
        f.dir[1] = (f.dir[1] as i32).wrapping_neg() as i16;
    }
}

/// The whole-course wall test: every wall whose bounding box meets the sweeps' box (so every wall a sweep can
/// cross) and whose height band holds the car, section by section in index order.
fn wall_test_whole<M: CourseMeter>(
    course: &Course,
    hint: u16,
    seg: &mut [WallSegment; 4],
    height: Option<i32>,
    m: &mut M,
) {
    let Some(h) = height.or_else(|| course.sections.get(hint as usize).map(|s| s.centre[1])) else {
        return;
    };
    let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
    for f in seg.iter() {
        for p in [f.from, f.to] {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let ix = course.whole_index();
    let mut near = Vec::new();
    ix.walls_in(lo, hi, &mut near);
    near.retain(|&(s, w)| ix.wall_holds(s, w, h));
    let mut i = 0;
    while i < near.len() {
        let s = near[i].0;
        let j = near[i..].iter().position(|e| e.0 != s).map_or(near.len(), |k| i + k);
        let sel: Vec<u16> = near[i..j].iter().map(|e| e.1).collect();
        m.poll(1);
        walls_of_section_sel(&course.sections[s as usize], seg, Some(&sel), m);
        i = j;
    }
}

/// `80041C78`: the four corners' sweeps from last tick's buffer to this tick's against the walls; the first hit's
/// fraction and corner, its wall direction; the bits of the corners that hit (0: none).
fn corner_walls(course: &Course, hint: i16, height: i32, k: &mut Contacts<Classic>) -> (i32, i32, u8) {
    let cur = k.corner_buffer as usize & 1;
    let mut seg = [Segment::default(); 4];
    for c in 0..4 {
        let (o, n) = (k.box_corners[1 - cur][c], k.box_corners[cur][c]);
        seg[c].from = [o[0].0 << 4, o[1].0 << 4];
        seg[c].to = [n[0].0 << 4, n[1].0 << 4];
    }
    wall_test(course, hint, height, &mut seg);
    let (mut bits, mut best, mut corner) = (0u8, 4096i32, 0usize);
    for (c, f) in seg.iter().enumerate() {
        let v = f.fraction as i16 as i32;
        if v == 4096 {
            continue;
        }
        bits |= 1 << c;
        if v < best {
            corner = c;
            best = v;
        }
    }
    if bits != 0 {
        k.wall_direction = [Q12(seg[corner].dir[0] as i32), Q12(seg[corner].dir[1] as i32)];
    }
    (best, corner as i32, bits)
}

/// `80033CE0`: the wall slide byte from the hit corner's movement along the wall.
fn wall_slide(k: &mut Contacts<Classic>, tick_rate: i32) {
    let (t1, t4) = (k.wall_direction[1].0, k.wall_direction[0].0);
    let b = k.corner_buffer as usize & 1;
    let c = k.wall_corner as usize & 3;
    let dx = k.box_corners[b][c][0].0.wrapping_sub(k.box_corners[1 - b][c][0].0);
    let dz = k.box_corners[b][c][1].0.wrapping_sub(k.box_corners[1 - b][c][1].0);
    if wsum(t1.wrapping_neg(), dx, t4, dz, 0) as i32 > 0 {
        reach(Branch::SlideAway);
        return;
    }
    let t10 = wsum(t4, dx, t1, dz, 0) as i32;
    let mut a = t10.wrapping_mul(tick_rate);
    let lim = 4096 / tick_rate;
    if a < 0 {
        a = a.wrapping_add(2047);
    }
    let v = (a >> 11).clamp(-64, 64);
    k.wall_slide = if lim < t10 || t10 < lim.wrapping_neg() {
        reach(Branch::Slide);
        v as i8
    } else {
        reach(Branch::SlideSlow);
        0
    };
}

/// The move with its wall test (`80033E18`): `mode` 0 a car's own move, 1 the rest of the move after a wall hit
/// (no buffer flip), 2 a push-out. Returns the corner bits of a wall hit (0 none) and the fraction left.
#[allow(clippy::too_many_arguments)]
fn move_with_walls(
    spec: &CarSpec<Classic>,
    t: &ClassicTables,
    course: &Course,
    hint: i16,
    tick_rate: i32,
    mv: [i32; 4],
    mode: u8,
    body: &mut RigidBody<Classic>,
    k: &mut Contacts<Classic>,
) -> (u8, i32) {
    body.position.x.0 = body.position.x.0.wrapping_add(mv[0]);
    body.position.y.0 = body.position.y.0.wrapping_add(mv[1]);
    body.position.z.0 = body.position.z.0.wrapping_add(mv[2]);
    body.heading = Ang4096(wrap_heading((body.heading.0 as u16 as i32).wrapping_add(mv[3])));
    if mode != 1 {
        k.corner_buffer = 1 - (k.corner_buffer & 1);
    }
    box_corners(spec, t, body, k);
    // the car's height in course units (the whole-course wall test's height band; GT2's rule ignores it)
    let (frac, corner, bits) = corner_walls(course, hint, body.position.z.0.wrapping_shl(4), k);
    if bits == 0 {
        return (0, 0);
    }
    reach(Branch::WallHit);
    k.wall_corner = corner as u8;
    if mode == 0 {
        k.wall_slide = 0;
    }
    wall_slide(k, tick_rate);
    let left = 0x1000 - frac;
    body.position.x.0 = body.position.x.0.wrapping_sub(m12(mv[0], left));
    body.position.y.0 = body.position.y.0.wrapping_sub(m12(mv[1], left));
    body.position.z.0 = body.position.z.0.wrapping_sub(m12(mv[2], left));
    body.heading = Ang4096(wrap_heading(
        (body.heading.0 as u16 as i32).wrapping_sub(m12(mv[3], left)),
    ));
    body.position.x.0 = body.position.x.0.wrapping_sub(k.wall_direction[1].0 >> 4);
    body.position.y.0 = body.position.y.0.wrapping_add(k.wall_direction[0].0 >> 4);
    if mode != 0 {
        box_corners(spec, t, body, k);
    }
    (bits, left)
}

/// What the wall response needs about the course and the race.
#[derive(Clone, Copy, Debug)]
pub struct WallRules {
    pub dirt: bool,
    /// The seed block's wall bytes: (speed km/h, loss %) on tarmac and on dirt courses.
    pub speed_loss: [(u8, u8); 2],
    pub tick_dt: i32,
    pub tick_rate: i32,
}

/// `80034050`: the wall response: the velocity projected onto the wall (the vertical part scaled with it above
/// 1.0), the impact, the scrape level and its speed loss, then the rest of the move (`800303D0`, `80033E18` mode
/// 1).
#[allow(clippy::too_many_arguments)]
fn wall_response(
    spec: &CarSpec<Classic>,
    t: &ClassicTables,
    course: &Course,
    hint: i16,
    rules: &WallRules,
    car_dt: i32,
    left: i32,
    body: &mut RigidBody<Classic>,
    k: &mut Contacts<Classic>,
) {
    let (vx, vy) = (body.velocity.x.0, body.velocity.y.0);
    let (wx, wz) = (k.wall_direction[0].0, k.wall_direction[1].0);
    let along = wsum(vx, wx, vy, wz, 0) as i32;
    body.velocity.x.0 = q12_mul(wx, along);
    body.velocity.y.0 = q12_mul(wz, along);
    let speed = len2_approx(vx, vy);
    if body.velocity.z.0 >= 4097 && speed > 0 {
        reach(Branch::WallVertical);
        body.velocity.z.0 = q12_mul(body.velocity.z.0, div_shift(along, speed, 0));
    }
    let dv = len2_approx(vx.wrapping_sub(body.velocity.x.0), vy.wrapping_sub(body.velocity.y.0));
    k.impact = Q12(0);
    let gain = if rules.dirt { 27 } else { 41 };
    if speed >= 2277 {
        reach(Branch::WallImpact);
        k.impact = Q12(s16(dv.wrapping_mul(gain) >> 12));
    }
    let (kmh, loss) = rules.speed_loss[rules.dirt as usize];
    let lim = (kmh as i32).wrapping_mul(1138);
    let level = if lim < dv { 4096 } else { div_shift(dv, lim, 0) };
    if (k.scrape_timer as i32) < level {
        reach(Branch::WallScrape);
        k.scrape_timer = level as i16;
        let s = 4096 - level.wrapping_mul(100 - loss as i32) / 100;
        body.velocity.x.0 = q12_mul(s, body.velocity.x.0);
        body.velocity.y.0 = q12_mul(s, body.velocity.y.0);
        body.velocity.z.0 = q12_mul(s, body.velocity.z.0);
    }
    // 800303D0: the rest of the move at the new velocity
    let mut mv = [0i32; 4];
    let v = [body.velocity.x.0, body.velocity.y.0, body.velocity.z.0];
    for c in 0..3 {
        mv[c] = m16(m12(left, v[c]), car_dt);
    }
    mv[3] = mulsh16(q12_mul(left, body.yaw_rate.0), car_dt, 7);
    move_with_walls(spec, t, course, hint, rules.tick_rate, mv, 1, body, k);
}

/// `80040078`'s and `80040EDC`'s box step for car `i` against every other car into buffer `cur`.
fn pair_boxes_of(
    i: usize,
    frames: &[CarFrame],
    t: &ClassicTables,
    bodies: &[RigidBody<Classic>],
    contacts: &[Contacts<Classic>],
    ps: &mut PairState,
    cur: usize,
) {
    let n = frames.len();
    let me = &frames[i];
    if me.no_contacts {
        return;
    }
    let h = bodies[i].heading.0 as i32;
    let (sn, cs) = (t.sin(h) as i64, t.cos(h) as i64);
    let g = &me.spec.geometry;
    let mut jj = 0;
    for j in 0..n {
        if i == j {
            continue;
        }
        if !frames[j].no_contacts {
            let pos = bodies[i].position;
            let dz = bodies[j].position.z.0.wrapping_sub(pos.z.0);
            if ((-0x2000i32).wrapping_sub(dz) ^ 0x2000i32.wrapping_sub(dz)) <= 0 {
                let idx = ps.at(i, jj);
                let kj = &contacts[j];
                for k in 0..4 {
                    let e = &mut ps.boxes[idx][k];
                    let corner = kj.box_corners[kj.corner_buffer as usize & 1][k];
                    let dv = [corner[0].0.wrapping_sub(pos.x.0), corner[1].0.wrapping_sub(pos.y.0)];
                    let far = |v: i32| (0xFFFF_0000u32 as i32).wrapping_sub(v) ^ 0xFFFFi32.wrapping_sub(v);
                    if far(dv[1]) > 0 || far(dv[0]) > 0 {
                        e.flags[cur] = 15;
                        continue;
                    }
                    let mut tt = cs * dv[0] as i64 + sn * dv[1] as i64;
                    if tt < 0 {
                        tt += 4095;
                    }
                    let a = (tt >> 12) as i32;
                    e.along[cur] = a;
                    let mut u = (-sn) * dv[0] as i64 + cs * dv[1] as i64;
                    if u < 0 {
                        u += 4095;
                    }
                    let b = (u >> 12) as i32;
                    e.across[cur] = b;
                    let mut fl = ((g.box_half_length.0 < b) as u8) << 3;
                    let hw = (g.frontal_width.0 as u16 as i16 as i32) / 2;
                    if b < g.box_half_width.0.wrapping_neg() {
                        fl |= 4;
                    }
                    if a < -hw {
                        fl |= 2;
                    }
                    if hw < a {
                        fl |= 1;
                    }
                    e.flags[cur] = fl;
                }
            }
        }
        jj += 1;
    }
}

/// `80040424`: the earliest crossing of car `jj`'s corners into car `i`'s box between last tick and this one: the
/// fraction (4096 none), the corner and the side.
fn pair_contact(i: usize, jj: usize, frame: &CarFrame, ps: &PairState) -> (i32, i8, i8) {
    let (mut best, mut bi, mut bk) = (4096i32, -1i8, -1i8);
    let side = ps.buffer as usize & 1;
    let other = 1 - side;
    let g = &frame.spec.geometry;
    let half = (g.frontal_width.0 as i16 as i32) / 2;
    let (x, y) = (g.box_half_length.0, g.box_half_width.0);
    let between = |a: i32, b: i32, c: i32| a <= b && b <= c;
    for k in 0..4 {
        let e = &ps.boxes[ps.at(i, jj)][k];
        let m = e.flags[other];
        if m == 0 || m == 15 {
            continue;
        }
        let nf = e.flags[side];
        if nf == 15 || m & nf != 0 {
            continue;
        }
        let fl = m ^ nf;
        let (a0, c0, a1, c1) = (e.along[other], e.across[other], e.along[side], e.across[side]);
        if fl & 8 != 0 {
            let d = div_shift(x.wrapping_sub(c0), c1.wrapping_sub(c0), 0);
            if d < best && between(-half, a0.wrapping_add(m12(d, a1.wrapping_sub(a0))), half) {
                (best, bi, bk) = (d, k as i8, 0);
            }
        }
        if fl & 4 != 0 {
            let d = div_shift(y.wrapping_neg().wrapping_sub(c0), c1.wrapping_sub(c0), 0);
            if d < best && between(-half, a0.wrapping_add(m12(d, a1.wrapping_sub(a0))), half) {
                (best, bi, bk) = (d, k as i8, 1);
            }
        }
        if fl & 2 != 0 {
            let d = div_shift((-half).wrapping_sub(a0), a1.wrapping_sub(a0), 0);
            if d < best && between(y.wrapping_neg(), c0.wrapping_add(m12(d, c1.wrapping_sub(c0))), x) {
                (best, bi, bk) = (d, k as i8, 2);
            }
        }
        if fl & 1 != 0 {
            let d = div_shift(half.wrapping_sub(a0), a1.wrapping_sub(a0), 0);
            if d < best && between(y.wrapping_neg(), c0.wrapping_add(m12(d, c1.wrapping_sub(c0))), x) {
                (best, bi, bk) = (d, k as i8, 3);
            }
        }
    }
    if bi >= 0 {
        reach(Branch::PairCrossing);
    }
    (best, bi, bk)
}

/// `800335E0`: one car's proximity zones from the other car's position in its frame.
fn zones(p: &mut [Proximity; 8], along: i32, across: i32, front: i32, rear: i32, width: i32) {
    use Proximity::{Near, Occupied};
    let (lo, hi) = (half(width.wrapping_neg()), half(width));
    if front < along {
        if across < lo {
            p[1] = Occupied;
        } else if hi < across {
            p[2] = Occupied;
        } else {
            p[0] = Occupied;
            if across > 0 {
                p[2] = Near;
            } else {
                p[1] = Near;
            }
        }
    } else if along < rear.wrapping_neg() {
        if across < lo {
            p[5] = Occupied;
        } else if hi < across {
            p[6] = Occupied;
        } else {
            p[7] = Occupied;
            if across > 0 {
                p[6] = Near;
            } else {
                p[5] = Near;
            }
        }
    } else if across < 0 {
        p[3] = Occupied;
        if along > 0 {
            p[1] = Near;
        } else {
            p[5] = Near;
        }
    } else {
        p[4] = Occupied;
        if along > 0 {
            p[2] = Near;
        } else {
            p[6] = Near;
        }
    }
}

fn closing_alert(gap: i32, closing: i32, neg_div: bool, s: &mut Surroundings<Classic>) {
    if closing < (0xFFFF_0000u32 as i32 | 24568) {
        reach(Branch::AlertClose);
        s.closing_alert = 4096;
    } else if closing < -1138 {
        let q = if neg_div {
            (gap << 12) / closing.wrapping_neg()
        } else {
            ((gap << 12) / closing).wrapping_neg()
        };
        if q < 12288 {
            reach(Branch::AlertSoon);
            s.closing_alert = 2048;
        }
    }
    if s.closing_alert == 0 && gap < 8192 {
        reach(Branch::AlertNear);
        s.closing_alert = 1024;
    }
}

/// `800336E8` for the pair (a, b): proximity zones, the closing alerts and the slipstream inputs.
fn proximity_and_draft(
    a: usize,
    b: usize,
    frames: &[CarFrame],
    bodies: &[RigidBody<Classic>],
    sur: &mut [Surroundings<Classic>],
) {
    let (fa, fb) = (&frames[a], &frames[b]);
    if fa.no_contacts || fb.no_contacts || fa.in_pit_lane != fb.in_pit_lane {
        return;
    }
    let (pa, pb) = (bodies[a].position, bodies[b].position);
    let dist = len3_approx(
        pa.x.0.wrapping_sub(pb.x.0),
        pa.y.0.wrapping_sub(pb.y.0),
        pa.z.0.wrapping_sub(pb.z.0),
    );
    if 0x64000 < dist {
        return;
    }
    let d = [
        pb.x.0.wrapping_sub(pa.x.0),
        pb.y.0.wrapping_sub(pa.y.0),
        pb.z.0.wrapping_sub(pa.z.0),
    ];
    let (ga, gb) = (&fa.spec.geometry, &fb.spec.geometry);
    let (ha, hb) = (s16(ga.frontal_height.0), s16(gb.frontal_height.0));
    if d[2] < (hb + 20480).wrapping_neg() || ha + 20480 < d[2] {
        return;
    }
    reach(Branch::PairNear);
    let (ba, bb) = (&bodies[a].basis, &bodies[b].basis);
    let row = |v: &Vec3<Q12>| [v.x.0, v.y.0, v.z.0];
    let (fwa, lta, fwb, ltb) = (row(&ba.forward), row(&ba.lateral), row(&bb.forward), row(&bb.lateral));
    let (mut a_along, mut a_across, mut b_along, mut b_across) = (0i32, 0i32, 0i32, 0i32);
    for k in 0..3 {
        a_along = a_along.wrapping_add(m12(fwa[k], d[k]));
        a_across = a_across.wrapping_add(m12(lta[k], d[k]));
        b_along = b_along.wrapping_sub(m12(fwb[k], d[k]));
        b_across = b_across.wrapping_sub(m12(ltb[k], d[k]));
    }
    let (la, wa, fwda) = (ga.box_half_length.0, ga.box_half_width.0, s16(ga.frontal_width.0));
    let (lb, wb, fwdb) = (gb.box_half_length.0, gb.box_half_width.0, s16(gb.frontal_width.0));
    if dist <= 0x14000 {
        reach(Branch::PairZones);
        let (t47, t49, t51) = (la.wrapping_add(wb), wa.wrapping_add(lb), fwda.wrapping_add(fwdb));
        let (sa, sb) = if a < b {
            let (x, y) = sur.split_at_mut(b);
            (&mut x[a], &mut y[0])
        } else {
            let (x, y) = sur.split_at_mut(a);
            (&mut y[0], &mut x[b])
        };
        zones(&mut sa.proximity, a_along, a_across, t47, t49, t51);
        zones(&mut sb.proximity, b_along, b_across, t49, t47, t51);
        let (va, vb) = (bodies[a].velocity, bodies[b].velocity);
        let dv = [
            vb.x.0.wrapping_sub(va.x.0),
            vb.y.0.wrapping_sub(va.y.0),
            vb.z.0.wrapping_sub(va.z.0),
        ];
        if fa.alert {
            let gap = a_along.wrapping_sub(wb).wrapping_sub(la);
            if gap > 0 && (fwda.wrapping_add(fwdb)).wrapping_neg() < a_across && a_across < fwda.wrapping_add(fwdb) {
                let mut c = 0i32;
                for k in 0..3 {
                    c = c.wrapping_add(q12_mul(fwa[k], dv[k]));
                }
                closing_alert(gap, c, true, sa);
            }
        }
        if fb.alert {
            let gap = b_along.wrapping_sub(wa).wrapping_sub(lb);
            if gap > 0 && (fwda.wrapping_add(fwdb)).wrapping_neg() < b_across && b_across < fwda.wrapping_add(fwdb) {
                let mut c = 0i32;
                for k in 0..3 {
                    c = c.wrapping_sub(q12_mul(fwb[k], dv[k]));
                }
                closing_alert(gap, c, false, sb);
            }
        }
    }
    // the slipstream: a behind b (b faster than 100 km/h, less than 1 s of b's travel), then b behind a
    let draft = |s: &mut Surroundings<Classic>, v: i32, along: i32, across: i32, w: i32| {
        let old = s.draft_input.0 as u16 as i32;
        if s16(s.draft_input.0) == 4096
            || v <= 0x1BC88
            || along >= 0
            || v.wrapping_neg() >= along
            || w.wrapping_neg() >= across
            || across >= w
        {
            return;
        }
        reach(Branch::Draft);
        let q = classic_core::math::divdi3((v.wrapping_add(along) as i64) << 12, v as i64).expect("speed > 0") as i32;
        let n = s16(q.wrapping_add(old));
        s.draft_input = Q12(if n < 4097 { n } else { 4096 });
    };
    draft(&mut sur[a], bodies[b].speed.0, b_along, b_across, fwdb);
    draft(&mut sur[b], bodies[a].speed.0, a_along, a_across, fwda);
}

/// The pair step's sensing part alone (`800335B8`'s clears of the zones, alert and draft input, then `800336E8` per
/// pair): the proximity zones, closing alerts and draft inputs the AI and the slipstream read. The modern physics
/// answers contacts itself and keeps this part GT2's. Not called by the classic stage.
pub fn surroundings(frames: &[CarFrame], bodies: &[RigidBody<Classic>], sur: &mut [Surroundings<Classic>]) {
    for s in sur.iter_mut() {
        s.closing_alert = 0;
        s.draft_input = Q12(0);
        s.proximity = [Proximity::Empty; 8];
    }
    let n = frames.len();
    for a in 0..n {
        for b in a + 1..n {
            proximity_and_draft(a, b, frames, bodies, sur);
        }
    }
}

/// The stage's inputs that are not car columns.
#[derive(Clone, Copy, Debug)]
pub struct CollisionRules<'a> {
    pub course: &'a Course,
    pub tables: &'a ClassicTables,
    pub walls: WallRules,
}

/// T9 for all cars (`8003442C`, outside the race hold). `moves`: this tick's move vectors (T8). Returns the cars
/// that raised the license's hard-hit penalty (damage class 1).
#[allow(clippy::too_many_arguments)]
pub fn collisions(
    rules: &CollisionRules,
    frames: &[CarFrame],
    moves: &[[i32; 4]],
    car_dt: &[i32],
    bodies: &mut [RigidBody<Classic>],
    contacts: &mut [Contacts<Classic>],
    sur: &mut [Surroundings<Classic>],
    misalignment: &mut [[u8; 4]],
    ps: &mut PairState,
    hard_hit_allowed: &[bool],
) -> Vec<usize> {
    let n = frames.len();
    let t = rules.tables;
    // 800335B8 and the contact flags
    for i in 0..n {
        contacts[i].wall = false;
        contacts[i].car = false;
        sur[i].closing_alert = 0;
        sur[i].draft_input = Q12(0);
        sur[i].proximity = [Proximity::Empty; 8];
    }
    // 800342CC: each car's move and walls
    for i in 0..n {
        let f = &frames[i];
        let (bits, left) = move_with_walls(
            f.spec,
            t,
            rules.course,
            f.section_hint,
            rules.walls.tick_rate,
            moves[i],
            0,
            &mut bodies[i],
            &mut contacts[i],
        );
        let k = &mut contacts[i];
        k.wall_result = bits;
        if bits == 0 {
            let s = (k.scrape_timer as u16 as i32).wrapping_sub(m16(rules.walls.tick_dt, 1365));
            k.scrape_timer = if (s << 16) < 0 { 0 } else { s as i16 };
            k.impact = Q12(0);
            continue;
        }
        k.wall = true;
        wall_response(
            f.spec,
            t,
            rules.course,
            f.section_hint,
            &rules.walls,
            car_dt[i],
            left,
            &mut bodies[i],
            &mut contacts[i],
        );
        if f.damage_class == 2 {
            let over = contacts[i].impact.0 as i16 as i32 - 341;
            if over >= 0 {
                reach(Branch::Misaligned);
                let c = contacts[i].wall_corner as usize & 3;
                let v = (over >> 3) + misalignment[i][c] as i32;
                misalignment[i][c] = if v < 256 { v as u8 } else { 255 };
            }
        }
    }
    // 80040078: the boxes into the new buffer
    ps.buffer = 1 - (ps.buffer & 1);
    let cur = ps.buffer as usize;
    for i in 0..n {
        pair_boxes_of(i, frames, t, bodies, contacts, ps, cur);
    }
    // 8004074C: the pair contacts
    for i in 0..n {
        if frames[i].no_contacts {
            continue;
        }
        let mut jj = 0;
        for j in 0..n {
            if i == j {
                continue;
            }
            if !frames[j].no_contacts {
                let (best, bi, bk) = pair_contact(i, jj, &frames[i], ps);
                let x = ps.at(i, jj);
                ps.fraction[x] = best as i16;
                ps.corner[x] = bi;
                ps.side[x] = bk;
            }
            jj += 1;
        }
    }
    // 800408D0: impulse and push-out per pair
    let tick_dt = rules.walls.tick_dt;
    for i in 1..n {
        for j in 0..i {
            let mi = ps.fraction[ps.at(i, j)] as i32;
            let mj = ps.fraction[ps.at(j, i - 1)] as i32;
            if mi == 0x1000 && mj == mi {
                continue;
            }
            reach(Branch::Impulse);
            let (m, a, b, side) = if mj >= mi {
                (mi, i, j, ps.side[ps.at(i, j)])
            } else {
                (mj, j, i, ps.side[ps.at(j, i - 1)])
            };
            let w = 0x1000 - (m as u16 as i32);
            let h = bodies[a].heading.0 as u16 as i32;
            let (sn, cs) = (t.sin(h), t.cos(h));
            let mut nv = [0i32; 3];
            match side {
                0 => nv[..2].copy_from_slice(&[s16(-sn), s16(cs)]),
                1 => nv[..2].copy_from_slice(&[s16(sn), s16(-cs)]),
                2 => nv[..2].copy_from_slice(&[s16(-cs), s16(-sn)]),
                3 => nv[..2].copy_from_slice(&[s16(cs), s16(sn)]),
                _ => {}
            }
            let va = [bodies[a].velocity.x.0, bodies[a].velocity.y.0, bodies[a].velocity.z.0];
            let vb = [bodies[b].velocity.x.0, bodies[b].velocity.y.0, bodies[b].velocity.z.0];
            let (mut da, mut db) = (0i32, 0i32);
            for k in 0..3 {
                da = da.wrapping_add(q12_mul(nv[k], va[k]));
                db = db.wrapping_sub(q12_mul(nv[k], vb[k]));
            }
            let (ma, mb) = (frames[a].time_scale, frames[b].time_scale);
            let imp = ((da as i64 * ma as i64 + db as i64 * mb as i64) / (ma as i64 + mb as i64)) as i32;
            let dv: [i32; 3] = core::array::from_fn(|k| q12_mul(nv[k], imp));
            let iabs = (if imp < 0 { imp.wrapping_neg() } else { imp }).wrapping_mul(164) >> 12;
            for c in [a, b] {
                let k = &mut contacts[c];
                k.impact = Q12(s16((k.impact.0 as u16 as i32).wrapping_add(iabs)));
                k.car = true;
            }
            for (k, v) in dv.iter().enumerate() {
                set_v(&mut bodies[a], k, -*v);
                set_v(&mut bodies[b], k, *v);
            }
            let mv: [i32; 3] = core::array::from_fn(|k| {
                s16(s16(m16(tick_dt, q12_mul(w, dv[k]))).wrapping_add(mulsh12(nv[k], 0x1000, 5)))
            });
            let fa = &frames[a];
            let (ra, ta) = move_with_walls(
                fa.spec,
                t,
                rules.course,
                fa.section_hint,
                rules.walls.tick_rate,
                [-mv[0], -mv[1], -mv[2], 0],
                2,
                &mut bodies[a],
                &mut contacts[a],
            );
            let fb = &frames[b];
            let (rb, tb) = move_with_walls(
                fb.spec,
                t,
                rules.course,
                fb.section_hint,
                rules.walls.tick_rate,
                [mv[0], mv[1], mv[2], 0],
                2,
                &mut bodies[b],
                &mut contacts[b],
            );
            if ra != 0 {
                if rb == 0 {
                    reach(Branch::PushWallA);
                    for k in 0..3 {
                        add_p(&mut bodies[b], k, q12_mul(ta, mv[k]));
                    }
                }
            } else if rb != 0 {
                reach(Branch::PushWallB);
                for k in 0..3 {
                    add_p(&mut bodies[a], k, q12_mul(tb, mv[k]).wrapping_neg());
                }
            }
        }
    }
    // 80040EDC: the boxes again for the cars that touched (same buffer)
    for i in 0..n {
        if contacts[i].car {
            box_corners(frames[i].spec, t, &bodies[i], &mut contacts[i]);
            pair_boxes_of(i, frames, t, bodies, contacts, ps, cur);
        }
    }
    // 80041280: the side push for the next tick
    for k in contacts.iter_mut() {
        k.side_push = [SpeedQ12(0); 2];
    }
    for i in 0..n {
        let f = &frames[i];
        if f.no_contacts {
            continue;
        }
        let g = &f.spec.geometry;
        let a = g.box_half_length.0.wrapping_mul(15) / 16;
        let b = g.box_half_width.0.wrapping_mul(15) / 16;
        let h = s16(g.frontal_width.0).wrapping_mul(15) / 32;
        let mut jj = 0;
        for j in 0..n {
            if i == j {
                continue;
            }
            if !frames[j].no_contacts {
                let e = &ps.boxes[ps.at(i, jj)];
                let mut ok = [false; 4];
                let (mut pw, mut px) = ([0i32; 4], [0i32; 4]);
                for k in 0..4 {
                    let (w, x) = (e[k].along[cur], e[k].across[cur]);
                    if e[k].flags[cur] != 15 && w < h && -h < w && x < a && -b < x {
                        ok[k] = true;
                        pw[k] = w;
                        px[k] = x;
                    }
                }
                if ok.iter().any(|&v| v) {
                    reach(Branch::SidePushTouch);
                    let hd = bodies[i].heading.0 as u16 as i32;
                    let (sn, cs) = (t.sin(hd), t.cos(hd));
                    let dx = bodies[j].position.x.0.wrapping_sub(bodies[i].position.x.0);
                    let dz = bodies[j].position.y.0.wrapping_sub(bodies[i].position.y.0);
                    let r1 = wsum(cs, dx, sn, dz, 0) as i32;
                    let r2 = wsum(sn.wrapping_neg(), dx, cs, dz, 0) as i32;
                    let q1 = (if r1 < 0 { r1.wrapping_neg() } else { r1 } << 12) / h;
                    let q2 = if r2 >= 0 {
                        (r2 << 12) / a
                    } else {
                        (r2.wrapping_neg() << 12) / b
                    };
                    let (mut best, mut dir) = (0i32, -1i32);
                    if q2 < q1 {
                        for m in 0..4 {
                            if ok[m] {
                                let v = if r1 > 0 {
                                    div_shift(h - pw[m], h * 2, 0)
                                } else {
                                    div_shift(h + pw[m], h * 2, 0)
                                };
                                if best < v {
                                    best = v;
                                    dir = if r1 > 0 { 3 } else { 2 };
                                }
                            }
                        }
                    } else {
                        for y in 0..4 {
                            if ok[y] {
                                let v = if r2 > 0 {
                                    div_shift(a - px[y], a + b, 0)
                                } else {
                                    div_shift(b + px[y], a + b, 0)
                                };
                                if best < v {
                                    best = v;
                                    dir = (r2 < 1) as i32;
                                }
                            }
                        }
                    }
                    if best != 0 {
                        reach(Branch::SidePush);
                        let vec = match dir {
                            0 => [-sn, cs],
                            1 => [sn, -cs],
                            3 => [cs, sn],
                            _ => [-cs, -sn],
                        };
                        let best = mul12_floor((best + 0x800).min(0x1000), 0x4C901);
                        for q in 0..2 {
                            let u = q12_mul(vec[q], best);
                            contacts[j].side_push[q].0 = contacts[j].side_push[q].0.wrapping_add(u);
                            contacts[i].side_push[q].0 = contacts[i].side_push[q].0.wrapping_sub(u);
                        }
                    }
                }
            }
            jj += 1;
        }
    }
    // 800336E8 per pair
    for a in 0..n {
        for b in a + 1..n {
            proximity_and_draft(a, b, frames, bodies, sur);
        }
    }
    // the hits: impact clamp, the license's hard-hit penalty, the hit timer
    let mut penalties = Vec::new();
    let tps = rules.walls.tick_rate;
    let three = 3 * tps;
    let lim = ((((three as i64) * 0x6666_6667) >> 32) as i32 >> 1) - (three >> 31);
    for i in 0..n {
        let k = &mut contacts[i];
        if k.impact.0 as i16 == 0 {
            continue;
        }
        if k.impact.0 as i16 as i32 >= 4097 {
            k.impact = Q12(4096);
        }
        if frames[i].damage_class == 1 && hard_hit_allowed[i] && k.impact.0 as i16 as i32 >= 683 {
            reach(Branch::HardHit);
            penalties.push(i);
        }
        if (k.hit_timer as i32) < lim {
            k.hit_timer = tps as i16;
        }
    }
    penalties
}

fn set_v(b: &mut RigidBody<Classic>, k: usize, d: i32) {
    let v = match k {
        0 => &mut b.velocity.x.0,
        1 => &mut b.velocity.y.0,
        _ => &mut b.velocity.z.0,
    };
    *v = v.wrapping_add(d);
}

fn add_p(b: &mut RigidBody<Classic>, k: usize, d: i32) {
    let v = match k {
        0 => &mut b.position.x.0,
        1 => &mut b.position.y.0,
        _ => &mut b.position.z.0,
    };
    *v = v.wrapping_add(d);
}

// what a race saved in the middle keeps (`physics::kept`)
engine_storage::keep!(PairState { buffer, boxes, fraction, corner, side, cars });
engine_storage::keep!(PairBox { flags, along, across });

#[cfg(test)]
mod tests;
