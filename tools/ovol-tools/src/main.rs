//! `ovol-tools`: command-line tools over OVol. Every command only reads, except `assets`, `gt2-pictures` and
//! `fields --doc`, which write only where they are told to.
//!
//! * `ovol-tools dump <ovol>`: every entry read back and checked, every record decoded.
//! * `ovol-tools kind <ovol> <tag>`: every entry of one kind as text, one line each.
//! * `ovol-tools assets <content folder> <assets folder> [picture.png]...`: the game's own files (the repository's
//!   `assets/` folder, and for a test pictures from outside it) built into its `game` volume (the `assets` crate).
//! * `ovol-tools fields <repo> [--doc FILE [--check]]`: the kind and record tables, as Markdown, from the `ovol`
//!   crate's sources.
//! * `ovol-tools gt2-pictures [--disc <GT2 .cue>] [--out <dir>] [--group <name>]`: every picture on a GT2 disc as a
//!   PNG, with contact sheets and an index.

#![forbid(unsafe_code)]

mod dump;
mod fields;
mod gt2_pictures;
mod kind;

use std::path::Path;
use std::process::ExitCode;

/// Lowercase hex.
pub(crate) fn hex(h: &[u8]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

const USAGE: &str = concat!(
    "usage: ovol-tools dump <ovol> | kind <ovol> <tag> | assets <content folder> <assets folder> [picture.png]... | ",
    "fields <repo> [--doc FILE [--check]] | gt2-pictures [--disc <cue>] [--out <dir>] [--group <name>]"
);

/// A command's result as the exit code, its error on standard error.
fn done<E: std::fmt::Display>(r: Result<(), E>, name: &str) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{name}{e}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["assets", out, assets, pictures @ ..] => {
            let pictures: Vec<_> = pictures.iter().map(std::path::PathBuf::from).collect();
            let built = assets::build(Path::new(out), Path::new(assets), &pictures).map(|b| {
                for (name, w, h) in &b.pictures {
                    println!("{name}\t{w} x {h}");
                }
                println!("{}: the layout and {} pictures", b.dir.display(), b.pictures.len());
            });
            done(built, "")
        }
        ["dump", r] => {
            if dump::run(Path::new(r)) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        ["kind", r, t] => done(kind::run(Path::new(r), t), ""),
        ["fields", rest @ ..] => done(fields::run(rest), ""),
        ["gt2-pictures", ..] => done(gt2_pictures::run(&args[1..]), "gt2-pictures: "),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
