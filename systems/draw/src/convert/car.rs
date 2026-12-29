//! Builds a car's drawable. In: the car's `Car` record and its `TexSet` (optional), read from the volume set, and
//! the caller's [`CarOptions`]. Out: a [`DrawableCar`] with one part per instance of the drawn mesh set (body or
//! night), its paints, wheels and lamps. One paint and, unless every level is asked for, one level of detail are
//! built. A car instance may not name a shared mesh.

use engine_render::{AlphaMode, BlendMode, Cull, MaterialDesc, MeshData, Range, Renderer, VertexColorMode};
use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::{Car, MeshSet};
use ovol::models::records::draw::{DrawTitle, NativeState, PartRole, SetFacts};
use ovol::models::records::model::SHARED;
use ovol::models::records::texture::TexSet;

use super::conv::{Conv, HUB_PART, SPACE_BODY, SPACE_BODY_WHEELS, mesh_bounds};
use super::{CarOptions, finest, levels, pick_title, read};
use crate::DrawError;
use crate::drawable::{Drawable, DrawableCar, Lamp, Paint, Part, Report, Wheel};
use crate::look::{Title, look_of};
use crate::program::gt4 as gt4p;

/// Draws one car: its body (or night) mesh set at one level of detail, one paint.
pub fn load_car(r: &mut dyn Renderer, o: &Ovol, id: &str, opts: &CarOptions) -> Result<DrawableCar, DrawError> {
    let car: Car = read(o, id, Kind::Car, 0)?;
    let texset: Option<TexSet> = match read(o, id, Kind::TexSet, 0) {
        Ok(t) => Some(t),
        Err(DrawError::Missing(_)) => None,
        Err(e) => return Err(e),
    };
    let v = &car.visual;
    let mut report = Report::default();
    let title = pick_title(o, id, Kind::Car, opts.look, &mut report);
    let mut cv = Conv::new(r, look_of(title), texset.as_ref(), true, opts.two_sided);
    cv.overrides = opts.overrides;
    cv.hub = opts.hub.clone().filter(|_| title == Some(Title::Gt2));
    cv.report = report;
    if texset.is_none() {
        cv.report.note("car: no TexSet: drawn untextured");
    }
    let night = matches!((&v.night, opts.night), (Some(_), true));
    let set: &MeshSet = match (&v.night, opts.night) {
        (Some(n), true) => n,
        (None, true) => {
            cv.report.note("car: no night mesh set: the body drawn");
            &v.body
        }
        _ => &v.body,
    };
    let lod = opts.lod.unwrap_or_else(|| finest(&v.lods));
    // GT4's program draws a GT4 car from its drawing facts; a record without them (or under another look)
    // draws from the shared fields alone
    let facts: Option<(&[NativeState], &SetFacts)> = match (title, &car.draw) {
        (Some(Title::Gt4), Some(d)) if d.title == DrawTitle::Gt4 => {
            let f = if night { d.night.as_ref() } else { Some(&d.body) };
            f.map(|f| (d.states.as_slice(), f))
        }
        _ => None,
    };
    if facts.is_some() {
        cv.report.note("car: drawn by the gt4 program from its drawing facts");
    }
    cv.facts = facts;
    cv.paint_lighting = car.paint_lighting.as_ref().map(|p| {
        let tables = if std::ptr::eq(set, &v.body) { &p.body } else { &p.night };
        tables.as_slice()
    });
    if opts.variant as usize > v.paints.len() && !v.paints.is_empty() {
        cv.report.note("car: variant past the paints");
    }
    let mut out = Drawable {
        title,
        ..Drawable::default()
    };
    let mut parts = Vec::with_capacity(set.parts.len());
    for (k, inst) in set.parts.iter().enumerate() {
        let mut part = Part {
            name: inst.name.clone(),
            level: inst.lod,
            item: None,
            bounds: None,
        };
        let role = facts.and_then(|(_, f)| f.parts.get(k)).map(|p| p.role);
        if role.is_some_and(|r| !gt4p::draws_role(r)) {
            cv.report.note("part left out by the program (its role)");
        } else if !((!opts.every_level && inst.lod.is_some_and(|l| l != lod)) || opts.hide.contains(&inst.name)) {
            if inst.mesh & SHARED != 0 {
                return Err(DrawError::Invalid(format!(
                    "{id}: car instance {} names a shared mesh",
                    inst.name
                )));
            }
            let mesh = set.meshes.get(inst.mesh as usize).ok_or_else(|| {
                DrawError::Invalid(format!("{id}: instance {} mesh {} past the set", inst.name, inst.mesh))
            })?;
            let variant = if inst.variant == 0 { opts.variant } else { inst.variant };
            let (lo, hi) = mesh_bounds(mesh);
            part.bounds = (lo[0] <= hi[0]).then_some((lo, hi));
            cv.on_hub = inst.name == HUB_PART;
            part.item = cv.place(
                &set.materials,
                (SPACE_BODY, inst.mesh),
                mesh,
                inst,
                variant,
                None,
                &mut out,
            )?;
        }
        parts.push(part);
    }
    if let Some((_, f)) = facts {
        let program = hulls(&mut cv, f, set, lod, &parts)?;
        out.program = Some(std::sync::Arc::new(program));
    }
    // the wheels' parts are the body set's (`Wheel::parts`): a night set with the same part there (GT1, GT4) draws
    // its own; one without (GT2's `.cno`, GT3's eve and night sets: the body alone) draws the body set's wheels
    let mut wheel_parts: Vec<Vec<u32>> = v.wheels.iter().map(|w| w.parts.clone()).collect();
    if night {
        let mut moved: Vec<(u32, u32)> = Vec::new();
        cv.materials.clear();
        cv.facts = None;
        cv.paint_lighting = car.paint_lighting.as_ref().map(|p| p.body.as_slice());
        for list in &mut wheel_parts {
            for pi in list.iter_mut() {
                let Some(inst) = v.body.parts.get(*pi as usize) else {
                    continue;
                };
                if set.parts.get(*pi as usize).is_some_and(|n| n.name == inst.name) {
                    continue;
                }
                if let Some(&(_, to)) = moved.iter().find(|(from, _)| from == pi) {
                    *pi = to;
                    continue;
                }
                let mut part = Part {
                    name: inst.name.clone(),
                    level: inst.lod,
                    item: None,
                    bounds: None,
                };
                if !((!opts.every_level && inst.lod.is_some_and(|l| l != lod)) || opts.hide.contains(&inst.name)) {
                    let mesh = v.body.meshes.get(inst.mesh as usize).ok_or_else(|| {
                        DrawError::Invalid(format!("{id}: instance {} mesh {} past the set", inst.name, inst.mesh))
                    })?;
                    let variant = if inst.variant == 0 { opts.variant } else { inst.variant };
                    let (lo, hi) = mesh_bounds(mesh);
                    part.bounds = (lo[0] <= hi[0]).then_some((lo, hi));
                    cv.on_hub = inst.name == HUB_PART;
                    part.item = cv.place(
                        &v.body.materials,
                        (SPACE_BODY_WHEELS, inst.mesh),
                        mesh,
                        inst,
                        variant,
                        None,
                        &mut out,
                    )?;
                }
                let to = parts.len() as u32;
                parts.push(part);
                moved.push((*pi, to));
                *pi = to;
            }
        }
        if !moved.is_empty() {
            cv.report
                .note("car: night set without the wheels: the body set's wheel parts drawn");
        }
    }
    out.report = cv.report;
    Ok(DrawableCar {
        base: out,
        levels: levels(&v.lods),
        level: lod,
        parts,
        paints: v
            .paints
            .iter()
            .map(|p| Paint {
                name: p.name.clone(),
                code: p.code.clone(),
                variant: p.variant,
            })
            .collect(),
        variant: opts.variant,
        night,
        wheels: v
            .wheels
            .iter()
            .zip(wheel_parts)
            .map(|(w, parts)| Wheel {
                place: w.place,
                centre: w.centre,
                radius_m: w.radius_m,
                parts,
            })
            .collect(),
        lamps: v
            .lights
            .iter()
            .map(|l| Lamp {
                kind: l.kind,
                position: l.position,
            })
            .collect(),
    })
}

