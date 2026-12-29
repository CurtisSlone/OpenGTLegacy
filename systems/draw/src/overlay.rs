//! Course overlays (CourseRunner): decorators that draw a course's physics over its drawable, one layer each
//! ([`CourseLayer`]), and the course's map laid over the world ([`CourseMap`]). Built once from a [`CourseGuide`]
//! (the `Physics` record in meters) with their meshes made then; `decorate` only adds the items. Unlit, raised a
//! little over the road so the course's own faces do not hide them, and drawn at the frame's exposure undone (a GT4
//! course's x 2 does not brighten them).

use engine_render::{
    AlphaMode, BlendMode, Cull, DrawItem, Filter, MaterialDesc, MeshData, MeshId, Range, Renderer, Vertex,
    VertexColorMode, Wrap, mat4_identity,
};
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::{Ground, SectorKind, Zone};
use ovol::models::records::ui2d::Ui2d;

use crate::convert::decode::texture_image;
use crate::convert::title_of;
use crate::decorate::{Decorator, Scene};
use crate::guide::{CourseGuide, GateKind, GuideLine};
use crate::look::{LineRole, MapFrame, look_of};
use crate::{DrawError, Drawable};

/// A course overlay layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CourseLayer {
    /// The road triangles colored by route section, and each section's start line.
    Sections,
    /// The road triangles colored by surface (the record's meanings; codes alone where the record has none).
    Surfaces,
    /// The pit: road triangles flagged pit lane, and the pit AI lines.
    Pit,
    /// The walls, raised as fences.
    Walls,
    /// Grid slots or start points, pole first.
    Grid,
    /// The timing lines and every disc sector set (`Physics.sector_sets`).
    Sectors,
    /// The AI lines as the opponents drive them.
    AiLines,
    /// The disc's AI lines, where the installer made finished ones of them.
    DiscLines,
}

impl CourseLayer {
    /// Every layer, in draw order.
    pub const ALL: [CourseLayer; 8] = [
        CourseLayer::Sections,
        CourseLayer::Surfaces,
        CourseLayer::Pit,
        CourseLayer::Walls,
        CourseLayer::Grid,
        CourseLayer::Sectors,
        CourseLayer::AiLines,
        CourseLayer::DiscLines,
    ];

    /// Its name (options, logs).
    pub fn name(self) -> &'static str {
        match self {
            CourseLayer::Sections => "sections",
            CourseLayer::Surfaces => "surfaces",
            CourseLayer::Pit => "pit",
            CourseLayer::Walls => "walls",
            CourseLayer::Grid => "grid",
            CourseLayer::Sectors => "sectors",
            CourseLayer::AiLines => "ai-lines",
            CourseLayer::DiscLines => "disc-lines",
        }
    }

    /// The `Physics` fields it reads.
    pub fn reads(self) -> &'static str {
        match self {
            CourseLayer::Sections => "road_points, road_tris, road_section, sections",
            CourseLayer::Surfaces => "road_points, road_tris, road_surface, surfaces",
            CourseLayer::Pit => {
                "road_flags (surfaces.zones, else the title's zone bits), ai_lines with pit_lines or the title's kinds"
            }
            CourseLayer::Walls => "walls",
            CourseLayer::Grid => "starts, else grid with grid_unit_m and grid_heading_raw",
            CourseLayer::Sectors => "timing, sector_sets, placed by sections",
            CourseLayer::AiLines => "RaceLines (a title's own courses: ai_lines), heights from the road, pit_lines",
            CourseLayer::DiscLines => "ai_lines where the course has RaceLines, heights from the road, pit_lines",
        }
    }
}

/// A row of an overlay's legend.
#[derive(Clone, Debug, PartialEq)]
pub struct LegendRow {
    pub color: [u8; 3],
    pub label: String,
    /// How many things of it the overlay draws (triangles, walls, slots, lines).
    pub count: usize,
}

