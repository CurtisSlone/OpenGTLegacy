//! Reference shots: a fixed set of car and course scenes per title, each drawn on a magenta
//! background through the common renderer, three ways:
//!
//! * the picture (the drawable with its decorators: what a viewer shows), compared with the saved baseline picture;
//! * for courses, the same without the backdrop (the sky dome would hide a hole in the road);
//! * the silhouette: the same drawable made solid ([`Solid`]: every material opaque, untextured, two-sided).
//!
//! Holes are pixels the silhouette covers where the picture shows the background: see-through faces, culled faces,
//! clipped texels. Where legacy's REF-MATCH captures exist, their scenes are drawn with the reference's own camera and
//! compared: cars by silhouette overlap, courses by tile luma.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use engine_render::{Camera, Mat4, Renderer, WgpuRenderer};
use ovol::io::Ovol;
use draw::{CarCoat, CarOptions, CourseGuide, CourseOptions, Decorator, Drawable, Scene, StudioLight, Title};
use serde_json::Value;

use crate::common::{NAME, Res, What, load_car, load_course};
use crate::img::{self, BG, Rgba};
use crate::probe::Solid;
use crate::refs::install::Install;

/// How the camera is placed.
#[derive(Clone, Debug)]
pub enum Cam {
    /// Legacy REF-MATCH's car orbit (Revisited's viewer): around the bounds' center at the box diagonal's distance.
    Orbit { yaw: f32, pitch: f32, zoom: f32 },
    /// The menu turntable at a yaw, degrees.
    Turntable { yaw_deg: f32 },
    /// 1.2 m over the course's run path at a part of its length, aimed 12 m ahead.
    Line { at: f32 },
    /// A fixed camera.
    Exact(Camera),
}

/// The decorators a scene draws with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// A car with its own reflection passes, the course frame for a course (the Showroom / CourseRunner way).
    Plain,
    /// The menu's car view (studio light, faded reflections, the title's exposure).
    Menu,
}

/// A legacy reference picture for a scene.
#[derive(Clone, Debug)]
pub struct LegacyRef {
    pub png: PathBuf,
    /// Legacy's own number for its port against the same picture (IoU for cars, luma mean for courses).
    pub legacy_score: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Shot {
    pub name: String,
    pub what: What,
    pub id: String,
    pub cam: Cam,
    pub style: Style,
    /// Drawn at this size.
    pub size: (u32, u32),
    /// Then resampled to this width (legacy GT3 courses: 669 drawn, shown at 640).
    pub squeeze_to: Option<u32>,
    pub legacy: Option<LegacyRef>,
}

/// The menu's car view, from the menu layout's `car_view`.
#[derive(Clone, Debug)]
pub struct MenuView {
    pitch_deg: f32,
    distance_m: f32,
    focal_per_height: f32,
    floor_at: f32,
    fit_aspect: f32,
    toward: [f32; 3],
    color: [f32; 3],
    ambient: [f32; 3],
    exposure: BTreeMap<String, f32>,
}

fn f32_of(v: &Value, k: &str) -> Res<f32> {
    v.get(k)
        .and_then(Value::as_f64)
        .map(|x| x as f32)
        .ok_or(format!("car_view.{k}: a number wanted"))
}

fn vec3_of(v: &Value, k: &str) -> Res<[f32; 3]> {
    let a = v
        .get(k)
        .and_then(Value::as_array)
        .ok_or(format!("{k}: three numbers wanted"))?;
    let n: Vec<f32> = a.iter().filter_map(Value::as_f64).map(|x| x as f32).collect();
    n.try_into().map_err(|_| format!("{k}: three numbers wanted"))
}

impl MenuView {
    pub fn from_layout(path: &Path) -> Res<MenuView> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let j: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let v = j.get("car_view").ok_or(format!("{}: no car_view", path.display()))?;
        let light = v.get("light").ok_or("car_view.light missing")?;
        Ok(MenuView {
            pitch_deg: f32_of(v, "pitch_deg")?,
            distance_m: f32_of(v, "distance_m")?,
            focal_per_height: f32_of(v, "focal_per_height")?,
            floor_at: f32_of(v, "floor_at")?,
            fit_aspect: f32_of(v, "fit_aspect")?,
            toward: vec3_of(light, "toward")?,
            color: vec3_of(light, "color")?,
            ambient: vec3_of(light, "ambient")?,
            exposure: v
                .get("exposure")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, x)| Some((k.clone(), x.as_f64()? as f32)))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// The menu's turntable camera (systems/menu turntable.rs `orbit_camera`, the same rule): around the floor
    /// point at a fixed distance and pitch, the lens fitted to the picture's height, the floor point at `floor_at`
    /// of the height.
    fn camera(&self, floor: [f32; 3], yaw: f32, aspect: f32) -> Camera {
        let pitch = self.pitch_deg.to_radians();
        let d = self.distance_m;
        let eye = [
            floor[0] + d * pitch.cos() * yaw.sin(),
            floor[1] + d * pitch.sin(),
            floor[2] + d * pitch.cos() * yaw.cos(),
        ];
        let f = self.focal_per_height.max(0.1) * (aspect / self.fit_aspect.max(0.1)).min(1.0);
        let fov_y = 2.0 * (0.5 / f).atan();
        let e = -pitch + ((self.floor_at - 0.5) / f).atan();
        Camera {
            eye,
            target: [
                eye[0] - e.cos() * yaw.sin(),
                eye[1] + e.sin(),
                eye[2] - e.cos() * yaw.cos(),
            ],
            up: [0.0, 1.0, 0.0],
            fov_y,
            near: 0.1,
            center: [0.0, 0.0],
            x_scale: 1.0,
        }
    }
}

fn expand_home(s: &str) -> PathBuf {
    match s.strip_prefix("~/") {
        Some(r) => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(r),
        None => PathBuf::from(s),
    }
}

fn arr_f32(v: Option<&Value>) -> Vec<f32> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).map(|x| x as f32).collect())
        .unwrap_or_default()
}

