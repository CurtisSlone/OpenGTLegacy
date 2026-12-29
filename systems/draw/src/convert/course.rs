//! Builds a course's drawable. In: the course's `Course` head record, its `Cell` records, its `TexSet` and
//! `Physics` records (both optional), read from the volume set, and the caller's [`CourseOptions`]. Out: a
//! [`DrawableCourse`] with the items of each resident group and each cell, the course's look and its view rules.
//! One level of detail is built, or every level when the course's visibility lists choose per frame.

use engine_render::{Layer, Renderer};
use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::{Cell, CellDrawFacts, Course, Physics};
use ovol::models::records::mesh::Mesh;
use ovol::models::records::model::{Instance, Placement, SHARED};
use ovol::models::records::texture::TexSet;

use super::conv::{Conv, SPACE_CELL, SPACE_GROUP, SPACE_SHARED, SPACE_UNDER, mesh_bounds, transform};
use super::{CourseOptions, finest, levels, pick_title, read};
use crate::DrawError;
use crate::course_look::{CourseLook, CourseView, Placed};
use crate::drawable::{CellItems, Drawable, DrawableCourse, GroupItems, Report};
use crate::look::look_of;

/// A course look's backdrop group: distant terrain and skylines in world coordinates that GT3 and GT4 draw after
/// the sky, between two depth clears (GT4 `backdrop`, slot 0x58; GT3 `far`, slot 22 / 0x58, drawn at a hundredth
/// of its depth). In [`Layer::Backdrop`] the sky never covers it and the course always does.
fn is_backdrop(group: &str) -> bool {
    matches!(group, "backdrop" | "far")
}

