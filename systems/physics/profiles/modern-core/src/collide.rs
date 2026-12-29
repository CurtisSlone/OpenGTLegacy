//! The modern collisions: each body box's corners swept against the course walls every step
//! (continuous: no tunneling at any speed the step allows), and car boxes against each other by separating axes,
//! both answered with an impulse at the contact point (restitution and Coulomb friction, the yaw included) and a
//! position correction. GT2's response
//! is the reference for the numbers: its wall projection is restitution 0 with a speed loss.

use super::car::{ModernCar, forward, left};
use super::params::ModernParams;
use crate::settings::{CarModel, ModernGlobals, WallModel};
use profile_classic::course::Course;
use crate::math::sq;

const ORIGIN_MASK: i32 = 0xFFC0_0000u32 as i32;
/// A box corner this close to a wall (m) touches it for the AI's wall result (the push-out leaves 1 cm; a
/// car creeping at 1 to 3 km/h crosses again only every few steps).
const AI_PROXIMITY_M: f64 = 0.08;
/// A front corner on a wall the nose points into by more than 30 degrees (the heading against the wall's
/// normal: cos 60 degrees) answers GT2's both-front result (`== 3`).
const AI_NOSE_IN_COS: f64 = 0.5;

/// The course's walls in meters (physics frame x, y), per section: segments (ax, ay, bx, by). `Debug` leaves out an
/// absent `whole` (the typed-state hash's form from before it).
#[derive(Clone, Default, PartialEq)]
pub struct Walls {
    pub sections: Vec<Vec<[f64; 4]>>,
    pub prev: Vec<u16>,
    pub next: Vec<u16>,
    /// GT2's scrape rule for this course: the normal speed of a full
    /// level (m/s; the seed byte in km/h: tarmac 120, dirt courses 60) and the share of the speed lost at a full
    /// level (tarmac 0.40, dirt 0.70).
    pub scrape_speed: f64,
    pub scrape_loss: f64,
    /// The whole-course walls (a course with [`profile_classic::course::Lookup::Whole`]): every wall near the car whose
    /// height band holds it, in place of the chain reach.
    pub whole: Option<WholeWalls>,
}

impl core::fmt::Debug for Walls {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut d = f.debug_struct("Walls");
        d.field("sections", &self.sections)
            .field("prev", &self.prev)
            .field("next", &self.next)
            .field("scrape_speed", &self.scrape_speed)
            .field("scrape_loss", &self.scrape_loss);
        if let Some(w) = &self.whole {
            d.field("whole", w);
        }
        d.finish()
    }
}

/// Every wall of a course in meters with its height band, in 16 m cells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WholeWalls {
    segs: Vec<[f64; 4]>,
    /// The band a car's height must be in: the lower foot - 2 m to the higher foot + 3 m (`course_whole`).
    band: Vec<(f64, f64)>,
    x0: f64,
    y0: f64,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<u32>>,
}

const WHOLE_CELL: f64 = 16.0;

impl WholeWalls {
    fn build(c: &Course) -> WholeWalls {
        let m = course::whole::METER as f64;
        let (below, above) = (
            course::whole::WALL_BELOW as f64 / m,
            course::whole::WALL_ABOVE as f64 / m,
        );
        let mut w = WholeWalls::default();
        for s in &c.sections {
            let (ox, oy, oz) = (
                (s.centre[0] & ORIGIN_MASK) as f64,
                (s.centre[1] & ORIGIN_MASK) as f64,
                (s.centre[2] & ORIGIN_MASK) as f64,
            );
            let p = |i: u16| {
                let v = s.vertices.get(i as usize).copied().unwrap_or_default();
                (
                    (ox + v.x as f64 * 1024.0) / m,
                    -(oz + v.z as f64 * 1024.0) / m,
                    (oy + v.y as f64 * 1024.0) / m,
                )
            };
            for k in &s.walls {
                let (a, b) = (p(k.a), p(k.b));
                w.segs.push([a.0, a.1, b.0, b.1]);
                w.band.push((a.2.min(b.2) - below, a.2.max(b.2) + above));
            }
        }
        if w.segs.is_empty() {
            return w;
        }
        let min = |k: usize| w.segs.iter().map(|q| q[k].min(q[k + 2])).fold(f64::INFINITY, f64::min);
        let max = |k: usize| {
            w.segs
                .iter()
                .map(|q| q[k].max(q[k + 2]))
                .fold(f64::NEG_INFINITY, f64::max)
        };
        (w.x0, w.y0) = (min(0), min(1));
        w.nx = ((max(0) - w.x0) / WHOLE_CELL) as usize + 1;
        w.ny = ((max(1) - w.y0) / WHOLE_CELL) as usize + 1;
        w.cells = vec![Vec::new(); w.nx * w.ny];
        for (i, q) in w.segs.iter().enumerate() {
            let (cx0, cx1) = (
                ((q[0].min(q[2]) - w.x0) / WHOLE_CELL) as usize,
                ((q[0].max(q[2]) - w.x0) / WHOLE_CELL) as usize,
            );
            let (cy0, cy1) = (
                ((q[1].min(q[3]) - w.y0) / WHOLE_CELL) as usize,
                ((q[1].max(q[3]) - w.y0) / WHOLE_CELL) as usize,
            );
            for cy in cy0..=cy1.min(w.ny - 1) {
                for cx in cx0..=cx1.min(w.nx - 1) {
                    w.cells[cy * w.nx + cx].push(i as u32);
                }
            }
        }
        w
    }

    /// The walls whose cells meet the box around `a` and `b` (grown by `margin` m) and whose band holds height
    /// `h` (m), each once, in course order.
    fn near(&self, a: [f64; 2], b: [f64; 2], h: f64, margin: f64, out: &mut Vec<[f64; 4]>) {
        out.clear();
        if self.cells.is_empty() {
            return;
        }
        let c = |v: f64, o: f64, n: usize| (((v - o) / WHOLE_CELL).floor().max(0.0) as usize).min(n - 1);
        let (lx, hx) = (a[0].min(b[0]) - margin, a[0].max(b[0]) + margin);
        let (ly, hy) = (a[1].min(b[1]) - margin, a[1].max(b[1]) + margin);
        if hx < self.x0 || hy < self.y0 {
            return;
        }
        let mut ids: Vec<u32> = Vec::new();
        for cy in c(ly, self.y0, self.ny)..=c(hy, self.y0, self.ny) {
            for cx in c(lx, self.x0, self.nx)..=c(hx, self.x0, self.nx) {
                ids.extend_from_slice(&self.cells[cy * self.nx + cx]);
            }
        }
        ids.sort_unstable();
        ids.dedup();
        out.extend(
            ids.into_iter()
                .filter(|&i| (self.band[i as usize].0..=self.band[i as usize].1).contains(&h))
                .map(|i| self.segs[i as usize]),
        );
    }
}

