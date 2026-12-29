//! The course as the physics and the AI read it:
//! the section chain with its start planes and track distances, each section's road mesh (vertices and faces with
//! their surface, shade and zone), its 4x4 collision grid and its walls; the sector splits, the grid slots, the AI
//! lines as stored (the node fill at load is physics' `classic::ai::lines`' job), the dirt and point-to-point flags.
//!
//! Format readers turn the course file into this at load (CHARTER: readers into the game's types; the `.tro` reader is
//! `gt2-course`, the conversion lives with the loader). The queries are GT2's, integer for integer:
//! [`Course::locate`] (`80028320` with the start-plane test `80027B48`), [`Course::find_face`]
//! (`80027BA8` / `80027974`, the GTE edge tests), [`Course::face_height`] (`80027BFC`), [`Course::probe`]
//! (`800283FC`, through `800287BC`) and [`Course::track_distance`] (`80028514`, through `80028BF8`).
//!
//! Coordinates: course units (65,536 to the meter) in GT2's course frame (x, height, z); the physics frame is the
//! course frame / 16 with z negated (`800287BC`, `80028BF8` negate it). [`CoursePoint::from_physics`] does that.

use classic_core::units::{CourseDistanceQ, PhysLen, Vec3};

pub use crate::whole::{FROM_ABOVE, WholeIndex, wall_band_holds};

/// The high bits of a section center that are its vertices' origin.
const ORIGIN_MASK: i32 = 0xFFC0_0000u32 as i32;

/// What GT2's own code would do, besides its result, while it answers a course query:
/// the port's bridge passes it to the runtime so a query answered here costs the game the same time. The plain
/// queries take `()`, which counts nothing.
///
/// * `enter`: functions GT2's code enters (each is also a poll point: the runtime charges the game's time there,
///   and its entry trace counts them);
/// * `poll`: the other poll points, one per pass of a loop's head;
/// * `div`: a call of libgcc's `__divdi3` (resident `80085F94`), which runs as the disc's own machine code;
/// * `lzc`: the GTE's leading-bit count `atan2s` (`80081A00`) makes of this value;
/// * `nclip`: the GTE's screen registers SXY0..2 (packed x | y << 16) at the last NCLIP of a face lookup
///   (`80027974`);
/// * `line`, `store`: the stores of the AI lines' load, in its order.
pub trait CourseMeter {
    #[inline]
    fn enter(&mut self, _n: u32) {}
    #[inline]
    fn poll(&mut self, _n: u32) {}
    #[inline]
    fn div(&mut self, _a: i64, _b: i64) {}
    #[inline]
    fn lzc(&mut self, _v: u32) {}
    #[inline]
    fn nclip(&mut self, _sxy: [u32; 3]) {}
    /// The AI lines' load (`80038D4C`) starts line `line` (its offset in the block becomes an address).
    #[inline]
    fn line(&mut self, _line: usize) {}
    /// The AI lines' load stores `size` bytes of `value` at byte `offset` of node `node` of line `line`, at this
    /// point among its poll points (a field's RAM hash can be taken in the middle of the load).
    #[inline]
    fn store(&mut self, _line: usize, _node: usize, _offset: u32, _size: u8, _value: i32) {}
    /// The wall test (`80027F50`) left a section with walls: what its last wall and last segment put in the GTE.
    #[inline]
    fn wall_gte(&mut self, _g: &WallGte) {}
}

/// What `80027F50` leaves in the GTE after a section with walls, as the register words it writes (x in the low
/// half, z in the high half): the last wall's two vertices and its line normal (V0), and the fourth segment's
/// start, end (z, x) and perpendicular (V1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WallGte {
    pub vertex_a: u32,
    pub vertex_b: u32,
    pub normal: u32,
    pub start: u32,
    pub end: u32,
    pub perp: u32,
}

impl CourseMeter for () {}