/// Draws one course: its resident groups and cells at one level of detail.
pub fn load_course(
    r: &mut dyn Renderer,
    o: &Ovol,
    id: &str,
    opts: &CourseOptions,
) -> Result<DrawableCourse, DrawError> {
    let ph = crate::loadtime::Phase::start();
    let course: Course = read(o, id, Kind::Course, 0)?;
    ph.done("course head record");
    let ph = crate::loadtime::Phase::start();
    let texset: Option<TexSet> = match read(o, id, Kind::TexSet, 0) {
        Ok(t) => Some(t),
        Err(DrawError::Missing(_)) => None,
        Err(e) => return Err(e),
    };
    ph.done("course TexSet record");
    let ph_all = crate::loadtime::Phase::start();
    let mut report = Report::default();
    let title = pick_title(o, id, Kind::Course, opts.look, &mut report);
    let look = look_of(title);
    let mut cv = Conv::new(r, look, texset.as_ref(), false, opts.two_sided);
    cv.report = report;
    if texset.is_none() {
        cv.report.note("course: no TexSet: drawn untextured");
    }
    let lod = opts.lod.unwrap_or_else(|| finest(&course.lods));
    cv.course_mats = crate::course_shade::course_mats(&course, &mut cv.report);
    cv.ground = true;
    // a course look is a PS2 course's: the GS adds a source times its alpha, and the shape of an added picture may be
    // in its alpha alone (GT4 Route 5's lamp stars)
    cv.weighted_add = course.look.is_some();
    let vis = course
        .look
        .as_ref()
        .and_then(|l| l.visibility.as_ref())
        .filter(|_| opts.lists && opts.lod.is_none());
    // every level when the lists choose (they name the far copies' models too)
    let at_level = |l: Option<u8>| vis.is_some() || l.is_none_or(|l| l == lod);
    let mut models: Vec<Option<u16>> = Vec::new();
    let mark = |out: &Drawable, models: &mut Vec<Option<u16>>, inst: &Instance| {
        models.resize(out.items.len(), None);
        if let Some(m) = models.last_mut() {
            *m = crate::course_shade::model_of(&inst.extras);
        }
    };
    let mut out = Drawable {
        frame: look.course_frame(&course, &mut cv.report),
        title,
        ..Drawable::default()
    };
    // the PS1 titles' ground pieces that sort behind the road go under it (a depth buffer put them over it)
    let ph = crate::loadtime::Phase::start();
    let mut road_under: Option<Physics> = None;
    if crate::underlay::any(&course.materials) {
        road_under = read(o, id, Kind::Physics, 0).ok();
    }
    let under = road_under.as_ref().map(crate::underlay::Road::new);
    let mut laid = 0u32;
    ph.done("course road for the ground pieces");
    let mut resident = Vec::new();
    let mut placed = Vec::new();
    let ph = crate::loadtime::Phase::start();
    if opts.resident {
        // the parallax bands drawn over the sky (the far band is the sky's backdrop as GT2 paints it, the
        // nearer ones shift against it as the camera moves: crate::CourseView), so after it
        let mut order: Vec<usize> = (0..course.resident.len()).collect();
        order.sort_by_key(|&g| course.resident[g].name == "parallax");
        let mut slots: Vec<Option<GroupItems>> = vec![None; course.resident.len()];
        for g in order {
            let group = &course.resident[g];
            let mut items = Vec::new();
            for inst in &group.instances {
                if !at_level(inst.lod) {
                    continue;
                }
                let mesh = pick_mesh(&course, &group.meshes, inst, id)?;
                let key = if inst.mesh & SHARED != 0 {
                    (SPACE_SHARED, inst.mesh & !SHARED)
                } else {
                    (SPACE_GROUP + g as u32, inst.mesh)
                };
                let layers = own_layers(course.resident_draw.get(g), inst, mesh, id)?;
                let lowered = under.as_ref().and_then(|r| crate::underlay::lay_under(r, &course.materials, mesh, inst));
                let (mesh, key) = match &lowered {
                    Some(m) => {
                        laid += 1;
                        (m, (SPACE_UNDER, laid))
                    }
                    None => (mesh, key),
                };
                let got = cv.place(&course.materials, key, mesh, inst, inst.variant, layers, &mut out)?;
                placed_of(got, inst, mesh, &mut placed);
                if let Some(k) = got {
                    // a course look's backdrop (GT4's distant scenery): drawn after the sky, before the depth clear
                    if is_backdrop(&group.name) && course.look.is_some() {
                        out.items[k].layer = Layer::Backdrop;
                    }
                    if group.name == "billboards" {
                        mark(&out, &mut models, inst);
                    }
                }
                items.extend(got);
            }
            slots[g] = Some(GroupItems {
                name: group.name.clone(),
                items,
            });
        }
        // in the record's order
        resident.extend(slots.into_iter().flatten());
    }
    ph.done("course resident groups (convert + upload)");
    let mut cells = Vec::new();
    let (first, end) = opts.cells.unwrap_or((0, course.cells.len() as u32));
    let ph = crate::loadtime::Phase::start();
    let mut read_ms = 0.0;
    for k in first..end.min(course.cells.len() as u32) {
        let tr = std::time::Instant::now();
        let got: Result<Cell, DrawError> = read(o, id, Kind::Cell, k);
        read_ms += tr.elapsed().as_secs_f64() * 1e3;
        let cell: Cell = match got {
            Ok(c) => c,
            Err(DrawError::Missing(_)) => {
                cv.report.note("course: a cell the head lists is not stored");
                continue;
            }
            Err(e) => return Err(e),
        };
        let mut items = Vec::new();
        for inst in &cell.instances {
            if !at_level(inst.lod) {
                continue;
            }
            let mesh = pick_mesh(&course, &cell.meshes, inst, id)?;
            let key = if inst.mesh & SHARED != 0 {
                (SPACE_SHARED, inst.mesh & !SHARED)
            } else {
                (SPACE_CELL, inst.mesh)
            };
            let layers = own_layers(cell.draw.as_ref(), inst, mesh, id)?;
            let lowered = under.as_ref().and_then(|r| crate::underlay::lay_under(r, &course.materials, mesh, inst));
            let (mesh, key) = match &lowered {
                Some(m) => {
                    laid += 1;
                    (m, (SPACE_UNDER, laid))
                }
                None => (mesh, key),
            };
            let got = cv.place(&course.materials, key, mesh, inst, inst.variant, layers, &mut out)?;
            placed_of(got, inst, mesh, &mut placed);
            if got.is_some() {
                mark(&out, &mut models, inst);
            }
            items.extend(got);
        }
        // the cell's meshes are not needed again: drop their cache entries (not the GPU meshes, which are drawn)
        cv.meshes.retain(|(t, _, _), _| *t != SPACE_CELL);
        let info = &course.cells[k as usize];
        cells.push(CellItems {
            cell: k,
            route_m: (info.from_m, info.to_m),
            items,
        });
    }
    if crate::loadtime::enabled() {
        eprintln!(
            "load-time: course cells: {} of {} cells, level {lod} of {} levels, record read+decode {read_ms:.1} ms",
            end.min(course.cells.len() as u32).saturating_sub(first),
            course.cells.len(),
            course.lods.len()
        );
    }
    ph.done("course cells (read + convert + upload)");
    if laid > 0 {
        cv.report.note(format!("course: {laid} ground pieces laid under the road"));
    }
    // the course's look (its sky's light) and its view rules (sections, LOD, hand-overs)
    let ph = crate::loadtime::Phase::start();
    let mut look = CourseLook::of(&course, texset.as_ref(), &mut cv.report);
    let physics: Option<Physics> = match course.scene.as_ref().map(|s| &s.draw) {
        Some(d) if look.night || !d.hide.is_empty() || !d.objects.is_empty() => {
            road_under.or_else(|| read(o, id, Kind::Physics, 0).ok())
        }
        _ => None,
    };
    let mut view = CourseView::new(&course, &placed, physics.as_ref());
    if look.night {
        look.lamps = crate::course_look::course_lamps(&placed, physics.as_ref());
        cv.report.note(format!("course look: {} night lamps", look.lamps.len()));
    }
    view.light_faces(!look.lamps.is_empty());
    ph.done("course look + view (sky light, road sections)");
    ph_all.done("course after head + TexSet");
    let lists = vis.map(|v| {
        models.resize(out.items.len(), None);
        cv.report
            .note("course visibility lists: every level drawn, the main view's list chooses each frame");
        crate::CourseLists {
            models,
            visibility: Some(v.main.clone()),
        }
    });
    out.report = cv.report;
    Ok(DrawableCourse {
        look,
        view,
        base: out,
        levels: levels(&course.lods),
        level: lod,
        resident,
        cells,
        lists,
    })
}

