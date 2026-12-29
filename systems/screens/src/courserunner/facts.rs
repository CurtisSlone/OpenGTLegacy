//! A course's facts for the panel, two ways: **as stored** (the catalog line, the Course head's non-drawing fields
//! and the Physics record, as the records hold them, raw values included) and **as raced** (real units where the
//! records give them: length in kilometers and miles, layout, surface, time of day, reverse, edition, region).
//! Records come through the typed read path; a record that is missing or fails to read is a fact too.
//!
//! Seam for later steps (not built: OVol records are frozen except Ui2d and the menu-art records): user tags and
//! fields over a course (the `meta` volume's `Edits`, the Showroom's decorator over records' data) would add rows
//! here as a third group, and a compare view would put two [`Facts`] side by side.

use ovol::models::records::catalog::{CourseLine, Region};
use ovol::models::records::course::{Course, Ground, Physics, Reflection, SectorKind, Zone};
use draw::{CourseGuide, LineRole, Title};

use crate::courserunner::courses::{display_name, layout_name};

/// A labeled value.
pub type Row = (String, String);

/// A course's facts.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// As the records store them, by record.
    pub source: Vec<(String, Vec<Row>)>,
    /// In real units.
    pub raced: Vec<Row>,
}

fn row(k: &str, v: impl Into<String>) -> Row {
    (k.to_string(), v.into())
}

/// Meters as kilometers and miles.
pub fn length(m: f64) -> String {
    format!("{:.3} km ({:.3} mi)", m / 1000.0, m / 1609.344)
}

fn ground(g: Ground) -> &'static str {
    match g {
        Ground::Tarmac => "tarmac",
        Ground::Kerb => "kerb",
        Ground::Grass => "grass",
        Ground::Gravel => "gravel",
        Ground::Sand => "sand",
        Ground::Dirt => "dirt",
        Ground::Offroad => "off road",
        Ground::OutOfBounds => "out of bounds",
        Ground::Nothing => "no surface",
        Ground::Unknown => "not decoded",
    }
}

fn region(r: Region) -> &'static str {
    match r {
        Region::Us => "North America",
        Region::Europe => "Europe",
        Region::Japan => "Japan and Asia",
    }
}

const NOT_HELD: &str = "not in the records";

