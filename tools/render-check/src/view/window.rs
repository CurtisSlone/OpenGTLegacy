//! The window command: winit (X11) and an orbit camera around the item.

use std::sync::Arc;

use engine_render::{Renderer, WgpuRenderer, WindowSurface};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::common::{NAME, Res, open_root};
use crate::view::{Args, Loaded, Orbit, load};

struct View {
    window: Arc<Window>,
    renderer: WgpuRenderer,
    surface: WindowSurface,
    loaded: Loaded,
    orbit: Orbit,
    home: Orbit,
}

struct App {
    args: Args,
    view: Option<View>,
    error: Option<String>,
    drag: Option<MouseButton>,
    last: Option<(f64, f64)>,
}

impl App {
    fn open(&mut self, el: &ActiveEventLoop) -> Res<View> {
        let attrs = Window::default_attributes()
            .with_title(format!("{NAME}: {}", self.args.id))
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 800.0));
        let window = Arc::new(el.create_window(attrs).map_err(|e| format!("window: {e}"))?);
        let size = window.inner_size();
        let (mut renderer, surface) = WgpuRenderer::for_window(
            &self.args.gpu,
            Box::new(el.owned_display_handle()),
            window.clone(),
            size.width,
            size.height,
        )
        .map_err(|e| e.to_string())?;
        let info = renderer.info();
        eprintln!(
            "{NAME}: adapter {} ({}, software {}, {})",
            info.name, info.backend, info.software, info.driver
        );
        let o = open_root(&self.args.root)?;
        let loaded = load(&mut renderer, &o, &self.args)?;
        let home = Orbit::of(&loaded.base, self.args.what, self.args.view.as_deref())?;
        Ok(View {
            window,
            renderer,
            surface,
            loaded,
            orbit: home,
            home,
        })
    }

    fn draw(&mut self) -> Res<()> {
        let Some(v) = self.view.as_mut() else { return Ok(()) };
        let scene = v.loaded.scene(v.orbit.camera());
        v.renderer
            .render_window(&mut v.surface, &scene.frame())
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn fail(&mut self, el: &ActiveEventLoop, e: String) {
        self.error = Some(e);
        el.exit();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match self.open(el) {
            Ok(v) => {
                v.window.request_redraw();
                self.view = Some(v);
            }
            Err(e) => self.fail(el, e),
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(v) = self.view.as_mut()
                    && let Err(e) = v.renderer.resize(&mut v.surface, s.width, s.height)
                {
                    self.fail(el, e.to_string());
                    return;
                }
                self.redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.draw() {
                    self.fail(el, e);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => match event.logical_key
            {
                Key::Named(NamedKey::Escape) => el.exit(),
                Key::Character(c) if c.eq_ignore_ascii_case("r") => {
                    if let Some(v) = self.view.as_mut() {
                        v.orbit = v.home;
                    }
                    self.redraw();
                }
                _ => {}
            },
            WindowEvent::MouseInput { state, button, .. } => {
                self.drag = (state == ElementState::Pressed).then_some(button);
                self.last = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = (position.x, position.y);
                if let (Some(b), Some(last), Some(v)) = (self.drag, self.last, self.view.as_mut()) {
                    let (dx, dy) = ((p.0 - last.0) as f32, (p.1 - last.1) as f32);
                    let o = &mut v.orbit;
                    match b {
                        MouseButton::Left => {
                            o.yaw -= dx * 0.008;
                            o.pitch = (o.pitch + dy * 0.008).clamp(-1.5, 1.5);
                        }
                        _ => {
                            // pan in the view plane
                            let k = o.distance * 0.0015;
                            let (cy, sy) = (o.yaw.cos(), o.yaw.sin());
                            o.center[0] -= dx * k * cy;
                            o.center[2] += dx * k * sy;
                            o.center[1] += dy * k;
                        }
                    }
                    v.window.request_redraw();
                }
                self.last = Some(p);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let s = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                if let Some(v) = self.view.as_mut() {
                    let min = v.orbit.radius * 0.02;
                    v.orbit.distance = (v.orbit.distance * 0.88f32.powf(s)).max(min);
                }
                self.redraw();
            }
            _ => {}
        }
    }
}

impl App {
    fn redraw(&self) {
        if let Some(v) = &self.view {
            v.window.request_redraw();
        }
    }
}

/// Opens the window and runs it until it is closed.
pub fn run(args: Args) -> Res<()> {
    let el = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
    el.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        args,
        view: None,
        error: None,
        drag: None,
        last: None,
    };
    el.run_app(&mut app).map_err(|e| format!("event loop: {e}"))?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}
