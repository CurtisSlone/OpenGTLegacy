//! A tool's frames: the [`Tool`] trait, [`Host`] (what runs a tool's egui frames on a renderer), the window loop
//! ([`run_window`], feature `window`), the same frames offscreen ([`Headless`], for scripted runs and checks), and
//! [`WindowHost`] (feature `window`) for an app with its own winit loop and window that shows a tool as one of its
//! screens (the game).
//!
//! One frame: egui runs the tool's [`Tool::frame`] over the whole window (3D views render into their targets during
//! it), egui's output becomes UI meshes ([`crate::Painter`]) and the renderer draws them over the cleared window or
//! target. The window redraws on input, and every frame while the tool animates or egui asks for it.
//!
//! A host app lends its renderer: [`Host::lent`] takes a [`ResourceMark`] (the renderer's resources when the tool
//! starts), and the tool's [`Gfx::clear_resources`] then drops only what was made after it, so the host's own
//! textures and meshes stay. Whatever the host makes after the mark can go with the tool's next clear: the host
//! compares [`Host::generation`] and makes such caches again.

use std::time::Duration;

use engine_render::{Camera, Frame, GpuOptions, Light, Renderer, ResourceMark, TargetId, UiMesh, WgpuRenderer};

use crate::Res;
use crate::painter::Painter;

/// What a frame's code gets besides egui: the renderer, and the resource generation (bumped by
/// [`Gfx::clear_resources`], so views and the painter know their textures are gone).
pub struct Gfx<'a> {
    renderer: &'a mut dyn Renderer,
    generation: &'a mut u64,
    /// A lent renderer: clears go back to this mark only.
    floor: Option<ResourceMark>,
}

impl<'a> Gfx<'a> {
    pub fn new(renderer: &'a mut dyn Renderer, generation: &'a mut u64) -> Gfx<'a> {
        Gfx {
            renderer,
            generation,
            floor: None,
        }
    }

    /// The same over a lent renderer: [`Gfx::clear_resources`] drops only what was made after `floor`.
    pub fn lent(renderer: &'a mut dyn Renderer, generation: &'a mut u64, floor: Option<ResourceMark>) -> Gfx<'a> {
        Gfx {
            renderer,
            generation,
            floor,
        }
    }

    pub fn renderer(&mut self) -> &mut dyn Renderer {
        &mut *self.renderer
    }

    /// The renderer's resources' generation.
    pub fn generation(&self) -> u64 {
        *self.generation
    }

    /// Drops every texture, material and mesh in the renderer (targets stay): before loading another item. egui's
    /// textures and the 3D views' target textures are made again by the shell and the views. Over a lent renderer
    /// only what was made after the host's mark goes (a renderer that cannot do that is logged and keeps all).
    pub fn clear_resources(&mut self) {
        match self.floor {
            None => self.renderer.clear_resources(),
            Some(m) => {
                if let Err(e) = self.renderer.clear_resources_to(m) {
                    crate::log(&format!("clearing the tool's renderer resources: {e}"));
                }
            }
        }
        *self.generation += 1;
    }
}

/// A tool: its whole window, one egui frame at a time.
pub trait Tool {
    /// The frame: `ui` covers the window (panels go in it); 3D views render through `gfx` during the call.
    fn frame(&mut self, ui: &mut egui::Ui, gfx: &mut Gfx<'_>);
    /// Redraw every frame (a turning car, a load in steps) instead of only on input.
    fn animating(&self) -> bool {
        false
    }
    /// One scripted step for a host's headless script (`screen STEP`): the tool's own script words that
    /// change its state (select, next, a view); the host draws the frames. The default: no steps.
    fn script(&mut self, step: &str) -> Res<()> {
        Err(format!("this tool takes no script steps ({step:?})"))
    }
}

/// The background behind the panels.
pub const CLEAR: [f32; 4] = [0.08, 0.08, 0.09, 1.0];

/// egui points per beam line on a tool screen seen through a CRT: 540 points at 480
/// lines, so egui's 14 point body text is about 12 beam lines high.
pub const TUBE_POINTS_PER_LINE: f32 = 1.125;

/// egui's pixels per point for a tool screen `height_px` pixels high scanned by a tube of `lines` beam lines: the UI
/// is [`TUBE_POINTS_PER_LINE`] points a beam line, the same number of lines tall at any window height (540 points
/// at 480 lines: 1.33 at 720p, 2 at 1080p, 4 at 2160p). Never below 1 (today's scale).
pub fn tube_pixels_per_point(height_px: u32, lines: u32) -> f32 {
    (height_px as f32 / (lines.max(1) as f32 * TUBE_POINTS_PER_LINE)).max(1.0)
}

/// What one frame produced: the UI meshes to draw, and what the window does next.
pub struct Painted {
    pub meshes: Vec<UiMesh>,
    /// For the window (clipboard, cursor, links); headless frames drop it.
    pub platform: egui::PlatformOutput,
    /// egui asked for the next frame at once.
    pub repaint: bool,
    /// egui asked for a frame after this delay (a progress bar polling a worker); None: not asked.
    pub repaint_after: Option<Duration>,
}

/// What runs a tool's egui frames on a renderer: the egui context, the [`Painter`] and the renderer's resource
/// generation. [`run_window`], [`Headless`] and [`WindowHost`] are built on it; a host app with its own target can
/// use it directly ([`Host::offscreen_input`], [`Host::frame`], [`paint_target`]).
pub struct Host {
    ctx: egui::Context,
    painter: Painter,
    generation: u64,
    floor: Option<ResourceMark>,
    /// The offscreen clock, seconds.
    time: f64,
}

impl Default for Host {
    fn default() -> Self {
        Host::new()
    }
}

impl Host {
    /// For a tool that owns its renderer (its clears drop everything).
    pub fn new() -> Host {
        Host {
            ctx: egui::Context::default(),
            painter: Painter::new(),
            generation: 0,
            floor: None,
            time: 0.0,
        }
    }

