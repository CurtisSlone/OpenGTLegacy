//! Scenes and decorators (S1 contracts, decorator): a frame put together from a drawable, and layers added over it
//! without changing it.
//!
//! [`Scene::of`] takes a [`Drawable`] and a camera and gives the frame the item asks for: its items (the backdrop
//! moved to the eye), its light, exposure and background, or the defaults. Each [`Decorator`] then adds to the scene:
//! a light or an exposure (a lighting decorator such as [`CourseLight`]), or items of its own (an overlay such as
//! [`GridOverlay`]). A decorator reads the drawable but never changes it, and cannot change or remove the scene's
//! items, only add after them; so the same drawable draws under any set of decorators, and with none it draws as
//! the adapter made it.

use engine_render::{
    AlphaMode, Camera, Cull, DrawItem, Frame, Light, LightRow, MaterialDesc, MaterialId, MeshData, MeshId, Range,
    Renderer, Vertex, VertexColorMode, mat4_identity,
};
use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::Course;
use ovol::models::records::texture::TexSet;

use crate::convert::decode::texture_image;
use crate::convert::{read, title_of};
use crate::drawable::{ItemState, PassKind, SpriteTurn};
use crate::look::{MapRef, look_of};
use crate::program::{CourseFrame, FrameState};
use crate::{DrawError, Drawable, Report};

/// The background when neither the item nor a decorator gives one.
pub const DEFAULT_CLEAR: [f32; 4] = [0.32, 0.36, 0.42, 1.0];

/// One frame being put together: what a [`Frame`] needs, owned. Decorators may set the light, the exposure and the
/// background and add items; the items already in the scene stay as they are.
#[derive(Clone, Debug)]
pub struct Scene {
    pub camera: Camera,
    pub light: Light,
    pub exposure: f32,
    pub clear: [f32; 4],
    /// The course the item is drawn on (a decorator such as [`CourseLight`] sets it; None: no course).
    pub course: Option<CourseFrame>,
    /// What the coated items (the cars) reflect (COAT: the course's sky probe and the live cube; None: nothing).
    pub env: Option<engine_render::ReflectionEnv>,
    items: Vec<DrawItem>,
}

impl Scene {
    /// The frame `base` asks for, seen by `camera`: its items with the camera-following ones (the backdrop) moved
    /// to the eye, and its own light, exposure and background where it has them (else the default light, 1.0 and
    /// [`DEFAULT_CLEAR`]).
    pub fn of(base: &Drawable, camera: Camera) -> Scene {
        Scene::decorated(base, camera, &[])
    }

    fn own(base: &Drawable, camera: Camera) -> Scene {
        let mut items = base.items.clone();
        for &k in &base.follow_camera {
            if let Some(it) = items.get_mut(k) {
                it.transform[3][0] = camera.eye[0];
                it.transform[3][1] = camera.eye[1];
                it.transform[3][2] = camera.eye[2];
            }
        }
        for sp in &base.sprites {
            if let Some(it) = items.get_mut(sp.item) {
                it.transform = turned(&it.transform, sp.turn, &camera);
            }
        }
        Scene {
            camera,
            light: base.frame.light.unwrap_or_default(),
            exposure: base.frame.exposure.unwrap_or(1.0),
            clear: base
                .frame
                .background
                .map(|c| [c[0], c[1], c[2], 1.0])
                .unwrap_or(DEFAULT_CLEAR),
            course: None,
            env: None,
            items,
        }
    }

    /// The frame of `base` with `decorators` applied in order, then `base`'s draw program asked for the
    /// frame's whole draw list (its own passes, such as GT4's sheared light-shadow hull, where they go).
    pub fn decorated(base: &Drawable, camera: Camera, decorators: &[&dyn Decorator]) -> Scene {
        Scene::viewed(base, camera, decorators, &crate::ItemsView::default())
    }

