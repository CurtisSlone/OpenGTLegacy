//! `ovol-explorer [<v2 ovol folder>]`: browse an OVol v2 folder. Read only: it never writes to the folder. The window
//! is engine-ui's (egui drawn through engine-render; `GTL_RENDER_ADAPTER` / `GTL_RENDER_BACKEND` pick the adapter);
//! the views are the library's [`ovol_explorer::Explorer`], which the game also shows as a screen.
//!
//! * **Records:** pick volumes and a kind, filter by content ID, pick an entry; the record shows as a tree of its
//!   fields with their Rust types (from the records' own derive, `ovol::format::tree`). Fields that hold nothing
//!   (`None`, empty lists and text) are marked; a text that is a content ID in the OVol is a link.
//! * **Coverage:** for one kind, every field path and how many entries of each volume fill it.
//! * Source files show as hex (the first 4 MiB of files over 64 MiB).
//!
//! The folder: the argument, else `$OVOL_V2`, else `~/.cache/gt-legacy/ovol-v2`.
//!
//! `ovol-explorer --check [<folder>]`: no window; reads every record entry as the Records view does and prints, per
//! kind, entries read and entries that did not (exit 1 if any did not).
//!
//! `ovol-explorer --coverage <kind> [<folder>]`: no window; prints the Coverage view of one kind as text
//! (path, type, then filled/entries per volume).

use std::path::PathBuf;
use std::sync::Arc;

use ovol_explorer::coverage;
use ovol_explorer::library::Library;

fn folder() -> PathBuf {
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        if a == "--check" {
            continue;
        }
        if a == "--coverage" {
            args.next();
            continue;
        }
        return PathBuf::from(a);
    }
    if let Some(v) = std::env::var_os("OVOL_V2") {
        return PathBuf::from(v);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join(".cache/gt-legacy/ovol-v2")
}

fn main() -> std::process::ExitCode {
    let root = folder();
    let lib = match Library::open(&root) {
        Ok(l) => Arc::new(l),
        Err(e) => {
            eprintln!("ovol-explorer: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    if std::env::args().any(|a| a == "--check") {
        return check(&lib);
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(p) = args.iter().position(|a| a == "--coverage") {
        return coverage_text(lib, args.get(p + 1).map_or("", String::as_str));
    }
    #[cfg(feature = "window")]
    {
        let gpu = match draw::gpu::from_env() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("ovol-explorer: {e}");
                return std::process::ExitCode::FAILURE;
            }
        };
        let mut tool = ovol_explorer::Explorer::with_library(lib);
        match engine_ui::run_window(
            &mut tool,
            engine_ui::WindowOptions {
                title: format!("OVol explorer: {}", root.display()),
                size: (1500.0, 900.0),
                gpu,
            },
        ) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("ovol-explorer: {e}");
                std::process::ExitCode::FAILURE
            }
        }
    }
    #[cfg(not(feature = "window"))]
    {
        eprintln!("ovol-explorer: built without the window feature: use --check or --coverage");
        std::process::ExitCode::FAILURE
    }
}

/// `--check`: every record entry read into a tree.
fn check(lib: &Library) -> std::process::ExitCode {
    use std::collections::BTreeMap;
    let mut per: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for i in 0..lib.entries.len() {
        let name = lib.entries[i].kind_name();
        let Some(r) = lib.record(i) else { continue };
        let c = per.entry(name).or_default();
        c.0 += 1;
        if let Err(e) = r {
            c.1 += 1;
            if c.1 <= 5 {
                eprintln!("{} {}: {e}", lib.entries[i].kind_name(), lib.entries[i].id);
            }
        }
    }
    let mut bad = 0;
    for (k, (n, b)) in &per {
        println!("{k}\t{n} read\t{b} did not");
        bad += b;
    }
    if bad == 0 {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

/// `--coverage <kind>`: the Coverage view as text.
fn coverage_text(lib: Arc<Library>, name: &str) -> std::process::ExitCode {
    use ovol::models::container::kind::Kind;
    let Some(kind) = Kind::ALL.iter().copied().find(|k| k.name() == name) else {
        let names: Vec<&str> = Kind::ALL.iter().map(|k| k.name()).collect();
        eprintln!("ovol-explorer: --coverage needs a kind: {}", names.join(" "));
        return std::process::ExitCode::FAILURE;
    };
    let scan = coverage::Scan::start(lib.clone(), kind);
    while !scan.finished() {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let Ok(r) = scan.result.lock() else {
        return std::process::ExitCode::FAILURE;
    };
    let vols: Vec<usize> = (0..lib.volumes.len()).filter(|&v| r.entries[v] > 0).collect();
    let head: Vec<String> = vols
        .iter()
        .map(|&v| format!("{} ({})", lib.volumes[v], r.entries[v]))
        .collect();
    println!("path\ttype\t{}", head.join("\t"));
    for l in &r.lines {
        let cells: Vec<String> = vols
            .iter()
            .map(|&v| format!("{}/{}", l.filled[v], l.present[v]))
            .collect();
        println!("{}{}\t{}\t{}", "  ".repeat(l.depth), l.path, l.ty, cells.join("\t"));
    }
    for (id, e) in &r.errors {
        println!("error {id}: {e}");
    }
    if r.error_count == 0 {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
