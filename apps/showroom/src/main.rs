//! The Showroom: every installed car of every title, drawn through the common
//! renderer, with its make, model and spec.
//!
//! ```text
//! showroom [--ovol-root DIR]... [--shots DIR]                                   a window
//! showroom --headless OUT_DIR [--script FILE] [--size WxH] [the same]          a scripted run, shots to PNGs
//! showroom --sweep OUT_DIR [--only gt1,gt2,...] [--sample N] [the same]        every car: load, draw, read
//!          [--ids FILE] [--background magenta|R,G,B] [--view NAME]            (the listed cars, a ground, a view)
//! ```
//!
//! Settings come from `showroom.cfg` next to the executable: any number of `ovol_root = DIR` lines (the installs;
//! `--ovol-root` replaces them), `shots = DIR` (default: `shots` next to the executable). Every run writes
//! `showroom.log` next to the executable. The adapter comes from `GTL_RENDER_ADAPTER` / `GTL_RENDER_BACKEND` as in
//! every GT Legacy tool.
//!
//! Window keys: Left / Right (or P / N, Page Up / Page Down) previous and next car in the list; 1 to 5 the views
//! front, side, three-quarter, rear, top; R resets the view; S saves a shot; B brake lamps. Mouse: left drag turns,
//! right or middle drag pans, the wheel zooms.

use std::path::Path;
use std::process::ExitCode;

use engine_ui::cfg::flag;
use engine_ui::view3d::NamedView;
use engine_ui::{Cfg, Res, log, log_start};
use screens::shell;
use screens::showroom::{app, car, headless};

fn run() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "showroom [--ovol-root DIR]... [--shots DIR]\n\
             showroom --headless OUT_DIR [--script FILE] [--size WxH] [...]\n\
             showroom --sweep OUT_DIR [--only gt1,gt2,...] [--sample N] [--ids FILE] \
             [--background magenta|R,G,B] [--view NAME] [...]"
        );
        return Ok(());
    }
    log_start("showroom", &args);
    let cfg = Cfg::for_tool("showroom");
    let roots = cfg.paths(&args, "--ovol-root", "ovol_root");
    if roots.is_empty() {
        log("no OVol roots: add ovol_root lines to showroom.cfg or give --ovol-root DIR");
    }
    let shots = shell::shots_dir(&args, &cfg);
    log(&format!("roots {roots:?}, shots {}", shots.display()));
    let opened = content_library::open_roots(&roots, log);
    let gpu = draw::gpu::from_env().map_err(|e| e.to_string())?;
    let mut app = app::Showroom::new(opened, shots);
    if let Some(out) = flag(&args, "--sweep") {
        let only: Vec<String> = flag(&args, "--only")
            .map(|s| s.split(',').map(|t| t.trim().to_string()).collect())
            .unwrap_or_default();
        let sample = flag(&args, "--sample")
            .map(|s| s.parse::<usize>().map_err(|e| format!("--sample {s}: {e}")))
            .transpose()?
            .unwrap_or(40);
        let mut finish = car::Finish::default();
        if let Some(b) = flag(&args, "--background") {
            finish.background = car::parse_background(&b)?;
        }
        let view = match flag(&args, "--view") {
            Some(v) => {
                NamedView::parse(&v).ok_or_else(|| format!("--view {v}: front, side, three-quarter, rear or top"))?
            }
            None => NamedView::ThreeQuarter,
        };
        let ids: Vec<String> = match flag(&args, "--ids") {
            Some(f) => std::fs::read_to_string(&f)
                .map_err(|e| format!("--ids {f}: {e}"))?
                .lines()
                .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
                .filter(|l| !l.is_empty())
                .collect(),
            None => Vec::new(),
        };
        let opts = headless::SweepOptions {
            only,
            ids,
            sample,
            finish,
            view,
        };
        let res = headless::sweep(&app, &gpu, Path::new(&out), &opts)?;
        let failed = res.iter().filter(|s| s.error.is_some()).count();
        log(&format!("{} cars swept, {failed} failed", res.len()));
        return Ok(());
    }
    if let Some(done) = shell::headless(&mut app, &args, &gpu, shell::WINDOW_MAX, headless::DEFAULT_SCRIPT) {
        return done;
    }
    #[cfg(feature = "window")]
    {
        engine_ui::run_window(
            &mut app,
            engine_ui::WindowOptions {
                title: "GT Legacy Showroom".into(),
                size: (1600.0, 900.0),
                gpu,
            },
        )
    }
    #[cfg(not(feature = "window"))]
    {
        Err("built without the window feature: use --headless or --sweep".into())
    }
}

fn main() -> ExitCode {
    shell::exit(run())
}
