//! The device: which adapter and API to draw on, opening it, and where its errors go.

use std::sync::{Arc, Mutex};

use super::pcache;
use super::window::Present;
use crate::{DeviceInfo, RenderError};

/// Which adapter to draw on.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum AdapterChoice {
    /// Hardware first (discrete, integrated, virtual, other), then software.
    #[default]
    Auto,
    /// Hardware adapters only.
    Hardware,
    /// Software adapters only (lavapipe / llvmpipe, WARP); wgpu's fallback adapter when none is listed.
    Software,
    /// The first adapter whose name contains this text (case ignored).
    Named(String),
}

/// Which graphics API to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Backend {
    /// Vulkan, DX12, Metal, then GL.
    #[default]
    Auto,
    Vulkan,
    Dx12,
    Metal,
    Gl,
}

/// Where opening a window's renderer on one API has got to ([`crate::WgpuRenderer::for_window_on`]); before it,
/// its adapters are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenStage {
    /// An adapter was picked; its device is opened next.
    Device,
}

impl Backend {
    /// Its name for the player.
    pub fn name(self) -> &'static str {
        match self {
            Backend::Auto => "Automatic",
            Backend::Vulkan => "Vulkan",
            Backend::Dx12 => "DirectX 12",
            Backend::Metal => "Metal",
            Backend::Gl => "OpenGL",
        }
    }

    pub(super) fn backends(self) -> wgpu::Backends {
        match self {
            Backend::Auto => wgpu::Backends::VULKAN | wgpu::Backends::DX12 | wgpu::Backends::METAL | wgpu::Backends::GL,
            Backend::Vulkan => wgpu::Backends::VULKAN,
            Backend::Dx12 => wgpu::Backends::DX12,
            Backend::Metal => wgpu::Backends::METAL,
            Backend::Gl => wgpu::Backends::GL,
        }
    }
}

/// The frames a window's CPU side may run ahead of its GPU unless the options say otherwise
/// (`desired_maximum_frame_latency`): 2, so the next picture is built while the GPU draws the last.
pub const FRAME_LATENCY: u32 = 2;

/// How to open the GPU, and the renderer's switches. Plain data: the caller fills it (an app from its settings and
/// its environment, [`GpuOptions::from_words`]); the renderer reads no environment itself.
#[derive(Clone, Debug)]
pub struct GpuOptions {
    pub adapter: AdapterChoice,
    pub backend: Backend,
    /// The window's present mode (offscreen drawing ignores it).
    pub present: Present,
    /// A file for the driver's pipeline cache (kept between runs where the backend has one: Vulkan); None: none.
    pub pipeline_cache: Option<std::path::PathBuf>,
    /// The frames a window's CPU side may run ahead of its GPU, 1 to 3 (a measuring aid; any other value means
    /// [`FRAME_LATENCY`]).
    pub frame_latency: u32,
    /// Make every material's pipelines ahead of a picture with a look (false, a measuring aid: each at first sight).
    pub warm_pipelines: bool,
}

impl Default for GpuOptions {
    fn default() -> Self {
        GpuOptions {
            adapter: AdapterChoice::default(),
            backend: Backend::default(),
            present: Present::default(),
            pipeline_cache: None,
            frame_latency: FRAME_LATENCY,
            warm_pipelines: true,
        }
    }
}

/// The options as words, as a caller found them (in its environment, on its command line); None: not given.
#[derive(Clone, Debug, Default)]
pub struct OptionWords {
    /// `auto`, `hardware`, `software`, or a part of an adapter's name.
    pub adapter: Option<String>,
    /// `auto`, `vulkan`, `dx12`, `metal`, `gl`.
    pub backend: Option<String>,
    /// `1` to `3`.
    pub frame_latency: Option<String>,
    /// `off`: no warm-up.
    pub pipeline_warm: Option<String>,
}

impl GpuOptions {
    /// Options from their words; a word not given leaves the default.
    pub fn from_words(w: &OptionWords) -> Result<GpuOptions, RenderError> {
        let mut o = GpuOptions::default();
        if let Some(a) = &w.adapter {
            o.adapter = Self::parse_adapter(a);
        }
        if let Some(b) = &w.backend {
            o.backend = Self::parse_backend(b)?;
        }
        if let Some(n) = w.frame_latency.as_deref().and_then(|v| v.trim().parse::<u32>().ok()) {
            o.frame_latency = n;
        }
        o.warm_pipelines = w.pipeline_warm.as_deref().is_none_or(|v| v.trim() != "off");
        Ok(o)
    }