    /// As [`Scene::decorated`], with a frame's view of `base`'s items (G3c: [`crate::CourseView::frame`]: each
    /// item's screen-door share, the backdrop bands' offsets from the eye) applied before the decorators and the
    /// draw program see them.
    pub fn viewed(base: &Drawable, camera: Camera, decorators: &[&dyn Decorator], view: &crate::ItemsView) -> Scene {
        let mut s = Scene::own(base, camera);
        for (it, &d) in s.items.iter_mut().zip(&view.doors) {
            it.door = d;
        }
        for &(k, l) in &view.lamp {
            if let Some(it) = s.items.get_mut(k) {
                it.lamp = l;
            }
        }
        for &(k, o) in &view.moves {
            if let Some(it) = s.items.get_mut(k) {
                for (t, v) in it.transform[3].iter_mut().zip(o) {
                    *t += v;
                }
            }
        }
        for d in decorators {
            d.decorate(base, &mut s);
        }
        if let Some(p) = &base.program {
            let state = FrameState {
                camera: s.camera,
                light: s.light,
                exposure: s.exposure,
                course: s.course,
            };
            let mut out = Vec::with_capacity(s.items.len() + 4);
            p.frame(&state, &s.items, &mut out);
            s.items = out;
        }
        s
    }

    /// The items, the drawable's first.
    pub fn items(&self) -> &[DrawItem] {
        &self.items
    }

    /// Adds an item after those already in the scene.
    pub fn add(&mut self, item: DrawItem) {
        self.items.push(item);
    }

    /// Adds an item before all others (the sky and backdrop draw in the order listed: it lies under them).
    pub fn add_first(&mut self, item: DrawItem) {
        self.items.insert(0, item);
    }

    /// Draws `base`'s items in `state` where the drawable offers a variant for it (`Drawable::variants`: the same
    /// vertices and place, the materials of that state); the others stay. The only way a decorator changes the
    /// drawable's items: to a mesh the adapter built for them.
    pub fn select(&mut self, base: &Drawable, state: ItemState) {
        for v in base.variants.iter().filter(|v| v.state == state) {
            if let Some(it) = self.items.get_mut(v.item) {
                it.mesh = v.mesh;
            }
        }
    }

    /// Sets the palette light row of `base`'s own items (their masked materials move toward it; items a
    /// decorator added keep theirs).
    pub fn set_light_row(&mut self, base: &Drawable, row: Option<LightRow>) {
        for it in self.items.iter_mut().take(base.items.len()) {
            it.light_row = row;
        }
    }

    /// Multiplies the color of every item in the scene (decorators' and program's included) by `k`: a caller that
    /// keeps an item's texels off the frame's exposure (a PS1 car on a GT4 course, `RaceCarLight::ps1_tint`).
    pub fn scale_tint(&mut self, k: f32) {
        if k == 1.0 {
            return;
        }
        for it in &mut self.items {
            for c in &mut it.tint[..3] {
                *c *= k;
            }
        }
    }

    /// Marks every item in the scene as a lit car's (`DrawItem::highlight`, SKYLIGHT S2): its lit materials go through
    /// the one highlight limit.
    pub fn limit_highlights(&mut self) {
        for it in &mut self.items {
            it.highlight = true;
        }
    }

    /// The renderer's frame.
    pub fn frame(&self) -> Frame<'_> {
        Frame {
            camera: self.camera,
            light: self.light,
            exposure: self.exposure,
            clear: self.clear,
            items: &self.items,
            env: self.env,
        }
    }
}

/// A sprite's placement `t` turned to `camera` (G3c): its origin and its
/// columns' lengths kept; a yaw sprite's y column kept and its z column turned toward the eye about it, a screen
/// sprite's columns along the camera's right, up and back.
pub fn turned(t: &engine_render::Mat4, turn: SpriteTurn, camera: &Camera) -> engine_render::Mat4 {
    let col = |c: usize| [t[c][0], t[c][1], t[c][2]];
    let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let unit = |v: [f32; 3]| {
        let l = len(v);
        if l > 1e-9 { v.map(|c| c / l) } else { v }
    };
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let size = [len(col(0)), len(col(1)), len(col(2))];
    let origin = [t[3][0], t[3][1], t[3][2]];
    let (x, y, z) = match turn {
        SpriteTurn::Yaw => {
            let a = unit(col(1));
            let d: [f32; 3] = std::array::from_fn(|k| camera.eye[k] - origin[k]);
            let dp: [f32; 3] = std::array::from_fn(|k| d[k] - dot(d, a) * a[k]);
            if len(dp) < 1e-6 {
                return *t;
            }
            let z = unit(dp);
            (unit(cross(a, z)), a, z)
        }
        SpriteTurn::Screen => {
            let back = unit(std::array::from_fn(|k| camera.eye[k] - camera.target[k]));
            let right = unit(cross(camera.up, back));
            (right, cross(back, right), back)
        }
    };
    [
        [x[0] * size[0], x[1] * size[0], x[2] * size[0], 0.0],
        [y[0] * size[1], y[1] * size[1], y[2] * size[1], 0.0],
        [z[0] * size[2], z[1] * size[2], z[2] * size[2], 0.0],
        [origin[0], origin[1], origin[2], 1.0],
    ]
}

