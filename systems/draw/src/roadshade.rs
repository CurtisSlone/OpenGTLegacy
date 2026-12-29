//! The road's shade under a car at run time: where the light is
//! blocked (tunnels, bridges, roofs, cliffs, trees) a car's sun light, its sun shadow and its sky light dim together.
//!
//! * **The data**: `Physics.road_shade`, one (a, b) per road triangle (a the sun reaching it, b the open sky).
//!   [`RoadShade`] finds the road triangle under each wheel contact (the highest one no more than
//!   [`WHEEL_REACH_M`] over the contact) and averages the wheels on road. GT3 and GT4
//!   store the pair per road vertex (the install keeps each triangle's corner mean), so there the pair is
//!   interpolated within the triangle from per-vertex values (the mean of the triangles that share the point); GT1 and
//!   GT2 store it per face (the shade class), so there each triangle's own pair is taken, as GT2 does.
//! * **The ease**: the pair moves toward the road's at most 1 / [`SHADE_EASE_S`] a second ([`ShadeEase`]), so a car
//!   does not flicker at triangle edges and a tunnel mouth takes 0.2 s to cross into.
//! * **The law** ([`ShadeLaw`], GT4 00398210 and 003983E0): each car light term (ambient with the floor,
//!   diffuse, specular) is scaled by K + (1 - K) b (1 - (1 - a) (1 - S)), S the term's level with no sun and K with no
//!   sky; the sun shadow by F = (shaded + (lit - shaded) a) b over the open road's F, its shaded share held to the
//!   diffuse term's S (the sun shadow goes with the car's sun light). GT3 and GT4 courses give their
//!   own levels (`Course.sky_light`); GT1 and GT2 courses take them from their own car light rows; own content from
//!   [`DEFAULT_NO_SUN_LEVEL`] and [`DEFAULT_NO_SKY_LEVEL`].
//! * **Night**: no shade. Lamps rule; GT3 and GT4 night courses mark every road triangle as no sky, and the PS1 night
//!   courses use their classes for darker lamp rows, which the car keeps as its light row.
//!
//! Render only: nothing here reaches physics or a recording.

use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::{Course, Physics};

use crate::DrawError;
use crate::carlight::D4_ROW_SHARES;
use crate::convert::read;
use crate::roadcells::{Edge, Inside, RoadCells};
use crate::skylight::{FLOOR_SHARE, SkyLight};

/// How long a car takes to move from full light to full shade, or back, seconds.
pub const SHADE_EASE_S: f64 = 0.2;
/// How far over a wheel's contact a road triangle may be and still count as under the wheel, meters
/// (a bridge deck above the car is not its road).
pub const WHEEL_REACH_M: f32 = 1.0;
/// Own content (no stored levels, no PS1 rows): the light left with no sun, as a share of the open road's: the
/// floor alone (the sky light, [`FLOOR_SHARE`]).
pub const DEFAULT_NO_SUN_LEVEL: f32 = FLOOR_SHARE;
/// Own content: the light left with no sky (a tunnel), as a share of the open road's: the floor times D4's tunnel
/// share (GT2's median row 2, [`D4_ROW_SHARES`]).
pub const DEFAULT_NO_SKY_LEVEL: f32 = FLOOR_SHARE * D4_ROW_SHARES[2];
/// Size of a lookup cell, meters.
const CELL_M: f32 = 8.0;
/// A road triangle over more cells than this along x or z is a bad record: it is left out of the lookup.
const MAX_SPAN: i32 = 64;
/// A point up to 1e-4 of a triangle's weight past its edge is on it.
const INSIDE: Inside = Inside { flat: 1e-9, edge: Edge::AtLeast(-1e-4) };

/// What the shade does to a car this frame: each light term's scale (0 ambient and floor, 1 diffuse, 2 specular)
/// and the sun shadow's strength (1 the open road's, 0 none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarShade {
    pub terms: [f32; 3],
    pub shadow: f32,
}

impl CarShade {
    /// The open road: nothing changed.
    pub const OPEN: CarShade = CarShade {
        terms: [1.0; 3],
        shadow: 1.0,
    };
}

impl Default for CarShade {
    fn default() -> CarShade {
        CarShade::OPEN
    }
}

/// Where a course's shade levels come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShadeSource {
    /// The course's own (`Course.sky_light`: GT3, GT4).
    Course,
    /// A GT1 / GT2 course's car light rows (row 1: no sun, row 2: no sky).
    Rows,
    /// Own content: [`DEFAULT_NO_SUN_LEVEL`], [`DEFAULT_NO_SKY_LEVEL`].
    Default,
    /// Night: no shade (lamps rule).
    Off,
}

/// One course's shade law: per car light term (ambient, diffuse, specular) its level with no sun (S) and with no
/// sky (K), and the sun shadow's F on the lit road and in shade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadeLaw {
    pub no_sun: [f32; 3],
    pub no_sky: [f32; 3],
    pub shadow: [f32; 2],
    pub source: ShadeSource,
}

