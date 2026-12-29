//! The workspace's own tasks, run as `cargo xtask <command>` (the alias is in `.cargo/config.toml`).
//!
//! Every cargo call made here inherits this process's environment, so the caller's settings (`CARGO_TARGET_DIR`,
//! `CARGO_BUILD_JOBS`, profile variables, data folders) apply to it.

mod glob;
mod rules;
mod source;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const WINDOWS: &str = "x86_64-pc-windows-gnu";

/// The data folders the ignored tiers read, each named by the environment variable the tests already use.
const DATA_VARS: [(&str, &str); 3] = [
    ("GTL_PLAIN", "GT2's plain (uncompressed) OVol install"),
    ("GTL_INSTALLED", "the installed OVol root with one folder per title"),
    ("GT2_INSTALLED", "GT2's installed OVol folder"),
];

const USAGE: &str = "\
usage: cargo xtask <command> [options]

commands:
  check            clippy (Linux, then Windows), the workspace tests, then the source checks
    --quick        only clippy for this platform and the source checks
    --no-windows   skip the Windows clippy run
  baseline         rewrite the source checks' baseline files (tools/xtask/baseline) from the tree as it is
  test-data        the ignored data tiers (physics, profile-classic, cardb, game); needs GTL_PLAIN,
                   GTL_INSTALLED and GT2_INSTALLED set to data folders
  help             this text

Set XTASK_WINDOWS_TARGET_DIR to give the Windows clippy run its own target folder.";

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result {
    let Some((command, options)) = args.split_first() else {
        println!("{USAGE}");
        return Err("no command given".into());
    };
    let root = workspace_root()?;
    match command.as_str() {
        "check" => {
            let mut quick = false;
            let mut windows = true;
            for o in options {
                match o.as_str() {
                    "--quick" => quick = true,
                    "--no-windows" => windows = false,
                    _ => return Err(format!("unknown option for check: {o}\n\n{USAGE}")),
                }
            }
            check(&root, quick, windows)
        }
        "baseline" => {
            no_options("baseline", options)?;
            source::write_baselines(&root)
        }
        "test-data" => {
            no_options("test-data", options)?;
            test_data(&root)
        }
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(format!("unknown command: {command}\n\n{USAGE}")),
    }
}

fn no_options(command: &str, options: &[String]) -> Result {
    match options.first() {
        Some(o) => Err(format!("unknown option for {command}: {o}")),
        None => Ok(()),
    }
}

/// The workspace root: two folders up from this crate (tools/xtask).
fn workspace_root() -> Result<PathBuf> {
    let here = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    let root = Path::new(&here).ancestors().nth(2).map(Path::to_path_buf);
    match root {
        Some(r) if r.join("Cargo.toml").is_file() => Ok(r),
        _ => Err(format!(
            "no workspace Cargo.toml two folders above {}",
            Path::new(&here).display()
        )),
    }
}

fn check(root: &Path, quick: bool, windows: bool) -> Result {
    let steps = if quick { 2 } else { 4 };
    let mut n = 0;
    let mut step = |what: &str| {
        n += 1;
        println!("\n== xtask check [{n}/{steps}]: {what}");
    };

    step("clippy");
    cargo(
        root,
        &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
        None,
    )?;

    if !quick {
        step(&format!("clippy for {WINDOWS}"));
        if !windows {
            println!("skipped (--no-windows)");
        } else if !target_installed(root, WINDOWS)? {
            println!("skipped: the {WINDOWS} target is not installed (rustup target add {WINDOWS})");
        } else {
            let args = [
                "clippy",
                "--workspace",
                "--all-targets",
                "--target",
                WINDOWS,
                "--",
                "-D",
                "warnings",
            ];
            let dir = std::env::var_os("XTASK_WINDOWS_TARGET_DIR");
            cargo(root, &args, dir)?;
        }

        step("tests");
        cargo(root, &["test", "--workspace"], None)?;
    }

    step("source checks");
    source::check(root)?;
    println!("\nxtask check: all passed");
    Ok(())
}

fn test_data(root: &Path) -> Result {
    let mut missing = Vec::new();
    for (var, what) in DATA_VARS {
        match std::env::var_os(var) {
            Some(v) if Path::new(&v).is_dir() => {}
            Some(v) => missing.push(format!(
                "  {var} = {} is not a folder ({what})",
                Path::new(&v).display()
            )),
            None => missing.push(format!("  {var} is not set ({what})")),
        }
    }
    if !missing.is_empty() {
        return Err(format!("the data tiers need these folders:\n{}", missing.join("\n")));
    }
    println!("\n== xtask test-data [1/2]: physics, profile-classic, cardb (ignored tests)");
    cargo(
        root,
        &[
            "test",
            "-p",
            "physics",
            "-p",
            "profile-classic",
            "-p",
            "cardb",
            "--",
            "--ignored",
        ],
        None,
    )?;
    println!("\n== xtask test-data [2/2]: game library (ignored tests)");
    cargo(root, &["test", "-p", "game", "--lib", "--", "--ignored"], None)?;
    println!("\nxtask test-data: all passed");
    Ok(())
}

/// Runs cargo in the workspace root with this process's environment; `target_dir` replaces `CARGO_TARGET_DIR`.
fn cargo(root: &Path, args: &[&str], target_dir: Option<OsString>) -> Result {
    let program = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    println!("$ cargo {}", args.join(" "));
    let mut command = Command::new(&program);
    command.args(args).current_dir(root);
    if let Some(dir) = target_dir {
        command.env("CARGO_TARGET_DIR", dir);
    }
    let status = command
        .status()
        .map_err(|e| format!("could not start {}: {e}", Path::new(&program).display()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`cargo {}` failed ({status})", args.join(" ")))
    }
}

/// Whether the toolchain has the standard library for `target` (its folder in the sysroot).
fn target_installed(root: &Path, target: &str) -> Result<bool> {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let out = Command::new(&rustc)
        .args(["--print", "sysroot"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("could not start {}: {e}", Path::new(&rustc).display()))?;
    if !out.status.success() {
        return Err(format!("`rustc --print sysroot` failed ({})", out.status));
    }
    let sysroot = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(Path::new(&sysroot)
        .join("lib/rustlib")
        .join(target)
        .join("lib")
        .is_dir())
}