fn size_of(v: Option<&Value>, def: (u32, u32)) -> (u32, u32) {
    match arr_f32(v).as_slice() {
        [w, h] => (*w as u32, *h as u32),
        _ => def,
    }
}

/// The shot list from the scene file, and the menu view (when the layout is found). Legacy scenes are added when
/// their folder exists (`legacy.dir`).
pub fn load_scenes(path: &Path, repo: &Path) -> Res<(Vec<Shot>, Option<MenuView>)> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let j: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let size = size_of(j.get("size"), (640, 400));
    let mut shots = Vec::new();
    let mut menu = None;
    if let Some(t) = j.get("turntable") {
        let layout = repo.join(
            t.get("layout")
                .and_then(Value::as_str)
                .unwrap_or("assets/menu/gt-menu-v2.json"),
        );
        menu = Some(MenuView::from_layout(&layout)?);
        let tsize = size_of(t.get("size"), (900, 820));
        for id in t
            .get("cars")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            for y in arr_f32(t.get("yaws_deg")) {
                shots.push(Shot {
                    name: format!("turntable-{id}-y{:03}", y.round() as i32),
                    what: What::Car,
                    id: id.into(),
                    cam: Cam::Turntable { yaw_deg: y },
                    style: Style::Menu,
                    size: tsize,
                    squeeze_to: None,
                    legacy: None,
                });
            }
        }
    }
    let views: Vec<(String, Cam)> = j
        .get("car_views")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some((
                v.get("name")?.as_str()?.to_string(),
                Cam::Orbit {
                    yaw: v.get("yaw")?.as_f64()? as f32,
                    pitch: v.get("pitch")?.as_f64()? as f32,
                    zoom: v.get("zoom")?.as_f64()? as f32,
                },
            ))
        })
        .collect();
    for id in j
        .get("cars")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        for (n, cam) in &views {
            shots.push(Shot {
                name: format!("car-{id}-{n}"),
                what: What::Car,
                id: id.into(),
                cam: cam.clone(),
                style: Style::Plain,
                size,
                squeeze_to: None,
                legacy: None,
            });
        }
    }
    for c in j.get("courses").and_then(Value::as_array).into_iter().flatten() {
        let Some(id) = c.get("id").and_then(Value::as_str) else {
            continue;
        };
        for at in arr_f32(c.get("at")) {
            shots.push(Shot {
                name: format!("course-{id}-{:02}", (at * 100.0).round() as i32),
                what: What::Course,
                id: id.into(),
                cam: Cam::Line { at },
                style: Style::Plain,
                size,
                squeeze_to: None,
                legacy: None,
            });
        }
    }
    if let Some(l) = j.get("legacy") {
        let dir = expand_home(
            l.get("dir")
                .and_then(Value::as_str)
                .unwrap_or("~/.cache/REF-MATCH/caps"),
        );
        if dir.join("results.json").is_file() {
            let gt4: BTreeMap<String, String> = l
                .get("gt4_cars")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            shots.extend(legacy_shots(&dir, &gt4)?);
        }
    }
    Ok((shots, menu))
}

fn vec3(v: Option<&Value>) -> Option<[f32; 3]> {
    arr_f32(v).try_into().ok()
}

