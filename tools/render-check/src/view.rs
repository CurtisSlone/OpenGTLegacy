//! The view commands: one car or one course from an OVol root, drawn through engine-render.
//!
//! ```text
//! render-check shot   <root> car|course <id> <out.png> [options]
//! render-check window <root> car|course <id> [options]
//! ```
//!
//! Options: `--size WxH` (shot; default 1024x640), `--view three-quarter|front|side|top|low` (default three-quarter
//! for cars, top for courses), `--eye x,y,z --target x,y,z` (a fixed camera), `--line M` (a course from 1.2 m over
//! its run path, M meters along), `--lod N`, `--paint N`, `--night`, `--hide PART`, `--two-sided`, `--cells A..B`,
//! `--no-resident`, `--light-from <course id>` (the item lit by that course's car light under its exposure; a
//! course uses its own when it has `lighting`), `--reflection own|off|<course id>` (a car: its reflection passes
//! with its own maps, none, or the map that course gives its cars; default own), `--braking` (a car: its braking
//! variant, brake lamps lit), `--light-row <course id>[:K]` (a car: that course's car light row K, default 0),
//! `--overlay grid` (a grid under the item), `--adapter auto|hardware|software|<name part>`, `--backend
//! auto|vulkan|dx12|metal|gl` (the environment's `GTL_RENDER_ADAPTER` / `GTL_RENDER_BACKEND` when not given).
//!
//! The window: left drag orbits, right or middle drag pans, the wheel zooms, R resets, Esc quits.

use std::path::PathBuf;

use draw::{
    CarBraking, CarLightRow, CarOptions, CarReflection, CourseLight, CourseOptions, Decorator, Drawable, GridOverlay,
    Scene,
};
use engine_render::{Camera, GpuOptions, Renderer, WgpuRenderer};
use ovol::io::Ovol;

use crate::common::{self, NAME, Res, What, Words, open_root};

pub mod inspect;
pub mod ui2d;
#[cfg(feature = "window")]
pub mod window;

/// What a shot or the window draws.
#[derive(Clone, Debug)]
pub struct Args {
    root: PathBuf,
    what: What,
    id: String,
    out: Option<PathBuf>,
    size: (u32, u32),
    view: Option<String>,
    eye: Option<[f32; 3]>,
    /// A course seen from 1.2 m over its run path this many meters along, aimed 12 m ahead.
    line_at: Option<f32>,
    target: Option<[f32; 3]>,
    car: CarOptions,
    course: CourseOptions,
    light_from: Option<String>,
    /// A car's reflection: `own` (the default), `off`, or a course id (the map it gives its cars).
    reflection: String,
    braking: bool,
    /// A course's car light row on a car: (course, class).
    light_row: Option<(String, usize)>,
    overlays: Vec<String>,
    gpu: GpuOptions,
}

/// The view commands' usage.
pub const USAGE: &str = "render-check shot <root> car|course <id> <out.png> [--size WxH] \
    [--view three-quarter|front|side|top|low] [--eye x,y,z --target x,y,z] [--line M] [--lod N] [--paint N] \
    [--night] [--hide PART] [--two-sided] [--cells A..B] [--no-resident] [--light-from COURSE] \
    [--reflection own|off|COURSE] [--braking] [--light-row COURSE[:K]] [--overlay grid] \
    [--adapter auto|hardware|software|NAME] [--backend auto|vulkan|dx12|metal|gl]\n  \
    render-check window <root> car|course <id> [the same options but --size]";

fn vec3(s: &str) -> Res<[f32; 3]> {
    let v: Vec<f32> = s
        .split(',')
        .map(|x| x.trim().parse::<f32>().map_err(|e| format!("{s:?}: {e}")))
        .collect::<Res<_>>()?;
    v.try_into().map_err(|_| format!("{s:?}: three numbers wanted"))
}

