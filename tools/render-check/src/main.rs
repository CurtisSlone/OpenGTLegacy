//! render-check: draws and checks installed OVol content through the draw system.
//!
//! ```text
//! render-check list   <root> [cars|courses] [text]             the catalogs' cars or courses
//! render-check shot   <root> car|course <id> <out.png> [..]    one item to a PNG ([`view`])
//! render-check window <root> car|course <id> [..]              one item in a window with an orbit camera
//! render-check parts <root> <car id>                           a car's parts, materials and textures in short
//! render-check materials <root> <course id>                    a course's materials in short
//! render-check texture <root> <id> <texture> <palette> <out.png>
//! render-check hud <root> <layout.json> <course id|-> [--out PNG] [--scale N] [--split WxH]
//! render-check ui2d-sheets <root> <ui2d id> [--out DIR]
//! render-check census|shots|run [..]                           the checks against saved baselines ([`refs`])
//! render-check audit <out dir> <ovol root>.. [..]              the draw census against the records ([`audit`])
//! render-check skylight <ovol root>..                          every course's sky light ([`skylight`])
//! ```
//!
//! Exit status: 0 done; 1 a command failed, or `census`, `shots` or `run` found new failures against the
//! baseline; 2 `census`, `shots` or `run` could not run.

use std::process::ExitCode;

mod audit;
mod common;
mod img;
mod probe;
mod refs;
mod skylight;
mod view;

use common::{NAME, Res};

const USAGE: &str = "usage:\n  render-check list <root> [cars|courses] [text]\n  \
    render-check parts <root> <car id>\n  render-check materials <root> <course id>\n  \
    render-check texture <root> <id> <texture> <palette> <out.png>\n  \
    render-check hud <root> <layout.json> <course id|-> [--out PNG] [--scale N] [--split WxH]\n  \
    render-check ui2d-sheets <root> <ui2d id> [--out DIR]\n  \
    render-check audit <out dir> <ovol root>.. [--threads N] [--what cars|courses] [--only ID,..]\n  \
    render-check skylight <ovol root>..";

fn usage() -> String {
    format!("{USAGE}\n  {}\n  {}", view::USAGE, refs::USAGE)
}

#[cfg(feature = "window")]
fn window(args: &[String]) -> Res<()> {
    view::window::run(view::parse(args, false)?)
}

#[cfg(not(feature = "window"))]
fn window(_: &[String]) -> Res<()> {
    Err("built without the `window` feature".into())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, rest) = match args.split_first() {
        Some((c, r)) => (c.as_str(), r),
        None => ("", &args[..]),
    };
    let done = match cmd {
        "census" | "shots" | "run" => {
            return match refs::run(cmd, rest) {
                Ok(false) => ExitCode::SUCCESS,
                Ok(true) => ExitCode::from(1),
                Err(e) => {
                    eprintln!("{NAME}: {e}");
                    ExitCode::from(2)
                }
            };
        }
        "list" => view::inspect::list(rest),
        "parts" => view::inspect::parts(rest),
        "texture" => view::inspect::texture(rest),
        "materials" => view::inspect::materials(rest),
        "hud" => view::ui2d::hud(rest),
        "ui2d-sheets" => view::ui2d::sheets(rest),
        "shot" => view::parse(rest, true).and_then(|a| view::shot(&a)),
        "window" => window(rest),
        "audit" => audit::run(rest),
        "skylight" => skylight::run(rest),
        _ => Err(usage()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{NAME}: {e}");
            ExitCode::FAILURE
        }
    }
}
