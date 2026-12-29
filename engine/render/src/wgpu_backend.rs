//! The wgpu implementation of [`Renderer`]: one device with its resources and targets. Its jobs are in the
//! modules below: the device (`wgpu_device.rs`: adapter choice, hardware first, software fallback, or forced),
//! the resources (`wgpu_resources.rs`), the pipelines (`wgpu_pipeline.rs`), the mesh pass and its draw order
//! (`wgpu_draw.rs`: the sky layer in item order, a depth clear, the backdrop layer in item order, a depth clear,
//! then the scene's passes, opaque, then blended far to near), the passes around it (`wgpu_passes.rs`) and the
//! window (`wgpu_window.rs`).

use std::collections::HashMap;

use crate::overlay::Overlay;
use crate::scene::{
    Filter, Frame, Image, MaterialDesc, MaterialId, MeshData, MeshId, TargetId, TextureId, Wrap,
};
use crate::ui::UiMesh;
use crate::{DeviceInfo, Quality, RenderError, Renderer};

#[path = "wgpu_crt.rs"]
mod crt;
#[path = "wgpu_cube.rs"]
mod cube;
use cube::CubeState;
#[path = "wgpu_device.rs"]
mod device;
pub use device::{AdapterChoice, Backend, FRAME_LATENCY, GpuOptions, OpenStage, OptionWords, set_error_log};
use device::{Gpu, Scopes, offscreen_instance, open_gpu};
#[path = "wgpu_draw.rs"]
mod draw;
use draw::{FrameU, ITEM_SIZE};
#[path = "wgpu_measure.rs"]
mod measure;
pub use measure::{Measured, Timed};
#[path = "wgpu_mips.rs"]
mod mips;
#[path = "wgpu_passes.rs"]
mod passes;
#[path = "wgpu_pcache.rs"]
mod pcache;
#[path = "wgpu_pipeline.rs"]
mod pipeline;
use pipeline::{PipeKey, blend_state};
#[path = "wgpu_post.rs"]
mod post;
#[path = "wgpu_resources.rs"]
mod resources;
use resources::{GpuMesh, Mat, MaterialU, Target};
#[path = "wgpu_screen.rs"]
mod screen;
#[path = "wgpu_shot.rs"]
mod shot;
#[path = "wgpu_twod.rs"]
mod twod;
#[path = "wgpu_ui.rs"]
mod ui;
#[path = "wgpu_window.rs"]
mod window;
pub use window::{Present, WindowImage, WindowSurface};

const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// The wgpu renderer: one device, its resources and targets.
pub struct WgpuRenderer {
    gpu: Gpu,
    shader: wgpu::ShaderModule,
    item_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<PipeKey, wgpu::RenderPipeline>,
    /// Per target format, how many of `materials` have their pipelines made ([`WgpuRenderer::warm_pipelines`]).
    warmed: HashMap<wgpu::TextureFormat, usize>,
    /// The warm-up is on ([`GpuOptions::warm_pipelines`]).
    warm: bool,
    samplers: HashMap<(Filter, Wrap, Wrap), wgpu::Sampler>,
    white: wgpu::TextureView,
    textures: Vec<wgpu::TextureView>,
    /// The texture that reads each target (`target_texture`).
    target_textures: HashMap<u32, u32>,
    materials: Vec<Mat>,
    meshes: Vec<GpuMesh>,
    targets: Vec<Target>,
    frame_buf: wgpu::Buffer,
    frame_layout: wgpu::BindGroupLayout,
    frame_group: wgpu::BindGroup,
    /// A black texel (the coat's maps when a frame has none) and the maps' sampler (linear, clamped).
    black: wgpu::TextureView,
    env_sampler: wgpu::Sampler,
    /// The live cubes' faces and turns, by slot, each made at the first frame that asks for it.
    cubes: Vec<Option<CubeState>>,
    item_buf: wgpu::Buffer,
    item_group: wgpu::BindGroup,
    item_capacity: u64,
    /// Bytes written to the queue since the last submit: staging memory the device keeps until a submit.
    pending_upload: usize,
    /// The 2D overlay's objects, made at its first use.
    twod: Option<twod::TwoD>,
    /// The tool UI's objects, made at its first use.
    ui: Option<ui::UiGpu>,
    /// The GPU mip pass, made at the first mipped texture (None inside: it could not be made, the CPU chain is used).
    mipgen: Option<Option<mips::MipGen>>,
    /// The picture passes' objects, made at the first picture with a look.
    post: Option<post::Post>,
    /// Each target's picture resources (internal picture, bloom, flare state, CRT tube).
    looks: post::Looks,
    /// The CRT's passes failed once on this device (a driver that refuses its kernels): the box average from then on.
    crt_failed: bool,
    /// No CRT at all, neither the screen's nor a look's ([`WgpuRenderer::set_crt`]).
    crt_off: bool,
    /// How much of a race's picture is drawn ([`WgpuRenderer::set_quality`]).
    quality: Quality,
    /// The screen CRT: one tube over every window frame (None: off, each look keeps its own CRT stage).
    screen: Option<screen::ScreenCrt>,
}