    /// Options for checks and tests: the words' when an adapter is named, else the software adapter on the API it
    /// comes through on this system (lavapipe on Vulkan; WARP on DX12 on Windows), so a check never lands on a
    /// hardware or translated driver by chance. A backend word still picks the API when given.
    /// (With every API listed, WSL's Mesa lists dzn and the d3d12 GL driver beside lavapipe; their threads take
    /// address space, and under a `ulimit -v` the test process crashed with SIGSEGV before drawing)
    pub fn for_checks(w: &OptionWords) -> Result<GpuOptions, RenderError> {
        let mut o = Self::from_words(w)?;
        if w.adapter.is_none() {
            o.adapter = AdapterChoice::Software;
            if w.backend.is_none() {
                o.backend = if cfg!(windows) {
                    Backend::Dx12
                } else if cfg!(target_os = "macos") {
                    Backend::Auto
                } else {
                    Backend::Vulkan
                };
            }
        }
        Ok(o)
    }

    /// The frames in flight a window asks for.
    pub(super) fn frames_in_flight(&self) -> u32 {
        if (1..=3).contains(&self.frame_latency) {
            self.frame_latency
        } else {
            FRAME_LATENCY
        }
    }

    /// `auto`, `hardware`, `software` (or `cpu`), else a part of an adapter's name.
    pub fn parse_adapter(s: &str) -> AdapterChoice {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => AdapterChoice::Auto,
            "hardware" | "gpu" => AdapterChoice::Hardware,
            "software" | "cpu" => AdapterChoice::Software,
            other => AdapterChoice::Named(other.to_string()),
        }
    }

    /// `auto`, `vulkan`, `dx12`, `metal`, `gl`.
    pub fn parse_backend(s: &str) -> Result<Backend, RenderError> {
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Backend::Auto,
            "vulkan" | "vk" => Backend::Vulkan,
            "dx12" | "d3d12" => Backend::Dx12,
            "metal" => Backend::Metal,
            "gl" | "gles" | "opengl" => Backend::Gl,
            other => {
                return Err(RenderError::Invalid(format!(
                    "backend {other:?} (auto, vulkan, dx12, metal, gl)"
                )));
            }
        })
    }
}

pub(super) fn rank(info: &wgpu::AdapterInfo) -> u32 {
    let ty = match info.device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    };
    let api = match info.backend {
        wgpu::Backend::Vulkan => 0,
        wgpu::Backend::Dx12 => 1,
        wgpu::Backend::Metal => 2,
        wgpu::Backend::Gl => 3,
        _ => 4,
    };
    ty * 8 + api
}

pub(super) fn device_info(info: &wgpu::AdapterInfo) -> DeviceInfo {
    DeviceInfo {
        name: info.name.clone(),
        backend: format!("{:?}", info.backend),
        software: info.device_type == wgpu::DeviceType::Cpu,
        driver: format!("{} {}", info.driver, info.driver_info).trim().to_string(),
    }
}

pub(super) struct Gpu {
    pub(super) adapter: wgpu::Adapter,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) info: DeviceInfo,
    /// Errors wgpu reports outside an error scope (kept, never a panic).
    pub(super) stray: Arc<Mutex<Vec<String>>>,
    /// The driver's pipeline cache and its file (None: no file named, or the backend has none).
    pub(super) pcache: Option<pcache::PipelineFile>,
    /// Set when the device is lost: wgpu's `Device::poll` panics on a lost device, so no poll after it.
    pub(super) lost: Arc<std::sync::atomic::AtomicBool>,
}

