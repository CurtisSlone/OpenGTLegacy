//! Drawables (S1 contracts, adapter output): what [`crate::load_car`] and [`crate::load_course`] give back. Renderer
//! resources placed as items, plus the item's structure as plain data (parts, paints, levels, wheels, lamps; resident
//! groups, cells, the backdrop) so the Showroom, the CourseRunner and the game never read the records themselves.

use std::collections::BTreeMap;
use std::fmt;

use engine_render::{DrawItem, MaterialDesc, MeshId};

use crate::look::{FrameLook, Title};

/// What was skipped or simplified, counted per note (the converter's gaps, and record problems found).
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub notes: BTreeMap<String, u64>,
}

impl Report {
    /// Counts one more of `s`.
    pub fn note(&mut self, s: impl Into<String>) {
        *self.notes.entry(s.into()).or_default() += 1;
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (k, n) in &self.notes {
            writeln!(f, "  {n:>7}  {k}")?;
        }
        Ok(())
    }
}

/// The part every drawable shares: placed meshes ready for a frame ([`crate::Scene`]), and what the item asks of
/// the frame.
#[derive(Clone, Debug, Default)]
pub struct Drawable {
    /// The placed meshes, in draw order.
    pub items: Vec<DrawItem>,
    /// Items placed around the camera each frame (`Placement::CameraCentred`: sky domes): [`crate::Scene::of`]
    /// moves their translation to the eye. Indices into `items`. They are drawn in `Layer::Sky` (first, in their
    /// order).
    pub follow_camera: Vec<usize>,
    /// World bounds of the items not following the camera (min, max); None when nothing is drawn.
    pub bounds: Option<([f32; 3], [f32; 3])>,
    /// Triangles drawn.
    pub triangles: u64,
    /// The frame the item asks for under its look (a course: its car light, exposure, background; a car: none).
    pub frame: FrameLook,
    /// The look it was drawn with: its title (None: [`crate::PlainLook`]).
    pub title: Option<Title>,
    /// Items the adapter also built for another state (a braking car's lamps): [`crate::Scene::select`] draws them
    /// in that state.
    pub variants: Vec<ItemVariant>,
    /// Passes the look draws over items (reflections): decorators add them ([`crate::CarReflection`]).
    pub passes: Vec<Pass>,
    /// The title's draw program for the item (None: the record holds no drawing facts, the plain path):
    /// [`crate::Scene`] asks it for the frame's whole draw list after the decorators.
    pub program: Option<std::sync::Arc<dyn crate::program::Program>>,
    /// Items turned to the camera each frame (G3c: `Placement::SpriteYaw` / `SpriteScreen`): [`crate::Scene::of`]
    /// turns them.
    pub sprites: Vec<Sprite>,
    pub report: Report,
}

/// How a sprite turns to the camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpriteTurn {
    /// About its own up axis (trees, boards, crowds: the quad stays upright).
    Yaw,
    /// Facing the camera (lamp glows).
    Screen,
}

/// An item turned to the camera each frame: its place and its columns' lengths (the quad's size) stay, its quad
/// (x right, y up, facing +z) turns; a yaw sprite about its placement's y column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    /// The item in [`Drawable::items`].
    pub item: usize,
    pub turn: SpriteTurn,
}

/// A state an item can be drawn in besides its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemState {
    /// The car brakes: brake lamps lit (`Material::alt` swapped in; GT3's braking-only packets drawn and its
    /// unbraked lenses left out).
    Braking,
}

/// An item's mesh in another state (same vertices and transform, other materials).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemVariant {
    /// The item in [`Drawable::items`].
    pub item: usize,
    pub state: ItemState,
    pub mesh: MeshId,
}

/// What a pass draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PassKind {
    /// An environment reflection added over the item's reflective ranges (GT2's sphere maps).
    Reflection,
}

/// A pass over an item's ranges: a mesh with the item's vertices and only the ranges the pass covers, each with the
/// pass's material (the look's), drawn at the item's place and depth.
#[derive(Clone, Debug, PartialEq)]
pub struct Pass {
    /// The item in [`Drawable::items`].
    pub item: usize,
    pub kind: PassKind,
    pub mesh: MeshId,
    /// The pass's material as the look gave it (a decorator may draw it with another texture: another map).
    pub material: MaterialDesc,
    /// Its strength (the look's; a decorator multiplies its tint by it).
    pub strength: f32,
}

/// A level of detail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// Drawn below this distance, meters (None: the title's own rule decides).
    pub distance_m: Option<f32>,
    /// The title's own rule and its raw value, as the record holds them (GT2's cars: rule 1, the file's "max
    /// distance", drawn while `distance x LOD zoom < raw`).
    pub rule: u8,
    pub raw: i64,
}

/// A car's placed part.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The part's name in the source.
    pub name: String,
    /// Its level of detail (an index into [`DrawableCar::levels`]); None: every level.
    pub level: Option<u8>,
    /// Its item in [`Drawable::items`] (None: not drawn: another level, hidden, or a mesh that draws nothing).
    pub item: Option<usize>,
    /// Its mesh's bounds in the part's own frame, meters (min, max; None: not built, or no vertices).
    pub bounds: Option<([f32; 3], [f32; 3])>,
}