impl Walls {
    pub fn from_course(c: &Course) -> Walls {
        let mut w = Walls::default();
        for s in &c.sections {
            let (ox, oz) = ((s.centre[0] & ORIGIN_MASK) as f64, (s.centre[2] & ORIGIN_MASK) as f64);
            let p = |i: u16| {
                let v = s.vertices.get(i as usize).copied().unwrap_or_default();
                let cx = ox + v.x as f64 * 1024.0;
                let cz = oz + v.z as f64 * 1024.0;
                (cx / 65536.0, -cz / 65536.0)
            };
            w.sections.push(
                s.walls
                    .iter()
                    .map(|k| {
                        let (a, b) = (p(k.a), p(k.b));
                        [a.0, a.1, b.0, b.1]
                    })
                    .collect(),
            );
            w.prev.push(s.prev);
            w.next.push(s.next);
        }
        if c.lookup == profile_classic::course::Lookup::Whole {
            w.whole = Some(WholeWalls::build(c));
        }
        w
    }

    /// The walls of section `hint` and `reach` sections each way.
    fn near(&self, hint: u16, reach: usize, out: &mut Vec<[f64; 4]>) {
        out.clear();
        let n = self.sections.len();
        if n == 0 {
            return;
        }
        let h = (hint as usize).min(n - 1);
        out.extend_from_slice(&self.sections[h]);
        let (mut a, mut b) = (h, h);
        for _ in 0..reach {
            a = self.prev[a] as usize % n;
            b = self.next[b] as usize % n;
            out.extend_from_slice(&self.sections[a]);
            if b != a {
                out.extend_from_slice(&self.sections[b]);
            }
        }
    }
}

/// With `ModernGlobals::ai_recovery`: the box corners touching a wall at the car's pose,
/// as GT2's wall result bits (bit k = corner k: FL, FR, RL, RR). A corner touches a wall when it is within
/// [`AI_PROXIMITY_M`] of the wall on the car's side, or past it. When a front corner touches a wall the nose
/// points into by more than 30 degrees ([`AI_NOSE_IN_COS`]), both front bits are set: GT2's `== 3`, the
/// nose-in answer its classic sweep gives (both front corners cross) and modern's push-out never does.
pub fn wall_touch_bits(
    car: &ModernCar,
    p: &ModernParams,
    g: &ModernGlobals,
    walls: &Walls,
    scratch: &mut Vec<[f64; 4]>,
) -> u8 {
    let pos = [car.pos[0], car.pos[1]];
    let reach = AI_PROXIMITY_M;
    match &walls.whole {
        Some(ww) => ww.near(
            pos,
            pos,
            car.pos[2],
            p.box_front.max(p.box_rear) + p.box_half_width + 1.0,
            scratch,
        ),
        None => walls.near(car.hint[0], g.wall_reach, scratch),
    }
    if scratch.is_empty() {
        return 0;
    }
    let cs = corners(p, pos, car.heading);
    let f = forward(car.heading);
    let mut bits = 0u8;
    let mut nose_in = false;
    for (k, c) in cs.iter().enumerate() {
        for s in scratch.iter() {
            let d = [s[2] - s[0], s[3] - s[1]];
            let len2 = d[0] * d[0] + d[1] * d[1];
            if len2 < 1e-12 {
                continue;
            }
            let len = len2.sqrt();
            // the wall's normal toward the car's middle (the road side)
            let mut n = [-d[1] / len, d[0] / len];
            if (pos[0] - s[0]) * n[0] + (pos[1] - s[1]) * n[1] < 0.0 {
                n = [-n[0], -n[1]];
            }
            // the corner beside the segment (its ends grown by the reach), at most `reach` on the road side
            let t = ((c[0] - s[0]) * d[0] + (c[1] - s[1]) * d[1]) / len2;
            if t < -reach / len || t > 1.0 + reach / len {
                continue;
            }
            let side = (c[0] - s[0]) * n[0] + (c[1] - s[1]) * n[1];
            // past the wall by more than the box's half width: a wall behind the car's middle line, not this corner's
            if side > reach || side < -p.box_half_width {
                continue;
            }
            bits |= 1 << k;
            if k < 2 && f[0] * n[0] + f[1] * n[1] < -AI_NOSE_IN_COS {
                nose_in = true;
            }
        }
    }
    if nose_in {
        bits |= 3;
    }
    bits
}

/// The box corners (FL, FR, RL, RR) in the world plane.
pub fn corners(p: &ModernParams, pos: [f64; 2], heading: f64) -> [[f64; 2]; 4] {
    let (f, l) = (forward(heading), left(heading));
    let c = |a: f64, b: f64| [pos[0] + a * f[0] + b * l[0], pos[1] + a * f[1] + b * l[1]];
    let w = p.box_half_width;
    [
        c(p.box_front, w),
        c(p.box_front, -w),
        c(-p.box_rear, w),
        c(-p.box_rear, -w),
    ]
}