impl Gpu {
    pub(super) fn is_lost(&self) -> bool {
        self.lost.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// The offscreen instance for `backend`, made once and kept for the process's life. A Vulkan instance destroyed
/// while threads live crashes at thread exit with Mesa's dzn ICD (WSL),
/// which every test thread would hit; keeping the instance avoids it.
pub(super) fn offscreen_instance(backend: Backend) -> Result<wgpu::Instance, RenderError> {
    static INSTANCES: Mutex<Vec<(Backend, wgpu::Instance)>> = Mutex::new(Vec::new());
    let mut v = INSTANCES
        .lock()
        .map_err(|_| RenderError::Device("instance cache poisoned".into()))?;
    if let Some((_, i)) = v.iter().find(|(b, _)| *b == backend) {
        return Ok(i.clone());
    }
    let i = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: backend.backends(),
        flags: wgpu::InstanceFlags::empty(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    v.push((backend, i.clone()));
    Ok(i)
}

pub(super) fn open_gpu(
    opts: &GpuOptions,
    backends: wgpu::Backends,
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'static>>,
    stage: &mut dyn FnMut(OpenStage),
) -> Result<Gpu, RenderError> {
    let mut adapters: Vec<wgpu::Adapter> = pollster::block_on(instance.enumerate_adapters(backends));
    adapters.sort_by_key(|a| rank(&a.get_info()));
    let mut tried = Vec::new();
    let mut candidates = Vec::new();
    for a in adapters {
        let i = a.get_info();
        let label = format!("{} ({:?}, {:?})", i.name, i.backend, i.device_type);
        let keep = match &opts.adapter {
            AdapterChoice::Auto => true,
            AdapterChoice::Hardware => i.device_type != wgpu::DeviceType::Cpu,
            AdapterChoice::Software => i.device_type == wgpu::DeviceType::Cpu,
            AdapterChoice::Named(n) => i.name.to_lowercase().contains(n.as_str()),
        };
        if !keep {
            tried.push(format!("{label}: not chosen ({:?})", opts.adapter));
            continue;
        }
        if let Some(s) = surface
            && !a.is_surface_supported(s)
        {
            tried.push(format!("{label}: cannot present to the window"));
            continue;
        }
        candidates.push(a);
    }
    if candidates.is_empty() && opts.adapter == AdapterChoice::Software {
        let req = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::None,
            force_fallback_adapter: true,
            compatible_surface: surface,
            apply_limit_buckets: false,
        };
        match pollster::block_on(instance.request_adapter(&req)) {
            Ok(a) => candidates.push(a),
            Err(e) => tried.push(format!("wgpu's fallback adapter: {e}")),
        }
    }
    for a in candidates {
        let i = a.get_info();
        stage(OpenStage::Device);
        match open_device(a, opts.pipeline_cache.as_deref()) {
            Ok(g) => return Ok(g),
            Err(e) => tried.push(format!("{} ({:?}): {e}", i.name, i.backend)),
        }
    }
    Err(RenderError::NoAdapter(format!(
        "{:?} on {:?}: {}",
        opts.adapter,
        opts.backend,
        if tried.is_empty() {
            "no adapter listed".to_string()
        } else {
            tried.join("; ")
        }
    )))
}

/// A validation and an out-of-memory error scope around some work on the device.
pub(super) struct Scopes {
    oom: wgpu::ErrorScopeGuard,
    val: wgpu::ErrorScopeGuard,
}

impl Scopes {
    pub(super) fn push(d: &wgpu::Device) -> Scopes {
        let oom = d.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let val = d.push_error_scope(wgpu::ErrorFilter::Validation);
        Scopes { oom, val }
    }

    /// The error the scopes caught (the validation one first), None for none.
    pub(super) fn pop(self) -> Option<wgpu::Error> {
        let e1 = pollster::block_on(self.val.pop());
        let e2 = pollster::block_on(self.oom.pop());
        e1.or(e2)
    }

    /// [`Scopes::pop`] with the work's own result: its error first, then the scopes', as text.
    pub(super) fn pop_with(self, r: Result<(), RenderError>) -> Option<String> {
        match (r, self.pop()) {
            (Err(e), _) => Some(e.to_string()),
            (Ok(()), Some(e)) => Some(e.to_string()),
            (Ok(()), None) => None,
        }
    }
}

/// Where wgpu's own errors (outside the calls' scopes) and a lost device are written the moment they happen,
/// beside the `Err` the next draw returns: [`set_error_log`].
pub(super) static ERROR_LOG: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

/// Send wgpu's uncaptured errors and a lost device to `sink` (the game's log) as they happen. Set once.
pub fn set_error_log(sink: fn(&str)) {
    let _ = ERROR_LOG.set(sink);
}

pub(super) fn say_error(msg: &str) {
    match ERROR_LOG.get() {
        Some(f) => f(msg),
        None => eprintln!("engine-render: {msg}"),
    }
}

pub(super) fn open_device(adapter: wgpu::Adapter, pipeline_file: Option<&std::path::Path>) -> Result<Gpu, RenderError> {
    let al = adapter.limits();
    // compute (the CRT stage) where the adapter has it: the downlevel limits, with the adapter's own storage sizes
    // (the tube's light planes at a large window); else the WebGL2 baseline (the picture then skips the CRT)
    let mut compute = wgpu::Limits::downlevel_defaults().using_resolution(al.clone());
    compute.max_storage_buffer_binding_size = al.max_storage_buffer_binding_size.min(1 << 30);
    compute.max_buffer_size = al.max_buffer_size.min(1 << 30);
    let wanted = if compute.check_limits(&al) {
        compute
    } else {
        wgpu::Limits::downlevel_webgl2_defaults().using_resolution(al.clone())
    };
    let limits = if wanted.check_limits(&al) { wanted } else { al };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("engine-render"),
        required_features: pcache::features(&adapter, pipeline_file),
        required_limits: limits,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }))
    .map_err(|e| RenderError::Device(format!("request_device: {e}")))?;
    let stray = Arc::new(Mutex::new(Vec::new()));
    let sink = stray.clone();
    device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
        let s = e.to_string();
        say_error(&format!("wgpu error: {s}"));
        if let Ok(mut v) = sink.lock() {
            v.push(s);
        }
    }));
    let pcache = pcache::open(&device, &adapter.get_info(), pipeline_file);
    let sink = stray.clone();
    let lost = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = lost.clone();
    device.set_device_lost_callback(move |reason, msg| {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
        // the renderer's own drop at exit is no news
        if reason == wgpu::DeviceLostReason::Destroyed {
            return;
        }
        let s = format!("device lost ({reason:?}): {msg}");
        say_error(&s);
        if let Ok(mut v) = sink.lock() {
            v.push(s);
        }
    });
    let info = device_info(&adapter.get_info());
    Ok(Gpu {
        adapter,
        device,
        queue,
        info,
        stray,
        pcache,
        lost,
    })
}