/// A road face of a section's high mesh (the track face words w0 / w1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoadFace {
    /// Vertex indices (9 bits); a triangle's fourth is the word's unused bits (never read as a corner).
    pub v: [u16; 4],
    /// w0 bit 30: a quad (the collision code's test).
    pub quad: bool,
    /// w1 bits 28-31: 0 tarmac, 1 kerb, 2 grass, 3 gravel / sand, 4 off-road, 5 dirt, 6 out of bounds.
    pub surface: u8,
    /// w1 bits 23-24: the car's lighting row.
    pub shade: u8,
    /// w1 bits 25-26: zone flags (bit 1 = pit lane).
    pub zone: u8,
}

/// A track vertex as stored: x and z (the horizontal pair the edge tests use) and the height, each in 1,024 course
/// units from the section origin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CourseVertex {
    pub x: i16,
    pub z: i16,
    pub y: i16,
}

/// A section's 4x4 collision grid (section +0x9C): each cell lists faces of the section's mesh, tested in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FaceGrid {
    /// x0, z0 in vertex units from the section origin.
    pub origin: [i16; 2],
    /// Cell size shifts (x, z).
    pub shift: [i16; 2],
    /// 16 cells (row = z, column = x), each a list of indices into [`CourseSection::faces`].
    pub cells: Vec<Vec<u32>>,
}

/// A wall segment (section +0x98): two vertices of the section's mesh and the stored normal (4.12, x and z).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wall {
    pub a: u16,
    pub b: u16,
    pub normal: [i16; 2],
}

/// One section of the chain.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseSection {
    pub prev: u16,
    pub next: u16,
    /// Track distance at the start plane.
    pub distance: i32,
    /// 4.12 weights of the along-track interpolation.
    pub fa: i16,
    pub fb: i16,
    pub plane_point: [i32; 3],
    pub plane_normal: [i16; 3],
    /// The center; its high bits are the vertices' origin.
    pub centre: [i32; 3],
    pub vertices: Vec<CourseVertex>,
    /// The high mesh's faces in list order (F3, F4, G3, G4, FT3, FT4, GT3, GT4).
    pub faces: Vec<RoadFace>,
    pub grid: FaceGrid,
    pub walls: Vec<Wall>,
}

/// One AI line node as the course stores it (the computed fields are filled at load: physics' `classic::ai::lines`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AiNodeDef {
    pub kind: i32,
    /// Physics frame (course / 16, z negated).
    pub x: i32,
    pub z: i32,
    pub radius: i32,
    pub heading: i32,
}

/// An imported course's pit lines for GT2's loader.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PitNodes {
    /// The section and course distance of every node of line 3 and of line 4.
    pub at: [Vec<(u16, i32)>; 2],
    /// How much slower than GT2 would a car takes the arc from each node of line 3, km/h.
    pub slower: Vec<u8>,
}

impl AiNodeDef {
    /// The heading the node's arc has at a point on it (node units); a straight's own.
    pub fn heading_at(&self, q: [f64; 2]) -> i32 {
        if self.kind == 0 || self.radius == 0 {
            return self.heading;
        }
        let (h, r) = (f64::from(self.heading) / 4096.0 * std::f64::consts::TAU, f64::from(self.radius));
        let c = [f64::from(self.x) - libm::cos(h) * r, f64::from(self.z) - libm::sin(h) * r];
        let d = [(q[0] - c[0]) * r.signum(), (q[1] - c[1]) * r.signum()];
        (libm::atan2(d[1], d[0]) / std::f64::consts::TAU * 4096.0).round() as i32
    }
}

