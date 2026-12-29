//! The car view: an installed car drawn the Showroom way (the draw system's adapter, the
//! car's own reflection maps for GT2, a studio light for the lit titles, GT2's menu floor disc), for the tile
//! pictures drawn once at load and for the live turntable a tile asks for (`turntable: true`).
//!
//! The turntable is GT2's GT Mode car view: the camera, not the
//! car, turns around the car's floor point at a fixed distance and pitch, with a lens fitted to the picture's
//! height (the width only crops) and the floor point at a set part of the height; the floor disc stays still. The
//! game's speed is the layout's (`seconds_per_turn`; GT2 turns once in 5.69 s). It is drawn every frame into its own
//! offscreen target, one texel per art pixel of the tile, and the overlay reads that target as a texture
//! (`Renderer::target_texture`): no read back. Off screen it is not drawn and does not turn.

use camera::orbit::{self, CarFraming, LookAt, Spin};
use engine_render::{
    AlphaMode, Camera, Cull, DrawItem, MaterialDesc, MeshData, MeshId, Range, Renderer, TargetId, TextureId, Vertex,
    VertexColorMode, mat4_identity,
};
use ovol::io::Ovol;
use draw::{CarCoat, CarOptions, Decorator, Drawable, Scene, StudioLight, Title};

use crate::layout::{CarView, Rgb};

/// GT2's menu floor: a disc on the car's floor, its center color fading to the rim color, drawn from a camera that
/// does not turn (a disc looks the same from any yaw). Unlit; just under the wheels so they stand on it.
pub struct FloorDisc {
    mesh: Option<MeshId>,
}

/// The rim points of GT2's floor disc (resident `8006C184`: 24 around).
const FLOOR_SIDES: u32 = 24;

impl FloorDisc {
    /// The disc under `base`'s bounds (none without bounds).
    pub fn new(r: &mut dyn Renderer, base: &Drawable, radius_m: f32, center: Rgb, rim: Rgb) -> Res<FloorDisc> {
        let Some((lo, hi)) = base.bounds else {
            return Ok(FloorDisc { mesh: None });
        };
        let (cx, cz) = (0.5 * (lo[0] + hi[0]), 0.5 * (lo[2] + hi[2]));
        // a centimeter under the lowest point: the tires and the shadow stay over it
        let y = lo[1] - 0.01;
        let v = |x: f32, z: f32, c: Rgb| Vertex {
            position: [x, y, z],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0; 2],
            color: [c[0], c[1], c[2], 255],
        };
        let mut vertices = vec![v(cx, cz, center)];
        for i in 0..FLOOR_SIDES {
            let a = i as f32 / FLOOR_SIDES as f32 * std::f32::consts::TAU;
            vertices.push(v(cx + radius_m * a.cos(), cz + radius_m * a.sin(), rim));
        }
        let mut indices = Vec::new();
        for i in 0..FLOOR_SIDES {
            indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % FLOOR_SIDES]);
        }
        let material = r
            .create_material(&MaterialDesc {
                alpha: AlphaMode::Opaque,
                vertex_color: VertexColorMode::Modulate,
                cull: Cull::None,
                lit: false,
                ..MaterialDesc::default()
            })
            .map_err(|e| e.to_string())?;
        let count = indices.len() as u32;
        let mesh = r
            .create_mesh(&MeshData {
                vertices,
                indices,
                ranges: vec![Range {
                    first: 0,
                    count,
                    material,
                }],
            })
            .map_err(|e| e.to_string())?;
        Ok(FloorDisc { mesh: Some(mesh) })
    }
}

impl Decorator for FloorDisc {
    fn name(&self) -> &str {
        "floor-disc"
    }

    fn decorate(&self, _base: &Drawable, scene: &mut Scene) {
        if let Some(mesh) = self.mesh {
            scene.add(DrawItem::new(mesh, mat4_identity()));
        }
    }
}

type Res<T> = Result<T, String>;

/// A car as the menus draw it: its drawable and the decorators of the car view (the studio light, the shared coat on
/// the studio probe, the floor disc).
pub struct MenuCar {
    pub base: Drawable,
    decorators: Vec<Box<dyn Decorator>>,
    pub clear: [f32; 4],
}