/// A level (a share of the open road's light at D4's reference normal) as term scales in the SkyLight model, the sun
/// going first: the open road's light is [`FLOOR_SHARE`] ambient and the rest sun, so a level down to the floor takes
/// only the sun (diffuse and specular), and below it the ambient too.
pub fn level_terms(level: f32) -> [f32; 3] {
    let l = if level.is_finite() { level.clamp(0.0, 1.0) } else { 1.0 };
    let a = FLOOR_SHARE;
    if l >= a {
        let s = (l - a) / (1.0 - a);
        [1.0, s, s]
    } else {
        [l / a, 0.0, 0.0]
    }
}

impl ShadeLaw {
    /// No shade.
    pub const OFF: ShadeLaw = ShadeLaw {
        no_sun: [1.0; 3],
        no_sky: [1.0; 3],
        shadow: [1.0; 2],
        source: ShadeSource::Off,
    };

    /// `course`'s law under its sky light `sky`: off at night (no open level), else the course's own levels, a PS1
    /// course's rows, or the defaults.
    pub fn of(course: &Course, sky: &SkyLight) -> ShadeLaw {
        if sky.open.is_none() {
            return ShadeLaw::OFF;
        }
        if let Some(r) = &course.sky_light {
            return ShadeLaw {
                no_sun: r.no_sun,
                no_sky: r.no_sky,
                shadow: r.shadow,
                source: ShadeSource::Course,
            };
        }
        let (sun, sky_level, source) = if course.scene.is_some() {
            // the course's own rows relative to row 0 (SkyLight::shade): what GT1 / GT2 leave a car at
            (sky.shade[1], sky.shade[2], ShadeSource::Rows)
        } else {
            (DEFAULT_NO_SUN_LEVEL, DEFAULT_NO_SKY_LEVEL, ShadeSource::Default)
        };
        let no_sun = level_terms(sun);
        // the sun shadow in sun-less shade: what is left of the sun there
        ShadeLaw {
            no_sun,
            no_sky: level_terms(sky_level),
            shadow: [1.0, no_sun[1]],
            source,
        }
    }

    /// The shade under (a, b), each 0..1 (1 open).
    pub fn shade(&self, a: f32, b: f32) -> CarShade {
        if self.source == ShadeSource::Off {
            return CarShade::OPEN;
        }
        let (a, b) = (unit(a), unit(b));
        let term = |i: usize| {
            let (s, k) = (self.no_sun[i], self.no_sky[i]);
            (k + (1.0 - k) * b * (1.0 - (1.0 - a) * (1.0 - s))).max(0.0)
        };
        // F over the open road's, its shaded share no more than the sun the car keeps with no sun (the diffuse
        // term's S): the sun shadow and the car's sun light go together. Some courses store a shaded F above the
        // lit one (GT3 Monaco 0.5, 1.0: a light shadow kept in shade), which a shadow cast along the sun cannot be.
        let [lit, shaded] = self.shadow;
        let share = if lit > 1e-6 { shaded / lit } else { 0.0 };
        let share = share.min(self.no_sun[1]).clamp(0.0, 1.0);
        let f = ((share + (1.0 - share) * a) * b).clamp(0.0, 1.0);
        CarShade {
            terms: [term(0), term(1), term(2)],
            shadow: f,
        }
    }
}

fn unit(x: f32) -> f32 {
    if x.is_finite() { x.clamp(0.0, 1.0) } else { 1.0 }
}

/// A course's road shade for lookups under the wheels, in the record's frame (meters).
#[derive(Clone, Debug, Default)]
pub struct RoadShade {
    tris: Vec<[u32; 3]>,
    /// Per triangle: (a, b), 0..1.
    tri: Vec<[f32; 2]>,
    /// Per point: (a, b) (the mean of its triangles'), when the course's pairs are interpolated.
    vertex: Option<Vec<[f32; 2]>>,
    /// `tris` by place, in the same order.
    cells: RoadCells,
}

impl RoadShade {
    /// Course `id`'s road shade (None: the record gives none, as for own content).
    pub fn from_course(o: &Ovol, id: &str) -> Result<Option<RoadShade>, DrawError> {
        let p: Physics = read(o, id, Kind::Physics, 0)?;
        let c: Option<Course> = read(o, id, Kind::Course, 0).ok();
        // GT3 and GT4 store the pair per road vertex: interpolate (their courses carry `sky_light`)
        let per_vertex = c.as_ref().is_some_and(|c| c.sky_light.is_some());
        Ok(RoadShade::from_physics(&p, per_vertex))
    }