/// The legacy REF-MATCH scenes whose reference picture is on disk, with their cameras.
fn legacy_shots(dir: &Path, gt4: &BTreeMap<String, String>) -> Res<Vec<Shot>> {
    let p = dir.join("results.json");
    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let j: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))?;
    let mut out = Vec::new();
    for r in j.as_array().into_iter().flatten() {
        let Some(name) = r.get("id").and_then(Value::as_str) else {
            continue;
        };
        let png = dir.join("ref").join(format!("{name}.png"));
        let cam = r.get("camera");
        let (Some(eye), Some(target), Some(fov)) = (
            vec3(cam.and_then(|c| c.get("eye"))),
            vec3(cam.and_then(|c| c.get("target"))),
            cam.and_then(|c| c.get("fovy_deg")).and_then(Value::as_f64),
        ) else {
            continue;
        };
        if !png.is_file() {
            continue;
        }
        let up = vec3(cam.and_then(|c| c.get("up"))).unwrap_or([0.0, 1.0, 0.0]);
        let kind = r.get("kind").and_then(Value::as_str).unwrap_or("");
        let (what, id, size, squeeze, score) = if kind == "car" {
            // car-gt3-<model>-<view> or car-gt4-<label>-<view>
            let rest = name.trim_start_matches("car-");
            let Some((stem, _view)) = rest.rsplit_once('-') else {
                continue;
            };
            let id = if let Some(m) = stem.strip_prefix("gt3-") {
                format!("gt3-{m}")
            } else if let Some(l) = stem.strip_prefix("gt4-") {
                match gt4.get(l) {
                    Some(i) => i.clone(),
                    None => continue,
                }
            } else {
                continue;
            };
            (
                What::Car,
                id,
                (640, 360),
                None,
                r.get("silhouette_iou").and_then(Value::as_f64),
            )
        } else {
            let Some(id) = r.get("course").and_then(Value::as_str) else {
                continue;
            };
            let gt3 = id.starts_with("gt3-");
            (
                What::Course,
                id.to_string(),
                if gt3 { (669, 480) } else { (640, 480) },
                gt3.then_some(640),
                // the legacy reference has no course number of this kind: nothing to set beside this one
                None,
            )
        };
        out.push(Shot {
            name: format!("legacy-{name}"),
            what,
            id,
            cam: Cam::Exact(Camera {
                eye,
                target,
                up,
                fov_y: (fov as f32).to_radians(),
                near: 0.1,
                center: [0.0, 0.0],
                x_scale: 1.0,
            }),
            style: Style::Plain,
            size,
            squeeze_to: squeeze,
            legacy: Some(LegacyRef {
                png,
                legacy_score: score,
            }),
        });
    }
    Ok(out)
}

fn title_name(t: Option<Title>) -> &'static str {
    match t {
        Some(Title::Gt1) => "gt1",
        Some(Title::Gt2) => "gt2",
        Some(Title::Gt3) => "gt3",
        Some(Title::Gt4) => "gt4",
        None => "",
    }
}

fn camera_for(shot: &Shot, base: &Drawable, guide: Option<&[[f32; 3]]>, menu: Option<&MenuView>) -> Res<Camera> {
    let (lo, hi) = base.bounds.unwrap_or(([-1.0; 3], [1.0; 3]));
    let c: [f32; 3] = std::array::from_fn(|a| 0.5 * (lo[a] + hi[a]));
    let diag = (0..3).map(|a| (hi[a] - lo[a]).powi(2)).sum::<f32>().sqrt().max(0.1);
    let aspect = shot.size.0 as f32 / shot.size.1 as f32;
    Ok(match &shot.cam {
        // a legacy car camera: legacy's direction and distance, aimed at this car's box center (its frame may sit
        // apart from the one legacy fitted; `frame_offset` records how far)
        Cam::Exact(cam) if shot.legacy.is_some() && shot.what == What::Car => {
            let d: [f32; 3] = std::array::from_fn(|k| c[k] - cam.target[k]);
            Camera {
                eye: std::array::from_fn(|k| cam.eye[k] + d[k]),
                target: c,
                ..*cam
            }
        }
        Cam::Exact(cam) => *cam,
        Cam::Orbit { yaw, pitch, zoom } => {
            let d = (diag * 0.5) / 0.4f32.sin() * 1.05 * zoom;
            Camera {
                eye: [
                    c[0] + d * yaw.sin() * pitch.cos(),
                    c[1] + d * pitch.sin(),
                    c[2] + d * yaw.cos() * pitch.cos(),
                ],
                target: c,
                up: [0.0, 1.0, 0.0],
                fov_y: 0.8,
                near: (d * 0.01).clamp(0.02, 1.0),
                center: [0.0, 0.0],
                x_scale: 1.0,
            }
        }
        Cam::Turntable { yaw_deg } => {
            let m = menu.ok_or("turntable scene without the menu layout")?;
            m.camera([c[0], lo[1], c[2]], yaw_deg.to_radians(), aspect)
        }
        Cam::Line { at } => match guide.filter(|p| p.len() > 1) {
            Some(p) => {
                let len = draw::path_length(p);
                let at_s = |s: f32| point_at(p, s.rem_euclid(len.max(1e-3)));
                let s = at * len;
                let (e, t) = (at_s(s), at_s(s + 12.0));
                Camera {
                    eye: [e[0], e[1] + 1.2, e[2]],
                    target: [t[0], t[1] + 1.2, t[2]],
                    up: [0.0, 1.0, 0.0],
                    fov_y: 47.85f32.to_radians(),
                    near: 0.1,
                    center: [0.0, 0.0],
                    x_scale: 1.0,
                }
            }
            // no run path in the record: above the course, looking down at its middle
            None => Camera {
                eye: [c[0] + diag * 0.25, c[1] + diag * 0.5, c[2] + diag * 0.35],
                target: c,
                up: [0.0, 1.0, 0.0],
                fov_y: 0.8,
                near: 1.0,
                center: [0.0, 0.0],
                x_scale: 1.0,
            },
        },
    })
}

