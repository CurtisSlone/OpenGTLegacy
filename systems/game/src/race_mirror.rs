//! MIRROR: the rear-view mirror of the race's hood view.
//! GT2's in-car view draws one (ovl0 `80029480` race_render_view, before the main view):
//!
//! * **When**: the view wants it (the in-car view, not looking back: view +0x109), one view (not the split screen),
//!   race kind != 0, two or more video fields a frame. The race camera writes the mirror's shot
//!   ([`camera::Mirror`], the view's [`camera::CameraShot::mirror`]); the drawing shows it in the hood view.
//! * **Eye**: a copy of the view moved 13107 / 65536 m (0.2 m) up and 32768 / 65536 m (0.5 m) back along its own
//!   axes, turned -32 / 4096 of a turn about its x axis and scaled (1, 1, -1): it looks backward, pitched 2.8 degrees
//!   down, mirrored left-right (det -1).
//! * **Lens and window**: H 120 over a 120 x 32 window (square pixels, centered), drawn at (100, 20) of the 320 x 240
//!   screen: top center.
//! * **Frame**: two black outlines (resident `8007E690`, a flat polyline 0x48 of color 0): the window's edge and one
//!   pixel inside it.
//! * **What it draws** (mode 1): the track's low mesh (no trackside objects, billboards, glows or sky dome; the sky's
//!   horizon fills only), the cars at level 2 (`800140A4`: CarDrawInfo +0 = 3) with their wheels, up to a depth key
//!   of 0x63FFFF (about 100 m) from the eye, no tire smoke; the own car not at all in an inside view (+0x108).
//!
//! The game's own: the same eye and lens from the race camera (the in-car eye, not the hood eye: the mirror is GT2's;
//! [`camera::CameraShot::mirror_view`]), rendered unmirrored into a small target at twice the window's pixels and
//! drawn left-right flipped over the race picture (the same picture as det -1), with the black frame. Unlike GT2's it shows the whole course with its sky and
//! trackside objects, and every car with its own model; the course's horizon fills lie under the
//! sky as the clear color and a ground plane.

use engine_render::{
    Camera, DrawItem, Layer, MaterialDesc, MeshData, MeshId, Overlay, Quad2d, Range, Renderer, TargetId, TextureId,
    Vertex, VertexColorMode,
};

use crate::race_draw::{CarPick, Res};

/// GT2's screen, pixels.
pub const SCREEN: [u32; 2] = [320, 240];
/// The mirror's window on GT2's screen: x, y, width, height (`80029480`).
pub const WINDOW: [u32; 4] = [100, 20, 120, 32];
/// The LOD zoom GT2's view set-up derives from the mirror's lens (`((max(W, h) / 2) << 12) / H` / 4096).
pub const LOD_ZOOM: f64 = 0.5;
/// The frame: GT2 pixels of black inside the window's edge (two one-pixel outlines).
pub const BORDER: u32 = 2;
/// The car level GT2 forces in the mirror (CarDrawInfo +0 = 3: level 2).
pub const CAR_LEVEL: u8 = 2;
/// The mirror is drawn at this many pixels per window pixel and averaged down (its edges smooth, still cheap).
pub const SUPERSAMPLE: u32 = 2;
/// The HUD layout's safe margin ([`hud::Layout::safe`]'s default): the mirror keeps to the top of the same area as
/// the HUD's blocks.
pub const SAFE: f32 = 0.035;

/// The mirror's rectangle (x, y, width, height, pixels) on a `w` x `h` picture: GT2's window at the HUD's whole scale
/// (`hud::placement`'s rule: the largest whole number of pixels per GT2 pixel that fits 320 x 240, at least 1),
/// centered across, its top GT2's 20 pixels under the top of the HUD's area (the safe margin, never lower than where
/// a centered 320 x 240 screen would start). None: the picture is narrower than the mirror.
pub fn rect(w: u32, h: u32) -> Option<[u32; 4]> {
    let (wf, hf) = (w as f32, h as f32);
    let s = (wf / SCREEN[0] as f32).min(hf / SCREEN[1] as f32).floor().max(1.0) as u32;
    let (mw, mh) = (WINDOW[2] * s, WINDOW[3] * s);
    if mw > w || mh > h {
        return None;
    }
    let top = (SAFE * hf).min(((hf - (SCREEN[1] * s) as f32) / 2.0).max(0.0)).floor() as u32;
    let y = top + WINDOW[1] * s;
    if y + mh > h {
        return None;
    }
    Some([(w - mw) / 2, y, mw, mh])
}

/// GT2's mirror pick for a car (`800140A4` mode 1 -> `80067354`): the level forced to [`CAR_LEVEL`] (the car's last
/// level when it has fewer), the wheels by GT2's measure (`dz`: the distance times [`LOD_ZOOM`]; the black ghost has
/// none), no shadow (a level-2 car's).
pub fn pick(dz: f64, levels: usize, light_row: u8) -> CarPick {
    let level = CAR_LEVEL.min(levels.saturating_sub(1).min(usize::from(u8::MAX)) as u8);
    let wheels = match () {
        _ if light_row < 3 && dz < 6.0 => Some(0),
        _ if light_row < 3 && dz < 12.0 => Some(1),
        _ if light_row < 3 && dz < 24.0 => Some(2),
        _ => None,
    };
    CarPick {
        level: Some(level),
        wheels,
        shadow: false,
    }
}