/// The words after `shot` (`with_out`: an output path follows the id) or `window`.
pub fn parse(args: &[String], with_out: bool) -> Res<Args> {
    let mut it = Words::new(args, USAGE);
    let root = PathBuf::from(it.need()?);
    let what = What::parse(it.need()?).ok_or(USAGE)?;
    let id = it.need()?.to_string();
    let out = if with_out { Some(PathBuf::from(it.need()?)) } else { None };
    let mut a = Args {
        root,
        what,
        id,
        out,
        size: (1024, 640),
        view: None,
        eye: None,
        line_at: None,
        target: None,
        car: CarOptions::default(),
        course: CourseOptions { lists: true, ..CourseOptions::default() },
        light_from: None,
        reflection: "own".into(),
        braking: false,
        light_row: None,
        overlays: Vec::new(),
        gpu: draw::gpu::from_env().map_err(|e| e.to_string())?,
    };
    while let Some(o) = it.word() {
        match o {
            "--size" => a.size = common::size(it.value(o)?, o)?,
            "--view" => a.view = Some(it.value(o)?.to_string()),
            "--eye" => a.eye = Some(vec3(it.value(o)?)?),
            "--line" => a.line_at = Some(it.parsed(o)?),
            "--target" => a.target = Some(vec3(it.value(o)?)?),
            "--lod" => {
                let n: u8 = it.parsed(o)?;
                a.car.lod = Some(n);
                a.course.lod = Some(n);
            }
            "--paint" => a.car.variant = it.parsed(o)?,
            "--night" => a.car.night = true,
            "--hide" => a.car.hide.push(it.value(o)?.to_string()),
            "--two-sided" => {
                a.car.two_sided = true;
                a.course.two_sided = true;
            }
            "--no-resident" => a.course.resident = false,
            "--light-from" => a.light_from = Some(it.value(o)?.to_string()),
            "--overlay" => a.overlays.push(it.value(o)?.to_string()),
            "--reflection" => a.reflection = it.value(o)?.to_string(),
            "--braking" => a.braking = true,
            "--light-row" => {
                let v = it.value(o)?;
                let (c, k) = v.split_once(':').unwrap_or((v, "0"));
                a.light_row = Some((c.to_string(), k.parse().map_err(|e| format!("--light-row {v}: {e}"))?));
            }
            "--cells" => {
                let v = it.value(o)?;
                let (x, y) = v.split_once("..").ok_or_else(|| format!("--cells {v}: A..B"))?;
                let n = |t: &str| t.parse().map_err(|e| format!("--cells: {e}"));
                a.course.cells = Some((n(x)?, n(y)?));
            }
            "--adapter" => a.gpu.adapter = GpuOptions::parse_adapter(it.value(o)?),
            "--backend" => a.gpu.backend = GpuOptions::parse_backend(it.value(o)?).map_err(|e| e.to_string())?,
            other => return Err(it.unknown(other)),
        }
    }
    Ok(a)
}

/// The drawable (the adapter's output) and the decorators drawn over it.
pub(crate) struct Loaded {
    pub base: Drawable,
    pub decorators: Vec<Box<dyn Decorator>>,
    /// A course's look and view rules (None: a car).
    pub course: Option<(draw::CourseLook, draw::CourseView)>,
    /// GT4's visibility lists.
    pub lists: Option<draw::CourseLists>,
}

impl Loaded {
    /// The frame seen by `camera`: the drawable's own, then each decorator in order.
    pub(crate) fn scene(&self, camera: Camera) -> Scene {
        let d: Vec<&dyn Decorator> = self.decorators.iter().map(|b| b.as_ref()).collect();
        let view = match &self.course {
            // GT2's race lens: LOD zoom 160 / 216
            Some((_, v)) => v.frame(self.base.items.len(), &camera, 160.0 / 216.0, |_| None),
            None => Default::default(),
        };
        let mut view = view;
        if let Some(l) = &self.lists {
            l.hide(camera.eye, &mut view, self.base.items.len());
        }
        Scene::viewed(&self.base, camera, &d, &view)
    }

    /// The picture's look: a course's own at `scale`, a car's the default one.
    pub(crate) fn look(&self, scale: u32, eye: [f32; 3]) -> engine_render::PictureLook {
        match &self.course {
            Some((l, _)) => l.picture(scale, eye),
            None => engine_render::PictureLook {
                scale,
                ..Default::default()
            },
        }
    }
}