/// One overlay layer over a course: a mesh made once, added as an item each frame.
#[derive(Clone, Debug)]
pub struct CourseOverlay {
    pub layer: CourseLayer,
    mesh: Option<MeshId>,
    /// What the colors mean.
    pub legend: Vec<LegendRow>,
}

/// Lift over the road for surface layers and for lines, meters.
const LIFT_SURFACE: f32 = 0.06;
const LIFT_LINE: f32 = 0.25;

/// Vertices and triangles being put together (one color per vertex).
#[derive(Default)]
struct Builder {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Builder {
    fn vertex(&mut self, p: [f32; 3], c: [u8; 4]) -> u32 {
        self.vertices.push(Vertex {
            position: p,
            normal: [0.0, 1.0, 0.0],
            uv: [0.0; 2],
            color: c,
        });
        self.vertices.len() as u32 - 1
    }

    fn tri(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], col: [u8; 4]) {
        let (i, j, k) = (self.vertex(a, col), self.vertex(b, col), self.vertex(c, col));
        self.indices.extend_from_slice(&[i, j, k]);
    }

    fn quad(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3], col: [u8; 4]) {
        self.tri(a, b, c, col);
        self.tri(a, c, d, col);
    }

    /// A flat band `width` wide from `a` to `b`, raised by `lift`.
    fn band(&mut self, a: [f32; 3], b: [f32; 3], width: f32, lift: f32, col: [u8; 4]) {
        let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
        let l = (dx * dx + dz * dz).sqrt();
        if l < 1e-4 {
            return;
        }
        let (sx, sz) = (-dz / l * width * 0.5, dx / l * width * 0.5);
        let at = |p: [f32; 3], s: f32| [p[0] + sx * s, p[1] + lift, p[2] + sz * s];
        self.quad(at(a, -1.0), at(b, -1.0), at(b, 1.0), at(a, 1.0), col);
    }

    /// A polyline as bands.
    fn path(&mut self, ps: &[[f32; 3]], width: f32, lift: f32, col: [u8; 4]) {
        for w in ps.windows(2) {
            self.band(w[0], w[1], width, lift, col);
        }
    }

    /// A line across `forward` at `p`, `half` meters each side, `width` thick, with a post at each end `post` high.
    fn gate(&mut self, p: [f32; 3], forward: [f32; 3], half: f32, width: f32, post: f32, col: [u8; 4]) {
        let side = [-forward[2], 0.0, forward[0]];
        let a = [p[0] - side[0] * half, p[1], p[2] - side[2] * half];
        let b = [p[0] + side[0] * half, p[1], p[2] + side[2] * half];
        self.band(a, b, width, LIFT_LINE, col);
        for e in [a, b] {
            let (x0, x1) = (
                [e[0] - forward[0] * 0.2, e[1], e[2] - forward[2] * 0.2],
                [e[0] + forward[0] * 0.2, e[1], e[2] + forward[2] * 0.2],
            );
            self.quad(x0, x1, [x1[0], x1[1] + post, x1[2]], [x0[0], x0[1] + post, x0[2]], col);
        }
    }
}

fn rgba(c: [u8; 3], a: u8) -> [u8; 4] {
    [c[0], c[1], c[2], a]
}

/// Six hues taken in turn (sections, raw surface codes).
const CYCLE: [[u8; 3]; 6] = [
    [230, 80, 60],
    [240, 200, 60],
    [80, 200, 90],
    [60, 190, 220],
    [110, 110, 240],
    [220, 90, 210],
];

/// A ground kind's color.
pub fn ground_color(g: Ground) -> [u8; 3] {
    match g {
        Ground::Tarmac => [150, 150, 160],
        Ground::Kerb => [230, 60, 60],
        Ground::Grass => [70, 190, 70],
        Ground::Gravel => [200, 170, 120],
        Ground::Sand => [240, 220, 120],
        Ground::Dirt => [150, 100, 60],
        Ground::Offroad => [120, 130, 60],
        Ground::OutOfBounds => [130, 40, 160],
        Ground::Nothing => [20, 20, 20],
        Ground::Unknown => [255, 0, 255],
    }
}