/// The course. Its `Debug` form is the derived one with `lookup` only when it is not GT2's and without the
/// index cache, so a GT2 course's form (the typed-state hash's `race.static`)
/// is the one from before the flag.
#[derive(Clone, Default, PartialEq)]
pub struct Course {
    /// Track length (course distance of a lap; distances wrap at it).
    pub length: i32,
    pub sections: Vec<CourseSection>,
    /// Sector split distances in use (header +0x24 count, +0x28).
    pub splits: Vec<i32>,
    pub grid_heading: i32,
    pub grid_slots: Vec<[i32; 3]>,
    /// AI lines by kind 0..6 as stored (block header +4 sentinel, then the lines).
    pub ai_lines: [Option<Vec<AiNodeDef>>; 7],
    /// What the loader is told of lines 3 and 4 and does not look for itself (an imported course's pit lane,
    /// [`crate::pits`]). Always None on GT2's own.
    pub pit_nodes: Option<PitNodes>,
    /// A car on the grid stands its front overhang behind its place along the way it faces (an imported course). Off, GT2's own
    /// rule: it is moved by as much, but to the side where the grid does not run along the x axis.
    pub grid_back: bool,
    /// `.crsinfo` flag 4: a dirt course.
    pub dirt: bool,
    /// `.crsinfo` flag 0x20: a point-to-point course.
    pub point_to_point: bool,
    /// How the road probe and the wall test find the road near a point: GT2's rule (the located section and up
    /// to 8 sections each way) or the whole course (imported courses whose roads join far apart along the lap).
    /// From the `.tro` head's tag (`gt2_course::tro::tag_lookup`); every GT2 disc course is [`Lookup::Gt2`].
    pub lookup: Lookup,
    /// The whole-course index ([`Lookup::Whole`]), built on first use and kept with the course (and its clones):
    /// a course changed after its first whole-course query needs a fresh one (`LookupCache::default()`).
    pub index: LookupCache,
}

impl core::fmt::Debug for Course {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut d = f.debug_struct("Course");
        d.field("length", &self.length)
            .field("sections", &self.sections)
            .field("splits", &self.splits)
            .field("grid_heading", &self.grid_heading)
            .field("grid_slots", &self.grid_slots)
            .field("ai_lines", &self.ai_lines)
            .field("dirt", &self.dirt)
            .field("point_to_point", &self.point_to_point);
        if let Some(p) = &self.pit_nodes {
            d.field("pit_nodes", p);
        }
        if self.lookup != Lookup::Gt2 {
            d.field("lookup", &self.lookup);
        }
        if self.grid_back {
            d.field("grid_back", &true);
        }
        d.finish()
    }
}

/// How a course is searched for the road under a point and for the walls near a car
/// (COURSE-LOOKUP). A content flag of the course (canonical track `lookup`); GT2's own courses are all `Gt2`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lookup {
    /// GT2's rule, exact: the probe tests the located section, then up to 8 sections each way (`800283FC`); the
    /// wall test the car's section and up to 8 each way within a chain length of 0xFFFFF (`800288F4`).
    #[default]
    Gt2,
    /// The whole course: the probe finds the face under the point in any section (a spatial index), stacked
    /// levels resolved by the height nearest the probe point, then by the section nearest the located one along
    /// the chain; the wall test reaches every wall near the car's sweep whose height band holds the car.
    Whole,
}

impl Lookup {
    /// The canonical name (`gt2` / `whole`).
    pub fn name(self) -> &'static str {
        match self {
            Lookup::Gt2 => "gt2",
            Lookup::Whole => "whole",
        }
    }

    pub fn parse(s: &str) -> Option<Lookup> {
        match s {
            "gt2" => Some(Lookup::Gt2),
            "whole" => Some(Lookup::Whole),
            _ => None,
        }
    }
}

/// The cached whole-course index of a course: not part of the course's value (equal, cloned with it).
#[derive(Default)]
pub struct LookupCache(pub(crate) std::sync::OnceLock<std::sync::Arc<WholeIndex>>);

impl Clone for LookupCache {
    fn clone(&self) -> Self {
        let c = LookupCache::default();
        if let Some(v) = self.0.get() {
            let _ = c.0.set(v.clone());
        }
        c
    }
}