impl WgpuRenderer {
    /// A renderer for offscreen drawing.
    pub fn new(opts: &GpuOptions) -> Result<WgpuRenderer, RenderError> {
        let instance = offscreen_instance(opts.backend)?;
        let gpu = open_gpu(opts, opts.backend.backends(), &instance, None, &mut |_| ())?;
        Ok(Self::with_gpu(gpu, opts))
    }

    /// Whether the graphics card was lost: nothing more can be drawn.
    pub fn is_lost(&self) -> bool {
        self.gpu.is_lost()
    }

    fn with_gpu(gpu: Gpu, opts: &GpuOptions) -> WgpuRenderer {
        let d = &gpu.device;
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("mesh.wgsl").into()),
        });
        let uniform = |binding, visibility, dynamic, size: u64| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: dynamic,
                min_binding_size: wgpu::BufferSize::new(size),
            },
            count: None,
        };
        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let env_texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let frame_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[
                uniform(0, vf, false, size_of::<FrameU>() as u64),
                env_texture(1),
                env_texture(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let item_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("item"),
            entries: &[uniform(
                0,
                wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                true,
                ITEM_SIZE,
            )],
        });
        let material_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &[
                uniform(0, wgpu::ShaderStages::FRAGMENT, false, size_of::<MaterialU>() as u64),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[Some(&frame_layout), Some(&item_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let frame_buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: size_of::<FrameU>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (item_buf, item_group) = Self::item_buffer(d, &item_layout, 64);
        let white = Self::upload(
            &gpu,
            &Image {
                width: 1,
                height: 1,
                rgba: vec![255; 4],
            },
            false,
        );
        let black = Self::upload(
            &gpu,
            &Image {
                width: 1,
                height: 1,
                rgba: vec![0, 0, 0, 255],
            },
            false,
        );
        let d = &gpu.device;
        let env_sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("coat maps"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let frame_group = Self::frame_group_of(d, &frame_layout, &frame_buf, &black, &black, &env_sampler);
        WgpuRenderer {
            gpu,
            shader,
            item_layout,
            material_layout,
            pipeline_layout,
            pipelines: HashMap::new(),
            warmed: HashMap::new(),
            warm: opts.warm_pipelines,
            samplers: HashMap::new(),
            white,
            textures: Vec::new(),
            target_textures: HashMap::new(),
            materials: Vec::new(),
            meshes: Vec::new(),
            targets: Vec::new(),
            frame_buf,
            frame_layout,
            frame_group,
            black,
            env_sampler,
            cubes: Vec::new(),
            item_buf,
            item_group,
            item_capacity: 64,
            pending_upload: 0,
            twod: None,
            ui: None,
            mipgen: None,
            post: None,
            looks: post::Looks::new(),
            crt_failed: false,
            crt_off: false,
            quality: Quality::High,
            screen: None,
        }
    }

    /// Writes the driver's pipeline cache to its file (`GpuOptions::pipeline_cache`): the bytes written, None when
    /// there is no cache (no file named, a backend without one) or the write failed. At a quiet point (after a race
    /// picture's first frame, at exit).
    pub fn save_pipeline_cache(&self) -> Option<usize> {
        self.gpu.pcache.as_ref()?.save()
    }

    /// Whether a pipeline cache is in use, for the log.
    pub fn pipeline_cache_in_use(&self) -> bool {
        self.gpu.pcache.is_some()
    }

    /// Errors wgpu reported outside the calls' own checks since the last call (normally none).
    fn take_stray(&self) -> Result<(), RenderError> {
        let mut v = self
            .gpu
            .stray
            .lock()
            .map_err(|_| RenderError::Gpu("error log poisoned".into()))?;
        if v.is_empty() {
            Ok(())
        } else {
            let s = v.join("; ");
            v.clear();
            Err(RenderError::Gpu(s))
        }
    }

    /// Run `f` inside a validation and out-of-memory error scope: a wgpu error becomes an `Err`.
    fn scoped<T>(&self, what: &str, f: impl FnOnce(&Self) -> T) -> Result<T, RenderError> {
        let scopes = Scopes::push(&self.gpu.device);
        let out = f(self);
        let t_pop = std::time::Instant::now();
        let popped = scopes.pop();
        crate::frame_stats::since(crate::frame_stats::Stat::ScopeNs, t_pop);
        if let Some(e) = popped {
            return Err(RenderError::Gpu(format!("{what}: {e}")));
        }
        self.take_stray()?;
        Ok(out)
    }
}

impl Renderer for WgpuRenderer {
    fn info(&self) -> DeviceInfo {
        self.gpu.info.clone()
    }

    fn quality(&self) -> Quality {
        self.quality
    }

    fn create_texture(&mut self, image: &Image, mips: bool) -> Result<TextureId, RenderError> {
        self.texture_new(image, mips)
    }

    fn create_texture_levels(&mut self, levels: &[Image]) -> Result<TextureId, RenderError> {
        self.texture_levels_new(levels)
    }

    fn create_material(&mut self, m: &MaterialDesc) -> Result<MaterialId, RenderError> {
        self.material_new(m)
    }

    fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshId, RenderError> {
        self.mesh_new(mesh)
    }

    fn clear_resources(&mut self) {
        self.warmed.clear();
        self.meshes.clear();
        self.materials.clear();
        self.textures.clear();
        self.target_textures.clear();
        if let Some(t) = &mut self.twod {
            t.groups.clear();
        }
        if let Some(u) = &mut self.ui {
            u.groups.clear();
        }
        // let the device free what was dropped
        self.flush_uploads(true);
    }

    fn resource_mark(&self) -> crate::ResourceMark {
        crate::ResourceMark {
            textures: self.textures.len() as u32,
            materials: self.materials.len() as u32,
            meshes: self.meshes.len() as u32,
        }
    }

    fn clear_resources_to(&mut self, mark: crate::ResourceMark) -> Result<(), RenderError> {
        // materials only name textures made before them and meshes only materials made before them, so what stays
        // below the mark names nothing that goes
        self.warmed.clear();
        self.meshes.truncate(mark.meshes as usize);
        self.materials.truncate(mark.materials as usize);
        self.textures.truncate(mark.textures as usize);
        self.target_textures.retain(|_, id| *id < mark.textures);
        let keep = |k: &u32, _: &mut wgpu::BindGroup| *k < mark.textures;
        if let Some(t) = &mut self.twod {
            t.groups.retain(keep);
        }
        if let Some(u) = &mut self.ui {
            u.groups.retain(keep);
        }
        self.flush_uploads(true);
        Ok(())
    }

    fn create_target(&mut self, width: u32, height: u32) -> Result<TargetId, RenderError> {
        let t = self.new_target(width, height)?;
        self.targets.push(t);
        Ok(TargetId(self.targets.len() as u32 - 1))
    }

    fn resize_target(&mut self, target: TargetId, width: u32, height: u32) -> Result<(), RenderError> {
        self.target(target)?;
        let t = self.new_target(width, height)?;
        self.targets[target.0 as usize] = t;
        self.looks.remove(&target.0);
        Ok(())
    }

    fn render(&mut self, target: TargetId, frame: &Frame<'_>) -> Result<(), RenderError> {
        let t = self.target(target)?;
        let (c, d, w, h) = (t.color_view.clone(), t.depth_view.clone(), t.width, t.height);
        self.update_cube(frame)?;
        self.draw(&c, &d, OFFSCREEN_FORMAT, w, h, frame, None)
    }

    fn render_look(
        &mut self,
        target: TargetId,
        frame: &Frame<'_>,
        look: &crate::PictureLook,
    ) -> Result<(), RenderError> {
        self.look_draw(target, frame, look)
    }

    fn render_overlay(&mut self, target: TargetId, overlay: &Overlay<'_>) -> Result<(), RenderError> {
        self.overlay_draw(target, overlay)
    }

    fn render_ui(&mut self, target: TargetId, meshes: &[UiMesh]) -> Result<(), RenderError> {
        self.ui_draw(target, meshes)
    }

    fn update_texture(&mut self, texture: TextureId, x: u32, y: u32, image: &Image) -> Result<(), RenderError> {
        self.texture_write(texture, x, y, image)
    }

    fn target_texture(&mut self, target: TargetId) -> Result<TextureId, RenderError> {
        self.target_texture_of(target)
    }

    fn read_rgba(&mut self, target: TargetId) -> Result<Vec<u8>, RenderError> {
        self.target_read(target)
    }
}

#[cfg(test)]
mod layer_tests;
#[cfg(test)]
mod test_support;