/// An AI line's color by its role.
pub fn line_color(role: Option<LineRole>) -> [u8; 3] {
    match role {
        Some(LineRole::Racing) => [255, 40, 40],
        Some(LineRole::Passing) => [255, 170, 40],
        Some(LineRole::PitEntry | LineRole::PitLane | LineRole::PitStop) => [255, 120, 0],
        Some(LineRole::SideSelector) => [200, 200, 255],
        None => [80, 220, 255],
    }
}

/// A sector line's color.
pub fn gate_color(k: GateKind) -> [u8; 3] {
    match k {
        GateKind::Timing(0) => [255, 255, 255],
        GateKind::Timing(_) => [255, 230, 0],
        GateKind::Sector { kind, .. } => match kind {
            SectorKind::Splits => [255, 200, 0],
            SectorKind::Logger => [0, 230, 255],
            SectorKind::Start | SectorKind::Finish => [160, 160, 160],
            SectorKind::Unknown => [255, 0, 255],
        },
    }
}

fn add_row(legend: &mut Vec<LegendRow>, color: [u8; 3], label: String) {
    match legend.iter_mut().find(|r| r.label == label) {
        Some(r) => r.count += 1,
        None => legend.push(LegendRow { color, label, count: 1 }),
    }
}

impl CourseOverlay {
    /// The layer's geometry for `g` and its legend (no renderer; tests and callers that draw elsewhere).
    fn geometry(g: &CourseGuide, layer: CourseLayer) -> (Builder, Vec<LegendRow>, bool) {
        let mut b = Builder::default();
        let mut legend = Vec::new();
        let road = &g.road;
        let lifted = |i: u32| {
            let p = road.points[i as usize];
            [p[0], p[1] + LIFT_SURFACE, p[2]]
        };
        let mut translucent = false;
        match layer {
            CourseLayer::Sections => {
                translucent = true;
                if !road.section.is_empty() {
                    for (k, t) in road.tris.iter().enumerate() {
                        let s = road.section[k] as usize;
                        let c = CYCLE[s % CYCLE.len()];
                        b.tri(lifted(t[0]), lifted(t[1]), lifted(t[2]), rgba(c, 140));
                    }
                    let n = road.section.iter().map(|&s| s as usize + 1).max().unwrap_or(0);
                    legend.push(LegendRow {
                        color: CYCLE[0],
                        label: format!("{n} route sections, colors in turn"),
                        count: road.tris.len(),
                    });
                }
                for s in &g.sections {
                    let f = [s.normal[0], 0.0, s.normal[2]];
                    let l = (f[0] * f[0] + f[2] * f[2]).sqrt();
                    if l > 1e-6 {
                        b.gate(s.point, [f[0] / l, 0.0, f[2] / l], 8.0, 0.4, 0.0, [255, 255, 255, 200]);
                    }
                }
                if !g.sections.is_empty() {
                    legend.push(LegendRow {
                        color: [255, 255, 255],
                        label: "section start".into(),
                        count: g.sections.len(),
                    });
                }
            }
            CourseLayer::Surfaces => {
                translucent = true;
                if !road.surface.is_empty() {
                    for (k, t) in road.tris.iter().enumerate() {
                        let code = road.surface[k];
                        let (c, label) = match g
                            .surfaces
                            .as_ref()
                            .and_then(|s| s.codes.iter().find(|c| c.code == code))
                        {
                            Some(sc) => (
                                ground_color(sc.ground),
                                format!("{code}: {:?}{}", sc.ground, if sc.proved { "" } else { " (lead)" }),
                            ),
                            None => (
                                CYCLE[code as usize % CYCLE.len()],
                                format!("{code}: no meaning in the record"),
                            ),
                        };
                        b.tri(lifted(t[0]), lifted(t[1]), lifted(t[2]), rgba(c, 170));
                        add_row(&mut legend, c, label);
                    }
                    legend.sort_by(|a, b| a.label.cmp(&b.label));
                }
            }
            CourseLayer::Pit => {
                let pit: u8 = g.zones.iter().filter(|z| z.zone == Zone::Pit).fold(0, |m, z| m | z.bit);
                if pit != 0 && !road.flags.is_empty() {
                    for (k, t) in road.tris.iter().enumerate() {
                        if road.flags[k] & pit != 0 {
                            b.tri(lifted(t[0]), lifted(t[1]), lifted(t[2]), [255, 120, 0, 255]);
                            add_row(&mut legend, [255, 120, 0], "pit lane road".into());
                        }
                    }
                }
                let pit = |l: &&GuideLine| l.role.is_some_and(LineRole::is_pit);
                let of = if g.raced.iter().any(|l| pit(&l)) { &g.raced } else { &g.lines };
                for l in of.iter().filter(pit) {
                    let c = line_color(l.role);
                    b.path(&l.points, 0.6, LIFT_LINE, rgba(c, 255));
                    let role = l.role.map_or("", LineRole::name);
                    add_row(&mut legend, c, format!("{role} (AI line kind {})", l.kind));
                }
            }
            CourseLayer::Walls => {
                for (a, c, n) in &g.walls {
                    // the side the wall faces: its normal against (b - a) turned a quarter
                    let along = [c[0] - a[0], c[2] - a[2]];
                    let left = n[0] * -along[1] + n[1] * along[0] >= 0.0;
                    let col = if left { [240, 70, 70] } else { [70, 140, 240] };
                    let h = 1.2;
                    b.quad(*a, *c, [c[0], c[1] + h, c[2]], [a[0], a[1] + h, a[2]], rgba(col, 255));
                    add_row(
                        &mut legend,
                        col,
                        if left {
                            "wall facing (-dz, dx)".into()
                        } else {
                            "wall facing the other way".into()
                        },
                    );
                }
            }
            CourseLayer::Grid => {
                for (k, p) in g.grid.iter().enumerate() {
                    let f = p.forward();
                    let s = [-f[2], 0.0, f[0]];
                    let at = |fw: f32, sd: f32| {
                        [
                            p.position[0] + f[0] * fw + s[0] * sd,
                            p.position[1] + LIFT_LINE,
                            p.position[2] + f[2] * fw + s[2] * sd,
                        ]
                    };
                    let col = if k == 0 {
                        [255, 255, 255, 255]
                    } else {
                        [255, 220, 0, 255]
                    };
                    // a car-sized outline (4.4 m x 1.8 m) and an arrow ahead of it
                    for (a, c) in [
                        ((2.2, -0.9), (2.2, 0.9)),
                        ((-2.2, -0.9), (-2.2, 0.9)),
                        ((-2.2, -0.9), (2.2, -0.9)),
                        ((-2.2, 0.9), (2.2, 0.9)),
                    ] {
                        b.band(at(a.0, a.1), at(c.0, c.1), 0.2, 0.0, col);
                    }
                    b.tri(at(3.6, 0.0), at(2.4, -0.7), at(2.4, 0.7), col);
                }
                if !g.grid.is_empty() {
                    legend.push(LegendRow {
                        color: [255, 255, 255],
                        label: "pole".into(),
                        count: 1,
                    });
                    legend.push(LegendRow {
                        color: [255, 220, 0],
                        label: "other slots".into(),
                        count: g.grid.len() - 1,
                    });
                }
            }
            CourseLayer::Sectors => {
                for gt in &g.gates {
                    let c = gate_color(gt.kind);
                    // sets side by side in height so lines at one distance stay apart
                    let up = match gt.kind {
                        GateKind::Timing(_) => 0.0,
                        GateKind::Sector { set, .. } => 0.3 * (set as f32 + 1.0),
                    };
                    let p = [gt.position[0], gt.position[1] + up, gt.position[2]];
                    b.gate(p, gt.forward, 9.0, 0.8, 3.0, rgba(c, 255));
                    let label = match gt.kind {
                        GateKind::Timing(0) => "timing: start / finish".to_string(),
                        GateKind::Timing(_) => "timing: split".to_string(),
                        GateKind::Sector { set, kind } => format!("sector set {set}: {kind:?}"),
                    };
                    add_row(&mut legend, c, label);
                }
            }
            CourseLayer::AiLines | CourseLayer::DiscLines => {
                let disc = layer == CourseLayer::DiscLines;
                let lines: &[GuideLine] = match (disc, g.raced.is_empty()) {
                    (false, false) => &g.raced,
                    (false, true) | (true, false) => &g.lines,
                    (true, true) => &[],
                };
                for l in lines {
                    // (the disc's paler, and under the others)
                    let c = line_color(l.role).map(|c| if disc { c / 2 + 70 } else { c });
                    let w = if l.role == Some(LineRole::Racing) { 0.8 } else { 0.5 };
                    b.path(&l.points, w, if disc { LIFT_LINE } else { LIFT_LINE + 0.05 }, rgba(c, 255));
                    let role = l.role.map_or("kind not named".to_string(), |r| r.name().to_string());
                    let whose = if disc { ", the disc's" } else { "" };
                    add_row(&mut legend, c, format!("kind {}: {role}{whose}", l.kind));
                }
            }
        }
        (b, legend, translucent)
    }

