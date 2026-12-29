//! The common renderer: one drawing layer that the game and the tools draw through.
//!
//! Title-neutral and OVol-free. Callers hand it plain data: RGBA8 images, meshes (positions, normals, texture
//! coordinates, vertex colors, a triangle list split into material ranges), materials (texture, base color, sampler,
//! alpha mode with the PS1 blend modes, vertex color rule, sides, light) and a frame (camera, light, exposure, placed
//! meshes, each in a layer).
//! Converting a title's records into this data is the caller's job (`draw` for OVol records).
//!
//! Drawing goes through one interface, [`Renderer`]. Today it has one implementation, [`WgpuRenderer`], which runs
//! on hardware adapters and on wgpu's software adapters (lavapipe / llvmpipe on Linux, WARP on Windows); see
//! [`AdapterChoice`]. An own CPU rasterizer can be added later as a second implementation of the same trait.
//!
//! Order: the [`Layer::Sky`] items first, then the [`Layer::Backdrop`] items, each in item order and each mesh's range
//! order and each followed by a depth clear;
//! then the scene's passes: opaque and alpha-clipped ranges (depth written), then blended ranges sorted far to near
//! (depth tested; written only when the material forces it). A PS1 blend with the STP rule draws twice: its opaque
//! texels in the first pass, its STP texels blended in the second. The backdrop's order is the items' order, never
//! the order materials were created in; the scene's opaque draws are grouped by material (creation order), which
//! the depth test makes moot for materials that write depth. Every drawn color is multiplied by the frame's
//! `exposure` (a title that scales its whole frame, GT4; 1.0 otherwise).

// (the tests' shared helper, `tests/common`, names the crate from outside)
#[cfg(test)]
extern crate self as engine_render;

mod deferred;
mod error;
pub mod frame_stats;
pub mod lightmodel;
pub mod load_stats;
mod look;
mod math;
mod mipchain;
mod overlay;
pub mod probe;
mod quality;
mod scene;
mod ui;
mod wgpu_backend;

pub use deferred::Deferred;
pub use error::RenderError;
pub use look::{
    Bloom, Flare, Horizon, Lamp, Lamps, MAX_LAMPS, PictureLook, STANDARD_LINES, SkyGlow, picture_scale,
};
pub use math::{Mat4, mat4_identity, mat4_mirrors, mat4_mul, mat4_transform_point};
pub use overlay::{Overlay, Quad2d};
pub use probe::{LiveCube, ReflectionEnv, SkyProbe};
pub use quality::Quality;
pub use scene::{
    AlphaMode, BlendMode, Camera, Cull, DirLight, DrawItem, Filter, Frame, Image, Knee, LAYER_BIAS_CONSTANT,
    LAYER_BIAS_SLOPE, LIMIT, Layer, Light, LightModel, LightRow, Limit, MAX_LAYER, MaterialDesc, MaterialId, MeshData,
    MeshId, OwnLight, Range, SPEC_SHARE, SPECULAR_TOP, SPECULAR_TOP_PLAIN, Shading, TargetId, TextureId, UvSource,
    Vertex, VertexColorMode, Wrap,
};
pub use ui::{UiMesh, UiVertex};
pub use mipchain::mip_chain;
pub use wgpu_backend::{
    AdapterChoice, Backend, FRAME_LATENCY, GpuOptions, OpenStage, OptionWords, Present, WgpuRenderer, WindowImage,
    WindowSurface,
};
pub use wgpu_backend::{Measured, Timed, set_error_log};

/// How many textures, materials and meshes a renderer holds at one moment ([`Renderer::resource_mark`]): a point to
/// clear back to with [`Renderer::clear_resources_to`]. For an app that lends its renderer to another part (the game
/// hosting a tool screen): the lender's resources made before the mark stay valid while the borrower clears its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResourceMark {
    pub textures: u32,
    pub materials: u32,
    pub meshes: u32,
}

impl ResourceMark {
    /// No resources: clearing back to it is a full [`Renderer::clear_resources`].
    pub fn is_empty(&self) -> bool {
        *self == ResourceMark::default()
    }
}

/// What the renderer runs on, for logs and test output.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    /// The adapter's name (`llvmpipe (LLVM 19.1.1, 256 bits)`, `Microsoft Direct3D12 (...)`).
    pub name: String,
    /// The API (`Vulkan`, `Dx12`, `Metal`, `Gl`, or `Cpu` for an own rasterizer).
    pub backend: String,
    /// True when the adapter is a software one (it renders on the CPU).
    pub software: bool,
    /// The driver and its version, as the adapter reports them.
    pub driver: String,
}