/// A layer over a drawable: reads it, adds to the scene, never changes either's items. A decorator that needs
/// renderer resources makes them once when it is built (as [`GridOverlay::new`]); `decorate` runs every frame.
pub trait Decorator {
    /// Its name (logs, options).
    fn name(&self) -> &str;
    /// Adds to `scene`, the frame of `base`.
    fn decorate(&self, base: &Drawable, scene: &mut Scene);
}

/// The light and exposure a course gives a car drawn on it (its look's frame: GT3 and GT4, the first car light that
/// is on under the course's exposure). Sets the scene's light and exposure; adds no items.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CourseLight {
    pub light: Light,
    /// None: 1.0.
    pub exposure: Option<f32>,
    /// The course's car shadow color and alpha as stored (`Lighting::shadow_color`; None: none), for the title
    /// programs that draw a car's shadow along the light (GT4).
    pub shadow: Option<[f32; 4]>,
}

impl CourseLight {
    /// The course `id`'s light under its own look (by the volume it is in). An error when the course has no car
    /// light that is on (GT1 and GT2 courses have none: their cars take no directional light).
    pub fn from_course(o: &Ovol, id: &str) -> Result<CourseLight, DrawError> {
        let course: Course = read(o, id, Kind::Course, 0)?;
        let look = look_of(title_of(o, id, Kind::Course));
        let f = look.course_frame(&course, &mut Report::default());
        let light = f
            .light
            .ok_or_else(|| DrawError::Missing(format!("{id}: no car light under the {} look", look.name())))?;
        Ok(CourseLight {
            light,
            exposure: f.exposure,
            shadow: course.lighting.as_ref().and_then(|l| l.shadow_color),
        })
    }
}

impl Decorator for CourseLight {
    fn name(&self) -> &str {
        "course-light"
    }

    fn decorate(&self, _base: &Drawable, scene: &mut Scene) {
        scene.light = self.light;
        scene.exposure = self.exposure.unwrap_or(1.0);
        scene.course = Some(CourseFrame {
            light: self.light,
            exposure: self.exposure,
            shadow: self.shadow,
        });
    }
}

/// A studio light for a car shown on its own (a menu turntable, the Showroom): a light that keeps its place
/// relative to the camera, so the side the camera sees is lit from whatever side the car is seen. `toward` is in
/// the camera's frame: x to the right, y up, z back toward the viewer. Sets the light and the exposure; adds no
/// items. Only lit materials take it (GT3's paint terms, GT4); the PS1 titles' cars are unlit (their texels as
/// stored) and look the same under any light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StudioLight {
    pub toward: [f32; 3],
    pub color: [f32; 3],
    pub ambient: [f32; 3],
    /// The frame's exposure (1: none). GT4 draws its frames at x 2; a studio may take that scale for GT4
    /// cars, whose texels times vertex colors are about half bright.
    pub exposure: f32,
}

impl StudioLight {
    /// The light's world direction (toward the light) for `camera`.
    pub fn world_toward(&self, camera: &Camera) -> [f32; 3] {
        let norm = |v: [f32; 3]| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if l > 1e-9 { v.map(|c| c / l) } else { [0.0, 1.0, 0.0] }
        };
        let cross = |a: [f32; 3], b: [f32; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let f = norm(std::array::from_fn(|k| camera.target[k] - camera.eye[k]));
        let r = norm(cross(f, camera.up));
        let u = cross(r, f);
        let t = self.toward;
        norm(std::array::from_fn(|k| r[k] * t[0] + u[k] * t[1] - f[k] * t[2]))
    }
}

impl Decorator for StudioLight {
    fn name(&self) -> &str {
        "studio-light"
    }

    fn decorate(&self, _base: &Drawable, scene: &mut Scene) {
        scene.light = Light {
            toward: self.world_toward(&scene.camera),
            color: self.color,
            ambient: self.ambient,
            ..Light::default()
        };
        scene.exposure = self.exposure;
    }
}

