//! Headless runs on an offscreen renderer: one shot, the install sweep (every installed course loads, draws a
//! frame from the grid camera with every overlay on, and gives its facts), contact sheets, and the default script
//! of the window's own frames offscreen (`--headless`; the run itself is [`crate::shell::run_script`]).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use engine_render::{Camera, Renderer, WgpuRenderer};
use engine_ui::cfg::flag;
use content_library::Root;
use engine_ui::{log, shot};
use ovol::io::Ovol;

use camera::orbit::{self, Orbit, TOP_PITCH};

use crate::courserunner::camera::{Mode, drawn};
use crate::courserunner::courses::{self, Entry};
use crate::courserunner::view::{CourseView, Toggles};
use crate::shell::{drawn_share, size_arg};

/// The longest side `--size` takes for a shot, a sweep or a film: the renderer says what it can make.
pub const TARGET_MAX: u32 = u32::MAX;

pub(crate) fn renderer() -> Result<WgpuRenderer, String> {
    let opts = draw::gpu::from_env().map_err(|e| e.to_string())?;
    let r = WgpuRenderer::new(&opts).map_err(|e| e.to_string())?;
    let i = r.info();
    log(&format!(
        "adapter {} ({}, software {}, {})",
        i.name, i.backend, i.software, i.driver
    ));
    Ok(r)
}

/// Draws `v` from `mode`'s home camera (RunLine: `run_at` meters along) with `t`, `w` x `h`: the pixels and the
/// clear color.
fn draw(
    r: &mut WgpuRenderer,
    v: &CourseView,
    mode: Mode,
    run_at: f32,
    t: &Toggles,
    (w, h): (u32, u32),
) -> Result<(Vec<u8>, [f32; 4]), String> {
    let cam = match mode {
        Mode::RunLine => v
            .path
            .look(run_at, 2.5, 25.0)
            .map(drawn)
            .unwrap_or_else(|| v.home(mode)),
        Mode::Overview => drawn(Orbit::over(v.frame_bounds(), TOP_PITCH).look()),
        _ => v.home(mode),
    };
    draw_from(r, v, cam, t, (w, h))
}

/// As [`draw`], from `cam`.
fn draw_from(
    r: &mut WgpuRenderer,
    v: &CourseView,
    cam: Camera,
    t: &Toggles,
    (w, h): (u32, u32),
) -> Result<(Vec<u8>, [f32; 4]), String> {
    let scene = v.scene(cam, t);
    let target = r.create_target(w, h).map_err(|e| e.to_string())?;
    r.render(target, &scene.frame()).map_err(|e| e.to_string())?;
    Ok((r.read_rgba(target).map_err(|e| e.to_string())?, scene.clear))
}

fn find<'a>(roots: &'a [Root], entries: &'a [Entry], id: &str) -> Option<(&'a Ovol, Option<&'a Entry>)> {
    if let Some(e) = entries.iter().find(|e| e.line.id == id) {
        return Some((&*roots[e.root].ovol, Some(e)));
    }
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    let k = Key {
        id: id.to_string(),
        kind: Kind::Course.tag(),
        sub: 0,
    };
    roots
        .iter()
        .find(|r| r.ovol.which(&k).is_some())
        .map(|r| (&*r.ovol, None))
}