    /// For a tool on a lent renderer: its clears drop only what was made after `floor` (take it with
    /// `Renderer::resource_mark` after the host has made its own resources).
    pub fn lent(floor: ResourceMark) -> Host {
        Host {
            floor: Some(floor),
            ..Host::new()
        }
    }

    /// The egui context (fonts, loaded textures, style, focus).
    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    /// The renderer's resource generation: it moves when the tool clears resources. A host keeping caches of its own
    /// made after the mark makes them again when it moved.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The renderer and the generation, for work between frames (a sweep loading items).
    pub fn gfx<'a>(&'a mut self, r: &'a mut dyn Renderer) -> Gfx<'a> {
        Gfx::lent(r, &mut self.generation, self.floor)
    }

    /// Input for an offscreen frame of `size` pixels at `ppp` pixels per point, a 60th of a second after the last,
    /// with `events` (mouse, keys).
    pub fn offscreen_input(&mut self, size: (u32, u32), ppp: f32, events: Vec<egui::Event>) -> egui::RawInput {
        self.time += 1.0 / 60.0;
        let (w, h) = size;
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w as f32 / ppp, h as f32 / ppp),
            )),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        if let Some(v) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            v.native_pixels_per_point = Some(ppp);
        }
        input
    }

    /// One egui frame of `run` (a tool's frame, or a host's own around it) with `input`, converted to UI meshes.
    pub fn frame(
        &mut self,
        r: &mut dyn Renderer,
        input: egui::RawInput,
        run: impl FnOnce(&mut egui::Ui, &mut Gfx<'_>),
    ) -> Res<Painted> {
        let out = {
            let mut gfx = Gfx::lent(r, &mut self.generation, self.floor);
            let mut run = Some(run);
            self.ctx.run_ui(input, |ui| {
                if let Some(f) = run.take() {
                    f(ui, &mut gfx)
                }
            })
        };
        // resources dropped during the frame or between frames: egui's textures are made again
        self.painter.sync(self.generation);
        self.painter
            .set_textures(r, &out.textures_delta)
            .map_err(|e| e.to_string())?;
        let ppp = out.pixels_per_point;
        let prims = self.ctx.tessellate(out.shapes, ppp);
        let meshes = self.painter.meshes(r, &prims, ppp).map_err(|e| e.to_string())?;
        self.painter.free_textures(&out.textures_delta);
        let delay = out
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.repaint_delay);
        Ok(Painted {
            meshes,
            platform: out.platform_output,
            repaint: delay.is_some_and(|d| d.is_zero()),
            repaint_after: delay.filter(|d| *d < Duration::from_secs(3600)),
        })
    }

    /// One frame of `tool`.
    pub fn tool_frame(&mut self, r: &mut dyn Renderer, input: egui::RawInput, tool: &mut dyn Tool) -> Res<Painted> {
        self.frame(r, input, |ui, gfx| tool.frame(ui, gfx))
    }
}

/// Clears `target` to `clear` and draws `meshes` over it (an offscreen frame of panels).
pub fn paint_target(r: &mut dyn Renderer, target: TargetId, clear: [f32; 4], meshes: &[UiMesh]) -> Res<()> {
    let blank = Frame {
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
    };
    r.render(target, &blank).map_err(|e| e.to_string())?;
    r.render_ui(target, meshes).map_err(|e| e.to_string())
}

/// The same frames offscreen: a target the window's size, egui input given by the caller, pixels read back.
pub struct Headless {
    pub renderer: WgpuRenderer,
    host: Host,
    target: TargetId,
    size: (u32, u32),
    /// Pixels per point (1: one egui point a pixel).
    pub ppp: f32,
}