fn point_at(p: &[[f32; 3]], s: f32) -> [f32; 3] {
    let mut acc = 0.0;
    for w in p.windows(2) {
        let l = draw::path_length(w);
        if acc + l >= s && l > 0.0 {
            let f = (s - acc) / l;
            return std::array::from_fn(|k| w[0][k] + (w[1][k] - w[0][k]) * f);
        }
        acc += l;
    }
    p[p.len() - 1]
}

/// A copy of the drawable with its backdrop (camera-following items) collapsed to a point: nothing of it draws.
fn without_backdrop(d: &Drawable) -> Drawable {
    let mut x = d.clone();
    let zero: Mat4 = [[0.0; 4]; 4];
    for &k in &x.follow_camera {
        if let Some(it) = x.items.get_mut(k) {
            it.transform = zero;
        }
    }
    x
}

const MAGENTA: [f32; 4] = [1.0, 0.0, 1.0, 1.0];

/// What one shot measured.
#[derive(Clone, Debug, Default)]
pub struct ShotResult {
    pub name: String,
    pub id: String,
    pub error: Option<String>,
    /// Silhouette pixels.
    pub covered: u64,
    /// Of them, showing the background in the picture.
    pub holes: u64,
    /// Against the baseline picture: (changed share, mean abs diff); None: no baseline (saved now).
    pub vs_base: Option<(f64, f64)>,
    pub base_holes: Option<u64>,
    /// Against the legacy reference: this run's number and legacy's (IoU for cars, tile luma MAD / luma mean for
    /// courses).
    pub vs_legacy: Option<(String, f64, Option<f64>)>,
    pub failed: Vec<String>,
    /// A legacy car camera moved to this car's box center: by how much (meters).
    pub moved: Option<[f32; 3]>,
}

impl ShotResult {
    pub fn hole_share(&self) -> f64 {
        self.holes as f64 / self.covered.max(1) as f64
    }
}

/// Tolerances.
#[derive(Clone, Copy, Debug)]
pub struct Tol {
    /// A pixel counts as changed past this channel difference.
    pub step: u8,
    /// A shot fails past this share of changed pixels.
    pub changed: f64,
    /// A shot fails when its holes grow by more than this share of its silhouette (and by more than `hole_px`).
    pub holes: f64,
    pub hole_px: u64,
}

impl Default for Tol {
    fn default() -> Self {
        Tol {
            step: 24,
            changed: 0.005,
            holes: 0.001,
            hole_px: 25,
        }
    }
}

/// Where the pictures go.
pub struct Dirs {
    pub run: PathBuf,
    pub baseline: PathBuf,
}

/// Targets by size: made once per run (the renderer keeps targets through `clear_resources`).
type Targets = std::collections::HashMap<(u32, u32), engine_render::TargetId>;

fn render(r: &mut dyn Renderer, tg: &mut Targets, scene: &Scene, size: (u32, u32), squeeze: Option<u32>) -> Res<Rgba> {
    let t = match tg.get(&size) {
        Some(t) => *t,
        None => {
            let t = r.create_target(size.0, size.1).map_err(|e| e.to_string())?;
            tg.insert(size, t);
            t
        }
    };
    r.render(t, &scene.frame()).map_err(|e| e.to_string())?;
    let px = r.read_rgba(t).map_err(|e| e.to_string())?;
    let img = Rgba {
        w: size.0,
        h: size.1,
        px,
    };
    Ok(match squeeze {
        Some(w) => img.resized(w, size.1),
        None => img,
    })
}

