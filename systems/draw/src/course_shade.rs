//! A GT3 / GT4 course's look record (`Course.look`) for the renderer:
//!
//! * at load, each material's own light ([`course_mats`]): pre-lit materials as their colors say, lit materials
//!   (GT3's kind 1 packets, GT4's lit shapes) lit per vertex normal by the course's first scene light that is on with
//!   the material's own terms, clamped as the GS clamps (255 / 128); the sky and the backdrop as stored. No fog
//!   (SKYLIGHT: the game draws no fog or haze; `Lighting.fog` stays in the record);
//! * each frame, the items the main view's visibility list leaves out hidden ([`CourseLists::hide`]). The billboards are
//!   `Placement::SpriteYaw` instances: the sprite rules turn them (G3c, the course look's drawing half).
//!
//! Title-neutral: everything comes from the record. What is not drawn yet: the lamp glows (stored), a second scene
//! light (four GT4 courses light with two), GT4's specular part.

use std::collections::BTreeSet;

use engine_render::{Light, OwnLight, Shading};
use ovol::models::records::course::{Course, MaterialLight, VisGrid};

use crate::{ItemsView, Report};

/// A course material's own light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CourseMat {
    /// Lit with these terms (the record's, times its color scale); None: drawn unlit, as its colors say.
    pub lit: Option<Shading>,
    pub shade: OwnLight,
}

/// The GS's ceiling on a lit sum: 255 over 0x80 = 1.0.
const GS_MAX: f32 = 255.0 / 128.0;

/// The light a course's lit materials take: its first scene light that is on with a direction (its second color
/// as the light), with the ambient the sum of every scene light that is on (their first colors). None: no scene
/// light on (night courses: GT3's and GT4's lit packets keep their stored colors).
fn scene_light(course: &Course, report: &mut Report) -> Option<Light> {
    let l = course.lighting.as_ref()?;
    let on: Vec<_> = l.scene_lights.iter().filter(|s| s.on).collect();
    let rgb = |c: [f32; 4]| [c[0], c[1], c[2]];
    let ambient = on
        .iter()
        .fold([0.0f32; 3], |a, s| std::array::from_fn(|k| a[k] + s.colors[0][k]));
    let mut lights = on
        .iter()
        .filter(|s| (s.toward[0] * s.toward[0] + s.toward[1] * s.toward[1] + s.toward[2] * s.toward[2]).is_normal());
    let first = lights.next()?;
    if lights.next().is_some() {
        report.note("course scene lights: the first drawn, the others' diffuse part left out");
    }
    Some(Light::new(first.toward, rgb(first.colors[1]), ambient))
}

/// Per material of `course` (in `Course.materials` order), its own light; empty when the record has no
/// look (GT1, GT2, own content: drawn as before).
pub(crate) fn course_mats(course: &Course, report: &mut Report) -> Vec<Option<CourseMat>> {
    let Some(look) = &course.look else {
        return Vec::new();
    };
    if look.materials.len() != course.materials.len() {
        report.note("course look: its material list does not match the materials: not applied");
        return Vec::new();
    }
    if course.lighting.as_ref().is_some_and(|l| l.fog.is_some()) {
        report.note("course fog: not drawn (no fog in the remaster)");
    }
    let light = scene_light(course, report);
    let mut lit_left = false;
    let out = look
        .materials
        .iter()
        .map(|m| match m {
            MaterialLight::Sky => None,
            MaterialLight::Prelit => Some(CourseMat {
                lit: None,
                shade: OwnLight {
                    light: None,
                    light_max: None,
                },
            }),
            MaterialLight::Lit(t) => match light {
                Some(l) => {
                    let s = |v: [f32; 3]| v.map(|x| x * t.scale);
                    Some(CourseMat {
                        lit: Some(Shading::plain(s(t.ambient), s(t.diffuse), s(t.emission))),
                        shade: OwnLight {
                            light: Some(l),
                            light_max: Some(GS_MAX),
                        },
                    })
                }
                None => {
                    lit_left = true;
                    Some(CourseMat {
                        lit: None,
                        shade: OwnLight {
                            light: None,
                            light_max: None,
                        },
                    })
                }
            },
        })
        .collect();
    if lit_left {
        report.note("course lit materials with no scene light on: drawn as stored");
    } else if look.materials.iter().any(|m| matches!(m, MaterialLight::Lit(_))) {
        report.note("course lit materials: the course's scene light on their normals");
    }
    out
}

/// The course model's model an instance draws (its extras' `gt4_model`), for the visibility lists.
pub(crate) fn model_of(extras: &str) -> Option<u16> {
    let (_, rest) = extras.split_once("\"gt4_model\":")?;
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The look's per-frame rule over a drawn course: which items the visibility lists draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseLists {
    /// Per item of the course's [`Drawable`]: the course model's model it draws (None: drawn whatever the lists
    /// say: the sky, the backdrop, the after-cars set).
    pub models: Vec<Option<u16>>,
    /// The main view's visibility grid (None: every model drawn).
    pub visibility: Option<VisGrid>,
}

impl CourseLists {
    /// The models the main view's list draws for a camera at `eye` (GT4 `VisionList::getVoronoi`: the grid cell
    /// under the eye, clamped to the grid, then that cell's point nearest the eye in 3D, the first on ties). None: no
    /// grid, or an empty cell (every model drawn).
    pub fn list(&self, eye: [f32; 3]) -> Option<&[u16]> {
        let g = self.visibility.as_ref()?;
        let (nx, nz) = (i64::from(g.cells_xz[0]), i64::from(g.cells_xz[1]));
        let ix = (((eye[0] - g.origin[0]) * nx as f32 * g.inverse[0]) as i64).clamp(0, nx - 1);
        let iz = (((eye[2] - g.origin[1]) * nz as f32 * g.inverse[1]) as i64).clamp(0, nz - 1);
        let cell = g.cells.get((iz * nx + ix) as usize)?;
        let mut best: Option<(f32, u32)> = None;
        for &pi in cell {
            let Some((li, p)) = g.points.get(pi as usize) else {
                continue;
            };
            let d: f32 = (0..3).map(|k| (p[k] - eye[k]).powi(2)).sum();
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, *li));
            }
        }
        best.and_then(|(_, li)| g.lists.get(li as usize)).map(Vec::as_slice)
    }

    /// Hides, in `view`, the items of a drawable of `n` items whose model the main view's list for a camera at
    /// `eye` leaves out (their door 0; the others keep theirs).
    pub fn hide(&self, eye: [f32; 3], view: &mut ItemsView, n: usize) {
        let Some(l) = self.list(eye) else { return };
        let drawn: BTreeSet<u16> = l.iter().copied().collect();
        if view.doors.len() < n {
            view.doors.resize(n, 1.0);
        }
        for (k, m) in self.models.iter().enumerate().take(n) {
            if let Some(m) = m
                && !drawn.contains(m)
            {
                view.doors[k] = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests;