/// The facts the course view needs of the items one instance placed.
fn placed_of(item: Option<usize>, inst: &Instance, mesh: &Mesh, out: &mut Vec<Placed>) {
    let Some(item) = item else { return };
    let t = transform(inst);
    let (lo, hi) = mesh_bounds(mesh);
    if inst.placement == Placement::CameraCentred {
        // a backdrop band: its own bounds (it is placed at the eye each frame)
        if inst.name.starts_with("parallax ") {
            out.push(Placed {
                item,
                name: inst.name.clone(),
                mesh: mesh.name.clone(),
                extras: inst.extras.clone(),
                origin: [0.0; 3],
                bounds: (lo, hi),
            });
        }
        return;
    }
    let mut b = ([f32::MAX; 3], [f32::MIN; 3]);
    if lo[0] <= hi[0] {
        for c in 0..8 {
            let p = [
                if c & 1 == 0 { lo[0] } else { hi[0] },
                if c & 2 == 0 { lo[1] } else { hi[1] },
                if c & 4 == 0 { lo[2] } else { hi[2] },
            ];
            let w = engine_render::mat4_transform_point(&t, p);
            for (a, v) in w.iter().enumerate() {
                b.0[a] = b.0[a].min(*v);
                b.1[a] = b.1[a].max(*v);
            }
        }
    } else {
        b = ([t[3][0], t[3][1], t[3][2]], [t[3][0], t[3][1], t[3][2]]);
    }
    out.push(Placed {
        item,
        name: inst.name.clone(),
        mesh: mesh.name.clone(),
        extras: inst.extras.clone(),
        origin: [t[3][0], t[3][1], t[3][2]],
        bounds: b,
    });
}

/// The per-range draw layers (the course draw facts, `Cell.draw` / `Course.resident_draw`) of an instance's own mesh
/// (None: a shared mesh, or none given); an error when they do not match the mesh's ranges.
fn own_layers<'a>(
    facts: Option<&'a CellDrawFacts>,
    inst: &Instance,
    mesh: &Mesh,
    id: &str,
) -> Result<Option<&'a [i8]>, DrawError> {
    match facts {
        Some(f) if inst.mesh & SHARED == 0 => f
            .layers(inst.mesh as usize, mesh.ranges.len())
            .map_err(|e| DrawError::Invalid(format!("{id}: mesh {}: {e}", mesh.name))),
        _ => Ok(None),
    }
}

/// The mesh an instance names: a shared one of the course, or one of its own table `own`.
fn pick_mesh<'a>(course: &'a Course, own: &'a [Mesh], inst: &Instance, id: &str) -> Result<&'a Mesh, DrawError> {
    let m = if inst.mesh & SHARED != 0 {
        course.shared.get((inst.mesh & !SHARED) as usize)
    } else {
        own.get(inst.mesh as usize)
    };
    m.ok_or_else(|| {
        DrawError::Invalid(format!(
            "{id}: instance {} mesh {:#x} past its table",
            inst.name, inst.mesh
        ))
    })
}