/// The facts of one course from what could be read. `course` and `physics` carry the read error when they failed.
pub fn facts(
    title: Option<Title>,
    line: Option<&CourseLine>,
    course: &Result<Course, String>,
    physics: &Result<Physics, String>,
    guide: Option<&CourseGuide>,
) -> Facts {
    let mut f = Facts::default();
    // as raced
    let name = line
        .and_then(|l| display_name(&l.names))
        .or_else(|| course.as_ref().ok().and_then(|c| display_name(&c.names)))
        .unwrap_or_else(|| "(no name)".into());
    f.raced.push(row("Course", name));
    f.raced.push(row(
        "Title",
        title.map_or("none (gtl)".to_string(), |t| format!("{t:?}").to_uppercase()),
    ));
    let len = physics
        .as_ref()
        .ok()
        .map(|p| p.length_m)
        .or_else(|| line.and_then(|l| l.length_m))
        .or_else(|| course.as_ref().ok().and_then(|c| c.length_m));
    f.raced.push(row("Length", len.map_or(NOT_HELD.to_string(), length)));
    f.raced
        .push(row("Layout", line.and_then(|l| l.layout).map_or(NOT_HELD, layout_name)));
    f.raced
        .push(row("Surface", line.and_then(|l| l.surface).map_or(NOT_HELD, ground)));
    let tod = match course.as_ref().ok().and_then(|c| c.scene.as_ref()) {
        Some(s) => {
            match s.reflection {
                Reflection::Day => "day",
                Reflection::Dusk => "dusk",
                Reflection::Night => "night",
            }
            .to_string()
                + " (the car reflection the course picks)"
        }
        None => NOT_HELD.to_string(),
    };
    f.raced.push(row("Time of day", tod));
    f.raced.push(row(
        "Reverse of",
        line.and_then(|l| l.reverse_of.clone()).unwrap_or_else(|| "no".into()),
    ));
    f.raced.push(row(
        "Edition of",
        line.and_then(|l| l.source.edition_of.clone())
            .unwrap_or_else(|| "no (the stock item)".into()),
    ));
    f.raced.push(row(
        "Region",
        line.and_then(|l| l.source.region).map_or("not known", region),
    ));
    if let Some(g) = guide {
        let pit_road = g.zones.iter().any(|z| z.zone == Zone::Pit)
            && g.road
                .flags
                .iter()
                .any(|&fl| g.zones.iter().any(|z| z.zone == Zone::Pit && fl & z.bit != 0));
        let pit_line = g.lines.iter().any(|l| l.role.is_some_and(LineRole::is_pit));
        f.raced.push(row(
            "Pit lane",
            match (pit_road, pit_line) {
                (false, false) => "none found in the records".to_string(),
                (r, l) => format!(
                    "{}{}",
                    if r { "road flagged" } else { "" },
                    if l {
                        if r { ", pit lines" } else { "pit lines" }
                    } else {
                        ""
                    }
                ),
            },
        ));
        f.raced.push(row("Grid", format!("{} places", g.grid.len())));
        f.raced.push(row("Walls", format!("{}", g.walls.len())));
        let racing = g.lines.iter().find(|l| l.role == Some(LineRole::Racing));
        f.raced.push(row(
            "Racing line",
            racing.map_or("not named in the records".to_string(), |l| {
                format!("{} nodes, {:.0} m", l.nodes, draw::path_length(&l.points))
            }),
        ));
    }
    f.raced.push(row("Corner sectors", "not computed (S4)"));

    // as stored
    if let Some(l) = line {
        f.source.push((
            "Catalog line".into(),
            vec![
                row("id", l.id.clone()),
                row("names", format!("{:?}", l.names)),
                row("length_m", format!("{:?}", l.length_m)),
                row("layout", format!("{:?}", l.layout)),
                row("surface", format!("{:?}", l.surface)),
                row("reverse_of", format!("{:?}", l.reverse_of)),
                row("source.edition_of", format!("{:?}", l.source.edition_of)),
                row("source.region", format!("{:?}", l.source.region)),
            ],
        ));
    }
    match course {
        Ok(c) => {
            let mut r = vec![
                row("id", c.id.clone()),
                row("names", format!("{:?}", c.names)),
                row("length_m", format!("{:?}", c.length_m)),
                row("cells", c.cells.len().to_string()),
                row("materials", c.materials.len().to_string()),
                row("shared meshes", c.shared.len().to_string()),
                row(
                    "resident groups",
                    c.resident
                        .iter()
                        .map(|g| g.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
                row(
                    "lods",
                    c.lods
                        .iter()
                        .map(|l| format!("{:?} (rule {}, raw {})", l.distance_m, l.rule, l.raw))
                        .collect::<Vec<_>>()
                        .join("; "),
                ),
                row("exposure", format!("{:?}", c.exposure)),
            ];
            match &c.scene {
                Some(s) => {
                    r.push(row("scene.crs_index", s.crs_index.to_string()));
                    r.push(row("scene.crs_flags", format!("0x{:04X}", s.crs_flags)));
                    r.push(row("scene.sky", format!("{} (index {})", s.sky.name, s.sky.index)));
                    r.push(row(
                        "scene.sky fills",
                        format!("above {:?}, below {:?}", s.sky.above, s.sky.below),
                    ));
                    r.push(row("scene.reflection", format!("{:?}", s.reflection)));
                    r.push(row(
                        "scene.car_light",
                        s.car_light
                            .iter()
                            .map(|l| format!("{:?} x {}", l.rgb, l.factor_4_12))
                            .collect::<Vec<_>>()
                            .join("; "),
                    ));
                    r.push(row(
                        "scene.parallax",
                        format!("{}", s.parallax.as_ref().map_or(0, |p| p.layers.len())),
                    ));
                    r.push(row("scene.draw.groups", s.draw.groups.len().to_string()));
                }
                None => r.push(row("scene", "None")),
            }
            match &c.lighting {
                Some(l) => {
                    r.push(row(
                        "lighting.car_lights on",
                        format!(
                            "{} of {}",
                            l.car_lights.iter().filter(|x| x.on).count(),
                            l.car_lights.len()
                        ),
                    ));
                    r.push(row(
                        "lighting.scene_lights on",
                        format!(
                            "{} of {}",
                            l.scene_lights.iter().filter(|x| x.on).count(),
                            l.scene_lights.len()
                        ),
                    ));
                    r.push(row("lighting.fog", format!("{:?}", l.fog)));
                    r.push(row("lighting.shadow_color", format!("{:?}", l.shadow_color)));
                    r.push(row(
                        "lighting.lamps",
                        format!("{} ({} kinds)", l.lamps.len(), l.lamp_kinds.len()),
                    ));
                }
                None => r.push(row("lighting", "None")),
            }
            f.source.push(("Course".into(), r));
        }
        Err(e) => f.source.push(("Course".into(), vec![row("read", e.clone())])),
    }
    match physics {
        Ok(p) => {
            let mut kinds: Vec<String> = p
                .ai_lines
                .iter()
                .map(|l| format!("{}: {}", l.kind, l.nodes.len()))
                .collect();
            kinds.dedup();
            let mut r = vec![
                row("length_m", format!("{}", p.length_m)),
                row("length_raw", p.length_raw.to_string()),
                row("unit_m", format!("{}", p.unit_m)),
                row("road_points", p.road_points.len().to_string()),
                row("road_tris", p.road_tris.len().to_string()),
                row("walls", p.walls.len().to_string()),
                row("sections", p.sections.len().to_string()),
                row(
                    "timing",
                    p.timing
                        .iter()
                        .map(|t| format!("kind {} at {:.1} m", t.kind, t.dist_m))
                        .collect::<Vec<_>>()
                        .join("; "),
                ),
                row("grid", p.grid.len().to_string()),
                row("starts", p.starts.len().to_string()),
                row("grid_unit_m", format!("{}", p.grid_unit_m)),
                row("grid_heading_raw", p.grid_heading_raw.to_string()),
                row("ai_lines (kind: nodes)", kinds.join(", ")),
                row(
                    "surfaces",
                    match &p.surfaces {
                        None => "None".into(),
                        Some(s) => format!("{} codes, {} zone bits", s.codes.len(), s.zones.len()),
                    },
                ),
                row(
                    "route_marks",
                    format!("{}", p.route_marks.as_ref().map_or(0, |m| m.marks.len())),
                ),
                row("pit_lines", format!("{:?}", p.pit_lines)),
                row(
                    "ai_file",
                    p.ai_file
                        .as_ref()
                        .map_or("None".to_string(), |a| format!("input {}", a.index)),
                ),
            ];
            for (k, s) in p.sector_sets.iter().enumerate() {
                let kind = match s.kind {
                    SectorKind::Splits => "Splits",
                    SectorKind::Logger => "Logger",
                    SectorKind::Start => "Start",
                    SectorKind::Finish => "Finish",
                    SectorKind::Unknown => "Unknown",
                };
                r.push(row(
                    &format!("sector_sets[{k}]"),
                    format!(
                        "{kind}, tag {:?}, section {:?}, {} lines",
                        s.tag,
                        s.section,
                        s.lines.len()
                    ),
                ));
            }
            if p.sector_sets.is_empty() {
                r.push(row("sector_sets", "none"));
            }
            f.source.push(("Physics".into(), r));
        }
        Err(e) => f.source.push(("Physics".into(), vec![row("read", e.clone())])),
    }
    f
}

#[cfg(test)]
mod tests;