/// A flat grid under the drawable's bounds (an overlay: S2's grids, walls and lines take the same shape): lines
/// every `step` meters across the bounds on the plane of their lowest point, unlit, drawn after the drawable.
#[derive(Clone, Copy, Debug)]
pub struct GridOverlay {
    mesh: Option<MeshId>,
    /// The spacing, meters.
    pub step: f32,
}

impl GridOverlay {
    /// Builds the grid's mesh for `base` (none when it has no bounds). The spacing: a power of ten giving 10 to 100
    /// lines across the larger side.
    pub fn new(r: &mut dyn Renderer, base: &Drawable, color: [f32; 4]) -> Result<GridOverlay, DrawError> {
        let Some((lo, hi)) = base.bounds else {
            return Ok(GridOverlay { mesh: None, step: 1.0 });
        };
        let size = (hi[0] - lo[0]).max(hi[2] - lo[2]).max(1e-3);
        let step = 10f32.powf((size / 10.0).log10().floor());
        let half = step * 0.02;
        let y = lo[1];
        let x0 = (lo[0] / step).floor() * step;
        let z0 = (lo[2] / step).floor() * step;
        let (nx, nz) = (
            ((hi[0] - x0) / step).ceil() as u32 + 1,
            ((hi[2] - z0) / step).ceil() as u32 + 1,
        );
        let (x1, z1) = (x0 + step * (nx - 1) as f32, z0 + step * (nz - 1) as f32);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut quad = |a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]| {
            let n = vertices.len() as u32;
            for p in [a, b, c, d] {
                vertices.push(Vertex {
                    position: [p[0], y, p[1]],
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.0; 2],
                    color: [255; 4],
                });
            }
            indices.extend_from_slice(&[n, n + 1, n + 2, n, n + 2, n + 3]);
        };
        for k in 0..nx {
            let x = x0 + step * k as f32;
            quad([x - half, z0], [x + half, z0], [x + half, z1], [x - half, z1]);
        }
        for k in 0..nz {
            let z = z0 + step * k as f32;
            quad([x0, z - half], [x0, z + half], [x1, z + half], [x1, z - half]);
        }
        let material = r.create_material(&MaterialDesc {
            base_color: color,
            alpha: AlphaMode::Opaque,
            vertex_color: VertexColorMode::Ignore,
            cull: Cull::None,
            lit: false,
            ..MaterialDesc::default()
        })?;
        let count = indices.len() as u32;
        let mesh = r.create_mesh(&MeshData {
            vertices,
            indices,
            ranges: vec![Range {
                first: 0,
                count,
                material,
            }],
        })?;
        Ok(GridOverlay { mesh: Some(mesh), step })
    }
}

impl Decorator for GridOverlay {
    fn name(&self) -> &str {
        "grid"
    }

    fn decorate(&self, _base: &Drawable, scene: &mut Scene) {
        if let Some(mesh) = self.mesh {
            scene.add(DrawItem::new(mesh, mat4_identity()));
        }
    }
}

/// The car's reflection passes (`Drawable::passes` of kind reflection: GT2's sphere maps over the reflective
/// faces), added over the car at the look's strength times `fade`, with the car's own map or the one a course
/// gives its cars (GT2: day, dusk or night, by the course's flags).
#[derive(Clone, Debug, PartialEq)]
pub struct CarReflection {
    /// Per pass mesh of the drawable it was built for: the material drawing it with the course's map (a pass not
    /// listed: its own material, the car record's map). Keyed by the pass's mesh, so a posed copy of the drawable
    /// ([`Drawable::posed`]) finds its passes' materials too.
    materials: Vec<(MeshId, MaterialId)>,
    /// Multiplies the strength (1: a clean car; GT2 fades it to 0 as the car gets dirty, CarDrawInfo +4).
    pub fade: f32,
}

impl CarReflection {
    /// With the car record's own maps (GT2: the day set's day map, the night set's night map).
    pub fn own() -> CarReflection {
        CarReflection {
            materials: Vec::new(),
            fade: 1.0,
        }
    }