/// A paint.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub name: String,
    /// The game's paint code (empty when none).
    pub code: String,
    /// The variant that draws it ([`crate::CarOptions::variant`]).
    pub variant: u32,
}

/// A wheel.
#[derive(Clone, Debug, PartialEq)]
pub struct Wheel {
    /// 0 front left, 1 front right, 2 rear left, 3 rear right, more for more axles.
    pub place: u8,
    /// The center in the car frame, meters.
    pub centre: [f32; 3],
    /// The radius, meters (None: not stored).
    pub radius_m: Option<f32>,
    /// The parts that draw it: indices into [`DrawableCar::parts`] (the body set's parts).
    pub parts: Vec<u32>,
}

/// A lamp on the car.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// The lamp kind, in the title's numbering.
    pub kind: u8,
    /// Its position in the car frame, meters.
    pub position: [f32; 3],
}

/// A car ready to draw: the adapter's contract for a `Car` record.
#[derive(Clone, Debug, Default)]
pub struct DrawableCar {
    pub base: Drawable,
    /// The car's levels of detail.
    pub levels: Vec<Level>,
    /// The level drawn.
    pub level: u8,
    /// Every placed part of the drawn mesh set (body or night), drawn or not.
    pub parts: Vec<Part>,
    /// The paints.
    pub paints: Vec<Paint>,
    /// The paint drawn (an instance variant).
    pub variant: u32,
    /// The night mesh set is drawn.
    pub night: bool,
    pub wheels: Vec<Wheel>,
    pub lamps: Vec<Lamp>,
}

impl Drawable {
    /// A drawable of some of these items, each at a place of the caller's: `place(k)` gives item `k`'s transform,
    /// None leaves it out. The items keep their order; their braking variants, passes and draw program go with them
    /// (re-indexed), so decorators work on the result as on the whole. A race draws a car this way each frame: the
    /// level picked, the wheels at their poses.
    pub fn posed(&self, mut place: impl FnMut(usize) -> Option<engine_render::Mat4>) -> Drawable {
        let mut map = vec![None; self.items.len()];
        let mut items = Vec::new();
        for (k, it) in self.items.iter().enumerate() {
            if let Some(t) = place(k) {
                map[k] = Some(items.len());
                items.push(DrawItem { transform: t, ..*it });
            }
        }
        let follow_camera = self
            .follow_camera
            .iter()
            .filter_map(|&k| map.get(k).copied().flatten())
            .collect();
        let variants = self
            .variants
            .iter()
            .filter_map(|v| {
                map.get(v.item)
                    .copied()
                    .flatten()
                    .map(|item| ItemVariant { item, ..*v })
            })
            .collect();
        let passes = self
            .passes
            .iter()
            .filter_map(|p| {
                map.get(p.item)
                    .copied()
                    .flatten()
                    .map(|item| Pass { item, ..p.clone() })
            })
            .collect();
        let sprites = self
            .sprites
            .iter()
            .filter_map(|sp| map.get(sp.item).copied().flatten().map(|item| Sprite { item, ..*sp }))
            .collect();
        Drawable {
            items,
            follow_camera,
            sprites,
            bounds: None,
            triangles: 0,
            frame: self.frame,
            title: self.title,
            variants,
            passes,
            program: self.program.as_ref().map(|p| p.posed(&map)),
            report: Report::default(),
        }
    }
}

/// A resident group's items.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupItems {
    /// The group's name (GT2: sky, sprites, parallax, foliage).
    pub name: String,
    /// Its items in [`Drawable::items`].
    pub items: Vec<usize>,
}

/// A cell's items.
#[derive(Clone, Debug, PartialEq)]
pub struct CellItems {
    /// The cell's number.
    pub cell: u32,
    /// Where the cell runs along the route, meters (from, to).
    pub route_m: (f32, f32),
    /// Its items in [`Drawable::items`].
    pub items: Vec<usize>,
}

/// A course ready to draw: the adapter's contract for a `Course` record (its head and the cells drawn).
#[derive(Clone, Debug, Default)]
pub struct DrawableCourse {
    pub base: Drawable,
    /// The course's levels of detail.
    pub levels: Vec<Level>,
    /// The level drawn.
    pub level: u8,
    /// The resident groups drawn (sky, backdrop, sprites, foliage), in the record's order.
    pub resident: Vec<GroupItems>,
    /// The cells drawn, in order.
    pub cells: Vec<CellItems>,
    /// What the course's picture adds around its meshes (G3c: horizon, sky glow, flare, bloom).
    pub look: crate::CourseLook,
    /// The frame's draw rules for its items (G3c: section hides, LOD with its fade, curved sections near only).
    pub view: crate::CourseView,
    /// GT4's visibility lists, when drawn with `CourseOptions::lists`: each frame
    /// [`crate::CourseLists::hide`] the items the main view's list leaves out.
    pub lists: Option<crate::CourseLists>,
}
