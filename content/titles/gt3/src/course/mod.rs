//! GT3's courses straight from the disc: a course file (`courses/EU/<name>`) read whole ([`file`],
//! [`model`]) and built in memory into its records: the physics ([`physics`]) and the drawing ([`objects`] cut the
//! models into pieces by kind, [`scene`] makes the course head, cells and texture set).

pub mod file;
pub mod lighting;
pub mod model;
pub mod objects;
pub mod physics;
pub mod scene;

use ovol::format::Error;
use ovol::models::records::course::{Cell, Course, Physics};
use ovol::models::records::texture::TexSet;

use file::{CourseFile, SLOT_COURSE, SLOT_FAR, SLOT_LIGHT, SLOT_SKY};
use model::Model;

/// A course's records.
pub struct CourseRecords {
    pub course: Course,
    pub tex: TexSet,
    pub cells: Vec<Cell>,
    pub physics: Physics,
    /// What the drawing's rules did (the installer's log).
    pub notes: Vec<String>,
}

/// The `GTM1` model of slot `slot` (None: the slot holds none).
fn model(c: &CourseFile, slot: usize) -> Result<Option<Model>, Error> {
    match c.section(slot) {
        Some(s) if s.tag == "GTM1" => Model::parse(&c.data, s.at).map(Some),
        _ => Ok(None),
    }
}

/// Course `id`'s physics only, from its course file (inflated).
pub fn physics(id: &str, data: Vec<u8>) -> Result<Physics, Error> {
    physics::physics(id, &CourseFile::new(data)?)
}

/// Course `id`'s records from its course file (inflated).
pub fn course(id: &str, data: Vec<u8>) -> Result<CourseRecords, Error> {
    let c = CourseFile::new(data)?;
    let physics = physics::physics(id, &c).map_err(|e| Error(format!("physics: {}", e.0)))?;
    let main = model(&c, SLOT_COURSE)?.ok_or_else(|| Error("no course model (slot 0x04)".into()))?;
    let light = model(&c, SLOT_LIGHT)?;
    let sky = model(&c, SLOT_SKY)?;
    let far = model(&c, SLOT_FAR)?;
    let road = c.road()?.unwrap_or_default();
    let (objs, infos) = objects::objects(&main, light.as_ref(), far.as_ref(), sky.as_ref(), &road);
    let cull_note = cull_note(
        &[("course", Some(&main)), ("far", far.as_ref()), ("sky", sky.as_ref())],
        &objs,
    );
    let picture = |key: &str| -> Option<(u32, u32, Vec<u8>)> {
        // `s<set>:t<NNN>`: the set's model by its base (course 0, light 100, sky 200, far 300)
        let (s, t) = key.strip_prefix('s')?.split_once(":t")?;
        let (s, t): (usize, usize) = (s.parse().ok()?, t.parse().ok()?);
        let m = match s / 100 {
            0 => Some(&main),
            1 => light.as_ref(),
            2 => sky.as_ref(),
            3 => far.as_ref(),
            _ => None,
        }?;
        let tex = m.sets.get(s % 100)?.textures.get(t.checked_sub(1)?)?;
        Some((tex.tex0.tw, tex.tex0.th, tex.rgba.clone()))
    };
    let (sections, length_m) = physics::sections(&road, c.road_length_m());
    let mut d = scene::build(id, &objs, &infos, &picture, &sections, length_m)
        .map_err(|e| Error(format!("drawing: {}", e.0)))?;
    d.course.lighting = lighting::lighting(&c).map_err(|e| Error(format!("lighting: {}", e.0)))?;
    d.course.time = lighting::time(&c).map_err(|e| Error(format!("time of day: {}", e.0)))?;
    d.course.sky_light = lighting::sky_light(&c).map_err(|e| Error(format!("shade levels: {}", e.0)))?;
    Ok(CourseRecords {
        course: d.course,
        tex: d.tex,
        cells: d.cells,
        physics,
        notes: vec![d.order_note, cull_note],
    })
}

/// The installer's face culling note (GT3PLATES): per drawn model, its meshes back-culled of those drawn
/// ([`Model::back_culled`]); the drawn triangles on single-sided and two-sided materials.
fn cull_note(models: &[(&str, Option<&Model>)], objs: &[objects::Object]) -> String {
    let mut parts = Vec::new();
    for (label, m) in models {
        let Some(m) = m else { continue };
        let drawn = m.draw_states_sets().iter().filter(|x| x.is_some()).count();
        let culled = m.back_culled().iter().filter(|&&c| c).count();
        parts.push(format!("{label} {culled} of {drawn}"));
    }
    let (mut one, mut two) = (0usize, 0usize);
    for o in objs.iter().filter(|o| !matches!(o.kind, "lod" | "collision")) {
        for (k, t) in &o.prims {
            if k.ends_with(objects::CULL_MARK) {
                one += t.len();
            } else {
                two += t.len();
            }
        }
    }
    format!(
        "face culling: meshes back-culled {}; triangles single sided {one}, two sided {two}",
        parts.join(", ")
    )
}
