//! GT4's courses straight from the disc:
//! `GT4.VOL/crs/<name>` and its `.ad`, read in memory into the records the
//! converted OVol holds.
//!
//! * The course file: a table of u32 section offsets from 0 (the first non-zero offset ends it), each section
//!   running to the next higher offset. Slot 1 is the course model set (`MDLS`), slot 0x54 / 4 the sky's, the
//!   `RNW4` section the runway ([`rnw4`]).
//! * [`physics`]: the physics record from the runway and the `.ad` ([`ad`]).
//! * [`road`], [`view`], [`head`]: the drawing (the course model's pieces, far copies and road groups as a view,
//!   the sky set as a view, then the head, cells and textures).

pub mod ad;
pub mod head;
pub mod lighting;
pub mod look;
pub mod physics;
pub mod rnw4;
pub mod road;
pub mod view;

use ovol::format::Error;
use ovol::models::records::course::{Cell, Course, CourseLook, InputRef, Physics, VisGrid, Visibility};
use ovol::models::records::texture::TexSet;

use crate::draw::mdls::{Set, u32at};
use crate::vol::Gt4Disc;

/// Where the course files sit.
pub const CRS: &str = "GT4.VOL/crs/";
/// The course model's slot.
pub const SLOT_MODEL: usize = 1;
/// The sky model set's slot.
pub const SLOT_SKY: usize = 0x54 / 4;

/// The course files' names, sorted (`GT4.VOL/crs/<name>`, no extension, no folder).
pub fn names(gt4: &Gt4Disc) -> Vec<String> {
    gt4.members
        .keys()
        .filter_map(|p| p.strip_prefix(CRS))
        .filter(|n| !n.contains('/') && !n.contains('.'))
        .map(String::from)
        .collect()
}

/// A course's content ID: `gt4-<name>`, lowercase, `_` as `-`.
pub fn course_id(name: &str) -> String {
    format!("gt4-{}", name.to_ascii_lowercase().replace('_', "-"))
}

/// A section of the course file: (slot, offset, length, tag).
pub type Section = (usize, usize, usize, [u8; 4]);

/// The course file's sections.
pub fn sections(d: &[u8]) -> Result<Vec<Section>, Error> {
    let mut first = usize::MAX;
    let mut table = Vec::new();
    let mut i = 0;
    while 4 * i < first.min(d.len()) {
        let o = u32at(d, 4 * i)? as usize;
        if o != 0 {
            if !o.is_multiple_of(4) || o > d.len() {
                return Err(Error(format!("course table word {i}: offset {o:#x} not plausible")));
            }
            first = first.min(o);
        }
        table.push((i, o));
        i += 1;
    }
    let mut starts: Vec<usize> = table.iter().map(|x| x.1).filter(|&o| o != 0).collect();
    starts.push(d.len());
    starts.sort_unstable();
    starts.dedup();
    Ok(table
        .iter()
        .filter(|x| x.1 != 0 && x.1 < d.len())
        .map(|&(slot, o)| {
            let end = starts[starts.partition_point(|&s| s <= o)];
            let mut tag = [0u8; 4];
            if let Some(t) = d.get(o..o + 4) {
                tag.copy_from_slice(t);
            }
            (slot, o, end - o, tag)
        })
        .collect())
}

/// A course's records.
pub struct Built {
    pub physics: Physics,
    pub course: Course,
    pub cells: Vec<Cell>,
    pub textures: TexSet,
    /// What the drawing's rules did (the installer's log).
    pub notes: Vec<String>,
}

/// The input files a course is built from: its course file, then its `.ad` when the disc has one.
pub fn inputs(gt4: &Gt4Disc, name: &str) -> Vec<String> {
    let mut v = vec![format!("{CRS}{name}")];
    let ad = format!("{CRS}{name}.ad");
    if gt4.members.contains_key(&ad) {
        v.push(ad);
    }
    v
}

