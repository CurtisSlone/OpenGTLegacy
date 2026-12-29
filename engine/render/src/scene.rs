//! The data the renderer draws: images, materials, meshes, a camera, a light and a frame of placed meshes.

use crate::math::{self, Mat4};

/// A texture's id (from [`crate::Renderer::create_texture`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(pub(crate) u32);
/// A material's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaterialId(pub(crate) u32);
/// A mesh's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeshId(pub(crate) u32);
/// An offscreen target's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TargetId(pub(crate) u32);

macro_rules! raw_id {
    ($($t:ident),*) => {$(
        impl $t {
            /// The id from its number: for a [`crate::Renderer`] implemented outside this crate (a CPU rasterizer)
            /// and for test doubles. An id no renderer gave out is refused by the renderer's calls
            /// ([`crate::RenderError::Invalid`]).
            pub const fn from_raw(n: u32) -> Self {
                $t(n)
            }
            /// Its number.
            pub const fn raw(self) -> u32 {
                self.0
            }
        }
    )*};
}
raw_id!(TextureId, MaterialId, MeshId, TargetId);

/// An RGBA8 image, rows top to bottom.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Texture filtering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Filter {
    /// Nearest texel, no mips (PS1 texels).
    Nearest,
    /// Linear, with mips when the texture has them.
    Linear,
}

/// Texture wrap on one axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wrap {
    Clamp,
    Repeat,
    Mirror,
}

/// How a blended material combines with what is drawn (the PS1's four modes included).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendMode {
    /// `src * a + dst * (1 - a)`.
    Alpha,
    /// PS1 mode 0: `0.5 * src + 0.5 * dst`.
    Average,
    /// PS1 mode 1: `src + dst`.
    Add,
    /// PS1 mode 2: `dst - src`.
    Subtract,
    /// PS1 mode 3: `0.25 * src + dst`.
    AddQuarter,
    /// `min(src, dst)`.
    Darken,
    /// `src + dst * (1 - a)` (premultiplied alpha).
    Premultiplied,
    /// `src * a + dst` (GS additive).
    AddAlpha,
    /// `src * dst` (the color multiplies what is drawn; a shared shadow: a factor of 1 leaves the
    /// picture as it is, so overlapping shadows commute and need no order).
    Multiply,
}

/// How a material's alpha applies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMode {
    /// Every texel drawn, opaque.
    Opaque,
    /// Texels whose alpha is under the cutoff are not drawn; the rest opaque.
    Clip(f32),
    /// Blended. `stp`: the PS1 rule: texels of alpha 0 are not drawn, texels of full alpha are drawn opaque, and only
    /// the texels between (the STP bit, stored as half alpha) blend.
    Blend { mode: BlendMode, stp: bool },
}

/// How vertex colors apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VertexColorMode {
    /// Not used.
    Ignore,
    /// Multiplied in.
    Modulate,
    /// Multiplied in, times two (0.5 is neutral: PS1 and PS2 GS modulation).
    Double,
}

/// Face culling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cull {
    /// Both sides drawn.
    None,
    /// Back faces culled; counter-clockwise on screen is the front (clockwise for an item whose transform mirrors).
    BackCcw,
    /// Back faces culled; clockwise on screen is the front.
    BackCw,
}

/// Where a material's texture coordinates come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UvSource {
    /// The mesh's own.
    #[default]
    Mesh,
    /// A sphere map: from the normal in the camera's frame (x right, y up, turned toward the camera first),
    /// `u = 0.5 + 0.5 x`, `v = 0.5 - 0.5 y`. The mesh's own coordinates are not used.
    SphereMap,
}