    /// The road shade of `p` (None: no pair a triangle). `per_vertex`: interpolate within each triangle from the
    /// points' values (the mean of the triangles sharing each point); else each triangle's own pair.
    pub fn from_physics(p: &Physics, per_vertex: bool) -> Option<RoadShade> {
        let n = p.road_tris.len();
        if n == 0 || p.road_shade.len() != n {
            return None;
        }
        let u = p.unit_m as f32;
        let points: Vec<[f32; 3]> = p.road_points.iter().map(|q| q.map(|v| v as f32 * u)).collect();
        let mut tris = Vec::with_capacity(n);
        let mut tri = Vec::with_capacity(n);
        for (t, s) in p.road_tris.iter().zip(&p.road_shade) {
            if t.iter().all(|&k| (k as usize) < points.len()) {
                tris.push(*t);
                tri.push(s.map(|v| f32::from(v) / 255.0));
            }
        }
        let vertex = per_vertex.then(|| {
            let mut sum = vec![[0.0f32; 3]; points.len()];
            for (t, s) in tris.iter().zip(&tri) {
                for &k in t {
                    let e = &mut sum[k as usize];
                    e[0] += s[0];
                    e[1] += s[1];
                    e[2] += 1.0;
                }
            }
            sum.iter()
                .map(|e| {
                    if e[2] > 0.0 {
                        [e[0] / e[2], e[1] / e[2]]
                    } else {
                        [1.0; 2]
                    }
                })
                .collect()
        });
        let cells = RoadCells::new(CELL_M, Some(MAX_SPAN), tris.iter().map(|t| t.map(|k| points[k as usize])));
        Some(RoadShade { tris, tri, vertex, cells })
    }

    /// The road triangles.
    pub fn triangles(&self) -> usize {
        self.tris.len()
    }

    /// Whether the pairs are interpolated within the triangles.
    pub fn interpolated(&self) -> bool {
        self.vertex.is_some()
    }

    /// The road triangle under `p` (record frame, meters): the highest one containing its (x, z) no more than
    /// [`WHEEL_REACH_M`] over it, with `p`'s weights in it and the road's height there. None: no road there.
    fn hit(&self, p: [f32; 3]) -> Option<(usize, [f32; 3], f32)> {
        let mut best: Option<(usize, [f32; 3], f32)> = None;
        for h in self.cells.over(p[0], p[2], INSIDE) {
            if h.y > p[1] + WHEEL_REACH_M || best.is_some_and(|(_, _, by)| by >= h.y) {
                continue;
            }
            best = Some((h.tri, h.weights, h.y));
        }
        best
    }

    /// The (a, b) of the road under contact `p` (record frame, meters): the highest road triangle containing its
    /// (x, z) no more than [`WHEEL_REACH_M`] over it. None: no road there.
    pub fn at(&self, p: [f32; 3]) -> Option<[f32; 2]> {
        let (i, w, _) = self.hit(p)?;
        Some(match &self.vertex {
            Some(v) => {
                let c = self.tris[i].map(|k| v[k as usize]);
                [0, 1].map(|j| w[0] * c[0][j] + w[1] * c[1][j] + w[2] * c[2][j])
            }
            None => self.tri[i],
        })
    }

    /// The road's height under `p` (record frame, meters), by the same rule as [`RoadShade::at`] (the sun shadow
    /// lies on it). None: no road there.
    pub fn height(&self, p: [f32; 3]) -> Option<f32> {
        self.hit(p).map(|(_, _, y)| y)
    }

    /// The mean (a, b) under the contacts on road, and how many were (None: none on road).
    pub fn under(&self, contacts: &[[f32; 3]]) -> Option<([f32; 2], usize)> {
        let (mut sum, mut n) = ([0.0f32; 2], 0usize);
        for p in contacts {
            if let Some(s) = self.at(*p) {
                sum[0] += s[0];
                sum[1] += s[1];
                n += 1;
            }
        }
        (n > 0).then(|| (sum.map(|v| v / n as f32), n))
    }
}

/// One car's shade pair eased toward the road's ([`SHADE_EASE_S`] from full light to full shade).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShadeEase {
    now: Option<[f32; 2]>,
    at: f64,
}

impl ShadeEase {
    /// The pair at draw time `t` (seconds) moving toward `target` (None: no wheel on road, the pair held). The first
    /// call, or a time that runs backward (a new race), takes the target as is.
    pub fn step(&mut self, target: Option<[f32; 2]>, t: f64) -> [f32; 2] {
        let next = match (self.now, target) {
            (None, Some(g)) => g,
            (None, None) => [1.0; 2],
            (Some(n), None) => n,
            (Some(_), Some(g)) if t.is_nan() || t < self.at => g,
            (Some(n), Some(g)) => {
                let d = ((t - self.at) / SHADE_EASE_S) as f32;
                [0, 1].map(|j| n[j] + (g[j] - n[j]).clamp(-d, d))
            }
        };
        self.now = Some(next);
        self.at = t;
        next
    }

    /// Forget the pair: the next step takes its target as is.
    pub fn reset(&mut self) {
        self.now = None;
    }
}

#[cfg(test)]
mod tests;