impl PartialEq for LookupCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl core::fmt::Debug for LookupCache {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "LookupCache({})",
            if self.0.get().is_some() { "built" } else { "empty" }
        )
    }
}

/// A point in the course frame (course units: x, height, z).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoursePoint {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl CoursePoint {
    /// A physics-frame point (x, horizontal y, height) to the course frame: x 16, height x 16, -y x 16 (the
    /// shifts wrap as GT2's).
    pub fn from_physics(p: Vec3<PhysLen>) -> CoursePoint {
        CoursePoint {
            x: p.x.0 << 4,
            y: p.z.0 << 4,
            z: (p.y.0 << 4).wrapping_neg(),
        }
    }
}

/// A road probe's result (`800283FC`'s 24-byte record: surface, shade, flags, section, the point, the height).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProbeHit {
    /// 0..6 from the face, 7 = no face.
    pub surface: u8,
    pub shade: u8,
    /// The zone flags (bit 1 pit lane).
    pub zone: u8,
    /// The section the point was located in (the next probe's hint).
    pub section: u16,
    /// Course units; 0x7FFFFFFF when no face was found.
    pub height: i32,
}

/// A face corner's place in a section's vertex list: GT2's 9-bit index (a `.tro` section holds at most 512
/// vertices: the word's other bits are not the index), or the whole index in a section of the native course store
/// (built from a canonical track, more than 512 vertices: COURSE-STRATEGY).
#[inline]
pub fn vertex_index(i: u16, vertices: usize) -> usize {
    if vertices <= 512 {
        (i & 0x1FF) as usize
    } else {
        i as usize
    }
}

/// `80081988` dot12 with an s32 vector and an s16 one (64-bit sum, floor shift, low 32 bits).
#[inline]
fn dot12(p: [i32; 3], q: [i16; 3]) -> i32 {
    let s = p[1] as i64 * q[1] as i64 + p[0] as i64 * q[0] as i64 + p[2] as i64 * q[2] as i64;
    (s >> 12) as i32
}

/// The GTE's NCLIP of (P, A, B) on s16 screen pairs: MAC0, low 32 bits.
#[inline]
pub(crate) fn nclip(p: (i32, i32), a: (i32, i32), b: (i32, i32)) -> i32 {
    let v = p.0 as i64 * a.1 as i64 + a.0 as i64 * b.1 as i64 + b.0 as i64 * p.1 as i64
        - p.0 as i64 * b.1 as i64
        - a.0 as i64 * p.1 as i64
        - b.0 as i64 * a.1 as i64;
    v as i32
}

impl CourseSection {
    /// `80027B48`: the point is past this section's start plane.
    pub fn past_plane(&self, p: CoursePoint) -> bool {
        self.past_plane_m(p, &mut ())
    }

    /// [`CourseSection::past_plane`], metered: `80027B48` and the `80081988` it calls.
    #[inline]
    pub fn past_plane_m(&self, p: CoursePoint, m: &mut impl CourseMeter) -> bool {
        m.enter(2);
        let d = [
            p.x.wrapping_sub(self.plane_point[0]),
            p.y.wrapping_sub(self.plane_point[1]),
            p.z.wrapping_sub(self.plane_point[2]),
        ];
        dot12(d, self.plane_normal) >= 0
    }

    fn vtx(&self, i: u16) -> CourseVertex {
        self.vertices
            .get(vertex_index(i, self.vertices.len()))
            .copied()
            .unwrap_or_default()
    }

    /// `80027BA8` -> `80027974`: the first face of the point's grid cell whose four GTE edge tests pass.
    pub fn find_face(&self, p: CoursePoint) -> Option<u32> {
        self.find_face_m(p, &mut ())
    }