/// How a material takes the frame's lights ([`Shading::model`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LightModel {
    /// Light 0 only: per channel `emission + ambient x La + diffuse x Ld x max(N . L, 0)`.
    #[default]
    Plain,
    /// The specular model: every light of the
    /// frame, per channel `lsum = emission + ambient x La + sum_k diffuse x Ld_k x max(N . L_k, 0) + specular x
    /// Ls_k x max(N . H_k, 0)^power`, `H_k` halfway between `L_k` and the infinite viewer (the camera's back axis),
    /// clamped to `0..`[`SPECULAR_TOP`] (`0..`[`SPECULAR_TOP_PLAIN`] without own terms), raised to the frame
    /// light's [`Light::floor`] when the material takes the floor ([`Shading::floor`]); `c x mix(1, lsum, wv)` with
    /// `wv` the vertex color's whiteness (`clamp((min(r, g, b) - 0.98) / 0.02, 0, 1)` on the vertex color as the
    /// material's mode applies it): a baked vertex color is the light and is not lit again. Drawn off the frame's
    /// exposure (the light is what shows), so the frame light is in exposed units (divided by
    /// the exposure) and so is the floor; the emission is not.
    Specular,
    /// A reflection pass (unlit): the map times the item's
    /// tint times a Schlick weight `clamp(f / f_m, 1, 1.6)`, `f = f0 + (1 - f0)(1 - N . V)^5`, `f_m = f0 + (1 -
    /// f0) / 32`; with a `knee`, the paint under it (the material's light-mask texture sampled at the mesh's own
    /// coordinates, times the vertex color by `paint`'s rule) and the reflection go through the knee and only what
    /// the knee adds is drawn (additively): on bright paint the reflection is cut and the sum eased under the
    /// knee's ceiling.
    Reflection {
        f0: f32,
        knee: Option<Knee>,
        paint: VertexColorMode,
    },
}

/// The specular model's clamp with own terms (255 at a scale of 128). A constant of the
/// shader.
pub const SPECULAR_TOP: f32 = 255.0 / 128.0;
/// The specular model's clamp without own terms (0..2). A constant of the shader.
pub const SPECULAR_TOP_PLAIN: f32 = 2.0;

/// A paint knee under a reflection pass ([`LightModel::Reflection`]; the caller's values): the paint luma ramp
/// over which it starts, the shoulder's start, its ceiling and the reflection's cut on bright paint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knee {
    pub ramp: (f32, f32),
    pub shoulder: f32,
    pub ceiling: f32,
    pub cut: f32,
}

/// The highlight limit's cap on the specular model's specular ([`DrawItem::highlight`]): each
/// channel's specular sum at most this share of the rest of the light sum (ambient, emission and diffuse), so a hot
/// spot sits at most this far over the surface's own light whatever a material's specular term and exponent.
pub const SPEC_SHARE: f32 = 0.25;

/// The highlight limit of an item that asks for it ([`DrawItem::highlight`]): the coat added over the paint,
/// cut by `cut` over bright paint (`ramp` on the paint's luma: a clear coat over white adds less), then every
/// channel of the sum eased from `shoulder` toward `ceiling` (an exponential shoulder, its tangent 1 at its
/// start): whatever the paint, the coat and the light, nothing passes the ceiling and nothing clips. Set so a
/// white reference surface's lit top reads white (about 215-235 luma), not blown out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub ramp: (f32, f32),
    pub cut: f32,
    pub shoulder: f32,
    pub ceiling: f32,
}

pub const LIMIT: Limit = Limit {
    ramp: (0.50, 0.66),
    cut: 0.4,
    shoulder: 0.66,
    ceiling: 0.92,
};

/// A lit material's own terms and its light model. [`LightModel::Plain`] reads ambient, diffuse and emission;
/// [`LightModel::Specular`] all of them when `terms`, else none (`La + sum Ld max(N . L, 0)`, no specular).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shading {
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub emission: [f32; 3],
    /// Multiplies each light's specular color (the specular model).
    pub specular: [f32; 3],
    /// The specular exponent (the specular model).
    pub power: f32,
    /// The terms above are the material's own (false: the specular model without terms).
    pub terms: bool,
    pub model: LightModel,
}

impl Default for Shading {
    /// The plain model with neutral terms (ambient and diffuse 1, nothing else).
    fn default() -> Self {
        Shading {
            ambient: [1.0; 3],
            diffuse: [1.0; 3],
            emission: [0.0; 3],
            specular: [0.0; 3],
            power: 0.0,
            terms: true,
            model: LightModel::Plain,
        }
    }
}

impl Shading {
    /// The plain model with own ambient, diffuse and emission terms.
    pub fn plain(ambient: [f32; 3], diffuse: [f32; 3], emission: [f32; 3]) -> Shading {
        Shading {
            ambient,
            diffuse,
            emission,
            ..Shading::default()
        }
    }

    /// The specular model without own terms.
    pub fn specular() -> Shading {
        Shading {
            terms: false,
            model: LightModel::Specular,
            ..Shading::default()
        }
    }