/// The drawable for an item and its decorators in a style.
fn load(
    r: &mut dyn Renderer,
    o: &Ovol,
    what: What,
    id: &str,
    style: Style,
    menu: Option<&MenuView>,
) -> Res<(Drawable, Vec<Box<dyn Decorator>>)> {
    match what {
        What::Car => {
            let mut c = load_car(r, o, id, &CarOptions::default())?;
            let mut ds: Vec<Box<dyn Decorator>> = Vec::new();
            // the one shared coat on the studio probe, every style and title
            let coat = CarCoat::on(&mut c, draw::studio_env(r)?);
            if let (Style::Menu, Some(m)) = (style, menu) {
                ds.push(Box::new(StudioLight {
                    toward: m.toward,
                    color: m.color,
                    ambient: m.ambient,
                    exposure: m
                        .exposure
                        .get(title_name(c.base.title))
                        .copied()
                        .unwrap_or(1.0)
                        .max(0.01),
                }));
            }
            ds.push(Box::new(coat));
            Ok((c.base, ds))
        }
        What::Course => {
            let c = load_course(r, o, id, &CourseOptions::default())?;
            Ok((c.base, Vec::new()))
        }
    }
}

fn scene(base: &Drawable, cam: Camera, ds: &[Box<dyn Decorator>]) -> Scene {
    let d: Vec<&dyn Decorator> = ds.iter().map(|b| b.as_ref()).collect();
    let mut s = Scene::decorated(base, cam, &d);
    s.clear = MAGENTA;
    s
}

/// The hole picture: the picture with hole pixels yellow and the rest dimmed.
fn hole_picture(pic: &Rgba, solid: &Rgba, holes_from: &Rgba) -> (Rgba, u64, u64) {
    let mut out = pic.clone();
    let (mut covered, mut holes) = (0u64, 0u64);
    for y in 0..pic.h {
        for x in 0..pic.w {
            let s = solid.at(x, y);
            let p = pic.at(x, y);
            let dim = [p[0] / 2, p[1] / 2, p[2] / 2, 255];
            if s == BG {
                out.set(x, y, [40, 40, 40, 255]);
                continue;
            }
            covered += 1;
            if img::shows_bg(holes_from.at(x, y)) {
                holes += 1;
                out.set(x, y, [255, 230, 0, 255]);
            } else {
                out.set(x, y, dim);
            }
        }
    }
    (out, covered, holes)
}