/// The drawing interface. Everything a frontend draws goes through these calls; resources are created once and
/// named by small ids. Implementations: [`WgpuRenderer`] (hardware and software adapters). Every call returns an
/// error, never panics, on bad input or a device problem.
pub trait Renderer {
    /// The device this renderer draws on.
    fn info(&self) -> DeviceInfo;
    /// How much of a race's picture is drawn. The default: all of it.
    fn quality(&self) -> Quality {
        Quality::High
    }
    /// A texture from an RGBA8 image (rows top to bottom); `mips` builds a mip chain (used by linear filters).
    fn create_texture(&mut self, image: &Image, mips: bool) -> Result<TextureId, RenderError>;
    /// A texture from its whole mip chain made beforehand ([`mip_chain`]: a worker thread made it, so the draw thread
    /// only uploads). One level is a texture without mips. The default: the first level with `mips` (the chain
    /// made again here).
    fn create_texture_levels(&mut self, levels: &[Image]) -> Result<TextureId, RenderError> {
        match levels.first() {
            Some(first) => self.create_texture(first, levels.len() > 1),
            None => Err(RenderError::Invalid("texture: no levels".into())),
        }
    }
    /// A material (its texture must exist).
    fn create_material(&mut self, material: &MaterialDesc) -> Result<MaterialId, RenderError>;
    /// A mesh (its ranges' materials must exist; indices in range; counts a multiple of 3).
    fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshId, RenderError>;
    /// Drop every texture, material and mesh (targets stay). Ids given before are invalid afterwards.
    fn clear_resources(&mut self);
    /// How many textures, materials and meshes exist now. The default: none (a renderer without marks).
    fn resource_mark(&self) -> ResourceMark {
        ResourceMark::default()
    }
    /// Drop the textures, materials and meshes made after `mark` (targets stay): ids made before the mark stay
    /// valid, ids made after it are invalid afterwards. A mark past what exists drops nothing of that kind. The
    /// default: an empty mark is a full [`Renderer::clear_resources`], any other is an error (not supported).
    fn clear_resources_to(&mut self, mark: ResourceMark) -> Result<(), RenderError> {
        if mark.is_empty() {
            self.clear_resources();
            Ok(())
        } else {
            Err(RenderError::Invalid(
                "clear_resources_to: not supported by this renderer".into(),
            ))
        }
    }
    /// An offscreen color + depth target of `width` x `height` pixels.
    fn create_target(&mut self, width: u32, height: u32) -> Result<TargetId, RenderError>;
    /// Draw `frame` into the target (cleared first).
    fn render(&mut self, target: TargetId, frame: &Frame<'_>) -> Result<(), RenderError>;
    /// Draw `frame` into the target with `look` around it: drawn at the look's scale in float with the horizon
    /// fills, the sky glow, bloom, the lens flare and the dither, then the CRT (the last stage) at the target's size.
    /// The default: [`Renderer::render`] (a renderer without the picture's passes).
    fn render_look(&mut self, target: TargetId, frame: &Frame<'_>, look: &PictureLook) -> Result<(), RenderError> {
        let _ = look;
        self.render(target, frame)
    }
    /// Draw a 2D overlay over what the target holds (not cleared): screen-space quads with the PS1's 2D rules
    /// (`Overlay`). Over a target a frame was rendered into, or alone over a cleared one.
    fn render_overlay(&mut self, target: TargetId, overlay: &Overlay<'_>) -> Result<(), RenderError>;
    /// The target's pixels: RGBA8, rows top to bottom, alpha 255.
    fn read_rgba(&mut self, target: TargetId) -> Result<Vec<u8>, RenderError>;
    /// A texture that reads the target's color (RGBA8, rows top to bottom): for drawing a 3D picture rendered
    /// offscreen into a 2D overlay (or a material) without reading it back. It is the target itself, not a copy:
    /// each draw that uses it sees what the target holds when that draw runs, so render into the target first,
    /// then draw with the texture (never both in one call). Its alpha is the clear color's everywhere: no mesh pass
    /// writes alpha (a texel's alpha is a clip key, a blend weight or, in GT3 / GT4 data, a reflection weight, not
    /// coverage). The 2D overlay drops texels of alpha under 0.25, so clear to alpha 1 for an opaque picture.
    /// Invalid after `clear_resources`, like every texture; the target stays. One texture a target: asked again, the
    /// same ID comes back (after a resize reading the new picture).
    fn target_texture(&mut self, target: TargetId) -> Result<TextureId, RenderError>;
    /// Writes `image` into texture `texture` at (`x`, `y`), its first level (a tool UI's font atlas growing). An
    /// error for a target's texture or a rectangle past the texture. The default: not supported.
    fn update_texture(&mut self, texture: TextureId, x: u32, y: u32, image: &Image) -> Result<(), RenderError> {
        let _ = (texture, x, y, image);
        Err(RenderError::Invalid(
            "update_texture: not supported by this renderer".into(),
        ))
    }
    /// Gives target `target` a new size (its pixels are lost; a texture taken from it before keeps the old picture
    /// until `target_texture` is taken again). For a view that follows a window's size without a target per size. The
    /// default: not supported.
    fn resize_target(&mut self, target: TargetId, width: u32, height: u32) -> Result<(), RenderError> {
        let _ = (target, width, height);
        Err(RenderError::Invalid(
            "resize_target: not supported by this renderer".into(),
        ))
    }
    /// Draws tool UI meshes over what the target holds (not cleared): [`UiMesh`]'s rules (the tools: the Showroom's
    /// and the CourseRunner's panels). The default: not supported.
    fn render_ui(&mut self, target: TargetId, meshes: &[UiMesh]) -> Result<(), RenderError> {
        let _ = (target, meshes);
        Err(RenderError::Invalid("render_ui: not supported by this renderer".into()))
    }
}