impl MenuCar {
    /// Car `id` from `o` in paint variant `variant` (0: as installed), on the wheels its set-up word `wheel` names
    /// (None: its own), with the car view's look. Its renderer resources stay until the renderer's `clear_resources`.
    pub fn load(r: &mut dyn Renderer, o: &Ovol, id: &str, variant: u32, wheel: Option<u32>, v: &CarView) -> Res<MenuCar> {
        // (an install from before the wheels' pictures, or one without this wheel: the car's own)
        let hub = wheel.and_then(|w| {
            draw::wheels::hub_of(o, w)
                .unwrap_or_else(|e| {
                    crate::log(&format!("car view: {id}: its own wheels are shown: {e}"));
                    None
                })
        });
        let opts = CarOptions {
            variant,
            hub,
            ..CarOptions::default()
        };
        let mut c = draw::load_car(r, o, id, &opts).map_err(|e| e.to_string())?;
        // the one shared coat (COAT) on the studio probe: no title gloss (GT2's sphere map, GT3 / GT4's specular)
        let coat = CarCoat::on(&mut c, draw::studio_env(r)?);
        let base = c.base;
        let title = match base.title {
            Some(Title::Gt1) => "gt1",
            Some(Title::Gt2) => "gt2",
            Some(Title::Gt3) => "gt3",
            Some(Title::Gt4) => "gt4",
            None => "",
        };
        let exposure = v.exposure.get(title).copied().unwrap_or(1.0).max(0.01);
        let mut decorators: Vec<Box<dyn Decorator>> = vec![
            Box::new(StudioLight {
                toward: v.light.toward,
                color: v.light.color,
                ambient: v.light.ambient,
                exposure,
            }),
            Box::new(coat),
        ];
        if let Some(f) = &v.floor {
            // the floor looks the same under any exposure
            let dim = |c: Rgb| c.map(|x| (f32::from(x) / exposure).round().clamp(0.0, 255.0) as u8);
            decorators.push(Box::new(FloorDisc::new(
                r,
                &base,
                f.radius_m,
                dim(f.center),
                dim(f.rim),
            )?));
        }
        let f = |c: u8| f32::from(c) / 255.0;
        Ok(MenuCar {
            base,
            decorators,
            clear: [f(v.clear[0]), f(v.clear[1]), f(v.clear[2]), 1.0],
        })
    }

    /// The frame seen by `camera`.
    pub fn scene(&self, camera: Camera) -> Scene {
        let d: Vec<&dyn Decorator> = self.decorators.iter().map(|b| b.as_ref()).collect();
        let mut s = Scene::decorated(&self.base, camera, &d);
        s.clear = self.clear;
        s
    }

    /// The car's floor point: the middle of its bounds at their lowest point.
    pub fn floor_point(&self) -> [f32; 3] {
        let (lo, hi) = self.base.bounds.unwrap_or(([-1.0; 3], [1.0; 3]));
        [0.5 * (lo[0] + hi[0]), lo[1], 0.5 * (lo[2] + hi[2])]
    }
}

/// GT2's GT Mode car-view camera (`camera::orbit::car_view`) at `yaw` for a picture of `aspect` (width / height),
/// framed by the layout's car view.
pub fn orbit_camera(floor: [f32; 3], yaw: f32, aspect: f32, v: &CarView) -> Camera {
    let framing = CarFraming {
        pitch_deg: v.pitch_deg,
        distance_m: v.distance_m,
        focal_per_height: v.focal_per_height,
        floor_at: v.floor_at,
        fit_aspect: v.fit_aspect,
    };
    drawn(orbit::car_view(floor, yaw, aspect, &framing))
}

/// The renderer's camera for a camera system's answer (a centered lens, square pixels).
pub fn drawn(l: LookAt) -> Camera {
    Camera {
        eye: l.eye,
        target: l.target,
        up: l.up,
        fov_y: l.fov_y,
        near: l.near,
        center: [0.0, 0.0],
        x_scale: 1.0,
    }
}

/// Whether a rectangle (x, y, w, h) shows in the visible part of the strip (x0, y0, x1, y1).
pub fn on_screen(r: [f32; 4], view: [f32; 4]) -> bool {
    r[0] < view[2] && r[0] + r[2] > view[0] && r[1] < view[3] && r[1] + r[3] > view[1]
}

/// A live turntable: the car, its target (one texel per art pixel of the tile) read as a texture, and its spin.
pub struct Turntable {
    pub car: MenuCar,
    pub target: TargetId,
    pub texture: TextureId,
    pub size: (u32, u32),
    pub spin: Spin,
}

impl Turntable {
    pub fn new(r: &mut dyn Renderer, car: MenuCar, size: (u32, u32), v: &CarView) -> Res<Turntable> {
        let target = r.create_target(size.0, size.1).map_err(|e| e.to_string())?;
        let texture = r.target_texture(target).map_err(|e| e.to_string())?;
        Ok(Turntable {
            car,
            target,
            texture,
            size,
            spin: Spin::new(v.start_yaw_deg.to_radians()),
        })
    }

    /// Draws the car at its spin's angle into the target (call only when the tile shows).
    pub fn draw(&self, r: &mut dyn Renderer, v: &CarView) -> Res<()> {
        let cam = orbit_camera(
            self.car.floor_point(),
            self.spin.yaw,
            self.size.0 as f32 / self.size.1 as f32,
            v,
        );
        let scene = self.car.scene(cam);
        r.render(self.target, &scene.frame()).map_err(|e| e.to_string())
    }
}

/// The turn rate, radians a second.
pub fn rate(v: &CarView) -> f32 {
    orbit::rate(v.seconds_per_turn)
}

#[cfg(test)]
mod tests;
