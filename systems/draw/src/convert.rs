//! Turns stored records into renderer resources. In: an open volume set (`Ovol`), an item id and the caller's
//! options. Out: a [`DrawableCar`](crate::DrawableCar) from a `Car` record ([`car::load_car`]) or a
//! [`DrawableCourse`](crate::DrawableCourse) from a `Course` record and its cells ([`course::load_course`]).
//! Records are read through the typed read path only. A title's own rules come from the item's look
//! (`crate::look`); the modules here hold the rules every title shares.
//!
//! This file holds the callers' options, the typed record read and the choice of a look and a level.

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::Record;
use ovol::models::records::model::LodSwitch;

use crate::DrawError;
use crate::drawable::{Level, Report};
use crate::look::Title;
use crate::wheels::Hub;

pub(crate) mod car;
pub(crate) mod conv;
pub(crate) mod course;
pub(crate) mod decode;

/// Which car to draw and how.
#[derive(Clone, Debug, Default)]
pub struct CarOptions {
    /// The level of detail (an index into the car's `lods`); None: the finest (the nearest switch).
    pub lod: Option<u8>,
    /// Build the parts of every level, not only `lod`'s (a caller that picks the level per frame, as a race does:
    /// [`crate::Drawable::posed`]). The meshes and textures are shared, so this costs only the other levels'
    /// meshes.
    pub every_level: bool,
    /// The paint: an instance variant (0 = the materials' base textures).
    pub variant: u32,
    /// Draw the night mesh set where the car has one.
    pub night: bool,
    /// Draw every face from both sides (a check for winding problems).
    pub two_sided: bool,
    /// Parts left out by name (a check: which part draws what).
    pub hide: Vec<String>,
    /// The look (None: the title of the volume the car is in).
    pub look: Option<Title>,
    /// Changes to the look's car rules, for checks (the Showroom's finish settings). The default changes
    /// nothing.
    pub overrides: LookOverrides,
    /// A GT2 shop wheel over the car's own (`crate::wheels`; a car without a hub picture keeps its own).
    pub hub: Option<Hub>,
}

/// Changes to a look's car rules, applied after the look shaded each material: the car-finish questions left open
/// as switches, so a check tool can show either answer. The default is the look's own rules,
/// unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LookOverrides {
    /// Every material lit by the frame's light (true) or drawn unlit (false); None: as the look says (GT1, GT2
    /// unlit; GT3, GT4 lit).
    pub lit: Option<bool>,
    /// Drop a material's own lit terms (GT3's paint lighting): the base color times the frame's light instead.
    pub no_own_terms: bool,
    /// The look's tread ranges (`Look::is_tread`: GT2's tread strips) drawn untextured in this color (GT2's menus:
    /// black) instead of the record's tread color; None: as the record holds them (the race's).
    pub tread: Option<[f32; 3]>,
}

/// Which parts of a course to draw.
#[derive(Clone, Debug)]
pub struct CourseOptions {
    /// Cells drawn: (first, end) by cell number; None: every cell.
    pub cells: Option<(u32, u32)>,
    /// Draw the resident groups (sky, backdrop, sprites, foliage templates).
    pub resident: bool,
    /// The level of detail (an index into the course's `lods`); None: the finest (the nearest switch).
    pub lod: Option<u8>,
    /// Draw every face from both sides (a check for winding problems).
    pub two_sided: bool,
    /// The look (None: the title of the volume the course is in).
    pub look: Option<Title>,
    /// With a course look's visibility lists (GT4), every level drawn and the lists choose each frame
    /// ([`crate::CourseLists::hide`]; the caller must apply it). Ignored with `lod` set.
    pub lists: bool,
}

impl Default for CourseOptions {
    fn default() -> Self {
        CourseOptions {
            cells: None,
            resident: true,
            lod: None,
            two_sided: false,
            look: None,
            lists: false,
        }
    }
}

/// A record through the typed read path.
pub(crate) fn read<T: Record>(o: &Ovol, id: &str, kind: Kind, sub: u32) -> Result<T, DrawError> {
    let key = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub,
    };
    let what = format!("{id} {kind:?} {sub}");
    match o.read_record::<T>(&key) {
        None => Err(DrawError::Missing(what)),
        Some(Err(e)) => Err(DrawError::Record(what, e)),
        Some(Ok(t)) => Ok(t),
    }
}

/// The title of the volume holding `id`'s `kind` record (None: no title's volume holds it).
pub(crate) fn title_of(o: &Ovol, id: &str, kind: Kind) -> Option<Title> {
    let key = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    };
    o.which(&key).and_then(|(v, _)| Title::of_volume(v))
}

/// The look for an item: the caller's, else its volume's title's, else the plain look (noted).
fn pick_title(o: &Ovol, id: &str, kind: Kind, wanted: Option<Title>, report: &mut Report) -> Option<Title> {
    let t = wanted.or_else(|| title_of(o, id, kind));
    if t.is_none() {
        report.note("item in no title's volume: the plain look (the record names no look)");
    }
    t
}

/// The record's level switches as the drawable's levels.
fn levels(lods: &[LodSwitch]) -> Vec<Level> {
    lods.iter()
        .map(|l| Level {
            distance_m: l.distance_m,
            rule: l.rule,
            raw: l.raw,
        })
        .collect()
}

/// The level whose switch is nearest (the finest), or 0.
fn finest(lods: &[LodSwitch]) -> u8 {
    let mut best: Option<(u8, f32)> = None;
    for (k, l) in lods.iter().enumerate() {
        let d = l.distance_m.unwrap_or(f32::MAX);
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((k as u8, d));
        }
    }
    best.map(|b| b.0).unwrap_or(0)
}