/// `--shot ID OUT.png [--camera grid|overview|run|fly] [--overlays LIST] [--size WxH] [--at METERS] [--back M --up M]
/// [--eye X,Y,Z --to X,Y,Z]` (meters, the record's frame: the same view of two builds or two installs).
pub fn shot(roots: &[Root], args: &[String]) -> Result<(), String> {
    let pos: Vec<&String> = args.iter().skip_while(|a| *a != "--shot").skip(1).take(2).collect();
    let [id, out] = pos[..] else {
        return Err("--shot ID OUT.png".into());
    };
    let (entries, _) = courses::courses(roots);
    let (o, e) = find(roots, &entries, id).ok_or_else(|| format!("{id}: not installed in any root"))?;
    let mode = match flag(args, "--camera") {
        Some(c) => Mode::parse(&c).ok_or_else(|| format!("no camera {c:?} (grid, overview, run, fly)"))?,
        None => Mode::Grid,
    };
    let t = match flag(args, "--overlays") {
        Some(s) => Toggles::parse(&s)?,
        None => Toggles::all(),
    };
    let at: f32 = flag(args, "--at").map_or(Ok(0.0), |s| s.parse().map_err(|_| "--at METERS"))?;
    let size = size_arg(args, (960, 600), TARGET_MAX)?;
    let mut r = renderer()?;
    let v = CourseView::load(&mut r, o, id, e.map(|e| &e.line))?;
    // the grid camera closer in (`--back M --up M`): a view like the game's own from the pole car
    let near: Option<(f32, f32)> = match (flag(args, "--back"), flag(args, "--up")) {
        (None, None) => None,
        (b, u) => Some((
            b.map_or(Ok(14.0), |s| s.parse().map_err(|_| "--back M"))?,
            u.map_or(Ok(4.5), |s| s.parse().map_err(|_| "--up M"))?,
        )),
    };
    for p in &v.problems {
        log(&format!("{id}: {p}"));
    }
    let point = |name: &str| -> Result<Option<[f32; 3]>, String> {
        let Some(s) = flag(args, name) else { return Ok(None) };
        let v: Vec<f32> = s.split(',').map_while(|c| c.parse().ok()).collect();
        v.try_into().map(Some).map_err(|_| format!("{name} X,Y,Z"))
    };
    let from = point("--eye")?.zip(point("--to")?);
    let (px, _) = match (near, v.guide.as_ref().and_then(|g| g.grid.first())) {
        _ if from.is_some() => {
            let (eye, target) = from.unwrap_or_default();
            let cam = Camera { eye, target, ..v.home(Mode::Fly) };
            draw_from(&mut r, &v, cam, &t, size)?
        }
        (Some((b, u)), Some(p)) if mode == Mode::Grid => draw_from(
            &mut r,
            &v,
            drawn(orbit::behind(p.position, p.heading_rad, b, u)),
            &t,
            size,
        )?,
        _ => draw(&mut r, &v, mode, at, &t, size)?,
    };
    shot::save_png(Path::new(out), size.0, size.1, &px)?;
    log(&format!("{id}: {} from {} in {:.2} s", out, mode.name(), v.load_s));
    for (k, val) in &v.facts.raced {
        log(&format!("  {k}: {val}"));
    }
    Ok(())
}

