//! Films of the courses with no car on them: the camera runs the line, frames are written as PNGs and an encoder joins
//! them. `--courses` lists what is installed; `--film OUT --plan FILE [--size WxH] [--fps N] [--blur K]` renders one
//! folder of frames for each line of the plan.
//!
//! A plan line is a course ID and settings: `gt2-... secs=10 speed=38 start=0.3 height=1.2 side=-2 lens=55 ahead=45 ease=1`.
//! `start` under 1 is a share of the line's length, otherwise meters. `speed` is meters a second, `lens` the vertical
//! field of view in degrees, `side` meters to the right of the line (negative: left). `#` starts a comment.
//!
//! The craft is in the camera (`camera::film`): the smoothed line, the eyes looking into the bend, the lean, the
//! speed easing in and out. Here each frame is the mean of several moments inside half the frame's time (a 180
//! degree shutter).

use std::path::PathBuf;

use engine_render::Renderer;
use engine_ui::cfg::flag;
use content_library::Root;
use engine_ui::{log, shot};

use camera::film::{Take, camera, distance};

use crate::courserunner::camera::drawn;
use crate::courserunner::courses;
use crate::courserunner::headless::TARGET_MAX;
use crate::shell::size_arg;
use crate::courserunner::view::{CourseView, Toggles};

/// One shot of the plan: the course and the take.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub id: String,
    pub take: Take,
}

/// The plan's shots.
pub fn plan(text: &str) -> Result<Vec<Shot>, String> {
    let mut v = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        let mut words = line.split_whitespace();
        let Some(id) = words.next() else { continue };
        let mut s = Shot {
            id: id.into(),
            take: Take::default(),
        };
        for w in words {
            let bad = || format!("plan line {}: {w}", n + 1);
            let (k, val) = w.split_once('=').ok_or_else(bad)?;
            let x: f32 = val.parse().map_err(|_| bad())?;
            match k {
                "secs" => s.take.secs = x,
                "speed" => s.take.speed = x,
                "start" => s.take.start = x,
                "height" => s.take.height = x,
                "side" => s.take.side = x,
                "lens" => s.take.lens = x,
                "ahead" => s.take.ahead = x,
                "ease" => s.take.ease = x,
                _ => return Err(bad()),
            }
        }
        if !(s.take.secs > 0.0 && s.take.lens > 5.0 && s.take.lens < 150.0 && s.take.ahead > 1.0) {
            return Err(format!("plan line {}: secs, lens or ahead out of range", n + 1));
        }
        v.push(s);
    }
    Ok(v)
}

/// `--courses`: the installed courses, one a line: ID, title, the line's length in meters, name.
pub fn list(roots: &[Root]) -> Result<(), String> {
    let (entries, _) = courses::courses(roots);
    for e in &entries {
        println!("{}\t{}\t{}", e.line.id, e.volume.dir(), e.name());
    }
    Ok(())
}

/// `--line ID OUT.tsv`: the line the camera runs, a point a line (meters along it, then x, y, z).
pub fn dump_line(roots: &[Root], args: &[String]) -> Result<(), String> {
    let pos: Vec<&String> = args.iter().skip_while(|a| *a != "--line").skip(1).take(2).collect();
    let [id, out] = pos[..] else { return Err("--line ID OUT.tsv".into()) };
    let (entries, _) = courses::courses(roots);
    let e = entries.iter().find(|e| &e.line.id == id).ok_or_else(|| format!("{id}: not installed"))?;
    let mut r = super::headless::renderer()?;
    let v = CourseView::load(&mut r, &roots[e.root].ovol, id, Some(&e.line))?;
    let text: Vec<String> =
        v.path.points.iter().zip(&v.path.at).map(|(p, s)| format!("{s:.2}\t{:.2}\t{:.2}\t{:.2}", p[0], p[1], p[2])).collect();
    std::fs::write(out, text.join("\n") + "\n").map_err(|e| format!("{out}: {e}"))
}

/// `--film OUT --plan FILE [--size WxH] [--fps N] [--blur K]`.
pub fn film(roots: &[Root], args: &[String]) -> Result<(), String> {
    let out = PathBuf::from(flag(args, "--film").ok_or("--film OUT")?);
    let file = flag(args, "--plan").ok_or("--plan FILE")?;
    let shots = plan(&std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?)?;
    let size = size_arg(args, (1920, 1080), TARGET_MAX)?;
    let fps: f32 = flag(args, "--fps").map_or(Ok(30.0), |s| s.parse().map_err(|_| "--fps N"))?;
    let blur: usize = flag(args, "--blur").map_or(Ok(4), |s| s.parse().map_err(|_| "--blur K"))?;
    let (entries, _) = courses::courses(roots);
    let mut r = super::headless::renderer()?;
    let t = Toggles { layers: Default::default(), minimap: false };
    for (n, sh) in shots.iter().enumerate() {
        let e = entries.iter().find(|e| e.line.id == sh.id).ok_or_else(|| format!("{}: not installed", sh.id))?;
        r.clear_resources();
        let v = CourseView::load(&mut r, &roots[e.root].ovol, &sh.id, Some(&e.line))?;
        let len = v.path.length();
        if len <= 0.0 {
            return Err(format!("{}: no line to run", sh.id));
        }
        let dir = out.join(format!("{:02}-{}", n + 1, sh.id));
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let frames = (sh.take.secs * fps).round() as usize;
        // (one target for the shot: they are freed only with the course)
        let target = r.create_target(size.0, size.1).map_err(|e| e.to_string())?;
        let t0 = std::time::Instant::now();
        for k in 0..frames {
            let p = dir.join(format!("f{k:05}.png"));
            if p.exists() {
                continue;
            }
            let mut sum = vec![0u32; (size.0 * size.1 * 4) as usize];
            let subs = blur.max(1);
            for j in 0..subs {
                let at = (k as f32 + 0.5 * j as f32 / subs as f32) / fps;
                let cam = camera(&v.path, distance(&sh.take, len, at), &sh.take)
                    .map(drawn)
                    .ok_or("no camera")?;
                let scene = v.scene(cam, &t);
                r.render(target, &scene.frame()).map_err(|e| e.to_string())?;
                for (s, b) in sum.iter_mut().zip(r.read_rgba(target).map_err(|e| e.to_string())?) {
                    *s += u32::from(b);
                }
            }
            let px: Vec<u8> = sum.iter().map(|s| (*s / subs as u32) as u8).collect();
            shot::save_png(&p, size.0, size.1, &px)?;
            if k % 60 == 0 {
                log(&format!("{}: frame {k} of {frames}, {:.1} s a frame", sh.id, t0.elapsed().as_secs_f64() / (k + 1) as f64));
            }
        }
        log(&format!("{}: {} ({:.0} m of line), {frames} frames in {:.0} s", sh.id, e.name(), len, t0.elapsed().as_secs_f64()));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