/// GT4's program for a car: the light-shadow hulls of level `lod` (the extra set's hull parts), each a mesh of its
/// own colored white with its coverage in the vertex alpha, blended without depth writes, following the body level's
/// item.
fn hulls(
    cv: &mut Conv<'_, '_>,
    f: &SetFacts,
    set: &MeshSet,
    lod: u8,
    parts: &[Part],
) -> Result<gt4p::Gt4Car, DrawError> {
    let mut prog = gt4p::Gt4Car::default();
    // the body level drawn: the item the hull follows
    let follows = set
        .parts
        .iter()
        .zip(&f.parts)
        .zip(parts)
        .find(|((inst, pf), _)| pf.role == PartRole::Body && inst.lod.is_none_or(|l| l == lod))
        .and_then(|(_, p)| p.item);
    let Some(follows) = follows else { return Ok(prog) };
    let material = cv.r.create_material(&MaterialDesc {
        alpha: AlphaMode::Blend {
            mode: BlendMode::Alpha,
            stp: false,
        },
        vertex_color: VertexColorMode::Modulate,
        cull: Cull::BackCcw,
        depth_write: Some(false),
        lit: false,
        ..MaterialDesc::default()
    })?;
    for (inst, pf) in f.extra.parts.iter().zip(&f.extra_parts) {
        if pf.role != PartRole::LightShadowHull || inst.lod.is_some_and(|l| l != lod) {
            continue;
        }
        let Some(mesh) = f.extra.meshes.get(inst.mesh as usize) else {
            return Err(DrawError::Invalid(format!(
                "hull {}: mesh {} past the extra set",
                inst.name, inst.mesh
            )));
        };
        let (mut vertices, indices) = cv.geometry(mesh)?;
        for v in &mut vertices {
            v.color = [255, 255, 255, v.color[3]];
        }
        let count = indices.len() as u32;
        if count == 0 {
            continue;
        }
        let id = cv.r.create_mesh(&MeshData {
            vertices,
            indices,
            ranges: vec![Range {
                first: 0,
                count,
                material,
            }],
        })?;
        cv.report
            .note("light-shadow hull: drawn sheared along a course's light (gt4 program)");
        prog.hulls.push(gt4p::Hull { mesh: id, follows });
    }
    Ok(prog)
}
