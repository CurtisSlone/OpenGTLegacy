//! CourseRunner: every installed course of every title, drawn through the common renderer (engine-render
//! with the draw system's adapter, looks and decorators), with its facts and overlays from the Course and Physics
//! records. A viewer only: no driving, no editing.
//!
//! ```text
//! courserunner [--ovol-root DIR]...                                    the window
//! courserunner --shot ID OUT.png [--camera grid|overview|run|fly] [--overlays LIST] [--size WxH] [--at METERS]
//! courserunner --sweep OUT [--title gt1|gt2|gt3|gt4] [--size WxH] [--sample N]
//! courserunner --courses                                               the installed courses
//! courserunner --film OUT --plan FILE [--size WxH] [--fps N] [--blur K] a film of the courses with no car (film.rs)
//! courserunner --sheet OUT                                             contact sheets of a sweep's shots
//! courserunner --headless OUT [--script FILE] [--size WxH]             the window's frames offscreen, scripted
//! ```
//!
//! OVol roots not given come from `courserunner.cfg` next to the executable (`ovol_root = ...` lines, relative
//! paths from its folder; `shots = DIR` for the window's shots, default `shots` there). Every run writes
//! `courserunner.log` there. The adapter comes from `GTL_RENDER_ADAPTER` /
//! `GTL_RENDER_BACKEND` as in every GT Legacy tool.
//!
//! This binary reads the arguments and the cfg file, opens the OVol roots and runs the tool from the `screens`
//! crate: one of the offscreen jobs above, the scripted run or the window.

use std::process::ExitCode;

use engine_ui::{Cfg, log, log_start};
use screens::courserunner::{headless, ui};
use screens::shell;

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "courserunner [--ovol-root DIR]...\n\
             courserunner --shot ID OUT.png [--camera grid|overview|run|fly] [--overlays LIST|all|none] \
             [--size WxH] [--at METERS] [--eye X,Y,Z --to X,Y,Z]\n\
             courserunner --sweep OUT [--title gt1|gt2|gt3|gt4] [--size WxH] [--sample N]\n\
             courserunner --sheet OUT\n\
             courserunner --headless OUT [--script FILE] [--size WxH]\n\
             overlays: {}, minimap",
            draw::CourseLayer::ALL
                .iter()
                .map(|l| l.name())
                .collect::<Vec<_>>()
                .join(", ")
        );
        return Ok(());
    }
    log_start("courserunner", &args);
    log(&format!("courserunner {}", env!("CARGO_PKG_VERSION")));
    if args.iter().any(|a| a == "--sheet") {
        return headless::sheet(&args);
    }
    let cfg = Cfg::for_tool("courserunner");
    let paths = cfg.paths(&args, "--ovol-root", "ovol_root");
    log(&format!("OVol roots {paths:?}"));
    let roots = content_library::open_roots(&paths, log);
    if args.iter().any(|a| a == "--shot") {
        return headless::shot(&roots, &args);
    }
    if args.iter().any(|a| a == "--courses") {
        return screens::courserunner::film::list(&roots);
    }
    if args.iter().any(|a| a == "--line") {
        return screens::courserunner::film::dump_line(&roots, &args);
    }
    if args.iter().any(|a| a == "--film") {
        return screens::courserunner::film::film(&roots, &args);
    }
    if args.iter().any(|a| a == "--sweep") {
        return headless::sweep(&roots, &args);
    }
    let shots = shell::shots_dir(&args, &cfg);
    let gpu = draw::gpu::from_env().map_err(|e| e.to_string())?;
    let mut app = ui::Runner::new(roots, shots);
    if let Some(done) = shell::headless(&mut app, &args, &gpu, headless::TARGET_MAX, headless::DEFAULT_SCRIPT) {
        return done;
    }
    #[cfg(feature = "window")]
    {
        engine_ui::run_window(
            &mut app,
            engine_ui::WindowOptions {
                title: format!("CourseRunner {}", env!("CARGO_PKG_VERSION")),
                size: (1440.0, 900.0),
                gpu,
            },
        )
    }
    #[cfg(not(feature = "window"))]
    {
        Err("built without the window feature: use --shot, --sweep or --headless".into())
    }
}

fn main() -> ExitCode {
    shell::exit(run())
}