    /// The layer `layer` of the course in `g`: its mesh made on `r` (none when the record holds nothing for it).
    pub fn new(r: &mut dyn Renderer, g: &CourseGuide, layer: CourseLayer) -> Result<CourseOverlay, DrawError> {
        let (b, legend, translucent) = CourseOverlay::geometry(g, layer);
        if b.indices.is_empty() {
            return Ok(CourseOverlay {
                layer,
                mesh: None,
                legend,
            });
        }
        let material = r.create_material(&MaterialDesc {
            base_color: [1.0; 4],
            alpha: if translucent {
                AlphaMode::Blend {
                    mode: BlendMode::Alpha,
                    stp: false,
                }
            } else {
                AlphaMode::Opaque
            },
            vertex_color: VertexColorMode::Modulate,
            cull: Cull::None,
            depth_write: translucent.then_some(false),
            lit: false,
            ..MaterialDesc::default()
        })?;
        let count = b.indices.len() as u32;
        let mesh = r.create_mesh(&MeshData {
            vertices: b.vertices,
            indices: b.indices,
            ranges: vec![Range {
                first: 0,
                count,
                material,
            }],
        })?;
        Ok(CourseOverlay {
            layer,
            mesh: Some(mesh),
            legend,
        })
    }

    /// True when the record held something for this layer.
    pub fn draws(&self) -> bool {
        self.mesh.is_some()
    }
}