/// Builds course `name` from its course file `d` and its `.ad` (`ad`: its bytes and its number among the inputs).
pub fn build(name: &str, d: &[u8], ad: Option<(&[u8], u32)>) -> Result<Built, Error> {
    let id = course_id(name);
    let secs = sections(d)?;
    let part = |s: &Section| {
        d.get(s.1..s.1 + s.2)
            .ok_or_else(|| Error("section past the end".into()))
    };
    let rs = secs
        .iter()
        .find(|s| &s.3 == b"RNW4")
        .ok_or_else(|| Error("no RNW4".into()))?;
    let rb = part(rs)?;
    let r = rnw4::parse(rb)?;
    let ad_ref = ad.map(|(b, index)| InputRef {
        index,
        sha: ovol::format::sha256(b),
    });
    let mut physics = physics::physics(&id, &r, rb, ad.map(|a| a.0), ad_ref);
    physics.sector_sets = rnw4::sector_sets(rb)?;
    let ms = secs
        .iter()
        .find(|s| s.0 == SLOT_MODEL && &s.3 == b"MDLS")
        .ok_or_else(|| Error("no course model".into()))?;
    let set = Set::course(part(ms)?.to_vec())?;
    let mut pieces = road::pieces(&set)?;
    road::tag(&mut pieces, &r);
    let roles = road::far_models(&set, &pieces);
    let cull_note = road::cull_note(&set, &pieces);
    let course_view = view::build(&set, &pieces, &roles, view::has_walls(&r))?;
    drop(pieces);
    let sky = match secs.iter().find(|s| s.0 == SLOT_SKY && &s.3 == b"MDLS") {
        Some(s) => {
            let sky = Set::course(part(s)?.to_vec()).map_err(|e| Error(format!("sky: {}", e.0)))?;
            Some(crate::draw::view::mdls_view(&sky, "sky", "sky", true).map_err(|e| Error(format!("sky: {}", e.0)))?)
        }
        None => None,
    };
    let secs_route = physics::sections(&r);
    // the course look: the backdrop, the after-cars set and the billboards as resident groups,
    // the visibility grids and lamp glows in `Course.look`
    let slot = |n: usize, t: &[u8; 4]| secs.iter().find(|s| s.0 == n && &s.3 == t);
    let env = match slot(lighting::SLOT_ENV, b"Env0") {
        Some(s) => Some(part(s)?),
        None => None,
    };
    let mut extra_views = Vec::new();
    if let Some(s) = slot(look::SLOT_BACKDROP, b"MDLS") {
        extra_views.push(("backdrop", look::set_view(part(s)?, "backdrop", "b")?));
    }
    if let Some(s) = slot(look::SLOT_AFTER_CARS, b"MDLS") {
        extra_views.push(("after-cars", look::set_view(part(s)?, "after cars", "a")?));
    }
    if let (Some(s), Some(e)) = (slot(look::SLOT_BLBD, b"BLBd"), env)
        && let Some(v) = look::billboards(part(s)?, e).map_err(|e| Error(format!("billboards: {}", e.0)))?
    {
        extra_views.push(("billboards", v));
    }
    let extra: Vec<(&'static str, &crate::draw::view::View)> = extra_views.iter().map(|(l, v)| (*l, v)).collect();
    let mut h = head::build(
        &id,
        f64::from(r.length),
        &secs_route,
        &course_view,
        sky.as_ref(),
        &extra,
    )
    .map_err(|e| Error(format!("drawing: {}", e.0)))?;
    drop(extra_views);
    let grid = |n: usize| -> Result<Option<VisGrid>, Error> {
        match slot(n, b"Vls0") {
            Some(s) => look::vis_grid(part(s)?).map_err(|e| Error(format!("visibility: {}", e.0))),
            None => Ok(None),
        }
    };
    let visibility = grid(look::SLOT_LIST_MAIN)?.map(|main| Visibility { main, mirror: None });
    let visibility = match visibility {
        Some(mut v) => {
            v.mirror = grid(look::SLOT_LIST_MIRROR)?;
            Some(v)
        }
        None => None,
    };
    let (glows, glow_kinds) = match (slot(look::SLOT_GTFX, b"GTFX"), env) {
        (Some(s), Some(e)) => look::glows(part(s)?, e).map_err(|e| Error(format!("lamp glows: {}", e.0)))?,
        _ => (Vec::new(), Vec::new()),
    };
    h.course.look = Some(CourseLook {
        materials: std::mem::take(&mut h.light),
        visibility,
        glows,
        glow_kinds,
    });
    h.course.lighting = match secs.iter().find(|s| s.0 == lighting::SLOT_ENV) {
        Some(s) => Some(lighting::lighting(part(s)?, rb).map_err(|e| Error(format!("lighting: {}", e.0)))?),
        None => None,
    };
    h.course.exposure = match secs.iter().find(|s| s.0 == lighting::SLOT_ENV) {
        Some(s) => Some(lighting::exposure(part(s)?).map_err(|e| Error(format!("exposure: {}", e.0)))?),
        None => None,
    };
    h.course.time = match secs.iter().find(|s| s.0 == lighting::SLOT_ENV) {
        Some(s) => Some(lighting::time(part(s)?).map_err(|e| Error(format!("time of day: {}", e.0)))?),
        None => None,
    };
    h.course.sky_light = match secs.iter().find(|s| s.0 == lighting::SLOT_ENV) {
        Some(s) => Some(lighting::sky_light(part(s)?).map_err(|e| Error(format!("shade levels: {}", e.0)))?),
        None => None,
    };
    Ok(Built {
        physics,
        course: h.course,
        cells: h.cells,
        textures: h.textures,
        notes: vec![h.order_note, cull_note],
    })
}

/// Builds course `name` from the disc.
pub fn from_disc(gt4: &Gt4Disc, name: &str) -> Result<Built, Error> {
    let d = gt4.contents(&format!("{CRS}{name}"))?;
    let ad_path = format!("{CRS}{name}.ad");
    let ad = if gt4.members.contains_key(&ad_path) {
        Some(gt4.contents(&ad_path)?)
    } else {
        None
    };
    build(name, &d, ad.as_deref().map(|b| (b, 1))).map_err(|e| Error(format!("{name}: {}", e.0)))
}
