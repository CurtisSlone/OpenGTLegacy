//! `layout-check check|summary <layout.json>...`, `layout-check paths` and `layout-check gt2-rows <repo> [--check]`
//! (see the library).

use std::path::Path;
use std::process::ExitCode;

use layout_check::{check, print_paths, summary};

/// Writes GT2's generated row files, or with `check` only says which differ (then false).
fn gt2_rows(root: &Path, check: bool) -> bool {
    match layout_check::gt2_rows::update(root, check) {
        Ok(stale) => {
            let names: Vec<String> = stale.iter().map(|p| p.display().to_string()).collect();
            let list = if names.is_empty() { "none".to_string() } else { names.join(", ") };
            println!("{}{list}", if check { "stale: " } else { "wrote: " });
            !check || stale.is_empty()
        }
        Err(e) => {
            eprintln!("gt2-rows: {e}");
            false
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ok = match args.split_first() {
        Some((c, rest)) if c == "check" && !rest.is_empty() => {
            rest.iter().fold(true, |ok, p| match check(Path::new(p)) {
                Ok(x) => ok & x,
                Err(e) => {
                    eprintln!("{p}: {e}");
                    false
                }
            })
        }
        Some((c, rest)) if c == "summary" && !rest.is_empty() => summary(rest),
        Some((c, rest)) if c == "paths" && rest.is_empty() => {
            print_paths();
            true
        }
        Some((c, [root])) if c == "gt2-rows" => gt2_rows(Path::new(root), false),
        Some((c, [root, check])) if c == "gt2-rows" && check == "--check" => gt2_rows(Path::new(root), true),
        _ => {
            eprintln!("usage: layout-check check|summary <layout.json>... | paths | gt2-rows <repo> [--check]");
            false
        }
    };
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