/// The quads that place the mirror's picture (`tex`, `tw` x `th` texels) on the race picture at `rect`: the picture
/// read smooth (averaging [`SUPERSAMPLE`]) and flipped left-right, then GT2's black frame ([`BORDER`] GT2 pixels at
/// the rectangle's scale) over its edge.
pub fn quads(rect: [u32; 4], tex: TextureId, tw: u32, th: u32) -> Vec<Quad2d> {
    let [x, y, w, h] = rect.map(|v| v as f32);
    let (tw, th) = (tw as f32, th as f32);
    let picture = Quad2d {
        pts: [[x, y], [x + w, y], [x, y + h], [x + w, y + h]],
        // flipped: the left edge reads the texture's right
        uvs: [[tw, 0.0], [0.0, 0.0], [tw, th], [0.0, th]],
        colors: [[128; 3]; 4],
        texture: Some(tex),
        semi: None,
    }
    .smooth();
    let b = (BORDER * rect[2] / WINDOW[2]) as f32;
    let bar =
        |x0: f32, y0: f32, x1: f32, y1: f32| Quad2d::shaded([[x0, y0], [x1, y0], [x0, y1], [x1, y1]], [[0; 3]; 4]);
    vec![
        picture,
        bar(x, y, x + w, y + b),
        bar(x, y + h - b, x + w, y + h),
        bar(x, y + b, x + b, y + h - b),
        bar(x + w - b, y + b, x + w, y + h - b),
    ]
}

/// The mirror's target and its texture, and the ground plane under its horizon.
pub struct MirrorTarget {
    pub target: TargetId,
    pub texture: TextureId,
    pub size: (u32, u32),
    /// The ground fill (a flat plane under the eye, drawn first; None: the course has no horizon fills).
    pub ground: Option<MeshId>,
}

/// How far the ground plane reaches from the eye, meters (its edge 1 m under the eye sits 0.006 degrees under the
/// horizon).
const GROUND_REACH_M: f32 = 10_000.0;

impl MirrorTarget {
    /// A target of `w` x `h` pixels (`spare`, an earlier race's, made that size; None: a new one) and the ground of
    /// `below` (the course's fill under the horizon; None: none).
    pub fn new(
        r: &mut dyn Renderer,
        w: u32,
        h: u32,
        below: Option<[f32; 3]>,
        spare: Option<TargetId>,
    ) -> Res<MirrorTarget> {
        let target = match spare {
            Some(t) => {
                r.resize_target(t, w, h).map_err(|e| e.to_string())?;
                t
            }
            None => r.create_target(w, h).map_err(|e| e.to_string())?,
        };
        let texture = r.target_texture(target).map_err(|e| e.to_string())?;
        let ground = match below {
            Some(c) => Some(ground_mesh(r, c)?),
            None => None,
        };
        Ok(MirrorTarget {
            target,
            texture,
            size: (w, h),
            ground,
        })
    }

    /// Resized to `w` x `h` (the texture taken again).
    pub fn resize(&mut self, r: &mut dyn Renderer, w: u32, h: u32) -> Res<()> {
        if self.size == (w, h) {
            return Ok(());
        }
        r.resize_target(self.target, w, h).map_err(|e| e.to_string())?;
        self.texture = r.target_texture(self.target).map_err(|e| e.to_string())?;
        self.size = (w, h);
        Ok(())
    }

    /// The ground item for `camera`: the plane 1 m under the eye in the sky layer (drawn first, under everything),
    /// its color kept off the frame's `exposure`.
    pub fn ground_item(&self, camera: &Camera, exposure: f32) -> Option<DrawItem> {
        let mesh = self.ground?;
        let mut t = engine_render::mat4_identity();
        t[3][0] = camera.eye[0];
        t[3][1] = camera.eye[1] - 1.0;
        t[3][2] = camera.eye[2];
        let k = if exposure > 1e-6 { 1.0 / exposure } else { 1.0 };
        Some(DrawItem {
            layer: Layer::Sky,
            tint: [k, k, k, 1.0],
            ..DrawItem::new(mesh, t)
        })
    }
}

/// A flat unlit plane of color `c` around its origin (y 0), [`GROUND_REACH_M`] each way.
fn ground_mesh(r: &mut dyn Renderer, c: [f32; 3]) -> Res<MeshId> {
    let material = r
        .create_material(&MaterialDesc {
            base_color: [c[0], c[1], c[2], 1.0],
            vertex_color: VertexColorMode::Modulate,
            lit: false,
            ..MaterialDesc::default()
        })
        .map_err(|e| format!("mirror ground: {e}"))?;
    let g = GROUND_REACH_M;
    let v = |x: f32, z: f32| Vertex {
        position: [x, 0.0, z],
        normal: [0.0, 1.0, 0.0],
        uv: [0.0, 0.0],
        color: [255; 4],
    };
    r.create_mesh(&MeshData {
        vertices: vec![v(-g, -g), v(g, -g), v(-g, g), v(g, g)],
        indices: vec![0, 2, 1, 1, 2, 3],
        ranges: vec![Range {
            first: 0,
            count: 6,
            material,
        }],
    })
    .map_err(|e| format!("mirror ground: {e}"))
}

/// The overlay that draws `quads` in the target's pixels.
pub fn overlay(quads: &[Quad2d]) -> Overlay<'_> {
    Overlay {
        scale: 1,
        origin: [0, 0],
        quads,
    }
}

#[cfg(test)]
mod tests;
