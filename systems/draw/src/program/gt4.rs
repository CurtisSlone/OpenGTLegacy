//! GT4's car program: the car drawn from its drawing facts (`Car.draw`).
//!
//! * **Alpha, from the GS state** of each range's draws (`content/titles/gt4` `walk.rs` reads
//!   it): a frame-alpha pass (FBMSK 0x00FFFFFF, or a blend weighted by the frame's alpha, ALPHA C = Ad) is left out; a
//!   blend `(Cs - 0) As + Cd` adds; other blends blend; the rest is opaque, cut at the lowest texel alpha the test
//!   keeps (TEST ATE / ATST / AREF; a fail mode that still writes color keeps every texel) where the draw's picture
//!   has texels under it. A blend under a test that passes only full alpha was split by the installer into the
//!   texels that pass (opaque, cut at the test) and those that fail (blended): each range says which side it holds.
//!   A material drawn only in one brake state is cut at the test (its alt texture swaps a clear picture in). This is
//!   exactly the rule the installer applied to the shared fields: the program reproduces today's picture.
//! * **Roles:** the passes the shared fields leave out (the light-shadow hull, sheen, frame-alpha masks) are never
//!   drawn as meshes of the car.
//! * **The light-shadow hull** (body model 1 of the level drawn): drawn sheared onto the ground along the course's
//!   car light, as GT3 draws its node 1 and legacy drew GT4's (its): a point at height
//!   y moves by `-L.xz / L.y` per meter of height and is flattened (kept invertible, y x 0.001) 2 cm over the ground;
//!   colored the course's car shadow color divided by the frame's exposure (GT4 divides it by `Env0` +0x38), its
//!   alpha the hull's vertex coverage times the shadow's alpha; normal blending, no depth writes, drawn before the
//!   body. Only on a course (a frame with a course's light and car shadow); a studio light draws no hull.

use engine_render::{DrawItem, Mat4, MeshId, mat4_mul};
use ovol::models::records::draw::{
    GsState, GsTest, MaterialFacts, NativeState, PartRole, RangeFacts, StateRun, TexelPart,
};
use ovol::models::records::material::{Alpha, Blend};

use super::{FrameState, Program};

/// How a GS draw is drawn without the frame's alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Opaque,
    Blend,
    Add,
}

const FBMSK_ALPHA_ONLY: u32 = 0x00FF_FFFF;
const PRIM_ABE: u16 = 1 << 6;

/// The draw's look; None for a pass that only the frame's alpha makes sense of (a mask writing only alpha, or a
/// sheen weighted by the frame's alpha).
pub fn look(g: &GsState) -> Option<Look> {
    if g.fbmsk & FBMSK_ALPHA_ONLY == FBMSK_ALPHA_ONLY {
        return None;
    }
    let abe = g.prim.is_some_and(|p| p & PRIM_ABE != 0);
    let (a, b, c, d) = (g.alpha & 3, (g.alpha >> 2) & 3, (g.alpha >> 4) & 3, (g.alpha >> 6) & 3);
    if abe && c == 1 {
        return None;
    }
    if abe {
        return Some(if (a, b, c, d) == (0, 2, 0, 1) {
            Look::Add
        } else {
            Look::Blend
        });
    }
    Some(Look::Opaque)
}

/// The lowest picture alpha (GS alpha x 2) that passes the test (0: every texel): ATST 1 ALWAYS, 5 GEQUAL, 6
/// GREATER; any other method read as GREATER 0x3F.
pub fn pass_min(t: &GsTest) -> u8 {
    if !t.ate {
        return 0;
    }
    let r = u16::from(t.aref);
    let min = match t.atst {
        1 => 0,
        5 => 2 * r,
        6 => 2 * r + 1,
        _ => 0x80,
    };
    min.min(255) as u8
}

/// The lowest picture alpha the test keeps: [`pass_min`], or 0 when the fail mode still writes color (AFAIL 1
/// FB_ONLY, 3 RGB_ONLY).
pub fn keep_min(t: &GsTest) -> u8 {
    if matches!(t.afail, Some(1 | 3)) { 0 } else { pass_min(t) }
}