/// Runs every shot, grouped by item (one load per item and style, then one solid load).
pub fn run(
    installs: &[Install],
    shots: &[Shot],
    menu: Option<&MenuView>,
    dirs: &Dirs,
    tol: Tol,
) -> Res<Vec<ShotResult>> {
    let mut r = WgpuRenderer::new(&draw::gpu::for_checks().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let info = r.info();
    eprintln!(
        "{NAME}: shots on {} ({}, software {})",
        info.name, info.backend, info.software
    );
    let mut groups: BTreeMap<(What, String, bool), Vec<&Shot>> = BTreeMap::new();
    for s in shots {
        groups
            .entry((s.what, s.id.clone(), s.style == Style::Menu))
            .or_default()
            .push(s);
    }
    let mut out = Vec::new();
    let mut targets = Targets::new();
    for ((what, id, _), list) in groups {
        let o = installs
            .iter()
            .find(|i| i.items.iter().any(|it| it.what == what && it.id == id))
            .map(|i| &i.ovol);
        let res = match o {
            None => Err(format!("{id}: in no install")),
            Some(o) => shoot_item(&mut r, o, what, &id, &list, menu, dirs, tol, &mut targets),
        };
        match res {
            Ok(v) => out.extend(v),
            Err(e) => {
                eprintln!("{NAME}: {id}: {e}");
                for s in list {
                    out.push(ShotResult {
                        name: s.name.clone(),
                        id: id.clone(),
                        error: Some(e.clone()),
                        failed: vec![format!("not drawn: {e}")],
                        ..ShotResult::default()
                    });
                }
            }
        }
        r.clear_resources();
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn shoot_item(
    r: &mut WgpuRenderer,
    o: &Ovol,
    what: What,
    id: &str,
    list: &[&Shot],
    menu: Option<&MenuView>,
    dirs: &Dirs,
    tol: Tol,
    tg: &mut Targets,
) -> Res<Vec<ShotResult>> {
    let style = list[0].style;
    let guide = if what == What::Course {
        CourseGuide::from_course(o, id).ok().map(|g| g.run_path())
    } else {
        None
    };
    // the pictures
    let (base, ds) = load(r, o, what, id, style, menu)?;
    let bare = without_backdrop(&base);
    let base_center: Option<[f32; 3]> = base
        .bounds
        .map(|(lo, hi)| std::array::from_fn(|k| 0.5 * (lo[k] + hi[k])));
    let mut pics = Vec::new();
    for s in list {
        let cam = camera_for(s, &base, guide.as_deref(), menu)?;
        let pic = render(r, tg, &scene(&base, cam, &ds), s.size, s.squeeze_to)?;
        let holes_from = if base.follow_camera.is_empty() {
            None
        } else {
            Some(render(r, tg, &scene(&bare, cam, &ds), s.size, s.squeeze_to)?)
        };
        pics.push((cam, pic, holes_from));
    }
    r.clear_resources();
    // the silhouettes
    let mut solid_r = Solid::new(r, what == What::Car);
    let (sbase, _) = load(&mut solid_r, o, what, id, Style::Plain, None)?;
    let sbase = without_backdrop(&sbase);
    let mut res = Vec::new();
    for (s, (cam, pic, holes_from)) in list.iter().zip(pics) {
        let sol = render(&mut solid_r, tg, &scene(&sbase, cam, &[]), s.size, s.squeeze_to)?;
        let (holes_img, covered, holes) = hole_picture(&pic, &sol, holes_from.as_ref().unwrap_or(&pic));
        let moved = match (&s.cam, &s.legacy, base_center) {
            (Cam::Exact(c0), Some(_), Some(c)) if what == What::Car => {
                Some(std::array::from_fn(|k| c[k] - c0.target[k]))
            }
            _ => None,
        };
        let mut sr = ShotResult {
            moved,
            name: s.name.clone(),
            id: id.to_string(),
            covered,
            holes,
            ..ShotResult::default()
        };
        let shots = dirs.run.join("shots");
        img::write_png(&shots.join(format!("{}.png", s.name)), &pic)?;
        img::write_png(&shots.join(format!("{}-holes.png", s.name)), &holes_img)?;
        // the baseline
        let bpng = dirs.baseline.join("shots").join(format!("{}.png", s.name));
        let bmeta = dirs.baseline.join("shots").join(format!("{}.holes", s.name));
        match img::read_png(&bpng).ok() {
            Some(b) => {
                sr.base_holes = std::fs::read_to_string(&bmeta).ok().and_then(|t| t.trim().parse().ok());
                match img::diff(&b, &pic, tol.step) {
                    Some(d) => {
                        sr.vs_base = Some(d);
                        if d.0 > tol.changed {
                            sr.failed.push(format!(
                                "{:.2} % of pixels changed (tolerance {:.2} %)",
                                d.0 * 100.0,
                                tol.changed * 100.0
                            ));
                        }
                        img::write_png(
                            &shots.join(format!("{}-diff.png", s.name)),
                            &img::diff_picture(&b, &pic, tol.step),
                        )?;
                    }
                    None => sr.failed.push(format!(
                        "size {}x{} differs from the baseline's {}x{}",
                        pic.w, pic.h, b.w, b.h
                    )),
                }
                if let Some(bh) = sr.base_holes {
                    let grow = holes.saturating_sub(bh);
                    if grow > tol.hole_px && grow as f64 > tol.holes * covered.max(1) as f64 {
                        sr.failed.push(format!("holes {bh} -> {holes} px"));
                    }
                }
            }
            None => {
                img::write_png(&bpng, &pic)?;
                std::fs::write(&bmeta, format!("{holes}\n")).map_err(|e| format!("{}: {e}", bmeta.display()))?;
            }
        }
        // the legacy reference
        if let Some(l) = &s.legacy {
            let rf = img::read_png(&l.png)?.resized(pic.w, pic.h);
            if what == What::Car {
                let theirs = img::foreground(&rf, 20);
                let ours: Vec<bool> = pic.pixels().map(|p| !img::shows_bg(p)).collect();
                sr.vs_legacy = Some(("silhouette IoU".into(), img::iou(&ours, &theirs), l.legacy_score));
            } else {
                sr.vs_legacy = Some(("tile luma MAD".into(), img::tile_luma_mad(&rf, &pic), l.legacy_score));
            }
            img::write_png(&shots.join(format!("{}-ref.png", s.name)), &rf)?;
        }
        res.push(sr);
    }
    Ok(res)
}

/// A thumbnail `w` wide.
fn thumb(img: &Rgba, w: u32) -> Rgba {
    let h = (img.h as f32 * w as f32 / img.w as f32).round().max(1.0) as u32;
    img.resized(w, h)
}

/// The diff sheet: `diff-sheet.html` (every shot: reference, baseline, now, difference, holes, with its numbers) and
/// `diff-sheet.png` (the rows of shots that failed or show holes, worst first, at most `max_rows`).
pub fn diff_sheet(dirs: &Dirs, results: &[ShotResult], max_rows: usize) -> Res<PathBuf> {
    let shots = dirs.run.join("shots");
    let mut html = String::from(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>ref-check diff sheet</title><style>\
         body{font:13px sans-serif;background:#222;color:#ddd} img{width:240px;margin:1px;image-rendering:pixelated}\
         .fail{color:#f66} td{vertical-align:top;padding:4px} tr{border-bottom:1px solid #444}</style></head><body>\
         <h1>ref-check diff sheet</h1><p>Columns: legacy reference (when used), baseline, now, difference (red: \
          changed), \
         holes (yellow: the silhouette covers it, the picture shows the magenta background).</p><table>\n",
    );
    let base_dir = dirs.baseline.join("shots");
    for s in results {
        let cell = |p: PathBuf| -> String {
            if p.is_file() {
                format!("<img src=\"file://{}\">", p.display())
            } else {
                "<span>(none)</span>".into()
            }
        };
        let status = if s.failed.is_empty() {
            "ok".to_string()
        } else {
            format!("<span class=fail>{}</span>", s.failed.join("; "))
        };
        let legacy = s
            .vs_legacy
            .as_ref()
            .map(|(k, v, l)| {
                format!(
                    "<br>{k}: ours {v:.3}, legacy port {}",
                    l.map(|x| format!("{x:.3}")).unwrap_or("-".into())
                )
            })
            .unwrap_or_default();
        let _ = writeln!(
            html,
            "<tr><td><b>{}</b><br>holes {} px ({:.3} %) of {} px{}<br>{}{}</td><td>{}{}{}{}{}</td></tr>",
            s.name,
            s.holes,
            s.hole_share() * 100.0,
            s.covered,
            s.base_holes.map(|b| format!(" (baseline {b})")).unwrap_or_default(),
            status,
            legacy,
            cell(shots.join(format!("{}-ref.png", s.name))),
            cell(base_dir.join(format!("{}.png", s.name))),
            cell(shots.join(format!("{}.png", s.name))),
            cell(shots.join(format!("{}-diff.png", s.name))),
            cell(shots.join(format!("{}-holes.png", s.name))),
        );
    }
    html.push_str("</table></body></html>\n");
    let mut tsv = String::from(
        "shot\titem\tsilhouette_px\thole_px\thole_share\tbaseline_hole_px\tchanged_share\tlegacy_metric\tours\
         \tlegacy_port\tfailed\n",
    );
    for s in results {
        let (lk, lv, ll) = match &s.vs_legacy {
            Some((k, v, l)) => (
                k.clone(),
                format!("{v:.4}"),
                l.map(|x| format!("{x:.4}")).unwrap_or_default(),
            ),
            None => Default::default(),
        };
        let _ = writeln!(
            tsv,
            "{}\t{}\t{}\t{}\t{:.5}\t{}\t{}\t{lk}\t{lv}\t{ll}\t{}",
            s.name,
            s.id,
            s.covered,
            s.holes,
            s.hole_share(),
            s.base_holes.map(|b| b.to_string()).unwrap_or_default(),
            s.vs_base.map(|d| format!("{:.5}", d.0)).unwrap_or_default(),
            s.failed.join("; ")
        );
    }
    std::fs::write(dirs.run.join("shots.tsv"), tsv).map_err(|e| e.to_string())?;
    let hp = dirs.run.join("diff-sheet.html");
    std::fs::write(&hp, html).map_err(|e| format!("{}: {e}", hp.display()))?;
    // the PNG: flagged rows
    let mut rows: Vec<&ShotResult> = results.iter().filter(|s| !s.failed.is_empty() || s.holes > 0).collect();
    // failed first, then by hole share
    rows.sort_by(|a, b| {
        a.failed
            .is_empty()
            .cmp(&b.failed.is_empty())
            .then(b.hole_share().total_cmp(&a.hole_share()))
    });
    rows.truncate(max_rows);
    let tw = 240u32;
    let mut pieces: Vec<Vec<Rgba>> = Vec::new();
    for s in &rows {
        let mut row = Vec::new();
        for p in [
            shots.join(format!("{}-ref.png", s.name)),
            base_dir.join(format!("{}.png", s.name)),
            shots.join(format!("{}.png", s.name)),
            shots.join(format!("{}-diff.png", s.name)),
            shots.join(format!("{}-holes.png", s.name)),
        ] {
            if let Ok(i) = img::read_png(&p) {
                row.push(thumb(&i, tw));
            }
        }
        pieces.push(row);
    }
    let width = pieces
        .iter()
        .map(|r| r.len() as u32 * (tw + 4))
        .max()
        .unwrap_or(tw)
        .max(tw);
    let height: u32 = pieces
        .iter()
        .map(|r| r.iter().map(|i| i.h).max().unwrap_or(0) + 6)
        .sum::<u32>()
        .max(1);
    let mut sheet = Rgba::new(width, height, [24, 24, 24, 255]);
    let mut y = 0;
    for r in &pieces {
        let mut x = 0;
        for i in r {
            sheet.blit(i, x, y);
            x += tw + 4;
        }
        y += r.iter().map(|i| i.h).max().unwrap_or(0) + 6;
    }
    let pp = dirs.run.join("diff-sheet.png");
    img::write_png(&pp, &sheet)?;
    let list: String = rows.iter().map(|s| format!("{}\n", s.name)).collect();
    std::fs::write(dirs.run.join("diff-sheet-rows.txt"), list).map_err(|e| e.to_string())?;
    Ok(hp)
}

/// The shots section of the report (markdown).
pub fn summary(results: &[ShotResult], legacy_used: &[String], top: usize) -> String {
    let mut s = String::from("## Reference shots\n\n");
    let failed: Vec<&ShotResult> = results.iter().filter(|r| !r.failed.is_empty()).collect();
    let no_base = results
        .iter()
        .filter(|r| r.vs_base.is_none() && r.error.is_none())
        .count();
    let _ = writeln!(
        s,
        "{} shots, {} failed against the baseline, {} new (saved as the baseline), {} not drawn.\n",
        results.len(),
        failed.len(),
        no_base,
        results.iter().filter(|r| r.error.is_some()).count()
    );
    if !failed.is_empty() {
        let _ = writeln!(s, "**Failed:**\n");
        for r in failed.iter().take(top * 2) {
            let _ = writeln!(s, "* `{}`: {}", r.name, r.failed.join("; "));
        }
        s.push('\n');
    }
    let mut holes: Vec<&ShotResult> = results.iter().filter(|r| r.holes > 0).collect();
    holes.sort_by(|a, b| b.hole_share().total_cmp(&a.hole_share()));
    let _ = writeln!(s, "### Holes (silhouette pixels showing the background), worst first\n");
    let _ = writeln!(s, "| Shot | Item | Hole px | Share of the silhouette | Baseline px |");
    let _ = writeln!(s, "|---|---|---|---|---|");
    for r in holes.iter().take(top) {
        let _ = writeln!(
            s,
            "| `{}` | `{}` | {} | {:.3} % | {} |",
            r.name,
            r.id,
            r.holes,
            r.hole_share() * 100.0,
            r.base_holes.map(|b| b.to_string()).unwrap_or("-".into())
        );
    }
    let leg: Vec<&ShotResult> = results.iter().filter(|r| r.vs_legacy.is_some()).collect();
    if !leg.is_empty() {
        let cars: Vec<(f64, Option<f64>)> = leg
            .iter()
            .filter_map(|r| r.vs_legacy.as_ref())
            .filter(|v| v.0.starts_with("silhouette"))
            .map(|v| (v.1, v.2))
            .collect();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let ours: Vec<f64> = cars.iter().map(|c| c.0).collect();
        let theirs: Vec<f64> = cars.iter().filter_map(|c| c.1).collect();
        let better = cars.iter().filter(|c| c.1.is_some_and(|t| c.0 >= t - 0.005)).count();
        let _ = writeln!(
            s,
            "\n### Against legacy's REF-MATCH references ({} scenes used)\n\nCars: mean silhouette IoU against GT3 \
             / GT4 \
             Revisited, ours {:.3}, the legacy port's {:.3}; ours matches or beats legacy's on {} of {} views (within \
             0.005). Courses: tile luma MAD against the reference (0..255, lower is closer) in the table below.\n",
            legacy_used.len(),
            mean(&ours),
            mean(&theirs),
            better,
            cars.len()
        );
        let _ = writeln!(
            s,
            "| Scene | Metric | Ours | Legacy port | Camera moved to our box center (m) |"
        );
        let _ = writeln!(s, "|---|---|---|---|---|");
        let mut worst = leg.clone();
        worst.sort_by(|a, b| {
            let k = |r: &ShotResult| r.vs_legacy.as_ref().map(|v| v.1 - v.2.unwrap_or(v.1)).unwrap_or(0.0);
            k(a).total_cmp(&k(b))
        });
        for r in worst.iter().take(top) {
            if let Some((k, v, l)) = &r.vs_legacy {
                let _ = writeln!(
                    s,
                    "| `{}` | {k} | {v:.3} | {} | {} |",
                    r.name,
                    l.map(|x| format!("{x:.3}")).unwrap_or("-".into()),
                    r.moved
                        .map(|m| format!("{:.2}, {:.2}, {:.2}", m[0], m[1], m[2]))
                        .unwrap_or("-".into())
                );
            }
        }
    }
    s
}
