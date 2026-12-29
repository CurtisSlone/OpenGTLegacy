//! The window: its surface, the present mode, taking the next image and presenting a picture into it.

use super::device::{Backend, GpuOptions, OpenStage, open_gpu, say_error};
use super::{OFFSCREEN_FORMAT, WgpuRenderer, shot};
use crate::overlay::Overlay;
use crate::scene::Frame;
use crate::ui::UiMesh;
use crate::RenderError;

/// How a window presents its pictures (`present =`); a mode the surface does not offer falls back (see
/// [`WindowSurface::present_mode`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Present {
    /// Wait for the display's refresh (FifoRelaxed, else Fifo).
    #[default]
    Vsync,
    /// Show each picture as soon as it is done (tearing without VRR; with VRR the display follows the pictures).
    Immediate,
    /// The newest picture at each refresh, no wait to draw.
    Mailbox,
}

impl Present {
    pub fn parse(s: &str) -> Result<Present, String> {
        Ok(match s.trim() {
            "vsync" => Present::Vsync,
            "immediate" => Present::Immediate,
            "mailbox" => Present::Mailbox,
            _ => return Err(format!("present {s:?}: vsync, immediate or mailbox")),
        })
    }

    /// The mode used from the modes a surface offers: the asked one, else the nearest (Immediate and Mailbox try
    /// each other, then vsync; vsync is always offered as Fifo).
    pub(super) fn pick(self, offered: &[wgpu::PresentMode]) -> wgpu::PresentMode {
        use wgpu::PresentMode as M;
        let order: &[M] = match self {
            Present::Vsync => &[M::FifoRelaxed, M::Fifo],
            Present::Immediate => &[M::Immediate, M::Mailbox, M::FifoRelaxed, M::Fifo],
            Present::Mailbox => &[M::Mailbox, M::Immediate, M::FifoRelaxed, M::Fifo],
        };
        order.iter().copied().find(|m| offered.contains(m)).unwrap_or(M::Fifo)
    }
}

/// A window's surface and depth buffer, made with [`WgpuRenderer::for_window`].
pub struct WindowSurface {
    pub(super) surface: wgpu::Surface<'static>,
    pub(super) config: wgpu::SurfaceConfiguration,
    pub(super) depth: wgpu::TextureView,
    /// The present modes the surface offers (for the log).
    pub(super) offered: Vec<wgpu::PresentMode>,
    /// A screenshot asked for and its result ([`WindowSurface::request_capture`]).
    pub(super) capture: shot::Capture,
    /// Makes the window's surface again (the system took it: a driver reset, the window moved to another GPU).
    pub(super) remake: Box<dyn Fn() -> Result<wgpu::Surface<'static>, RenderError>>,
    /// Pictures in a row that found the surface lost.
    pub(super) lost: u32,
    /// `config` changed since the surface was last set up with it ([`WgpuRenderer::set_present`]).
    pub(super) changed: bool,
}

/// So many pictures in a row with a lost surface, each made again, before the loss is an error.
pub(super) const MAX_LOST: u32 = 60;

impl WindowSurface {
    /// The surface's size, pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// The present mode in use, the modes the surface offers and the frames the CPU may run ahead of the GPU, as
    /// text (for the log).
    pub fn present_mode(&self) -> String {
        format!(
            "{:?} (offered {:?}), {} frames in flight",
            self.config.present_mode, self.offered, self.config.desired_maximum_frame_latency
        )
    }
}

/// A window picture begun with [`WgpuRenderer::begin_window`]: the surface's image, held until
/// [`WgpuRenderer::present_window_overlay`] draws into it and presents it.
pub struct WindowImage {
    pub(super) tex: wgpu::SurfaceTexture,
}