    /// The specular model with own terms (a fixed-function material: Ma, Md, Ms, Me and the exponent).
    pub fn specular_terms(
        ambient: [f32; 3],
        diffuse: [f32; 3],
        specular: [f32; 3],
        emission: [f32; 3],
        power: f32,
    ) -> Shading {
        Shading {
            ambient,
            diffuse,
            emission,
            specular,
            power,
            terms: true,
            model: LightModel::Specular,
        }
    }

    /// A reflection pass's weight ([`LightModel::Reflection`]); `paint`: the vertex color rule of the material
    /// under it.
    pub fn reflection(f0: f32, knee: Option<Knee>, paint: VertexColorMode) -> Shading {
        Shading {
            model: LightModel::Reflection { f0, knee, paint },
            ..Shading::default()
        }
    }

    /// Whether the specular model raises this material's sum to the light's floor: always without own terms, with them
    /// when an ambient term is above 0.
    pub fn floor(&self) -> bool {
        !self.terms || self.ambient.iter().any(|a| *a > 0.0)
    }
}

/// A material's own light, beyond the frame's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OwnLight {
    /// A lit material takes this light instead of the frame's, on its vertex normals as stored (not turned toward
    /// the camera: a vertex is lit once, whichever side is seen). None: the frame's.
    pub light: Option<Light>,
    /// Each channel of the lit sum at most this. None: no ceiling.
    pub light_max: Option<f32>,
}

/// A material.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialDesc {
    /// The texture (None: untextured, the base color alone).
    pub texture: Option<TextureId>,
    /// Multiplies the texture (RGBA).
    pub base_color: [f32; 4],
    pub filter: Filter,
    /// Wrap per axis (u, v).
    pub wrap: [Wrap; 2],
    pub alpha: AlphaMode,
    pub vertex_color: VertexColorMode,
    pub cull: Cull,
    /// Depth writes forced on or off (None: on for opaque and clipped, off for blended).
    pub depth_write: Option<bool>,
    /// Lit by the frame's light (false: drawn as its colors say, for pre-lit and self-lit surfaces).
    pub lit: bool,
    /// The lit terms and light model (None: the plain model, ambient and diffuse 1, no emission). Used only when
    /// `lit`, except a [`LightModel::Reflection`] pass's weight (unlit).
    pub shading: Option<Shading>,
    /// Where the texture coordinates come from.
    pub uv: UvSource,
    /// The material's own light and ceiling (None: the frame's light, no ceiling).
    pub own_light: Option<OwnLight>,
    /// A light mask, sampled at the texture's coordinates with its sampler: its red channel is how far an item's
    /// [`LightRow`] moves the texel. None: the material ignores light rows.
    pub light_mask: Option<TextureId>,
    /// The draw layer (the renderer's own draw order): opaque and clipped draws go
    /// in passes by layer, lower first, and blended draws of one depth by layer; layer k draws k depth-bias steps
    /// ([`LAYER_BIAS_CONSTANT`], [`LAYER_BIAS_SLOPE`]) nearer the camera (negative: farther). So a decal laid onto
    /// its surface at a higher layer always shows over it and still loses to anything in front of it by more than
    /// a step. 0 = the base; clamped to +-[`MAX_LAYER`].
    pub layer: i8,
    /// A blended decal lying on the ground (baked shadows, road paint): on a [`DrawItem::ground`] item it draws
    /// right after the ground's opaque draws, before every other
    /// item, so what stands on the ground (a car's wheels) covers it. False, or on another item: blended as usual.
    pub ground: bool,
}

/// The highest draw layer (and minus it the lowest) a material takes ([`MaterialDesc::layer`]).
pub const MAX_LAYER: i8 = 16;
/// One draw-layer step of constant depth bias, in the depth format's units (reversed Z: + is nearer):
/// enough for exactly coplanar faces; about 0.06 mm at 10 m, under 1 mm at
/// 100 m.
pub const LAYER_BIAS_CONSTANT: i32 = 64;
/// One draw-layer step of slope-scaled depth bias (per unit of the face's depth slope).
pub const LAYER_BIAS_SLOPE: f32 = 2.0;

impl Default for MaterialDesc {
    fn default() -> Self {
        MaterialDesc {
            texture: None,
            base_color: [1.0; 4],
            filter: Filter::Linear,
            wrap: [Wrap::Repeat; 2],
            alpha: AlphaMode::Opaque,
            vertex_color: VertexColorMode::Modulate,
            cull: Cull::None,
            depth_write: None,
            lit: true,
            shading: None,
            uv: UvSource::Mesh,
            own_light: None,
            light_mask: None,
            layer: 0,
            ground: false,
        }
    }
}