/// An item at the world's place with the frame's exposure undone.
fn unexposed(mesh: MeshId, scene: &Scene) -> DrawItem {
    let k = if scene.exposure > 1e-6 {
        1.0 / scene.exposure
    } else {
        1.0
    };
    DrawItem {
        tint: [k, k, k, 1.0],
        ..DrawItem::new(mesh, mat4_identity())
    }
}

impl Decorator for CourseOverlay {
    fn name(&self) -> &str {
        self.layer.name()
    }

    fn decorate(&self, _base: &Drawable, scene: &mut Scene) {
        if let Some(m) = self.mesh {
            let it = unexposed(m, scene);
            scene.add(it);
        }
    }
}

/// The course's map image (its `Ui2d` record under the course's ID, piece `minimap`) laid flat over the world where
/// the title's rule puts it ([`crate::Look::course_map_frame`]), above the course, half see-through: a check that
/// the map and the course agree.
#[derive(Clone, Debug)]
pub struct CourseMap {
    mesh: MeshId,
    /// The world rectangle it covers: (x0, z0), (x1, z1).
    pub area: ([f32; 2], [f32; 2]),
}

impl CourseMap {
    /// Course `id`'s map over `base`. An error when the course has no map record or its look no map rule.
    pub fn from_course(r: &mut dyn Renderer, o: &Ovol, id: &str, base: &Drawable) -> Result<CourseMap, DrawError> {
        let look = look_of(title_of(o, id, Kind::Course));
        let frame = look
            .course_map_frame()
            .ok_or_else(|| DrawError::Missing(format!("{id}: no map rule under the {} look", look.name())))?;
        let key = Key {
            id: id.to_string(),
            kind: Kind::Ui2d.tag(),
            sub: 0,
        };
        let u: Ui2d = match o.read_record::<Ui2d>(&key) {
            None => return Err(DrawError::Missing(format!("{id} Ui2d 0 (no course map)"))),
            Some(Err(e)) => return Err(DrawError::Record(format!("{id} Ui2d 0"), e)),
            Some(Ok(u)) => u,
        };
        let piece = u
            .pieces
            .iter()
            .find(|p| p.name == "minimap")
            .or_else(|| u.pieces.first())
            .ok_or_else(|| DrawError::Invalid(format!("{id} Ui2d 0: no piece")))?;
        let tex = u
            .images
            .get(piece.image as usize)
            .ok_or_else(|| DrawError::Invalid(format!("{id} Ui2d 0: image {}", piece.image)))?;
        let (img, _) = texture_image(tex, piece.palette).map_err(|e| DrawError::Invalid(format!("{id}: {e}")))?;
        let texture = r.create_texture(&img, false)?;
        let y = base.bounds.map_or(0.0, |(_, hi)| hi[1]) + 2.0;
        let (w, h) = (img.width.max(1) as f32, img.height.max(1) as f32);
        let rc = piece.rect;
        let world = |u: f32, v: f32| map_to_world(frame, u, v);
        let (x0, z0) = world(rc.x as f32, rc.y as f32);
        let (x1, z1) = world((rc.x + rc.w) as f32, (rc.y + rc.h) as f32);
        let uv = |u: f32, v: f32| [u / w, v / h];
        let v = |x: f32, z: f32, t: [f32; 2]| Vertex {
            position: [x, y, z],
            normal: [0.0, 1.0, 0.0],
            uv: t,
            color: [255, 255, 255, 150],
        };
        let (u0, v0, u1, v1) = (rc.x as f32, rc.y as f32, (rc.x + rc.w) as f32, (rc.y + rc.h) as f32);
        let material = r.create_material(&MaterialDesc {
            texture: Some(texture),
            filter: Filter::Nearest,
            wrap: [Wrap::Clamp; 2],
            alpha: AlphaMode::Blend {
                mode: BlendMode::Alpha,
                stp: false,
            },
            vertex_color: VertexColorMode::Modulate,
            cull: Cull::None,
            depth_write: Some(false),
            lit: false,
            ..MaterialDesc::default()
        })?;
        let mesh = r.create_mesh(&MeshData {
            vertices: vec![
                v(x0, z0, uv(u0, v0)),
                v(x1, z0, uv(u1, v0)),
                v(x1, z1, uv(u1, v1)),
                v(x0, z1, uv(u0, v1)),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            ranges: vec![Range {
                first: 0,
                count: 6,
                material,
            }],
        })?;
        Ok(CourseMap {
            mesh,
            area: ([x0, z0], [x1, z1]),
        })
    }
}

/// Texel (u, v) of a course map to world (x, z) under `f`.
pub fn map_to_world(f: MapFrame, u: f32, v: f32) -> (f32, f32) {
    (
        (u - f.center[0]) * f.meters_per_texel,
        (v - f.center[1]) * f.meters_per_texel,
    )
}

impl Decorator for CourseMap {
    fn name(&self) -> &str {
        "minimap"
    }

    fn decorate(&self, _base: &Drawable, scene: &mut Scene) {
        let it = unexposed(self.mesh, scene);
        scene.add(it);
    }
}

#[cfg(test)]
mod tests;