/// The item of `a` and its decorators, with a few lines about it on standard error.
pub(crate) fn load(r: &mut dyn Renderer, o: &Ovol, a: &Args) -> Res<Loaded> {
    let t = std::time::Instant::now();
    let (base, course, lists) = match a.what {
        What::Car => common::load_car(r, o, &a.id, &a.car).map(|c| (c.base, None, None)),
        What::Course => {
            common::load_course(r, o, &a.id, &a.course).map(|c| (c.base, Some((c.look, c.view)), c.lists))
        }
    }?;
    let mut decorators: Vec<Box<dyn Decorator>> = Vec::new();
    if let Some(c) = &a.light_from {
        decorators.push(Box::new(
            CourseLight::from_course(o, c).map_err(|e| format!("--light-from {c}: {e}"))?,
        ));
    }
    if a.what == What::Car {
        if let Some((c, k)) = &a.light_row {
            decorators.push(Box::new(
                CarLightRow::from_course(o, c, *k).map_err(|e| format!("--light-row {c}:{k}: {e}"))?,
            ));
        }
        if a.braking {
            decorators.push(Box::new(CarBraking));
        }
        match a.reflection.as_str() {
            "off" => {}
            "own" => decorators.push(Box::new(CarReflection::own())),
            c => decorators.push(Box::new(
                CarReflection::from_course(r, o, &base, c).map_err(|e| format!("--reflection {c}: {e}"))?,
            )),
        }
    }
    for name in &a.overlays {
        match name.as_str() {
            "grid" => decorators.push(Box::new(
                GridOverlay::new(r, &base, [0.85, 0.85, 0.2, 1.0]).map_err(|e| e.to_string())?,
            )),
            other => return Err(format!("--overlay {other}: grid")),
        }
    }
    eprintln!(
        "{NAME}: look {:?}, frame {:?}, decorators {:?}",
        base.title,
        base.frame,
        decorators.iter().map(|d| d.name()).collect::<Vec<_>>()
    );
    eprintln!(
        "{NAME}: {} {}: {} items ({} follow the camera), {} triangles, bounds {:?}, {:.2} s",
        a.what.name(),
        a.id,
        base.items.len(),
        base.follow_camera.len(),
        base.triangles,
        base.bounds,
        t.elapsed().as_secs_f64()
    );
    if !base.report.notes.is_empty() {
        eprint!("{NAME}: converter notes (count, note):\n{}", base.report);
    }
    Ok(Loaded {
        base,
        decorators,
        course,
        lists,
    })
}

/// The orbit around the item's bounds: center, distance, yaw and pitch (radians) for a named view.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Orbit {
    pub center: [f32; 3],
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
    /// Half the bounds' diagonal (the window's zoom limit).
    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    pub radius: f32,
}

impl Orbit {
    pub(crate) fn of(l: &Drawable, what: What, view: Option<&str>) -> Res<Orbit> {
        let (lo, hi) = l.bounds.unwrap_or(([-1.0; 3], [1.0; 3]));
        let center = std::array::from_fn(|a| 0.5 * (lo[a] + hi[a]));
        let radius = (0..3).map(|a| (hi[a] - lo[a]).powi(2)).sum::<f32>().sqrt().max(0.1) * 0.5;
        let view = view.unwrap_or(if what == What::Car { "three-quarter" } else { "top" });
        let (yaw, pitch, k) = match view {
            "three-quarter" => (0.75f32, 0.35f32, 2.2f32),
            "front" => (0.0, 0.1, 2.4),
            "side" => (std::f32::consts::FRAC_PI_2, 0.1, 2.4),
            "top" => (0.3, 1.2, 1.6),
            "low" => (0.6, 0.12, 1.3),
            v => return Err(format!("--view {v}: three-quarter, front, side, top, low")),
        };
        Ok(Orbit {
            center,
            distance: radius * k,
            yaw,
            pitch,
            radius,
        })
    }

    pub(crate) fn camera(&self) -> Camera {
        let (cy, sy, cp, sp) = (self.yaw.cos(), self.yaw.sin(), self.pitch.cos(), self.pitch.sin());
        let d = self.distance;
        let eye = [
            self.center[0] + d * cp * sy,
            self.center[1] + d * sp,
            self.center[2] + d * cp * cy,
        ];
        Camera {
            eye,
            target: self.center,
            up: [0.0, 1.0, 0.0],
            fov_y: 0.8,
            near: (self.distance * 0.002).clamp(0.02, 5.0),
            center: [0.0, 0.0],
            x_scale: 1.0,
        }
    }
}

