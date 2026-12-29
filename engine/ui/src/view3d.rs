//! A 3D view inside the panels: an offscreen target the size of its rectangle, shown as an egui image (the target's
//! texture, no read back), an orbit camera around an item's bounds with named views, mouse orbit, pan and zoom.
//!
//! The world frame: right-handed, +y up, meters, a car's front toward -z, its right toward +x.

use engine_render::{Camera, Renderer, TargetId, TextureId};

use crate::Res;
use crate::shell::Gfx;

/// A named camera direction around an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NamedView {
    /// Seen from in front (from -z).
    Front,
    /// From behind (from +z).
    Rear,
    /// From the item's right (from +x).
    Side,
    /// From the front right, a little above.
    ThreeQuarter,
    /// From above (a little turned, so the up direction stays defined).
    Top,
}

impl NamedView {
    pub const ALL: [NamedView; 5] = [
        NamedView::Front,
        NamedView::Side,
        NamedView::ThreeQuarter,
        NamedView::Rear,
        NamedView::Top,
    ];

    pub fn name(self) -> &'static str {
        match self {
            NamedView::Front => "front",
            NamedView::Rear => "rear",
            NamedView::Side => "side",
            NamedView::ThreeQuarter => "three-quarter",
            NamedView::Top => "top",
        }
    }

    /// From its name (`three-quarter`, `front`, ...).
    pub fn parse(s: &str) -> Option<NamedView> {
        NamedView::ALL.into_iter().find(|v| v.name() == s)
    }

    /// Yaw (radians, 0 = from +z, turning toward +x), pitch (radians above the horizon) and distance in bounding
    /// radii.
    fn angles(self) -> (f32, f32, f32) {
        use std::f32::consts::{FRAC_PI_2, PI};
        match self {
            NamedView::Front => (PI, 0.08, 2.5),
            NamedView::Rear => (0.0, 0.08, 2.5),
            NamedView::Side => (FRAC_PI_2, 0.05, 2.5),
            NamedView::ThreeQuarter => (PI - 0.8, 0.3, 2.3),
            NamedView::Top => (PI - 0.3, 1.35, 2.3),
        }
    }
}

/// An orbit around a center: distance, yaw and pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub center: [f32; 3],
    pub distance: f32,
    /// Radians: 0 puts the eye toward +z, pi / 2 toward +x.
    pub yaw: f32,
    /// Radians above the horizon.
    pub pitch: f32,
    /// Half the bounds' diagonal (the zoom's limits and the near plane follow it).
    pub radius: f32,
    /// Vertical field of view, radians.
    pub fov_y: f32,
}

impl Orbit {
    /// The named view around bounds (min, max); no bounds: a 2 m box at the origin.
    pub fn fit(bounds: Option<([f32; 3], [f32; 3])>, view: NamedView) -> Orbit {
        let (lo, hi) = bounds.unwrap_or(([-1.0; 3], [1.0; 3]));
        let center = std::array::from_fn(|a| 0.5 * (lo[a] + hi[a]));
        let radius = (0..3).map(|a| (hi[a] - lo[a]).powi(2)).sum::<f32>().sqrt().max(0.1) * 0.5;
        let (yaw, pitch, k) = view.angles();
        Orbit {
            center,
            distance: radius * k,
            yaw,
            pitch,
            radius,
            fov_y: 0.7,
        }
    }

    /// The same orbit turned to another named view (center and radius kept).
    pub fn with_view(self, view: NamedView) -> Orbit {
        let (yaw, pitch, k) = view.angles();
        Orbit {
            yaw,
            pitch,
            distance: self.radius * k,
            ..self
        }
    }

    pub fn eye(&self) -> [f32; 3] {
        let (cy, sy, cp, sp) = (self.yaw.cos(), self.yaw.sin(), self.pitch.cos(), self.pitch.sin());
        let d = self.distance;
        [
            self.center[0] + d * cp * sy,
            self.center[1] + d * sp,
            self.center[2] + d * cp * cy,
        ]
    }

    pub fn camera(&self) -> Camera {
        Camera {
            eye: self.eye(),
            target: self.center,
            up: [0.0, 1.0, 0.0],
            fov_y: self.fov_y,
            near: (self.distance * 0.01).clamp(0.01, 5.0),
            center: [0.0, 0.0],
            x_scale: 1.0,
        }
    }