    /// With the map course `course_id` gives the cars drawn on it, under its own look, for the passes of `car`
    /// (resources made here, once). An error when the course's look names no map (GT1: its map is in no record;
    /// GT3, GT4: their reflections are drawn live by the games, from no stored map).
    pub fn from_course(
        r: &mut dyn Renderer,
        o: &Ovol,
        car: &Drawable,
        course_id: &str,
    ) -> Result<CarReflection, DrawError> {
        let course: Course = read(o, course_id, Kind::Course, 0)?;
        let look = look_of(title_of(o, course_id, Kind::Course));
        let map = look.car_reflection_map(&course).ok_or_else(|| {
            DrawError::Missing(format!(
                "{course_id}: no car reflection map under the {} look",
                look.name()
            ))
        })?;
        CarReflection::from_map(r, o, car, map)
    }

    /// With map `map` (a texture of a `TexSet` in `o`) for the passes of `car` (resources made here, once): a course
    /// of a title whose records name no car map draws the cars that carry reflections with GT2's map for its time
    /// of day ([`crate::gt2_reflection_map`], read from the car's own volume).
    pub fn from_map(r: &mut dyn Renderer, o: &Ovol, car: &Drawable, map: MapRef) -> Result<CarReflection, DrawError> {
        let set: TexSet = read(o, map.id, Kind::TexSet, 0)?;
        let tex = set
            .textures
            .get(map.texture as usize)
            .ok_or_else(|| DrawError::Missing(format!("{} texture {}", map.id, map.texture)))?;
        let (img, _) = texture_image(tex, 0).map_err(|e| DrawError::Invalid(format!("{}: {e}", map.id)))?;
        let texture = r.create_texture(&img, tex.mips && img.width > 1 && img.height > 1)?;
        let mut made: Vec<(MaterialDesc, MaterialId)> = Vec::new();
        let mut materials = Vec::new();
        for p in &car.passes {
            if p.kind != PassKind::Reflection {
                continue;
            }
            let want = MaterialDesc {
                texture: Some(texture),
                ..p.material.clone()
            };
            let id = match made.iter().find(|(d, _)| *d == want) {
                Some((_, id)) => *id,
                None => {
                    let id = r.create_material(&want)?;
                    made.push((want, id));
                    id
                }
            };
            materials.push((p.mesh, id));
        }
        Ok(CarReflection { materials, fade: 1.0 })
    }
}

impl Decorator for CarReflection {
    fn name(&self) -> &str {
        "car-reflection"
    }

    fn decorate(&self, base: &Drawable, scene: &mut Scene) {
        for p in &base.passes {
            if p.kind != PassKind::Reflection {
                continue;
            }
            // the item as the scene draws it (its place)
            let Some(it) = scene.items().get(p.item).copied() else {
                continue;
            };
            let s = (p.strength * self.fade).max(0.0);
            scene.add(DrawItem {
                tint: [s, s, s, 1.0],
                layer: it.layer,
                material: self.materials.iter().find(|(m, _)| *m == p.mesh).map(|&(_, id)| id),
                ..DrawItem::new(p.mesh, it.transform)
            });
        }
    }
}

/// A braking car: its items drawn in their braking variants (brake lamps lit: `Material::alt` swapped in, GT3's
/// braking-only packets drawn).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarBraking;

impl Decorator for CarBraking {
    fn name(&self) -> &str {
        "braking"
    }

    fn decorate(&self, base: &Drawable, scene: &mut Scene) {
        scene.select(base, ItemState::Braking);
    }
}

/// A course's car light row on a car (GT2's palette light: rows 0, 1, 2 for the shade class of
/// the road under the car). Sets the row on the car's items; their masked materials move toward it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarLightRow {
    pub row: LightRow,
}

impl CarLightRow {
    /// Row `class` of course `course_id` under its own look. An error when the look has no rows (GT3, GT4) or the
    /// course holds none.
    pub fn from_course(o: &Ovol, course_id: &str, class: usize) -> Result<CarLightRow, DrawError> {
        let course: Course = read(o, course_id, Kind::Course, 0)?;
        let look = look_of(title_of(o, course_id, Kind::Course));
        let row = look.car_light_row(&course, class).ok_or_else(|| {
            DrawError::Missing(format!(
                "{course_id}: no car light row {class} under the {} look",
                look.name()
            ))
        })?;
        Ok(CarLightRow { row })
    }
}

impl Decorator for CarLightRow {
    fn name(&self) -> &str {
        "car-light-row"
    }

    fn decorate(&self, base: &Drawable, scene: &mut Scene) {
        scene.set_light_row(base, Some(self.row));
    }
}

#[cfg(test)]
mod tests;