    /// [`CourseSection::find_face`], metered: `80027BA8`, `80027974` and one pass of its loop per face tested. The
    /// GTE is left as the lookup leaves it: the point in SXY0 and the first edge of the face after the last one
    /// tested (the list's last face stands in for a face past its end) in SXY1 / SXY2, NCLIP done.
    pub fn find_face_m(&self, p: CoursePoint, m: &mut impl CourseMeter) -> Option<u32> {
        m.enter(2);
        let x = p.x.wrapping_sub(self.centre[0] & ORIGIN_MASK) >> 10;
        let y = p.z.wrapping_sub(self.centre[2] & ORIGIN_MASK) >> 10;
        let g = &self.grid;
        let gx = (x.wrapping_sub(g.origin[0] as i32) >> (g.shift[0] as u32 & 31)) as u32;
        let gy = (y.wrapping_sub(g.origin[1] as i32) >> (g.shift[1] as u32 & 31)) as u32;
        if gx >= 4 || gy >= 4 {
            return None;
        }
        let list = g.cells.get((gy * 4 + gx) as usize)?;
        let pt = (x as i16 as i32, y as i16 as i32);
        let sxy = |v: CourseVertex| (v.x as i32, v.z as i32);
        let packed = |v: CourseVertex| (v.x as u16 as u32) | (v.z as u16 as u32) << 16;
        for (k, &fi) in list.iter().enumerate() {
            m.poll(1);
            let f = &self.faces[fi as usize];
            let p0 = sxy(self.vtx(f.v[0]));
            let p1 = sxy(self.vtx(f.v[1]));
            let p2 = sxy(self.vtx(f.v[2]));
            let p3 = if f.quad { sxy(self.vtx(f.v[3])) } else { p2 };
            let n0 = nclip(pt, p0, p1);
            let n1 = nclip(pt, p2, p1);
            let n2 = nclip(pt, p2, p3);
            let n3 = nclip(pt, p0, p3);
            let hit = ((n0.wrapping_neg() as u32) | (n1 as u32) | (n2.wrapping_neg() as u32) | (n3 as u32)) as i32 >= 0;
            if hit || k + 1 == list.len() {
                let nf = &self.faces[list[(k + 1).min(list.len() - 1)] as usize];
                m.nclip([
                    (x as u32 & 0xFFFF) | (y as u32) << 16,
                    packed(self.vtx(nf.v[0])),
                    packed(self.vtx(nf.v[1])),
                ]);
            }
            if hit {
                return Some(fi);
            }
        }
        None
    }

    /// `80027BFC`: the height of face `fi` under the point (a quad is split into four triangles around its
    /// vertex average).
    pub fn face_height(&self, fi: u32, p: CoursePoint) -> i32 {
        self.face_height_m(fi, p, &mut ())
    }