impl Headless {
    /// A `w` x `h` frame on the adapter `gpu` names.
    pub fn new(gpu: &GpuOptions, w: u32, h: u32) -> Res<Headless> {
        let mut renderer = WgpuRenderer::new(gpu).map_err(|e| e.to_string())?;
        let target = renderer.create_target(w, h).map_err(|e| e.to_string())?;
        Ok(Headless {
            renderer,
            host: Host::new(),
            target,
            size: (w, h),
            ppp: 1.0,
        })
    }

    /// The egui context (fonts, loaded textures, style).
    pub fn ctx(&self) -> &egui::Context {
        self.host.ctx()
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The renderer and its generation, for work between frames (a sweep loading items).
    pub fn gfx(&mut self) -> Gfx<'_> {
        self.host.gfx(&mut self.renderer)
    }

    /// One frame of `tool` with `events` (mouse, keys) as its input, drawn into the target. A 60th of a second
    /// passes per frame.
    pub fn frame(&mut self, tool: &mut dyn Tool, events: Vec<egui::Event>) -> Res<()> {
        let input = self.host.offscreen_input(self.size, self.ppp, events);
        let p = self.host.tool_frame(&mut self.renderer, input, tool)?;
        paint_target(&mut self.renderer, self.target, CLEAR, &p.meshes)
    }

    /// The last frame's pixels: RGBA8, rows top to bottom.
    pub fn rgba(&mut self) -> Res<Vec<u8>> {
        self.renderer.read_rgba(self.target).map_err(|e| e.to_string())
    }
}

/// The window's title, size and adapter.
#[derive(Clone, Debug)]
pub struct WindowOptions {
    pub title: String,
    /// Logical pixels.
    pub size: (f64, f64),
    pub gpu: GpuOptions,
}

#[cfg(feature = "window")]
pub use window::{EventUse, WindowHost, run_window};

#[cfg(feature = "window")]
mod window {
    use std::sync::Arc;
    use std::time::Instant;

    use engine_render::{Renderer, WgpuRenderer, WindowSurface};
    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::window::{Window, WindowId};

    use super::{CLEAR, Gfx, Host, Painted, Tool, WindowOptions};
    use crate::Res;
    use crate::cfg::log;