/// The draws' state.
fn gs(states: &[NativeState], r: &StateRun) -> Result<GsState, String> {
    match states.get(r.state as usize) {
        Some(NativeState::Gs(g)) => Ok(*g),
        Some(NativeState::Ps1(_)) => Err("a PS1 state in GT4 facts".into()),
        None => Err(format!("state {} past the table", r.state)),
    }
}

/// The alpha rule of a range of material `mat` from its draws' facts; None when the range is left out (a frame-alpha
/// pass). An error when its draws disagree (the installer groups ranges by look and test).
pub fn range_alpha(states: &[NativeState], mat: &MaterialFacts, range: &RangeFacts) -> Result<Option<Alpha>, String> {
    let mut out: Option<Option<Alpha>> = None;
    for r in &range.runs {
        let g = gs(states, r)?;
        let (look, keep) = match (r.texels, look(&g)) {
            (_, None) => {
                if out.is_some_and(|o| o.is_some()) {
                    return Err("a frame-alpha draw in a drawn range".into());
                }
                out = Some(None);
                continue;
            }
            (TexelPart::Whole, Some(l)) => (l, if l == Look::Opaque { keep_min(&g.test) } else { 0 }),
            (TexelPart::Passing, Some(_)) => (Look::Opaque, pass_min(&g.test)),
            (TexelPart::Failing, Some(_)) => (Look::Blend, 0),
        };
        let cut = keep > 0
            && mat
                .texels
                .is_some_and(|t| (t.clear > 0 || t.partial > 0) && t.min < keep);
        let alpha = match look {
            Look::Blend => Alpha::Blend {
                mode: Blend::Alpha,
                stp: false,
            },
            Look::Add => Alpha::Blend {
                mode: Blend::Add,
                stp: false,
            },
            Look::Opaque if cut || mat.when.is_some() => Alpha::Clip {
                cutoff: (f32::from(keep.max(1)) - 0.5) / 255.0,
            },
            Look::Opaque => Alpha::Opaque,
        };
        match out {
            None => out = Some(Some(alpha)),
            Some(Some(a)) if a == alpha => {}
            _ => return Err("draws of one range disagree on their alpha".into()),
        }
    }
    out.ok_or_else(|| "a range with no draws".to_string())
}

/// Whether a part of this role is drawn as a mesh of the car (the hull, sheen and masks are not: the hull is drawn
/// sheared by [`Gt4Car::frame`], the frame-alpha passes need the frame's alpha). The brake discs' added glow is not
/// either: GT4's VM sets its strength (no input of the game's own carries it), and legacy leaves it out unless asked
/// (gt4-ovol
/// `render.rs` RENDER-PASS-GT4, `Gt4CarOpts::brake_glow` off, `PSX_GT4_BRAKE_GLOW=on`); drawn always it lit every
/// car at rest.
pub fn draws_role(role: PartRole) -> bool {
    !matches!(
        role,
        PartRole::LightShadowHull | PartRole::Sheen | PartRole::Mask | PartRole::EnvironmentPass | PartRole::BrakeGlow
    )
}

/// How far over the ground the sheared hull lies (meters): GT3's shadows are lifted 2 cm.
pub const HULL_LIFT_M: f32 = 0.02;
/// The sheared hull's height scale (kept invertible, as GT3 Revisited's draw and legacy did).
pub const HULL_FLAT: f32 = 1e-3;
/// The lowest light (its height in the car's frame, the light direction normalized) that throws a hull: lower
/// suns would throw it past any sensible length.
pub const HULL_MIN_LIGHT_Y: f32 = 0.05;

/// A hull ready to draw: its mesh (white, the coverage in the vertex alpha), the car item it follows and the
/// placement relative to that item.
#[derive(Clone, Copy, Debug)]
pub struct Hull {
    pub mesh: MeshId,
    /// The body level's item in the drawable (the hull follows its transform).
    pub follows: usize,
}