    /// [`CourseSection::face_height`], metered: `80027BFC` and its division.
    pub fn face_height_m(&self, fi: u32, p: CoursePoint, m: &mut impl CourseMeter) -> i32 {
        m.enter(1);
        let f = &self.faces[fi as usize];
        let dx = p.x.wrapping_sub(self.centre[0] & ORIGIN_MASK);
        let dz0 = p.z.wrapping_sub(self.centre[2] & ORIGIN_MASK);
        let base = self.centre[1] & ORIGIN_MASK;
        let mut a = self.vtx(f.v[0]);
        let mut b = self.vtx(f.v[1]);
        let mut cv = self.vtx(f.v[2]);
        if f.quad {
            let xs = dx >> 10;
            let zs = dz0 >> 10;
            let d = self.vtx(f.v[3]);
            let cx = (a.x as i32 + b.x as i32 + cv.x as i32 + d.x as i32) >> 2;
            let cz = (a.z as i32 + b.z as i32 + cv.z as i32 + d.z as i32) >> 2;
            let cy = (a.y as i32 + b.y as i32 + cv.y as i32 + d.y as i32) >> 2;
            let ex = xs.wrapping_sub(cx);
            let ez = zs.wrapping_sub(cz);
            let side = |v: CourseVertex| {
                ex.wrapping_mul(v.z as i32 - cz)
                    .wrapping_sub(ez.wrapping_mul(v.x as i32 - cx))
                    < 0
            };
            let bits = side(a) as u32 | (side(b) as u32) << 1 | (side(cv) as u32) << 2 | (side(d) as u32) << 3;
            let (a0, c0) = (a, cv);
            match bits {
                1 | 3 | 7 => {
                    a = d;
                    b = a0;
                }
                4 | 12 | 13 => {
                    a = b;
                    b = c0;
                }
                8 | 9 | 11 => {
                    a = c0;
                    b = d;
                }
                _ => a = a0,
            }
            cv = CourseVertex {
                x: cx as i16,
                z: cz as i16,
                y: cy as i16,
            };
        }
        let (ax, bz) = (a.x as i32 - cv.x as i32, b.z as i32 - cv.z as i32);
        let (az, bx) = (a.z as i32 - cv.z as i32, b.x as i32 - cv.x as i32);
        let (ay, by) = (a.y as i32 - cv.y as i32, b.y as i32 - cv.y as i32);
        let xs = dx.wrapping_sub((cv.x as i32) << 10);
        let zs = dz0.wrapping_sub((cv.z as i32) << 10);
        let det = ax.wrapping_mul(bz).wrapping_sub(az.wrapping_mul(bx));
        let mut h = (cv.y as i32) << 10;
        if det != 0 {
            let num = (xs as i64)
                .wrapping_mul(ay.wrapping_mul(bz).wrapping_sub(az.wrapping_mul(by)) as i64)
                .wrapping_add((zs as i64).wrapping_mul(ax.wrapping_mul(by).wrapping_sub(ay.wrapping_mul(bx)) as i64));
            m.div(num, det as i64);
            h = (classic_core::math::divdi3(num, det as i64).expect("det != 0") as i32).wrapping_add(h);
        }
        base.wrapping_add(h)
    }
}

impl Course {
    /// Whether the course has a racing line the AI can drive: the main one (kind 6, or 0) or a passing line, with nodes.
    /// Six of GT2's developer courses hold a line of none (`l_20`, `test_20a`, `test_30a`, `test_40a`, `test_hs2`,
    /// `test_l1`).
    pub fn has_racing_line(&self) -> bool {
        [6, 0, 1, 2].into_iter().any(|k| self.ai_lines[k].as_ref().is_some_and(|l| !l.is_empty()))
    }

    fn section(&self, i: u16) -> Option<&CourseSection> {
        self.sections.get(i as usize)
    }

    /// `80028320`: the section holding the point, searched from the hint: back while the point is not past the
    /// start plane, then forward while the next section's plane is passed (a full lap returns the first stop).
    pub fn locate(&self, hint: u16, p: CoursePoint) -> u16 {
        self.locate_m(hint, p, &mut ())
    }

    /// [`Course::locate`], metered: `80028320`, its plane tests, and one pass per turn of its two loops (the walk
    /// back; the walk forward, whose head holds the full-lap test).
    pub fn locate_m(&self, hint: u16, p: CoursePoint, m: &mut impl CourseMeter) -> u16 {
        m.enter(1);
        let mut idx = hint;
        let Some(mut s) = self.section(hint) else { return hint };
        let n = self.sections.len();
        let mut guard = 0;
        while !s.past_plane_m(p, m) {
            m.poll(1);
            idx = s.prev;
            match self.section(s.prev) {
                Some(x) => s = x,
                None => return idx,
            }
            guard += 1;
            if guard > n {
                return idx;
            }
        }
        let stop = idx;
        let start = s as *const CourseSection;
        let mut cur = s;
        let mut nxt = match self.section(s.next) {
            Some(x) => x,
            None => return idx,
        };
        loop {
            if !nxt.past_plane_m(p, m) {
                return idx;
            }
            m.poll(1);
            if core::ptr::eq(start, nxt) {
                return stop;
            }
            idx = cur.next;
            cur = nxt;
            nxt = match self.section(nxt.next) {
                Some(x) => x,
                None => return idx,
            };
        }
    }