/// A vertex. A zero normal means "none": the light then uses the face's own normal.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [u8; 4],
}

/// A range of a mesh's triangle list drawn with one material.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub first: u32,
    pub count: u32,
    pub material: MaterialId,
}

/// A mesh: vertices, a triangle list and its material ranges.
#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub ranges: Vec<Range>,
}

/// Which part of the frame an item draws in. Layers draw in this order, each whole (its opaque and blended ranges)
/// before the next, whatever order the items, meshes or materials were created or listed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    /// Drawn first, in item order and each mesh's range order (no sorting), then the depth is cleared: sky domes
    /// and other backgrounds around the camera, which everything after them covers.
    Sky,
    /// Drawn next, in item order and each mesh's range order (no sorting), then the depth is cleared: distant
    /// scenery in world coordinates (GT3's and GT4's course backdrop), which covers the sky and which the scene
    /// always covers.
    Backdrop,
    /// The scene: opaque ranges, then blended ranges far to near.
    #[default]
    Scene,
}

/// A palette light row: a masked texel moves toward `color` by `factor` (0 unchanged, 1 all the way) before the
/// vertex color, the light and the tint: `t + (color - t) x factor x mask` (a PS1 GTE INTPL at full precision).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightRow {
    pub color: [f32; 3],
    pub factor: f32,
}

/// A mesh placed in the frame.
#[derive(Clone, Copy, Debug)]
pub struct DrawItem {
    pub mesh: MeshId,
    /// Local to world.
    pub transform: Mat4,
    /// Multiplies the color (RGBA).
    pub tint: [f32; 4],
    /// The part of the frame it draws in.
    pub layer: Layer,
    /// Every range of the mesh drawn with this material instead of its own (None: the mesh's own). A pass over a
    /// mesh with other settings: a reflection with another map, a highlight.
    pub material: Option<MaterialId>,
    /// The light row for its masked materials (None: unchanged).
    pub light_row: Option<LightRow>,
    /// A screen-door fade (LOD fade): the share of the item's pixels drawn, by an 8 x 8 ordered pattern fixed
    /// to the picture: `c` in (0, 1] keeps the pixels whose threshold is under `c`, `-c` the others, so a level
    /// fading in at `c` and the one going out at `-c` cover each pixel once. 1: every pixel (no fade); 0: not drawn
    /// (hidden; the item keeps its index).
    pub door: f32,
    /// How much the picture's night lamps light the item (`PictureLook::lamps`; 0: not lit by them).
    pub lamp: f32,
    /// The item's lit materials go through the one highlight limit ([`SPEC_SHARE`] on the
    /// specular model's specular, then [`LIMIT`] on the color as shown with the coat added, `lightmodel::limit`).
    /// False:
    /// as before.
    pub highlight: bool,
    /// The shared coat's strength on the item's lit materials ([`crate::probe`]; 0: no coat). A coated item
    /// is left out of the live cube's faces.
    pub coat: f32,
    /// How much of the frame's live cube the coat reads (0: the sky probe stands in for it;
    /// [`crate::probe::cube_read`]).
    pub coat_cube: f32,
    /// The ground (a course's model): its opaque draws come first in the scene, then its [`MaterialDesc::ground`]
    /// decals, then everything else.
    pub ground: bool,
}

impl DrawItem {
    /// `mesh` placed by `transform`: no tint, in the scene layer, with its own materials and no light row.
    pub fn new(mesh: MeshId, transform: Mat4) -> DrawItem {
        DrawItem {
            mesh,
            transform,
            tint: [1.0; 4],
            layer: Layer::Scene,
            material: None,
            light_row: None,
            door: 1.0,
            lamp: 0.0,
            highlight: false,
            coat: 0.0,
            coat_cube: 0.0,
            ground: false,
        }
    }
}

/// A perspective camera, right-handed.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    /// Vertical field of view, radians.
    pub fov_y: f32,
    /// The near plane's distance (the far plane is at infinity).
    pub near: f32,
    /// Where the picture's center looks, off the line from the eye to the target, as tangents (x right, y up):
    /// an off-center lens (GT2's race lens has its principal point off the screen's center). `[0, 0]`: centered.
    pub center: [f32; 2],
    /// The horizontal scale against square pixels (GT2's race lens squeezes x by its two focal lengths' ratio);
    /// 1: square pixels.
    pub x_scale: f32,
}