    /// Turns by a mouse drag of (dx, dy) pixels.
    pub fn turn(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.5, 1.5);
    }

    /// Moves the center by a drag of (dx, dy) pixels in a view `height` pixels tall (the point under the mouse
    /// follows it).
    pub fn pan(&mut self, dx: f32, dy: f32, height: f32) {
        let per_px = 2.0 * self.distance * (self.fov_y * 0.5).tan() / height.max(1.0);
        let (cy, sy, cp, sp) = (self.yaw.cos(), self.yaw.sin(), self.pitch.cos(), self.pitch.sin());
        // the camera's right and up in the world
        let right = [cy, 0.0, -sy];
        let up = [-sp * sy, cp, -sp * cy];
        for a in 0..3 {
            self.center[a] += (-dx * right[a] + dy * up[a]) * per_px;
        }
    }

    /// Zooms by wheel steps (positive: closer).
    pub fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * 0.9f32.powf(steps)).clamp(self.radius * 0.3, self.radius * 30.0);
    }
}

/// `cam` for a `w` x `h` view: a view taller than wide widens the vertical field so the horizontal one keeps the
/// camera's (a fitted object stays in view in a narrow panel).
pub fn fit_aspect(mut cam: Camera, w: u32, h: u32) -> Camera {
    if w > 0 && h > w {
        let aspect = w as f32 / h as f32;
        cam.fov_y = 2.0 * ((cam.fov_y * 0.5).tan() / aspect).atan();
    }
    cam
}

/// A 3D view: its target (made at its first show, resized with its rectangle) and the target's texture.
#[derive(Debug, Default)]
pub struct View3d {
    target: Option<TargetId>,
    texture: Option<TextureId>,
    size: (u32, u32),
    /// The renderer's resource generation the texture belongs to.
    generation: u64,
}

impl View3d {
    pub fn new() -> View3d {
        View3d::default()
    }

    /// The target (None before the first show).
    pub fn target(&self) -> Option<TargetId> {
        self.target
    }

    /// The target's size, pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Makes the target `w` x `h` pixels (made or resized as needed) and its texture current.
    pub fn ensure(&mut self, r: &mut dyn Renderer, generation: u64, w: u32, h: u32) -> Res<TargetId> {
        let (w, h) = (w.max(1), h.max(1));
        let t = match self.target {
            None => {
                let t = r.create_target(w, h).map_err(|e| e.to_string())?;
                self.texture = None;
                t
            }
            Some(t) if self.size != (w, h) => {
                r.resize_target(t, w, h).map_err(|e| e.to_string())?;
                self.texture = None;
                t
            }
            Some(t) => t,
        };
        self.target = Some(t);
        self.size = (w, h);
        if self.texture.is_none() || self.generation != generation {
            self.texture = Some(r.target_texture(t).map_err(|e| e.to_string())?);
            self.generation = generation;
        }
        Ok(t)
    }

    /// Shows the view in the space left in `ui` (`aspect`: None fills it): orbit with the left button, pan with the
    /// right or middle button, zoom with the wheel. `draw` renders into the target with the orbit's camera (the
    /// renderer and the target given). Returns the response (hover, clicks).
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        gfx: &mut Gfx<'_>,
        orbit: &mut Orbit,
        draw: impl FnOnce(&mut dyn Renderer, TargetId, Camera) -> Res<()>,
    ) -> Res<egui::Response> {
        let resp = View3d::place(ui);
        let rect = resp.rect;
        if resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            orbit.turn(d.x, d.y);
        } else if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            let d = resp.drag_delta();
            orbit.pan(d.x, d.y, rect.height());
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                orbit.zoom(scroll / 50.0);
            }
        }
        let cam = orbit.camera();
        self.draw_in(ui, gfx, rect, |r, t, (w, h)| draw(r, t, fit_aspect(cam, w, h)))?;
        Ok(resp)
    }

    /// Takes the space left in `ui` for a view (clicks and drags sensed). With [`View3d::draw_in`], for a tool that
    /// drives its own camera from the response instead of an [`Orbit`].
    pub fn place(ui: &mut egui::Ui) -> egui::Response {
        let size = ui.available_size();
        ui.allocate_exact_size(size, egui::Sense::click_and_drag()).1
    }

    /// Renders into the target sized to `rect` (`draw` gets the renderer, the target and its size in pixels) and
    /// shows it there.
    pub fn draw_in(
        &mut self,
        ui: &mut egui::Ui,
        gfx: &mut Gfx<'_>,
        rect: egui::Rect,
        draw: impl FnOnce(&mut dyn Renderer, TargetId, (u32, u32)) -> Res<()>,
    ) -> Res<()> {
        let ppp = ui.ctx().pixels_per_point();
        let (w, h) = (
            (rect.width() * ppp).round().max(1.0) as u32,
            (rect.height() * ppp).round().max(1.0) as u32,
        );
        let generation = gfx.generation();
        let t = self.ensure(gfx.renderer(), generation, w, h)?;
        draw(gfx.renderer(), t, (w, h))?;
        if let Some(tex) = self.texture {
            ui.painter().image(
                egui::TextureId::User(u64::from(tex.raw())),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