    /// `800283FC` in section `sec` (the located one), then up to 8 sections each way.
    pub fn probe_in(&self, sec: u16, p: CoursePoint) -> ProbeHit {
        self.probe_in_m(sec, p, &mut ())
    }

    /// [`Course::probe_in`], metered: `800283FC` (its seventeen lookups are written out, no loop).
    pub fn probe_in_m(&self, sec: u16, p: CoursePoint, m: &mut impl CourseMeter) -> ProbeHit {
        if self.lookup == Lookup::Whole {
            return self.probe_whole_m(sec, p, m);
        }
        m.enter(1);
        let Some(s) = self.section(sec) else {
            return ProbeHit {
                surface: 7,
                shade: 4,
                zone: 0,
                section: sec,
                height: 0x7FFF_FFFF,
            };
        };
        if let Some(f) = s.find_face_m(p, m) {
            return self.hit(sec, s, f, p, m);
        }
        let (mut a, mut b) = (s.prev, s.next);
        for _ in 0..8 {
            let sa = &self.sections[a as usize];
            if let Some(f) = sa.find_face_m(p, m) {
                return self.hit(sec, sa, f, p, m);
            }
            let sb = &self.sections[b as usize];
            if let Some(f) = sb.find_face_m(p, m) {
                return self.hit(sec, sb, f, p, m);
            }
            a = sa.prev;
            b = sb.next;
        }
        ProbeHit {
            surface: 7,
            shade: 4,
            zone: 0,
            section: sec,
            height: 0x7FFF_FFFF,
        }
    }

    fn hit(&self, sec: u16, s: &CourseSection, f: u32, p: CoursePoint, m: &mut impl CourseMeter) -> ProbeHit {
        let face = &s.faces[f as usize];
        ProbeHit {
            surface: face.surface,
            shade: face.shade,
            zone: face.zone,
            section: sec,
            height: s.face_height_m(f, p, m),
        }
    }

    /// `800287BC`: locate the point from the hint, then probe there.
    pub fn probe(&self, hint: u16, p: CoursePoint) -> ProbeHit {
        self.probe_m(hint, p, &mut ())
    }

    /// [`Course::probe`], metered.
    pub fn probe_m(&self, hint: u16, p: CoursePoint, m: &mut impl CourseMeter) -> ProbeHit {
        m.enter(1);
        let sec = self.locate_m(hint, p, m);
        self.probe_in_m(sec, p, m)
    }

    /// `80028514`: the track distance of the point (located from the hint), interpolated between the section's
    /// start plane and the next one's, wrapped at the track length.
    pub fn track_distance(&self, hint: u16, p: CoursePoint) -> CourseDistanceQ {
        self.track_distance_m(hint, p, &mut ())
    }

    /// [`Course::track_distance`], metered: `80028514`, its two dot products and its division.
    pub fn track_distance_m(&self, hint: u16, p: CoursePoint, meter: &mut impl CourseMeter) -> CourseDistanceQ {
        meter.enter(1);
        let n = &self.sections[self.locate_m(hint, p, meter) as usize];
        meter.enter(2);
        let m = &self.sections[n.next as usize];
        let d = [
            p.x.wrapping_sub(n.plane_point[0]),
            p.y.wrapping_sub(n.plane_point[1]),
            p.z.wrapping_sub(n.plane_point[2]),
        ];
        let a = ((dot12(d, n.plane_normal) as i64 * n.fb as i64) >> 12) as i32;
        let d = [
            m.plane_point[0].wrapping_sub(p.x),
            m.plane_point[1].wrapping_sub(p.y),
            m.plane_point[2].wrapping_sub(p.z),
        ];
        let b = ((dot12(d, m.plane_normal) as i64 * n.fa as i64) >> 12) as i32;
        let s = a.wrapping_add(b);
        let q = if s != 0 {
            meter.div((a as i64) << 12, s as i64);
            classic_core::math::divdi3((a as i64) << 12, s as i64).expect("s != 0") as i32
        } else {
            0
        };
        let total = self.length;
        let np = n.distance;
        let mut t = m.distance.wrapping_sub(np);
        if total < t {
            t = t.wrapping_sub(total);
        } else if t < 0 {
            t = t.wrapping_add(total);
        }
        t = np.wrapping_add(((t as i64 * q as i64) >> 12) as i32);
        if total < t {
            t = t.wrapping_sub(total);
        } else if t < 0 {
            t = t.wrapping_add(total);
        }
        CourseDistanceQ(t)
    }
}