impl Camera {
    /// The view matrix.
    pub fn view(&self) -> Mat4 {
        math::look_at(self.eye, self.target, self.up)
    }

    /// The projection for a target of `aspect` = width / height (reversed depth: 1 near, 0 at infinity).
    pub fn projection(&self, aspect: f32) -> Mat4 {
        let mut m = math::perspective_reversed(self.fov_y, aspect.max(1e-6), self.near.max(1e-6));
        // x_ndc = m00 (x / d - cx), y_ndc = m11 (y / d - cy), d = -z the depth
        let xs = if self.x_scale.is_finite() && self.x_scale > 0.0 {
            self.x_scale
        } else {
            1.0
        };
        m[0][0] *= xs;
        m[2][0] = m[0][0] * self.center[0];
        m[2][1] = m[1][1] * self.center[1];
        m
    }
}

/// A directional light beyond the first ([`Light::more`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DirLight {
    /// Toward the light (world space; normalized by the renderer).
    pub toward: [f32; 3],
    pub color: [f32; 3],
    pub specular: [f32; 3],
}

/// The frame's light: a directional light and an ambient term, which every lit material takes; the specular
/// model ([`LightModel::Specular`]) also takes up to three more lights, each light's specular color and the floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Toward the light (world space; normalized by the renderer).
    pub toward: [f32; 3],
    pub color: [f32; 3],
    pub ambient: [f32; 3],
    /// The first light's specular color (the specular model).
    pub specular: [f32; 3],
    /// Lights 2 to 4 (the specular model).
    pub more: [Option<DirLight>; 3],
    /// The least light sum of the specular model (0: none).
    pub floor: f32,
}

impl Light {
    /// A light with no specular, no more lights and no floor.
    pub const fn new(toward: [f32; 3], color: [f32; 3], ambient: [f32; 3]) -> Light {
        Light {
            toward,
            color,
            ambient,
            specular: [0.0; 3],
            more: [None; 3],
            floor: 0.0,
        }
    }

    /// Every directional light: the first, then the others.
    pub fn lights(&self) -> impl Iterator<Item = DirLight> + '_ {
        std::iter::once(DirLight {
            toward: self.toward,
            color: self.color,
            specular: self.specular,
        })
        .chain(self.more.iter().flatten().copied())
    }

    /// Every color term (ambient, colors, speculars, floor) times `k` (a palette row's level, an exposure).
    pub fn scaled(&self, k: f32) -> Light {
        let m = |c: [f32; 3]| c.map(|x| x * k);
        Light {
            toward: self.toward,
            color: m(self.color),
            ambient: m(self.ambient),
            specular: m(self.specular),
            more: self.more.map(|l| {
                l.map(|l| DirLight {
                    toward: l.toward,
                    color: m(l.color),
                    specular: m(l.specular),
                })
            }),
            floor: self.floor * k,
        }
    }
}

impl Default for Light {
    fn default() -> Self {
        Light::new([0.4, 1.0, 0.6], [0.55, 0.55, 0.55], [0.6, 0.6, 0.6])
    }
}

impl Frame<'static> {
    /// A frame with no items: the target cleared to `clear` and nothing else.
    pub fn empty(clear: [f32; 4]) -> Frame<'static> {
        Frame {
            camera: Camera {
                eye: [0.0, 0.0, 1.0],
                target: [0.0; 3],
                up: [0.0, 1.0, 0.0],
                fov_y: 1.0,
                near: 0.1,
                center: [0.0, 0.0],
                x_scale: 1.0,
            },
            light: Light::default(),
            exposure: 1.0,
            clear,
            items: &[],
            env: None,
        }
    }
}

/// What to draw in one picture.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    pub camera: Camera,
    pub light: Light,
    /// Multiplies every drawn color (RGB) at the end of its shading, lit or not; 1.0 leaves the colors as shaded.
    /// The clear color is not scaled. Blending is linear in the scale, so this equals scaling the finished frame,
    /// except that each write clamps at 1.0 after the scale.
    pub exposure: f32,
    /// The background (RGBA).
    pub clear: [f32; 4],
    pub items: &'a [DrawItem],
    /// What the coated items reflect (a sky probe, a live cube around a point; None: nothing).
    pub env: Option<crate::probe::ReflectionEnv>,
}