pub(crate) fn camera(a: &Args, l: &Drawable) -> Res<Camera> {
    let mut c = Orbit::of(l, a.what, a.view.as_deref())?.camera();
    if let Some(e) = a.eye {
        c.eye = e;
        c.near = 0.1;
    }
    if let Some(t) = a.target {
        c.target = t;
    }
    // `RV_FOV_DEG` sets the vertical lens, in degrees
    if let Some(f) = std::env::var("RV_FOV_DEG").ok().and_then(|v| v.parse::<f32>().ok()) {
        c.fov_y = f.to_radians();
    }
    Ok(c)
}

/// Draws the item offscreen and writes the PNG; its path goes to standard output.
pub fn shot(a: &Args) -> Res<()> {
    let o = open_root(&a.root)?;
    let mut r = WgpuRenderer::new(&a.gpu).map_err(|e| e.to_string())?;
    let info = r.info();
    eprintln!(
        "{NAME}: adapter {} ({}, software {}, {})",
        info.name, info.backend, info.software, info.driver
    );
    let l = load(&mut r, &o, a)?;
    let mut cam = camera(a, &l.base)?;
    if let Some(m) = a.line_at {
        let p = draw::CourseGuide::from_course(&o, &a.id)
            .map_err(|e| format!("--line: {e}"))?
            .run_path();
        if p.len() < 2 {
            return Err("--line: the course has no run path".into());
        }
        let len = draw::path_length(&p).max(1e-3);
        let at = |s: f32| line_point(&p, s.rem_euclid(len));
        let (e, t) = (at(m), at(m + 12.0));
        cam.eye = [e[0], e[1] + 1.2, e[2]];
        cam.target = [t[0], t[1] + 1.2, t[2]];
        cam.near = 0.1;
        eprintln!("{NAME}: line {m} m: eye {:?}, target {:?}", cam.eye, cam.target);
    }
    let scene = l.scene(cam);
    eprintln!("{NAME}: light {:?}, exposure {}", scene.light, scene.exposure);
    let target = r.create_target(a.size.0, a.size.1).map_err(|e| e.to_string())?;
    // the picture's look (4x, 2x on a software adapter; the CRT last); `RV_PLAIN=1` draws the plain pass at the
    // target's size, `RV_FRAMES=N` draws it N times and gives the mean (frame time)
    let plain = std::env::var("RV_PLAIN").is_ok_and(|v| v == "1");
    let look = l.look(engine_render::picture_scale(info.software), scene.camera.eye);
    let frames = std::env::var("RV_FRAMES")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(1)
        .max(1);
    let draw = |r: &mut WgpuRenderer| -> Res<Vec<u8>> {
        if plain {
            r.render(target, &scene.frame()).map_err(|e| e.to_string())?;
        } else {
            r.render_look(target, &scene.frame(), &look)
                .map_err(|e| e.to_string())?;
        }
        r.read_rgba(target).map_err(|e| e.to_string())
    };
    let t = std::time::Instant::now();
    let mut px = draw(&mut r)?;
    eprintln!(
        "{NAME}: drawn in {:.2} s (first: pipelines made)",
        t.elapsed().as_secs_f64()
    );
    if frames > 1 {
        let t = std::time::Instant::now();
        for _ in 0..frames {
            px = draw(&mut r)?;
        }
        eprintln!(
            "{NAME}: frame time {:.1} ms (mean of {frames}, {}, read back included)",
            t.elapsed().as_secs_f64() * 1e3 / f64::from(frames),
            if plain { "plain" } else { "look" }
        );
    }
    let out = a.out.as_ref().ok_or("no output path")?;
    saved(out, a.size.0, a.size.1, &px)
}

/// Writes a PNG and prints its path.
pub(crate) fn saved(out: &std::path::Path, width: u32, height: u32, rgba: &[u8]) -> Res<()> {
    common::write_png(out, width, height, rgba)?;
    println!("{}", out.display());
    Ok(())
}

/// The point `s` meters along the polyline `p` (clamped to its ends).
fn line_point(p: &[[f32; 3]], s: f32) -> [f32; 3] {
    let mut left = s.max(0.0);
    for w in p.windows(2) {
        let d: [f32; 3] = std::array::from_fn(|k| w[1][k] - w[0][k]);
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if left <= l && l > 0.0 {
            let f = left / l;
            return std::array::from_fn(|k| w[0][k] + d[k] * f);
        }
        left -= l;
    }
    p.last().copied().unwrap_or_default()
}