/// GT4's car program for one loaded car.
#[derive(Clone, Debug, Default)]
pub struct Gt4Car {
    pub hulls: Vec<Hull>,
}

/// The shear onto the ground (car frame, y up) along the light toward `l` (car frame): `x' = x + d.x y`,
/// `y' = 0.001 y + lift`, `z' = z + d.z y` with `d = -l.xz / l.y`. None when the light is too low.
pub fn shear(l: [f32; 3]) -> Option<Mat4> {
    let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
    if !n.is_normal() {
        return None;
    }
    let l = l.map(|c| c / n);
    if l[1] < HULL_MIN_LIGHT_Y {
        return None;
    }
    let (dx, dz) = (-l[0] / l[1], -l[2] / l[1]);
    Some([
        [1.0, 0.0, 0.0, 0.0],
        [dx, HULL_FLAT, dz, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, HULL_LIFT_M, 0.0, 1.0],
    ])
}

/// `toward` (world) in the frame of the item placed by `m` (its linear part inverted; None when singular).
pub fn into_item(m: &Mat4, toward: [f32; 3]) -> Option<[f32; 3]> {
    let a = |c: usize, r: usize| m[c][r];
    let det = a(0, 0) * (a(1, 1) * a(2, 2) - a(2, 1) * a(1, 2)) - a(1, 0) * (a(0, 1) * a(2, 2) - a(2, 1) * a(0, 2))
        + a(2, 0) * (a(0, 1) * a(1, 2) - a(1, 1) * a(0, 2));
    if !det.is_normal() {
        return None;
    }
    // the inverse's row r is the cross product of columns r+1, r+2 over the determinant
    let col = |c: usize| [a(c, 0), a(c, 1), a(c, 2)];
    let cross = |u: [f32; 3], v: [f32; 3]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let dot = |u: [f32; 3], v: [f32; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    Some(std::array::from_fn(|r| {
        dot(cross(col((r + 1) % 3), col((r + 2) % 3)), toward) / det
    }))
}

/// The hull's tint on a course: the shadow color (`Env0` +0xA60..+0xA68, 0..1 as stored: 0 to 0.04 on the courses
/// looked at) divided by the frame's exposure, as GT4 does (0038F240); the shadow's alpha (+0xA6C as stored,
/// 0.75 to 1.7) as the alpha scale, not clamped over 1 (the coverage times it saturates in the target).
pub fn hull_tint(shadow: [f32; 4], exposure: Option<f32>) -> [f32; 4] {
    let e = exposure.filter(|e| e.is_finite() && *e > 0.0).unwrap_or(1.0);
    let c = |x: f32| (x / e).clamp(0.0, 1.0);
    [c(shadow[0]), c(shadow[1]), c(shadow[2]), shadow[3].max(0.0)]
}

impl Program for Gt4Car {
    fn name(&self) -> &'static str {
        "gt4 car"
    }

    fn frame(&self, state: &FrameState, items: &[DrawItem], out: &mut Vec<DrawItem>) {
        if let Some(c) = state.course
            && let Some(shadow) = c.shadow
        {
            for h in &self.hulls {
                let Some(body) = items.get(h.follows) else { continue };
                let Some(s) = into_item(&body.transform, c.light.toward).and_then(shear) else {
                    continue;
                };
                out.push(DrawItem {
                    tint: hull_tint(shadow, c.exposure),
                    ..DrawItem::new(h.mesh, mat4_mul(&body.transform, &s))
                });
            }
        }
        out.extend_from_slice(items);
    }

    fn posed(&self, map: &[Option<usize>]) -> std::sync::Arc<dyn Program> {
        std::sync::Arc::new(Gt4Car {
            hulls: self
                .hulls
                .iter()
                .filter_map(|h| {
                    map.get(h.follows)
                        .copied()
                        .flatten()
                        .map(|follows| Hull { follows, ..*h })
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests;