    /// What a window event did in egui.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EventUse {
        /// egui used it (a click on a widget, typing into a field).
        pub consumed: bool,
        /// The window should redraw.
        pub repaint: bool,
    }

    /// A tool's frames in a window another loop owns: winit's events go to egui (egui-winit), a frame runs the tool
    /// and gives UI meshes, and the caller draws them on its surface (`WgpuRenderer::render_window_ui`, or
    /// `render_window_ui_overlay` with its own 2D drawing on top). [`run_window`] is built on it; the game uses it
    /// for its tool screens.
    pub struct WindowHost {
        host: Host,
        state: egui_winit::State,
        /// The pixels per point the caller asked for (a tool screen through a CRT), or none: the window's own.
        ppp: Option<f32>,
        /// The last frame used `ppp` (its zoom is put back to 1 once, when it is taken away).
        owned: bool,
    }

    impl WindowHost {
        /// For `window`, with `host` ([`Host::new`] for a tool's own renderer, [`Host::lent`] for a lent one).
        pub fn new(window: &Window, host: Host) -> WindowHost {
            let state = egui_winit::State::new(
                host.ctx().clone(),
                egui::ViewportId::ROOT,
                window,
                Some(window.scale_factor() as f32),
                None,
                Some(2048),
            );
            WindowHost {
                host,
                state,
                ppp: None,
                owned: false,
            }
        }

        /// The pixels per point the next frames use ([`crate::tube_pixels_per_point`] while a CRT scans the
        /// window), never below the window's own; none: the window's own scale (egui's zoom back to 1).
        pub fn set_pixels_per_point(&mut self, ppp: Option<f32>) {
            self.ppp = ppp;
        }

        pub fn host(&self) -> &Host {
            &self.host
        }

        pub fn host_mut(&mut self) -> &mut Host {
            &mut self.host
        }

        /// Gives egui a window event.
        pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> EventUse {
            let r = self.state.on_window_event(window, event);
            EventUse {
                consumed: r.consumed,
                repaint: r.repaint,
            }
        }

        /// A text field (or another widget) has the keyboard.
        pub fn wants_keyboard(&self) -> bool {
            self.host.ctx().egui_wants_keyboard_input()
        }

        /// One frame of `run` with the window's input; the platform output (cursor icon) is applied.
        pub fn frame(
            &mut self,
            window: &Window,
            r: &mut dyn Renderer,
            run: impl FnOnce(&mut egui::Ui, &mut Gfx<'_>),
        ) -> Res<Painted> {
            // the scale is egui's zoom over the window's own, set at once (not at the next pass) so this frame's
            // input (its size in points) already uses it; the keyboard's zoom is off while the caller owns it
            let native = window.scale_factor() as f32;
            let owned = self.ppp.is_some();
            if owned || self.owned {
                let zoom = self.ppp.map_or(1.0, |p| (p / native).max(1.0));
                self.host.ctx().options_mut(|o| {
                    o.zoom_factor = zoom;
                    o.zoom_with_keyboard = !owned;
                });
            }
            self.owned = owned;
            let input = self.state.take_egui_input(window);
            let mut p = self.host.frame(r, input, run)?;
            self.state
                .handle_platform_output(window, std::mem::take(&mut p.platform));
            Ok(p)
        }
    }

    struct Shown {
        window: Arc<Window>,
        renderer: WgpuRenderer,
        surface: WindowSurface,
        host: WindowHost,
    }

    struct App<'t> {
        opts: WindowOptions,
        tool: &'t mut dyn Tool,
        shown: Option<Shown>,
        /// egui asked for a frame at this time.
        due: Option<Instant>,
        error: Option<String>,
    }

    impl App<'_> {
        fn open(&mut self, el: &ActiveEventLoop) -> Res<Shown> {
            let attrs = Window::default_attributes()
                .with_title(self.opts.title.clone())
                .with_inner_size(winit::dpi::LogicalSize::new(self.opts.size.0, self.opts.size.1))
                .with_min_inner_size(winit::dpi::LogicalSize::new(640.0, 400.0));
            let window = Arc::new(el.create_window(attrs).map_err(|e| format!("window: {e}"))?);
            let size = window.inner_size();
            let (renderer, surface) = WgpuRenderer::for_window(
                &self.opts.gpu,
                Box::new(el.owned_display_handle()),
                window.clone(),
                size.width,
                size.height,
            )
            .map_err(|e| e.to_string())?;
            let info = renderer.info();
            log(&format!(
                "adapter {} ({}, software {}, {})",
                info.name, info.backend, info.software, info.driver
            ));
            let host = WindowHost::new(&window, Host::new());
            Ok(Shown {
                window,
                renderer,
                surface,
                host,
            })
        }

        fn draw(&mut self) -> Res<()> {
            let Some(s) = self.shown.as_mut() else { return Ok(()) };
            let tool = &mut *self.tool;
            let p = s
                .host
                .frame(&s.window, &mut s.renderer, |ui, gfx| tool.frame(ui, gfx))?;
            s.renderer
                .render_window_ui(&mut s.surface, CLEAR, &p.meshes)
                .map_err(|e| e.to_string())?;
            self.due = None;
            if p.repaint || self.tool.animating() {
                s.window.request_redraw();
            } else if let Some(d) = p.repaint_after {
                self.due = Some(Instant::now() + d);
            }
            Ok(())
        }
    }

    impl ApplicationHandler for App<'_> {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            if self.shown.is_some() {
                return;
            }
            match self.open(el) {
                Ok(s) => {
                    s.window.request_redraw();
                    self.shown = Some(s);
                }
                Err(e) => {
                    self.error = Some(e);
                    el.exit();
                }
            }
        }

        fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
            let Some(s) = self.shown.as_mut() else { return };
            let resp = s.host.on_window_event(&s.window, &event);
            match event {
                WindowEvent::CloseRequested => el.exit(),
                WindowEvent::Resized(sz) => {
                    if let Err(e) = s.renderer.resize(&mut s.surface, sz.width, sz.height) {
                        self.error = Some(e.to_string());
                        el.exit();
                        return;
                    }
                    s.window.request_redraw();
                }
                WindowEvent::RedrawRequested => {
                    if let Err(e) = self.draw() {
                        self.error = Some(e);
                        el.exit();
                    }
                    return;
                }
                _ => {}
            }
            if resp.repaint
                && let Some(s) = &self.shown
            {
                s.window.request_redraw();
            }
        }

        fn about_to_wait(&mut self, el: &ActiveEventLoop) {
            match self.due {
                Some(t) if t <= Instant::now() => {
                    self.due = None;
                    if let Some(s) = &self.shown {
                        s.window.request_redraw();
                    }
                    el.set_control_flow(ControlFlow::Wait);
                }
                Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
                None => el.set_control_flow(ControlFlow::Wait),
            }
        }
    }

    /// Runs `tool` in a window until it is closed. Errors: no adapter, no window, a renderer error in a frame.
    pub fn run_window(tool: &mut dyn Tool, opts: WindowOptions) -> Res<()> {
        let el = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
        let mut app = App {
            opts,
            tool,
            shown: None,
            due: None,
            error: None,
        };
        el.run_app(&mut app).map_err(|e| format!("event loop: {e}"))?;
        match app.error {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
