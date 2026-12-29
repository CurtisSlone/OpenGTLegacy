//! Generates this title's structure readers from its layout files (`layouts/*.json`, the only source: a decode
//! is a layout change, never hand-written reader code).

use std::path::Path;
use std::process::exit;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("layouts");
    println!("cargo:rerun-if-changed=layouts");
    let code = layout_check::load_dir(&dir).and_then(|l| layout_check::generate(&l));
    let out = std::env::var("OUT_DIR").map(|d| Path::new(&d).join("layouts.rs"));
    match (code, out) {
        (Ok(c), Ok(p)) => {
            if let Err(e) = std::fs::write(&p, c) {
                eprintln!("{}: {e}", p.display());
                exit(1);
            }
        }
        (Err(e), _) => {
            eprintln!("layouts: {e}");
            exit(1);
        }
        (_, Err(e)) => {
            eprintln!("OUT_DIR: {e}");
            exit(1);
        }
    }
}
