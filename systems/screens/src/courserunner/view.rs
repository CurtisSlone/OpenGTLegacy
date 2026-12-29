//! One course loaded for viewing: its drawable (the draw system's adapter), its guide and overlay decorators, its
//! map and its facts. Everything is read through the typed path; the drawing records only by `load_course`.

use std::collections::BTreeSet;

use draw::{
    CourseGuide, CourseLayer, CourseMap, CourseOptions, CourseOverlay, Decorator, DrawableCourse, Scene, Title,
};
use engine_render::{Camera, Renderer};
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::catalog::CourseLine;
use ovol::models::records::course::{Course, Physics};

use camera::film::Line;
use camera::orbit::{self, Orbit, TOP_PITCH};

use crate::courserunner::camera::{Mode, drawn};
use crate::courserunner::facts::{Facts, facts};

/// Which decorators are on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toggles {
    pub layers: BTreeSet<CourseLayerKey>,
    pub minimap: bool,
}

/// A layer as a set key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CourseLayerKey(pub usize);

impl CourseLayerKey {
    pub fn of(l: CourseLayer) -> CourseLayerKey {
        CourseLayerKey(CourseLayer::ALL.iter().position(|x| *x == l).unwrap_or(0))
    }
}

impl Toggles {
    /// Every layer on (the sweep), the map off.
    pub fn all() -> Toggles {
        Toggles {
            layers: CourseLayer::ALL.iter().map(|l| CourseLayerKey::of(*l)).collect(),
            minimap: false,
        }
    }

    /// The window's start: the grid, the sectors and the AI lines.
    pub fn start() -> Toggles {
        Toggles {
            layers: [CourseLayer::Grid, CourseLayer::Sectors, CourseLayer::AiLines]
                .iter()
                .map(|l| CourseLayerKey::of(*l))
                .collect(),
            minimap: false,
        }
    }

    pub fn none() -> Toggles {
        Toggles {
            layers: BTreeSet::new(),
            minimap: false,
        }
    }

    pub fn has(&self, l: CourseLayer) -> bool {
        self.layers.contains(&CourseLayerKey::of(l))
    }

    pub fn set(&mut self, l: CourseLayer, on: bool) {
        if on {
            self.layers.insert(CourseLayerKey::of(l));
        } else {
            self.layers.remove(&CourseLayerKey::of(l));
        }
    }

    /// From a list such as `grid,walls,minimap`, `all` or `none`.
    pub fn parse(s: &str) -> Result<Toggles, String> {
        match s {
            "all" => return Ok(Toggles::all()),
            "none" => return Ok(Toggles::none()),
            _ => {}
        }
        let mut t = Toggles::none();
        for w in s.split(',').map(str::trim).filter(|w| !w.is_empty()) {
            if w == "minimap" {
                t.minimap = true;
                continue;
            }
            let l = CourseLayer::ALL
                .iter()
                .find(|l| l.name() == w)
                .ok_or_else(|| format!("no overlay {w:?}"))?;
            t.set(*l, true);
        }
        Ok(t)
    }
}

/// A loaded course.
pub struct CourseView {
    pub id: String,
    pub title: Option<Title>,
    pub drawable: DrawableCourse,
    pub guide: Option<CourseGuide>,
    pub overlays: Vec<CourseOverlay>,
    pub map: Option<CourseMap>,
    pub facts: Facts,
    /// What did not load (records, overlays, the map), as lines for the panel and the sweep.
    pub problems: Vec<String>,
    pub path: Line,
    pub load_s: f64,
}

fn key(kind: Kind, id: &str) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    }
}

impl CourseView {
    /// Loads course `id` from `o` onto `r`. Only the drawable is required: a course whose physics or map fails
    /// still shows, with the failure in `problems`.
    pub fn load(r: &mut dyn Renderer, o: &Ovol, id: &str, line: Option<&CourseLine>) -> Result<CourseView, String> {
        let t0 = std::time::Instant::now();
        let drawable = draw::load_course(r, o, id, &CourseOptions::default()).map_err(|e| e.to_string())?;
        let title = drawable.base.title;
        let mut problems = Vec::new();
        let course: Result<Course, String> = match o.read_record::<Course>(&key(Kind::Course, id)) {
            Some(Ok(c)) => Ok(c),
            Some(Err(e)) => Err(e.to_string()),
            None => Err("no Course record".into()),
        };
        let physics: Result<Physics, String> = match o.read_record::<Physics>(&key(Kind::Physics, id)) {
            Some(Ok(p)) => Ok(p),
            Some(Err(e)) => Err(e.to_string()),
            None => Err("no Physics record".into()),
        };
        let guide = match &physics {
            Ok(p) => {
                let mut g = CourseGuide::from_physics(p, draw::look_of(title));
                match o.read_record(&key(Kind::RaceLines, id)) {
                    Some(Ok(r)) => g.add_raced(p, &r, draw::look_of(title)),
                    Some(Err(e)) => problems.push(format!("racing lines: {e}")),
                    None => {}
                }
                Some(g)
            }
            Err(e) => {
                problems.push(format!("physics: {e}"));
                None
            }
        };
        let mut overlays = Vec::new();
        if let Some(g) = &guide {
            if g.unplaced > 0 {
                problems.push(format!("sectors: {} lines not placed (no route sections)", g.unplaced));
            }
            for l in CourseLayer::ALL {
                match CourseOverlay::new(r, g, l) {
                    Ok(ov) => overlays.push(ov),
                    Err(e) => problems.push(format!("overlay {}: {e}", l.name())),
                }
            }
        }
        let map = match CourseMap::from_course(r, o, id, &drawable.base) {
            Ok(m) => Some(m),
            Err(draw::DrawError::Missing(_)) => None,
            Err(e) => {
                problems.push(format!("map: {e}"));
                None
            }
        };
        let facts = facts(title, line, &course, &physics, guide.as_ref());
        let path = Line::new(guide.as_ref().map(CourseGuide::run_path).unwrap_or_default());
        Ok(CourseView {
            id: id.to_string(),
            title,
            drawable,
            guide,
            overlays,
            map,
            facts,
            problems,
            path,
            load_s: t0.elapsed().as_secs_f64(),
        })
    }

    /// The frame from `camera` with the decorators `t` turns on.
    pub fn scene(&self, camera: Camera, t: &Toggles) -> Scene {
        let mut ds: Vec<&dyn Decorator> = Vec::new();
        for ov in &self.overlays {
            if t.has(ov.layer) {
                ds.push(ov);
            }
        }
        if t.minimap
            && let Some(m) = &self.map
        {
            ds.push(m);
        }
        Scene::decorated(&self.drawable.base, camera, &ds)
    }

    /// What a view frames: the road's bounds (the drawable's also hold far scenery rings), else the drawable's.
    pub fn frame_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        self.guide
            .as_ref()
            .and_then(CourseGuide::road_bounds)
            .or(self.drawable.base.bounds)
    }

    /// The camera a mode starts from.
    pub fn home(&self, mode: Mode) -> Camera {
        let over = || drawn(Orbit::over(self.frame_bounds(), 1.2).look());
        match mode {
            Mode::Overview => drawn(Orbit::over(self.frame_bounds(), TOP_PITCH).look()),
            Mode::Fly => over(),
            Mode::RunLine => self.path.look(0.0, 2.5, 25.0).map(drawn).unwrap_or_else(over),
            Mode::Grid => self
                .guide
                .as_ref()
                .and_then(|g| g.grid.first())
                .map(|p| drawn(orbit::grid(p.position, p.heading_rad)))
                .unwrap_or_else(over),
        }
    }
}

#[cfg(test)]
mod tests;