impl WgpuRenderer {
    /// A renderer that can also draw into a window: the instance gets the window system's `display` (wgpu's GL
    /// backend needs it on Linux), the window's surface is made, and the first adapter (as [`WgpuRenderer::new`]
    /// ranks them) that can present to it is opened. `window` is anything wgpu takes as a surface target, such as
    /// an `Arc<winit::window::Window>` (safe surface creation, no `unsafe`).
    ///
    /// On Windows, `auto` tries DirectX 12 alone first and only then Vulkan and GL: listing Vulkan's adapters loads
    /// the system's Vulkan driver and layers, and a broken one ends the program there. A caller can go further and
    /// open one API at a time ([`WgpuRenderer::for_window_on`]).
    pub fn for_window(
        opts: &GpuOptions,
        display: Box<dyn wgpu::wgt::WgpuHasDisplayHandle>,
        window: impl Into<wgpu::SurfaceTarget<'static>> + Clone + 'static,
        width: u32,
        height: u32,
    ) -> Result<(WgpuRenderer, WindowSurface), RenderError> {
        let stage = &mut |_| ();
        if cfg!(windows) && opts.backend == Backend::Auto {
            let first = Self::window_on(opts, wgpu::Backends::DX12, None, window.clone(), (width, height), stage);
            return match first {
                Ok(w) => Ok(w),
                // (its reason goes with theirs when they fail too)
                Err(e) => Self::window_on(
                    opts,
                    wgpu::Backends::VULKAN | wgpu::Backends::GL,
                    Some(display),
                    window,
                    (width, height),
                    stage,
                )
                .map_err(|e2| RenderError::Device(format!("{e}; then {e2}"))),
            };
        }
        Self::window_on(opts, opts.backend.backends(), Some(display), window, (width, height), stage)
    }

    /// [`WgpuRenderer::for_window`] on `opts.backend` alone: no other API's driver is loaded, so a driver that
    /// crashes is known by the API. `stage` hears what is about to be done (a crash there ends the program: the
    /// caller writes it down first).
    pub fn for_window_on(
        opts: &GpuOptions,
        display: Box<dyn wgpu::wgt::WgpuHasDisplayHandle>,
        window: impl Into<wgpu::SurfaceTarget<'static>> + Clone + 'static,
        size: (u32, u32),
        stage: &mut dyn FnMut(OpenStage),
    ) -> Result<(WgpuRenderer, WindowSurface), RenderError> {
        // (DirectX 12 and Metal take no display)
        let display = matches!(opts.backend, Backend::Auto | Backend::Vulkan | Backend::Gl).then_some(display);
        Self::window_on(opts, opts.backend.backends(), display, window, size, stage)
    }