/// `--sweep OUT [--title gt2] [--size WxH] [--sample N]`: every installed course (of one title) loaded, drawn from
/// the grid camera with every overlay on, its facts read. Writes `OUT/<title>/sweep.tsv` and, for every N-th
/// course, its grid shot and a map-view shot (overlays and the course map on).
pub fn sweep(roots: &[Root], args: &[String]) -> Result<(), String> {
    let out = PathBuf::from(flag(args, "--sweep").ok_or("--sweep OUT")?);
    let want = flag(args, "--title");
    let size = size_arg(args, (480, 300), TARGET_MAX)?;
    let every: usize = flag(args, "--sample").map_or(Ok(8), |s| s.parse().map_err(|_| "--sample N"))?;
    let (entries, problems) = courses::courses(roots);
    for p in &problems {
        log(&format!("library: {p}"));
    }
    let entries: Vec<&Entry> = entries
        .iter()
        .filter(|e| want.as_deref().is_none_or(|t| e.volume.dir() == t))
        .collect();
    if entries.is_empty() {
        return Err("no installed course matches".into());
    }
    let mut r = renderer()?;
    let mut tsv: Vec<String> = vec![
        "id\ttitle\tresult\tload_s\titems\ttriangles\tdrawn_share\tgrid_places\tsectors\tai_lines\twalls\toverlays_drawn\tmap\tlength\tproblems"
            .into(),
    ];
    let (mut ok, mut failed, mut empty) = (0usize, 0usize, 0usize);
    for (k, e) in entries.iter().enumerate() {
        let id = &e.line.id;
        let dir = out.join(e.volume.dir());
        r.clear_resources();
        let o = &roots[e.root].ovol;
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String, String> {
            let v = CourseView::load(&mut r, o, id, Some(&e.line))?;
            let (px, clear) = draw(&mut r, &v, Mode::Grid, 0.0, &Toggles::all(), size)?;
            let share = drawn_share(&px, [clear[0], clear[1], clear[2]]);
            if k % every.max(1) == 0 {
                shot::save_png(&dir.join(format!("{id}-grid.png")), size.0, size.1, &px)?;
                let t = Toggles {
                    minimap: true,
                    ..Toggles::all()
                };
                let (mp, _) = draw(&mut r, &v, Mode::Overview, 0.0, &t, size)?;
                shot::save_png(&dir.join(format!("{id}-map.png")), size.0, size.1, &mp)?;
            }
            let g = v.guide.as_ref();
            let length = v
                .facts
                .raced
                .iter()
                .find(|x| x.0 == "Length")
                .map_or("", |x| x.1.as_str());
            Ok(format!(
                "ok\t{:.2}\t{}\t{}\t{:.3}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                v.load_s,
                v.drawable.base.items.len(),
                v.drawable.base.triangles,
                share,
                g.map_or(0, |g| g.grid.len()),
                g.map_or(0, |g| g.gates.len()),
                g.map_or(0, |g| g.lines.len()),
                g.map_or(0, |g| g.walls.len()),
                v.overlays
                    .iter()
                    .filter(|o| o.draws())
                    .map(|o| o.layer.name())
                    .collect::<Vec<_>>()
                    .join(","),
                if v.map.is_some() { "yes" } else { "no" },
                length,
                v.problems.join("; ")
            ))
        }));
        let line = match run {
            Ok(Ok(s)) => {
                ok += 1;
                if s.split('\t')
                    .nth(4)
                    .and_then(|x| x.parse::<f64>().ok())
                    .is_some_and(|x| x < 0.05)
                {
                    empty += 1;
                    log(&format!("{id}: less than 5 % of the frame drawn"));
                }
                s
            }
            Ok(Err(err)) => {
                failed += 1;
                log(&format!("{id}: error: {err}"));
                format!("error\t\t\t\t\t\t\t\t\t\t\t\t{err}")
            }
            Err(p) => {
                failed += 1;
                let m = p
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                log(&format!("{id}: PANIC: {m}"));
                format!("panic\t\t\t\t\t\t\t\t\t\t\t\t{m}")
            }
        };
        tsv.push(format!("{id}\t{}\t{line}", e.volume.dir()));
        if (k + 1) % 20 == 0 {
            log(&format!("{} of {} courses", k + 1, entries.len()));
        }
    }
    let name = want.as_deref().unwrap_or("all");
    let path = out.join(format!("sweep-{name}.tsv"));
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut f = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    writeln!(f, "{}", tsv.join("\n")).map_err(|e| e.to_string())?;
    log(&format!(
        "sweep {name}: {} courses, {ok} drew, {failed} failed, {empty} drew under 5 % of the frame; {}",
        entries.len(),
        path.display()
    ));
    Ok(())
}

/// `--sheet DIR`: contact sheets of the sweep's shots under DIR (`contact-grid.png`, `contact-map.png`).
pub fn sheet(args: &[String]) -> Result<(), String> {
    let dir = PathBuf::from(flag(args, "--sheet").ok_or("--sheet DIR")?);
    for kind in ["grid", "map"] {
        let mut files: Vec<PathBuf> = Vec::new();
        for t in ["gt1", "gt2", "gt3", "gt4", "gtl"] {
            let Ok(rd) = std::fs::read_dir(dir.join(t)) else {
                continue;
            };
            let mut fs: Vec<PathBuf> = rd
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.to_string_lossy().ends_with(&format!("-{kind}.png")))
                .collect();
            fs.sort();
            files.extend(fs);
        }
        let mut cells = Vec::new();
        for f in &files {
            let (w, h, px) = shot::load_png(f)?;
            let label = f
                .file_name()
                .map(|n| {
                    n.to_string_lossy()
                        .trim_end_matches(&format!("-{kind}.png"))
                        .to_string()
                })
                .unwrap_or_default();
            cells.push((label, w, h, px));
        }
        if cells.is_empty() {
            continue;
        }
        let s = shot::sheet(&cells, 8, 240, 150);
        let p = dir.join(format!("contact-{kind}.png"));
        shot::save_png(&p, s.width, s.height, &s.rgba)?;
        log(&format!("{}: {} shots", p.display(), cells.len()));
    }
    Ok(())
}

/// The script used when none is given: the first course, a whole-window shot and a view shot.
pub const DEFAULT_SCRIPT: &str = "next\nframes 3\nshot courserunner\nview-shot view\n";