/// The first crossing of segment p0 -> p1 with segment a -> b: (t along p0 -> p1).
fn cross_segments(p0: [f64; 2], p1: [f64; 2], a: [f64; 2], b: [f64; 2]) -> Option<f64> {
    let r = [p1[0] - p0[0], p1[1] - p0[1]];
    let s = [b[0] - a[0], b[1] - a[1]];
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let q = [a[0] - p0[0], a[1] - p0[1]];
    let t = (q[0] * s[1] - q[1] * s[0]) / den;
    let u = (q[0] * r[1] - q[1] * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

/// An impulse at world point `c` along unit normal `n` (and its tangent friction) on one body against a fixed
/// wall: restitution `e`, friction `mu`. Returns the velocity change of the CG.
fn wall_impulse(car: &mut ModernCar, p: &ModernParams, c: [f64; 2], n: [f64; 2], e: f64, mu: f64) -> f64 {
    let rc = [c[0] - car.pos[0], c[1] - car.pos[1]];
    let r = car.yaw_rate;
    let vc = [car.vel[0] - r * rc[1], car.vel[1] + r * rc[0]];
    let vn = vc[0] * n[0] + vc[1] * n[1];
    if vn >= 0.0 {
        return 0.0;
    }
    let (m, i) = (p.mass, p.yaw_inertia);
    let rn = rc[0] * n[1] - rc[1] * n[0];
    let j = -(1.0 + e) * vn / (1.0 / m + rn * rn / i);
    let t = [-n[1], n[0]];
    let vt = vc[0] * t[0] + vc[1] * t[1];
    let rt = rc[0] * t[1] - rc[1] * t[0];
    let jt = (-vt / (1.0 / m + rt * rt / i)).clamp(-mu * j, mu * j);
    let pv = [j * n[0] + jt * t[0], j * n[1] + jt * t[1]];
    car.vel[0] += pv[0] / m;
    car.vel[1] += pv[1] / m;
    car.yaw_rate += (rc[0] * pv[1] - rc[1] * pv[0]) / i;
    (pv[0] * pv[0] + pv[1] * pv[1]).sqrt() / m
}

/// GT2's wall response at the CG ("Wall scrape level and
/// speed loss"; `wall_model = Gt2`): the velocity's component normal to the wall removed (restitution
/// 0, no friction), an upward speed above 1 m/s scaled by the along-wall speed over the old speed (x `wall_popup`),
/// then a hit harder than the scrape level raises it and costs `level x loss` of the speed. The yaw rate is GT2's
/// (unchanged), plus `wall_yaw_share` of the yaw the removed normal momentum would give at the hit corner. Returns
/// the CG's velocity change (m/s).
fn wall_gt2(
    car: &mut ModernCar,
    p: &ModernParams,
    g: &ModernGlobals,
    walls: &Walls,
    c: [f64; 2],
    n: [f64; 2],
    dir: [f64; 2],
) -> f64 {
    let v0 = car.vel;
    let vn = v0[0] * n[0] + v0[1] * n[1];
    if vn >= 0.0 {
        return 0.0;
    }
    let s = v0[0] * dir[0] + v0[1] * dir[1];
    car.vel[0] = dir[0] * s;
    car.vel[1] = dir[1] * s;
    let vmag = (v0[0] * v0[0] + v0[1] * v0[1]).sqrt();
    if car.vel[2] > 1.0 && vmag > 0.0 {
        car.vel[2] *= g.wall_popup * s / vmag;
    }
    let dv = (sq(v0[0] - car.vel[0]) + sq(v0[1] - car.vel[1])).sqrt();
    if g.wall_yaw_share != 0.0 {
        let rc = [c[0] - car.pos[0], c[1] - car.pos[1]];
        let j = -vn * p.mass;
        car.yaw_rate += g.wall_yaw_share * (rc[0] * n[1] * j - rc[1] * n[0] * j) / p.yaw_inertia.max(1.0);
    }
    // the scrape level: only a hit harder than the current level costs speed (GT2 needs 2 km/h of speed)
    if vmag >= 2277.0 / 4096.0 && walls.scrape_speed > 0.0 {
        let lv = (dv / walls.scrape_speed).min(1.0);
        if car.scrape_level < lv {
            car.scrape_level = lv;
            let k = 1.0 - lv * walls.scrape_loss * g.wall_loss_scale;
            for x in car.vel.iter_mut() {
                *x *= k;
            }
        }
    }
    dv
}

/// One car against the walls near it, after its step moved it from `before` (position, heading).
pub fn walls(
    car: &mut ModernCar,
    p: &ModernParams,
    g: &ModernGlobals,
    walls: &Walls,
    before: ([f64; 2], f64),
    scratch: &mut Vec<[f64; 4]>,
) {
    match &walls.whole {
        // the whole course: every wall the box can meet between the two positions, at the car's level
        Some(ww) => ww.near(
            before.0,
            [car.pos[0], car.pos[1]],
            car.pos[2],
            p.box_front.max(p.box_rear) + p.box_half_width + 1.0,
            scratch,
        ),
        None => walls.near(car.hint[0], g.wall_reach, scratch),
    }
    if scratch.is_empty() {
        return;
    }
    for _ in 0..3 {
        let c0 = corners(p, before.0, before.1);
        let c1 = corners(p, [car.pos[0], car.pos[1]], car.heading);
        let mut best: Option<(f64, usize, [f64; 4])> = None;
        for k in 0..4 {
            for s in scratch.iter() {
                if let Some(t) = cross_segments(c0[k], c1[k], [s[0], s[1]], [s[2], s[3]]) {
                    if best.is_none_or(|b| t < b.0) {
                        best = Some((t, k, *s));
                    }
                }
            }
        }
        let Some((_, k, s)) = best else { return };
        let d = [s[2] - s[0], s[3] - s[1]];
        let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if len < 1e-9 {
            return;
        }
        let mut n = [-d[1] / len, d[0] / len];
        if (c0[k][0] - s[0]) * n[0] + (c0[k][1] - s[1]) * n[1] < 0.0 {
            n = [-n[0], -n[1]];
        }
        let depth = (c1[k][0] - s[0]) * n[0] + (c1[k][1] - s[1]) * n[1];
        let push = -depth + g.wall_skin;
        car.pos[0] += n[0] * push;
        car.pos[1] += n[1] * push;
        let corner = [c1[k][0] + n[0] * push, c1[k][1] + n[1] * push];
        let dir = [d[0] / len, d[1] / len];
        let dv = match g.wall_model {
            WallModel::Gt2 => wall_gt2(car, p, g, walls, corner, n, dir),
            WallModel::Impulse => wall_impulse(car, p, corner, n, g.wall_restitution, g.wall_friction),
            WallModel::Rigid => wall_rigid(car, p, g, walls, &s, n),
        };
        let cc = &mut car.contacts;
        cc.wall = true;
        cc.impact = cc.impact.max(dv);
        cc.wall_dir = [d[0] / len, d[1] / len];
        cc.corner = k as u8;
        cc.corners |= 1 << k;
    }
    if g.wall_model == WallModel::Rigid {
        wall_ends(car, p, g, walls, before, scratch);
    }
}

/// `WallModel::Rigid`: the body against a fixed wall `s` (its normal `n` toward the car), the
/// car already pushed out of it. The contact point is the mean of the corners near the wall, each by how deep the
/// body's crush zone reaches it ([`WALL_CRUSH_M`]): a flat hit meets the wall at its middle and does not turn the car,
/// a hit on one corner turns it. Returns the impact (m/s): the CG's speed into the wall, GT2's scale.
fn wall_rigid(car: &mut ModernCar, p: &ModernParams, g: &ModernGlobals, w: &Walls, s: &[f64; 4], n: [f64; 2]) -> f64 {
    let (mut sum, mut at) = (0.0, [0.0, 0.0]);
    for c in corners(p, [car.pos[0], car.pos[1]], car.heading) {
        let d = (c[0] - s[0]) * n[0] + (c[1] - s[1]) * n[1] - g.wall_skin;
        let k = (1.0 - d.max(0.0) / WALL_CRUSH_M).max(0.0);
        sum += k;
        at = [at[0] + k * c[0], at[1] + k * c[1]];
    }
    if sum <= 0.0 {
        return 0.0;
    }
    wall_hit(car, p, g, w, [at[0] / sum, at[1] / sum], n)
}

/// How deep a body's crush zone is for where it meets a wall (m).
const WALL_CRUSH_M: f64 = 0.15;

/// One rigid hit of a car on something fixed at world point `c`: the restitution falls with the speed as between cars
/// but lower (`wall_rigid_restitution`), the friction is `wall_friction`, more on a dirt course's banks by GT2's own
/// ratio of the speed a scrape costs. The body gives way over a good part of its length, so the force acts closer to
/// the CG than the point of a stiff box: `wall_lever` of the way out, and less in a hit that would turn the car by more
/// than `wall_turn_per` x the speed into the wall (up to `wall_turn_limit`) at once. A car leaning on the wall or rubbing along it is not turned and loses little speed
/// ([`WALL_HIT`]): held by its nose or tail it could not drive off again. Returns the impact (m/s).
fn wall_hit(car: &mut ModernCar, p: &ModernParams, g: &ModernGlobals, w: &Walls, c: [f64; 2], n: [f64; 2]) -> f64 {
    let into = -(car.vel[0] * n[0] + car.vel[1] * n[1]);
    let arm = [c[0] - car.pos[0], c[1] - car.pos[1]];
    let rough = if w.scrape_loss > 0.0 { (w.scrape_loss / TARMAC_SCRAPE_LOSS).clamp(1.0, 2.0) } else { 1.0 };
    let point = into + car.yaw_rate * (arm[1] * n[0] - arm[0] * n[1]);
    let hard = ((point - WALL_HIT[0]) / (WALL_HIT[1] - WALL_HIT[0])).clamp(0.0, 1.0);
    let rub = g.wall_friction * rough * hard.max(g.wall_rub);
    let mut k = g.wall_lever * hard;
    // the most this hit may turn the car: by the speed into the wall, so by both the hit's angle and the car's speed
    let turn_limit = (g.wall_turn_per * into.max(0.0)).min(g.wall_turn_limit);
    for i in 0..12 {
        let rc = [k * arm[0], k * arm[1]];
        let vn = into + car.yaw_rate * (rc[1] * n[0] - rc[0] * n[1]);
        if vn <= 0.0 {
            return 0.0;
        }
        let [e_crash, e_low, v_e] = g.wall_rigid_restitution;
        let e = if vn > 0.5 { e_crash + (e_low - e_crash) * super::math::exp(-vn / v_e.max(1e-6)) } else { 0.0 };
        let (vel, r) = (car.vel, car.yaw_rate);
        wall_impulse(car, p, [car.pos[0] + rc[0], car.pos[1] + rc[1]], n, e, rub);
        if i == 11 || (car.yaw_rate - r).abs() <= turn_limit {
            break;
        }
        // too much turn: again, nearer to the CG
        (car.vel, car.yaw_rate) = (vel, r);
        k *= 0.8;
    }
    into.max(0.0)
}

/// The speed into a wall (m/s) up to which a car only leans on it, and from which a hit turns it and drags at it in
/// full.
const WALL_HIT: [f64; 2] = [0.5, 3.0];

/// GT2's share of the speed a full scrape costs on tarmac ([`Walls::scrape_loss`]; dirt courses 0.70).
const TARMAC_SCRAPE_LOSS: f64 = 0.40;

/// `WallModel::Rigid`: a wall's end against the side of the body. The corners' sweep cannot see it: the end passes
/// between two corners and the car then stands across the wall. An end outside the body at the step's start and inside
/// it now pushes the car back off the face it came through.
fn wall_ends(
    car: &mut ModernCar,
    p: &ModernParams,
    g: &ModernGlobals,
    w: &Walls,
    before: ([f64; 2], f64),
    near: &[[f64; 4]],
) {
    let local = |pos: [f64; 2], heading: f64, q: [f64; 2]| {
        let (f, l) = (forward(heading), left(heading));
        let d = [q[0] - pos[0], q[1] - pos[1]];
        [d[0] * f[0] + d[1] * f[1], d[0] * l[0] + d[1] * l[1]]
    };
    let hw = p.box_half_width;
    for s in near {
        for q in [[s[0], s[1]], [s[2], s[3]]] {
            let b = local([car.pos[0], car.pos[1]], car.heading, q);
            if b[0] >= p.box_front || b[0] <= -p.box_rear || b[1].abs() >= hw {
                continue;
            }
            let a = local(before.0, before.1, q);
            // how far outside each face (front, rear, left, right) it was: the face it came through
            let out = [a[0] - p.box_front, -p.box_rear - a[0], a[1] - hw, -hw - a[1]];
            let Some((k, _)) = out.iter().enumerate().filter(|o| *o.1 >= 0.0).max_by(|x, y| x.1.total_cmp(y.1)) else {
                continue;
            };
            let (f, l) = (forward(car.heading), left(car.heading));
            // the push on the car: away from the end, against the face's outward direction
            let (n, depth) = match k {
                0 => ([-f[0], -f[1]], p.box_front - b[0]),
                1 => (f, b[0] + p.box_rear),
                2 => ([-l[0], -l[1]], hw - b[1]),
                _ => (l, b[1] + hw),
            };
            let push = depth + g.wall_skin;
            car.pos[0] += n[0] * push;
            car.pos[1] += n[1] * push;
            let hit = wall_hit(car, p, g, w, q, n);
            let cc = &mut car.contacts;
            cc.impact = cc.impact.max(hit);
            if !cc.wall {
                cc.wall = true;
                cc.wall_dir = [-n[1], n[0]];
                // the nearer corner of that face
                cc.corner = match k {
                    0 => (b[1] < 0.0) as u8,
                    1 => 2 + (b[1] < 0.0) as u8,
                    2 => 2 * (b[0] < 0.0) as u8,
                    _ => 1 + 2 * (b[0] < 0.0) as u8,
                };
                cc.corners |= 1 << cc.corner;
            }
        }
    }
}

/// Two cars' boxes by separating axes; an overlap is pushed apart and answered with an impulse at the deepest
/// corner. The cars are weighed by their rubber-band time scales `ts`, not their masses (quirk H7, kept in both
/// strategies by the review decision): each counts as the pair's mean mass times its time scale.
pub fn pair(
    a: &mut ModernCar,
    pa: &ModernParams,
    b: &mut ModernCar,
    pb: &ModernParams,
    ts: [f64; 2],
    g: &ModernGlobals,
) {
    let reach = |p: &ModernParams| (sq(p.box_front.max(p.box_rear)) + sq(p.box_half_width)).sqrt();
    let dx = [b.pos[0] - a.pos[0], b.pos[1] - a.pos[1]];
    let dist2 = dx[0] * dx[0] + dx[1] * dx[1];
    let rr = reach(pa) + reach(pb);
    if dist2 > rr * rr || (a.pos[2] - b.pos[2]).abs() > 2.5 {
        return;
    }
    let ca = corners(pa, [a.pos[0], a.pos[1]], a.heading);
    let cb = corners(pb, [b.pos[0], b.pos[1]], b.heading);
    let axes = [forward(a.heading), left(a.heading), forward(b.heading), left(b.heading)];
    let proj = |c: &[[f64; 2]; 4], n: [f64; 2]| {
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for q in c {
            let v = q[0] * n[0] + q[1] * n[1];
            lo = lo.min(v);
            hi = hi.max(v);
        }
        (lo, hi)
    };
    let mut best = (f64::MAX, [0.0, 0.0]);
    for n in axes {
        let (a0, a1) = proj(&ca, n);
        let (b0, b1) = proj(&cb, n);
        let o = a1.min(b1) - a0.max(b0);
        if o <= 0.0 {
            return;
        }
        if o < best.0 {
            // the normal from a to b
            let s = if dx[0] * n[0] + dx[1] * n[1] >= 0.0 { 1.0 } else { -1.0 };
            best = (o, [n[0] * s, n[1] * s]);
        }
    }
    let (overlap, n) = best;
    // the contact point: b's corner deepest toward a, or a's toward b, whichever is inside the other's span
    let deepest = |c: &[[f64; 2]; 4], dir: f64| {
        let mut k = 0;
        let mut v = f64::MAX;
        for (i, q) in c.iter().enumerate() {
            let x = dir * (q[0] * n[0] + q[1] * n[1]);
            if x < v {
                v = x;
                k = i;
            }
        }
        c[k]
    };
    let pb_c = deepest(&cb, 1.0);
    let pa_c = deepest(&ca, -1.0);
    let c = [(pb_c[0] + pa_c[0]) / 2.0, (pb_c[1] + pa_c[1]) / 2.0];
    let mean = (pa.mass + pb.mass) / 2.0;
    let (ma, mb) = (mean * ts[0].max(0.1), mean * ts[1].max(0.1));
    let (ia, ib) = (
        pa.yaw_inertia * ma / pa.mass.max(1.0),
        pb.yaw_inertia * mb / pb.mass.max(1.0),
    );
    let share_a = mb / (ma + mb);
    let sep = overlap * g.car_separation;
    a.pos[0] -= n[0] * sep * share_a;
    a.pos[1] -= n[1] * sep * share_a;
    b.pos[0] += n[0] * sep * (1.0 - share_a);
    b.pos[1] += n[1] * sep * (1.0 - share_a);
    let ra = [c[0] - a.pos[0], c[1] - a.pos[1]];
    let rb = [c[0] - b.pos[0], c[1] - b.pos[1]];
    let va = [a.vel[0] - a.yaw_rate * ra[1], a.vel[1] + a.yaw_rate * ra[0]];
    let vb = [b.vel[0] - b.yaw_rate * rb[1], b.vel[1] + b.yaw_rate * rb[0]];
    let rv = [vb[0] - va[0], vb[1] - va[1]];
    let vn = rv[0] * n[0] + rv[1] * n[1];
    let (mut dva, mut dvb) = (0.0, 0.0);
    if g.car_model == CarModel::Gt2 {
        // GT2's response: both cars to the weighted mean normal
        // velocity along n at the CG (plastic, tangent untouched, no approach test), the weights the time scales
        // (H7); no yaw (plus `car_yaw_share` of the lever-arm yaw); then the side push `F = 8000 kgf x min(1, 0.5 +
        // overlap share)` along n on both, `F / m dt` this step; GT2's impact `164 x |imp|` (m/s) on both
        let da = a.vel[0] * n[0] + a.vel[1] * n[1];
        let db = -(b.vel[0] * n[0] + b.vel[1] * n[1]);
        let (wa, wb) = (ts[0].max(0.0), ts[1].max(0.0));
        let imp = if wa + wb > 0.0 {
            (da * wa + db * wb) / (wa + wb)
        } else {
            0.0
        };
        a.vel[0] -= n[0] * imp;
        a.vel[1] -= n[1] * imp;
        b.vel[0] += n[0] * imp;
        b.vel[1] += n[1] * imp;
        if g.car_yaw_share != 0.0 {
            let ra = [c[0] - a.pos[0], c[1] - a.pos[1]];
            let rb = [c[0] - b.pos[0], c[1] - b.pos[1]];
            a.yaw_rate -= g.car_yaw_share * imp * pa.mass * (ra[0] * n[1] - ra[1] * n[0]) / pa.yaw_inertia.max(1.0);
            b.yaw_rate += g.car_yaw_share * imp * pb.mass * (rb[0] * n[1] - rb[1] * n[0]) / pb.yaw_inertia.max(1.0);
        }
        let ext = |p: &ModernParams| {
            let w = p.box_half_width;
            // the box's extent along n (its half length or half width, the nearer axis)
            ((p.box_front + p.box_rear) / 2.0).min(w.max(0.1) * 2.0).max(0.1)
        };
        let share = (overlap / ext(pa).min(ext(pb))).min(1.0);
        let f = g.side_push_force * (0.5 + share).min(1.0);
        let dt = g.side_push_dt;
        a.vel[0] -= n[0] * f / pa.mass.max(1.0) * dt;
        a.vel[1] -= n[1] * f / pa.mass.max(1.0) * dt;
        b.vel[0] += n[0] * f / pb.mass.max(1.0) * dt;
        b.vel[1] += n[1] * f / pb.mass.max(1.0) * dt;
        dva = 4.0 * imp.abs();
        dvb = dva;
    } else if vn < 0.0 {
        let rna = ra[0] * n[1] - ra[1] * n[0];
        let rnb = rb[0] * n[1] - rb[1] * n[0];
        let k = 1.0 / ma + 1.0 / mb + rna * rna / ia + rnb * rnb / ib;
        let j = -(1.0 + g.car_restitution) * vn / k;
        let t = [-n[1], n[0]];
        let vt = rv[0] * t[0] + rv[1] * t[1];
        let rta = ra[0] * t[1] - ra[1] * t[0];
        let rtb = rb[0] * t[1] - rb[1] * t[0];
        let kt = 1.0 / ma + 1.0 / mb + rta * rta / ia + rtb * rtb / ib;
        let jt = (-vt / kt).clamp(-g.car_friction * j, g.car_friction * j);
        let pv = [j * n[0] + jt * t[0], j * n[1] + jt * t[1]];
        a.vel[0] -= pv[0] / ma;
        a.vel[1] -= pv[1] / ma;
        b.vel[0] += pv[0] / mb;
        b.vel[1] += pv[1] / mb;
        a.yaw_rate -= (ra[0] * pv[1] - ra[1] * pv[0]) / ia;
        b.yaw_rate += (rb[0] * pv[1] - rb[1] * pv[0]) / ib;
        let pm = (pv[0] * pv[0] + pv[1] * pv[1]).sqrt();
        dva = pm / ma;
        dvb = pm / mb;
    }
    a.contacts.car = true;
    b.contacts.car = true;
    a.contacts.impact = a.contacts.impact.max(dva);
    b.contacts.impact = b.contacts.impact.max(dvb);
}

/// The separating-axis test of two boxes at the given poses: the smallest overlap and its axis (unit, from a toward
/// b), or `None` when they are apart.
fn sat(ca: &[[f64; 2]; 4], ha: f64, cb: &[[f64; 2]; 4], hb: f64, dx: [f64; 2]) -> Option<(f64, [f64; 2])> {
    let axes = [forward(ha), left(ha), forward(hb), left(hb)];
    let proj = |c: &[[f64; 2]; 4], n: [f64; 2]| {
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for q in c {
            let v = q[0] * n[0] + q[1] * n[1];
            lo = lo.min(v);
            hi = hi.max(v);
        }
        (lo, hi)
    };
    let mut best = (f64::MAX, [0.0, 0.0]);
    for n in axes {
        let (a0, a1) = proj(ca, n);
        let (b0, b1) = proj(cb, n);
        let o = a1.min(b1) - a0.max(b0);
        if o <= 0.0 {
            return None;
        }
        if o < best.0 {
            let s = if dx[0] * n[0] + dx[1] * n[1] >= 0.0 { 1.0 } else { -1.0 };
            best = (o, [n[0] * s, n[1] * s]);
        }
    }
    Some(best)
}

/// Whether world point `q` is inside the box of a car at `pos`, `heading` (a margin `m` outside counts).
fn inside(p: &ModernParams, pos: [f64; 2], heading: f64, q: [f64; 2], m: f64) -> bool {
    let (f, l) = (forward(heading), left(heading));
    let d = [q[0] - pos[0], q[1] - pos[1]];
    let u = d[0] * f[0] + d[1] * f[1];
    let w = d[0] * l[0] + d[1] * l[1];
    u <= p.box_front + m && u >= -p.box_rear - m && w.abs() <= p.box_half_width + m
}

/// With `CarModel::Rigid`: two cars' boxes as rigid bodies with their
/// real masses and yaw inertias. The overlap's normal from the separating axes (from the pose where the step first
/// touched when the pair moved far in the step: no wrong axis after a deep step); the contact point is the mean of
/// the corners of either box inside the other (a square face on a face hits at its middle: no lever arm); the overlap past `rigid_slop` removed by position in the mass ratio (no velocity from it); then
/// `rigid_iterations` rounds of sequential impulses at the point with accumulated clamping: the normal impulse
/// reaches the restitution target `-e(v) vn0` (`e(v) = e_crash + (e_low - e_crash) exp(-v / v_e)`, v the closing
/// speed at the point, none under 0.5 m/s: resting contact does not bounce), the friction impulse within `mu` of it.
/// No yaw is added by hand: it is the impulse's lever arm over the inertia, and the tires answer the new slip.
/// `before`: each car's (position, heading) at the step's start. The impact is GT2's scale: 2 x the closing speed
/// (x 41 = 82 per m/s, as GT2's `164 x |imp|`).
pub fn pair_rigid(
    a: &mut ModernCar,
    pa: &ModernParams,
    b: &mut ModernCar,
    pb: &ModernParams,
    before: [([f64; 2], f64); 2],
    g: &ModernGlobals,
) {
    let reach = |p: &ModernParams| (sq(p.box_front.max(p.box_rear)) + sq(p.box_half_width)).sqrt();
    let dx = [b.pos[0] - a.pos[0], b.pos[1] - a.pos[1]];
    let rr = reach(pa) + reach(pb);
    if dx[0] * dx[0] + dx[1] * dx[1] > rr * rr || (a.pos[2] - b.pos[2]).abs() > 2.5 {
        return;
    }
    let pose = |c: &ModernCar| ([c.pos[0], c.pos[1]], c.heading);
    let (ea, eb) = (pose(a), pose(b));
    let test = |qa: ([f64; 2], f64), qb: ([f64; 2], f64)| {
        let ca = corners(pa, qa.0, qa.1);
        let cb = corners(pb, qb.0, qb.1);
        sat(&ca, qa.1, &cb, qb.1, [qb.0[0] - qa.0[0], qb.0[1] - qa.0[1]])
    };
    let Some((overlap, mut n)) = test(ea, eb) else { return };
    // the swept part: a pair that moved more than a quarter of the thinnest box half this step takes its normal from
    // the first touching pose (bisection on the step's straight-line poses)
    let lerp = |q0: ([f64; 2], f64), q1: ([f64; 2], f64), t: f64| {
        let dh = (q1.1 - q0.1 + core::f64::consts::PI).rem_euclid(core::f64::consts::TAU) - core::f64::consts::PI;
        (
            [q0.0[0] + (q1.0[0] - q0.0[0]) * t, q0.0[1] + (q1.0[1] - q0.0[1]) * t],
            q0.1 + dh * t,
        )
    };
    let mv = [
        (eb.0[0] - before[1].0[0]) - (ea.0[0] - before[0].0[0]),
        (eb.0[1] - before[1].0[1]) - (ea.0[1] - before[0].0[1]),
    ];
    let thin = pa.box_half_width.min(pb.box_half_width).max(0.1);
    if (mv[0] * mv[0] + mv[1] * mv[1]).sqrt() > 0.25 * thin && test(before[0], before[1]).is_none() {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..8 {
            let mid = (lo + hi) / 2.0;
            if test(lerp(before[0], ea, mid), lerp(before[1], eb, mid)).is_some() {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        if let Some((_, n1)) = test(lerp(before[0], ea, hi), lerp(before[1], eb, hi)) {
            n = n1;
        }
    }
    // the contact points: corners of either box inside the other, the two deepest along n
    let ca = corners(pa, ea.0, ea.1);
    let cb = corners(pb, eb.0, eb.1);
    let mut pts: Vec<([f64; 2], f64)> = Vec::with_capacity(8);
    let tol = 0.02;
    for q in cb.iter() {
        if inside(pa, ea.0, ea.1, *q, tol) {
            // depth: how far b's corner is past a's face toward b
            let d = ca.iter().map(|c| c[0] * n[0] + c[1] * n[1]).fold(f64::MIN, f64::max) - (q[0] * n[0] + q[1] * n[1]);
            pts.push((*q, d));
        }
    }
    for q in ca.iter() {
        if inside(pb, eb.0, eb.1, *q, tol) {
            let d = (q[0] * n[0] + q[1] * n[1]) - cb.iter().map(|c| c[0] * n[0] + c[1] * n[1]).fold(f64::MAX, f64::min);
            pts.push((*q, d));
        }
    }
    if pts.is_empty() {
        let deepest = |c: &[[f64; 2]; 4], dir: f64| {
            *c.iter()
                .min_by(|p, q| (dir * (p[0] * n[0] + p[1] * n[1])).total_cmp(&(dir * (q[0] * n[0] + q[1] * n[1]))))
                .unwrap()
        };
        let (qb, qa) = (deepest(&cb, 1.0), deepest(&ca, -1.0));
        pts.push(([(qa[0] + qb[0]) / 2.0, (qa[1] + qb[1]) / 2.0], overlap));
    }
    // one contact point: the mean of the corners inside (the overlap region's middle: a square face on a face hits at
    // the middle, an offset hit between the two cars' corners). Two points with the same restitution target would
    // lock the cars' relative rotation (a welded face), which crumpling bodies do not do.
    let k = pts.len() as f64;
    let mid = pts
        .iter()
        .fold([0.0, 0.0], |m, (q, _)| [m[0] + q[0] / k, m[1] + q[1] / k]);
    answer(a, pa, b, pb, n, overlap, mid, g);
}

/// The answer to a contact of two cars at `mid`, its normal `n` from a to b: the overlap past the slop removed in the
/// mass ratio, then the impulses ([`pair_rigid`]'s doc).
#[allow(clippy::too_many_arguments)]
fn answer(
    a: &mut ModernCar,
    pa: &ModernParams,
    b: &mut ModernCar,
    pb: &ModernParams,
    n: [f64; 2],
    overlap: f64,
    mid: [f64; 2],
    g: &ModernGlobals,
) {
    let pts = [(mid, overlap)];
    let (ma, mb) = (pa.mass.max(1.0), pb.mass.max(1.0));
    let (ia, ib) = (pa.yaw_inertia.max(1.0), pb.yaw_inertia.max(1.0));
    // position: the overlap past the slop, in the mass ratio
    let corr = (overlap - g.rigid_slop).max(0.0) * g.rigid_correction;
    let (sa, sb) = (mb / (ma + mb), ma / (ma + mb));
    a.pos[0] -= n[0] * corr * sa;
    a.pos[1] -= n[1] * corr * sa;
    b.pos[0] += n[0] * corr * sb;
    b.pos[1] += n[1] * corr * sb;
    let t = [-n[1], n[0]];
    let cross = |r: [f64; 2], v: [f64; 2]| r[0] * v[1] - r[1] * v[0];
    let rel = |a: &ModernCar, b: &ModernCar, ra: [f64; 2], rb: [f64; 2]| {
        let va = [a.vel[0] - a.yaw_rate * ra[1], a.vel[1] + a.yaw_rate * ra[0]];
        let vb = [b.vel[0] - b.yaw_rate * rb[1], b.vel[1] + b.yaw_rate * rb[0]];
        [vb[0] - va[0], vb[1] - va[1]]
    };
    let [e_crash, e_low, v_e] = g.rigid_restitution;
    struct P {
        ra: [f64; 2],
        rb: [f64; 2],
        target: f64,
        kn: f64,
        kt: f64,
        jn: f64,
        jt: f64,
    }
    let mut closing: f64 = 0.0;
    let mut ps: Vec<P> = pts
        .iter()
        .map(|(q, _)| {
            let ra = [q[0] - a.pos[0], q[1] - a.pos[1]];
            let rb = [q[0] - b.pos[0], q[1] - b.pos[1]];
            let rv = rel(a, b, ra, rb);
            let vn0 = rv[0] * n[0] + rv[1] * n[1];
            closing = closing.max(-vn0);
            let e = if vn0 < -0.5 {
                e_crash + (e_low - e_crash) * super::math::exp(-(-vn0) / v_e.max(1e-6))
            } else {
                0.0
            };
            let (rna, rnb) = (cross(ra, n), cross(rb, n));
            let (rta, rtb) = (cross(ra, t), cross(rb, t));
            P {
                ra,
                rb,
                target: if vn0 < 0.0 { -e * vn0 } else { 0.0 },
                kn: 1.0 / ma + 1.0 / mb + rna * rna / ia + rnb * rnb / ib,
                kt: 1.0 / ma + 1.0 / mb + rta * rta / ia + rtb * rtb / ib,
                jn: 0.0,
                jt: 0.0,
            }
        })
        .collect();
    let apply = |a: &mut ModernCar, b: &mut ModernCar, p: &P, j: [f64; 2]| {
        a.vel[0] -= j[0] / ma;
        a.vel[1] -= j[1] / ma;
        b.vel[0] += j[0] / mb;
        b.vel[1] += j[1] / mb;
        a.yaw_rate -= cross(p.ra, j) / ia;
        b.yaw_rate += cross(p.rb, j) / ib;
    };
    for _ in 0..g.rigid_iterations.max(1) {
        for p in ps.iter_mut() {
            let rv = rel(a, b, p.ra, p.rb);
            let vn = rv[0] * n[0] + rv[1] * n[1];
            let jn = (p.jn + (p.target - vn) / p.kn).max(0.0);
            let d = jn - p.jn;
            p.jn = jn;
            apply(a, b, p, [n[0] * d, n[1] * d]);
            let rv = rel(a, b, p.ra, p.rb);
            let vt = rv[0] * t[0] + rv[1] * t[1];
            let lim = g.rigid_friction * p.jn;
            let jt = (p.jt - vt / p.kt).clamp(-lim, lim);
            let d = jt - p.jt;
            p.jt = jt;
            apply(a, b, p, [t[0] * d, t[1] * d]);
        }
    }
    a.contacts.car = true;
    b.contacts.car = true;
    let imp = 2.0 * closing;
    a.contacts.impact = a.contacts.impact.max(imp);
    b.contacts.impact = b.contacts.impact.max(imp);
}

/// A car's outline for contacts with other cars (`CarModel::Round`): the box with its corners cut by `car_corner` m
/// (front left, then clockwise seen with left as the first side), as real bodies are round there in plan.
fn outline(p: &ModernParams, pos: [f64; 2], heading: f64, cut: f64) -> [[f64; 2]; 8] {
    let (f, l) = (forward(heading), left(heading));
    let (w, fr, re) = (p.box_half_width, p.box_front, -p.box_rear);
    let k = cut.min(0.4 * w).min(0.2 * (fr - re)).max(0.0);
    [
        [fr - k, w],
        [fr, w - k],
        [fr, k - w],
        [fr - k, -w],
        [re + k, -w],
        [re, k - w],
        [re, w - k],
        [re + k, w],
    ]
    .map(|[a, b]| [pos[0] + a * f[0] + b * l[0], pos[1] + a * f[1] + b * l[1]])
}

/// The smallest overlap of two outlines and its axis (unit, from a toward b): the separating axes are both cars' sides
/// and their cut corners. `None` when they are apart.
fn outline_overlap(ca: &[[f64; 2]; 8], ha: f64, cb: &[[f64; 2]; 8], hb: f64) -> Option<(f64, [f64; 2])> {
    let span = |c: &[[f64; 2]; 8], n: [f64; 2]| {
        c.iter().map(|q| q[0] * n[0] + q[1] * n[1]).fold((f64::MAX, f64::MIN), |s, v| (s.0.min(v), s.1.max(v)))
    };
    let mut best = (f64::MAX, [0.0, 0.0]);
    for h in [ha, hb] {
        let (f, l) = (forward(h), left(h));
        let r = core::f64::consts::FRAC_1_SQRT_2;
        let d = [[r * (f[0] + l[0]), r * (f[1] + l[1])], [r * (f[0] - l[0]), r * (f[1] - l[1])]];
        for n in [f, l, d[0], d[1]] {
            let ((a0, a1), (b0, b1)) = (span(ca, n), span(cb, n));
            // either way round: the shorter way out, whichever side the centers are on
            for (o, s) in [(a1 - b0, 1.0), (b1 - a0, -1.0)] {
                if o <= 0.0 {
                    return None;
                }
                if o < best.0 {
                    best = (o, [n[0] * s, n[1] * s]);
                }
            }
        }
    }
    Some(best)
}

/// The middle of the area two outlines share (the mean of its corners), or `None` when they share none.
fn shared_middle(ca: &[[f64; 2]; 8], cb: &[[f64; 2]; 8]) -> Option<[f64; 2]> {
    let mut poly: Vec<[f64; 2]> = ca.to_vec();
    for i in 0..8 {
        let (p, q) = (cb[i], cb[(i + 1) % 8]);
        let d = [q[0] - p[0], q[1] - p[1]];
        // the outline runs clockwise: inside is to the right of each side
        let side = |v: &[f64; 2]| d[1] * (v[0] - p[0]) - d[0] * (v[1] - p[1]);
        let mut next = Vec::with_capacity(poly.len() + 1);
        for j in 0..poly.len() {
            let (u, v) = (poly[j], poly[(j + 1) % poly.len()]);
            let (su, sv) = (side(&u), side(&v));
            if su >= 0.0 {
                next.push(u);
            }
            if (su > 0.0 && sv < 0.0) || (su < 0.0 && sv > 0.0) {
                let t = su / (su - sv);
                next.push([u[0] + (v[0] - u[0]) * t, u[1] + (v[1] - u[1]) * t]);
            }
        }
        poly = next;
        if poly.is_empty() {
            return None;
        }
    }
    let k = poly.len() as f64;
    let sum = poly.iter().fold([0.0, 0.0], |m, q| [m[0] + q[0], m[1] + q[1]]);
    Some([sum[0] / k, sum[1] / k])
}

/// `CarModel::Round`: [`pair_rigid`]'s answer between bodies with cut corners. The contact's
/// direction is the side the cars first touched with in this step (a pair apart at its start: 8 bisections), else the
/// least overlap's; its point the middle of the area they share.
pub fn pair_round(
    a: &mut ModernCar,
    pa: &ModernParams,
    b: &mut ModernCar,
    pb: &ModernParams,
    before: [([f64; 2], f64); 2],
    g: &ModernGlobals,
) {
    let reach = |p: &ModernParams| (sq(p.box_front.max(p.box_rear)) + sq(p.box_half_width)).sqrt();
    let dx = [b.pos[0] - a.pos[0], b.pos[1] - a.pos[1]];
    let rr = reach(pa) + reach(pb);
    if dx[0] * dx[0] + dx[1] * dx[1] > rr * rr || (a.pos[2] - b.pos[2]).abs() > 2.5 {
        return;
    }
    let end = [([a.pos[0], a.pos[1]], a.heading), ([b.pos[0], b.pos[1]], b.heading)];
    let shapes = |q: [([f64; 2], f64); 2]| {
        (outline(pa, q[0].0, q[0].1, g.car_corner), outline(pb, q[1].0, q[1].1, g.car_corner))
    };
    let test = |q: [([f64; 2], f64); 2]| {
        let (ca, cb) = shapes(q);
        outline_overlap(&ca, q[0].1, &cb, q[1].1)
    };
    let Some((mut overlap, mut n)) = test(end) else { return };
    if test(before).is_none() {
        let at = |t: f64| {
            [0, 1].map(|i| {
                let (p, q) = (before[i], end[i]);
                let dh = (q.1 - p.1 + core::f64::consts::PI).rem_euclid(core::f64::consts::TAU) - core::f64::consts::PI;
                ([p.0[0] + (q.0[0] - p.0[0]) * t, p.0[1] + (q.0[1] - p.0[1]) * t], p.1 + dh * t)
            })
        };
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..8 {
            let mid = (lo + hi) / 2.0;
            if test(at(mid)).is_some() { hi = mid } else { lo = mid }
        }
        if let Some((_, first)) = test(at(hi)) {
            n = first;
            let (ca, cb) = shapes(end);
            let far = ca.iter().map(|q| q[0] * n[0] + q[1] * n[1]).fold(f64::MIN, f64::max);
            let near = cb.iter().map(|q| q[0] * n[0] + q[1] * n[1]).fold(f64::MAX, f64::min);
            overlap = far - near;
        }
    }
    let (ca, cb) = shapes(end);
    let Some(mid) = shared_middle(&ca, &cb) else { return };
    answer(a, pa, b, pb, n, overlap, mid, g);
}

#[cfg(test)]
mod tests;