impl Course {
    /// `80028214`: the section whose center is nearest the point (the norm `max + mid/2 + min/4` of the offsets,
    /// unsigned), then located from it when it is not section 0.
    pub fn nearest_section(&self, p: CoursePoint) -> u16 {
        self.nearest_section_m(p, &mut ())
    }

    /// [`Course::nearest_section`], metered: `80028214` and one pass of its loop per section.
    pub fn nearest_section_m(&self, p: CoursePoint, m: &mut impl CourseMeter) -> u16 {
        m.enter(1);
        let (mut best, mut idx) = (u32::MAX, -1i32);
        for (k, s) in self.sections.iter().enumerate() {
            m.poll(1);
            let mut a = s.centre[0].wrapping_sub(p.x).unsigned_abs();
            let mut b = s.centre[1].wrapping_sub(p.y).unsigned_abs();
            let mut c = s.centre[2].wrapping_sub(p.z).unsigned_abs();
            if a < b {
                core::mem::swap(&mut a, &mut b);
            }
            if a < c {
                core::mem::swap(&mut a, &mut c);
            }
            if b < c {
                core::mem::swap(&mut b, &mut c);
            }
            let v = a.wrapping_add(b >> 1).wrapping_add(c >> 2);
            if v < best {
                best = v;
                idx = k as i32;
            }
        }
        if idx > 0 {
            self.locate_m(idx as u16, p, m)
        } else {
            idx as u16
        }
    }

    /// The section at course distance `d`: the last whose start plane is at or before it, the ring's last for a `d` before
    /// them all. An imported open course has its road before the start at distances under 0; a car there has the length more.
    /// The road of a place known to be at `d` is looked for from here (not GT2's: [`Course::locate`] walks the start
    /// planes from its hint, and they have no ends, so from a section far along it can stop at another road's).
    pub fn section_at(&self, d: CourseDistanceQ) -> u16 {
        let at = |s: &CourseSection| s.distance.rem_euclid(self.length.max(1));
        let before = |f: &dyn Fn(i32) -> bool| {
            let all = self.sections.iter().enumerate().filter(|(_, s)| f(at(s)));
            all.max_by_key(|(_, s)| at(s)).map(|(k, _)| k as u16)
        };
        before(&|s| s <= d.0).or_else(|| before(&|_| true)).unwrap_or(0)
    }

    /// `8002888C`: a probe's height at the physics point (x, z) from 100 m up, in physics length (>> 4), or
    /// 0x7FFFFFFF; the hint follows the located section.
    pub fn probe_height(&self, hint: &mut u16, x: i32, z: i32) -> i32 {
        self.probe_height_m(hint, x, z, &mut ())
    }

    /// [`Course::probe_height`], metered: `8002888C`.
    pub fn probe_height_m(&self, hint: &mut u16, x: i32, z: i32, m: &mut impl CourseMeter) -> i32 {
        m.enter(1);
        let p = CoursePoint {
            x: x << 4,
            y: 0x64000 << 4,
            z: (z << 4).wrapping_neg(),
        };
        let h = self.probe_m(*hint, p, m);
        *hint = h.section;
        if h.height != 0x7FFF_FFFF {
            h.height >> 4
        } else {
            h.height
        }
    }
}

#[cfg(test)]
mod tests;