    /// [`WgpuRenderer::for_window`] with the APIs `backends` (`display`: the window system's, None where the APIs need
    /// none).
    pub(super) fn window_on(
        opts: &GpuOptions,
        backends: wgpu::Backends,
        display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>,
        window: impl Into<wgpu::SurfaceTarget<'static>> + Clone + 'static,
        (width, height): (u32, u32),
        stage: &mut dyn FnMut(OpenStage),
    ) -> Result<(WgpuRenderer, WindowSurface), RenderError> {
        let base = match display {
            Some(d) => wgpu::InstanceDescriptor::new_with_display_handle(d),
            None => wgpu::InstanceDescriptor::new_without_display_handle(),
        };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            flags: wgpu::InstanceFlags::empty(),
            ..base
        });
        // kept for the process's life (see `offscreen_instance`): one window per process
        std::mem::forget(instance.clone());
        let maker = instance.clone();
        let remake = move || {
            maker
                .create_surface(window.clone())
                .map_err(|e| RenderError::Device(format!("window surface: {e}")))
        };
        let surface = remake()?;
        let gpu = open_gpu(opts, backends, &instance, Some(&surface), stage)?;
        let caps = surface.get_capabilities(&gpu.adapter);
        // a plain (not sRGB) format: the colors are drawn as stored, like the offscreen target
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| RenderError::Device("the window offers no surface format".into()))?;
        // COPY_SRC when offered: screenshots copy the presented image out (wgpu_shot.rs)
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | (caps.usages & wgpu::TextureUsages::COPY_SRC);
        let config = wgpu::SurfaceConfiguration {
            usage,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: width.max(1),
            height: height.max(1),
            present_mode: opts.present.pick(&caps.present_modes),
            desired_maximum_frame_latency: opts.frames_in_flight(),
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
        };
        let r = Self::with_gpu(gpu, opts);
        let depth = r.depth_view(config.width, config.height);
        let mut ws = WindowSurface {
            surface,
            config,
            depth,
            offered: caps.present_modes.clone(),
            capture: Default::default(),
            remake: Box::new(remake),
            lost: 0,
            changed: false,
        };
        r.configure(&mut ws)?;
        Ok((r, ws))
    }

    /// Resize the window's surface (and its depth buffer).
    pub fn resize(&mut self, ws: &mut WindowSurface, width: u32, height: u32) -> Result<(), RenderError> {
        ws.config.width = width.max(1);
        ws.config.height = height.max(1);
        ws.depth = self.depth_view(ws.config.width, ws.config.height);
        self.configure(ws)
    }

    pub(super) fn configure(&self, ws: &mut WindowSurface) -> Result<(), RenderError> {
        self.scoped("configuring the window surface", |r| {
            ws.surface.configure(&r.gpu.device, &ws.config)
        })?;
        ws.changed = false;
        Ok(())
    }

    /// Another present mode for the window from the next picture on: the surface is set up again just before that
    /// picture's image is taken. Not here, as the caller may hold the image of this one ([`WindowImage`]), and wgpu
    /// then refuses and leaves the surface with no setup at all.
    pub fn set_present(&self, ws: &mut WindowSurface, present: Present) {
        ws.config.present_mode = present.pick(&ws.offered);
        ws.changed = true;
    }

    /// Draw `frame` into the window and present it. Ok(false): nothing drawn this time (the surface was busy,
    /// hidden or outdated; it is reconfigured, try again next frame).
    pub fn render_window(&mut self, ws: &mut WindowSurface, frame: &Frame<'_>) -> Result<bool, RenderError> {
        let Some(tex) = self.surface_texture(ws)? else {
            return Ok(false);
        };
        let view = tex.texture.create_view(&Default::default());
        let depth = ws.depth.clone();
        self.draw(
            &view,
            &depth,
            ws.config.format,
            ws.config.width,
            ws.config.height,
            frame,
            None,
        )?;
        self.present_surface(ws, tex);
        Ok(true)
    }

    /// Clear the window to `clear` and draw a 2D overlay into it (the overlay's rules, [`Overlay`]), then present it.
    /// For 2D screens (menus) that draw no 3D frame. Ok(false): nothing drawn this time, as
    /// [`WgpuRenderer::render_window`].
    pub fn render_window_overlay(
        &mut self,
        ws: &mut WindowSurface,
        clear: [f32; 4],
        overlay: &Overlay<'_>,
    ) -> Result<bool, RenderError> {
        let Some(img) = self.begin_window(ws)? else {
            return Ok(false);
        };
        self.present_window_overlay(ws, img, clear, overlay)?;
        Ok(true)
    }

    /// Takes the window's next image (waiting for one as the present mode does), so the caller can take the time
    /// its picture shows just before building it. None: nothing to draw into this time (reconfigured when
    /// outdated), as [`WgpuRenderer::render_window`].
    pub fn begin_window(&mut self, ws: &mut WindowSurface) -> Result<Option<WindowImage>, RenderError> {
        Ok(self.surface_texture(ws)?.map(|tex| WindowImage { tex }))
    }

    /// Clears an image [`WgpuRenderer::begin_window`] took to `clear`, draws a 2D overlay into it and presents it
    /// (through the screen CRT when it is on).
    pub fn present_window_overlay(
        &mut self,
        ws: &mut WindowSurface,
        img: WindowImage,
        clear: [f32; 4],
        overlay: &Overlay<'_>,
    ) -> Result<(), RenderError> {
        let size = (ws.config.width, ws.config.height);
        self.present_screen(ws, img.tex, |r, view, format| {
            r.overlay_into(view, format, size, overlay, Some(clear))
        })
    }

    /// Clear the window to `clear` and draw tool UI meshes into it ([`UiMesh`]'s rules), then present it. A 3D view
    /// inside the UI is rendered into an offscreen target first and drawn as a mesh with the target's texture.
    /// Ok(false): nothing drawn this time, as [`WgpuRenderer::render_window`].
    pub fn render_window_ui(
        &mut self,
        ws: &mut WindowSurface,
        clear: [f32; 4],
        meshes: &[UiMesh],
    ) -> Result<bool, RenderError> {
        let none = Overlay {
            scale: 1,
            origin: [0, 0],
            quads: &[],
        };
        self.render_window_ui_overlay(ws, clear, meshes, &none)
    }

    /// Clear the window to `clear`, draw tool UI meshes into it, then a 2D overlay over them, then present it: a
    /// tool's panels with a host's own 2D drawing on top (a host's top bar over a tool screen). Ok(false): nothing
    /// drawn this time, as [`WgpuRenderer::render_window`].
    pub fn render_window_ui_overlay(
        &mut self,
        ws: &mut WindowSurface,
        clear: [f32; 4],
        meshes: &[UiMesh],
        overlay: &Overlay<'_>,
    ) -> Result<bool, RenderError> {
        let Some(tex) = self.surface_texture(ws)? else {
            return Ok(false);
        };
        let size = (ws.config.width, ws.config.height);
        self.present_screen(ws, tex, |r, view, format| {
            r.ui_into(view, format, size, meshes, Some(clear))?;
            if !overlay.quads.is_empty() {
                r.overlay_into(view, format, size, overlay, None)?;
            }
            Ok(())
        })?;
        Ok(true)
    }

    /// Draws a window frame with `draw(renderer, view, format)` and presents it: with the screen CRT on, into the
    /// screen texture, through the tube, then copied into the window's image; else (or when the tube fails, said
    /// once) straight into the window's image.
    pub(super) fn present_screen(
        &mut self,
        ws: &mut WindowSurface,
        tex: wgpu::SurfaceTexture,
        mut draw: impl FnMut(&mut Self, &wgpu::TextureView, wgpu::TextureFormat) -> Result<(), RenderError>,
    ) -> Result<(), RenderError> {
        let view = tex.texture.create_view(&Default::default());
        let (w, h) = (ws.config.width, ws.config.height);
        if self.screen_crt_active() {
            let (sv, color) = {
                let d = &self.gpu.device;
                let sc = self
                    .screen
                    .as_mut()
                    .ok_or_else(|| RenderError::Gpu("screen CRT missing".into()))?;
                let s = sc.screen(d, w, h)?;
                (s.view.clone(), s.color.clone())
            };
            draw(self, &sv, OFFSCREEN_FORMAT)?;
            if self.screen_tube(&color, w, h, Some((&view, ws.config.format)))? {
                self.present_surface(ws, tex);
                return Ok(());
            }
        }
        draw(self, &view, ws.config.format)?;
        self.present_surface(ws, tex);
        Ok(())
    }

    /// The window's next texture (None: nothing to draw into this time; reconfigured when outdated, made again when
    /// lost).
    pub(super) fn surface_texture(
        &mut self,
        ws: &mut WindowSurface,
    ) -> Result<Option<wgpu::SurfaceTexture>, RenderError> {
        if ws.changed {
            self.configure(ws)?;
        }
        match ws.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                ws.lost = 0;
                Ok(Some(t))
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => Ok(None),
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.configure(ws)?;
                Ok(None)
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                ws.lost += 1;
                // (with the device gone too, no surface helps: everything on it is lost)
                if ws.lost > MAX_LOST || self.gpu.lost.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(RenderError::Device("the window's surface was lost".into()));
                }
                if ws.lost == 1 {
                    say_error("the window's surface was lost; making it again");
                }
                ws.surface = (ws.remake)()?;
                self.configure(ws)?;
                Ok(None)
            }
            // (seen on Windows over Vulkan: what wgpu has against it goes to the error log) Set up again as it is,
            // and from the second time in a row on a new surface
            wgpu::CurrentSurfaceTexture::Validation => {
                ws.lost += 1;
                if ws.lost > MAX_LOST || self.gpu.lost.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(RenderError::Device("the window's surface failed validation".into()));
                }
                if ws.lost == 1 {
                    let c = &ws.config;
                    say_error(&format!(
                        "the window's surface failed validation ({} x {}, {:?}); setting it up again",
                        c.width, c.height, c.present_mode
                    ));
                } else {
                    ws.surface = (ws.remake)()?;
                }
                // what wgpu reported is this failure, in the error log already: it must not fail the new setup
                let _ = self.take_stray();
                self.configure(ws)?;
                Ok(None)
            }
        }
    }
}
