//! The reference commands: checks over installed OVol content against saved baselines, so a render regression is
//! caught before anyone looks at a picture.
//!
//! ```text
//! render-check census [options]   the texture reach census only (no GPU)
//! render-check shots  [options]   the reference shots only (software adapter)
//! render-check run    [options]   both, and report.md
//!
//! options:
//!   --cfg FILE        an app cfg whose ovol_root lines name the installs (repeatable; default: the Showroom's and
//!                     CourseRunner's cfgs, apps/showroom/data/showroom.cfg, apps/courserunner/data/courserunner.cfg)
//!   --root DIR        an install folder besides the cfgs' (repeatable)
//!   --title gtN       census: only this title (repeatable)
//!   --what cars|courses   census: only cars or courses
//!   --only ID,..      census: only these items
//!   --threads N       census threads (default 3)
//!   --scenes FILE     the scene list (default tools/render-check/scenes.json)
//!   --shots-only TEXT shots whose name contains it
//!   --home DIR        baselines and runs (default ~/.cache/gt-legacy/ref-check)
//!   --accept          save this run as the baseline (census and shots), after reporting against the old one
//!   --changed F, --holes F, --step N   shot tolerances (defaults 0.005, 0.001, 24)
//! ```
//!
//! [`run`] gives whether the run has new failures against the baseline. A first run (no baseline yet) saves its
//! results as the baseline and passes.

use std::path::{Path, PathBuf};
use std::time::Instant;

pub mod census;
pub mod install;
pub mod shots;

use crate::common::{NAME, Res, What, Words};

struct Args {
    cmd: String,
    cfgs: Vec<PathBuf>,
    roots: Vec<PathBuf>,
    filter: census::Filter,
    threads: usize,
    scenes: PathBuf,
    shots_only: Option<String>,
    home: PathBuf,
    accept: bool,
    tol: shots::Tol,
}

pub const USAGE: &str = "render-check census|shots|run [--cfg FILE].. [--root DIR].. [--title gtN].. \
    [--what cars|courses] [--only ID,..] [--threads N] [--scenes FILE] [--shots-only TEXT] [--home DIR] [--accept] \
    [--changed F] [--holes F] [--step N]";

/// The options after the command `cmd`.
fn parse(cmd: &str, args: &[String]) -> Res<Args> {
    let mut a = Args {
        cmd: cmd.to_string(),
        cfgs: Vec::new(),
        roots: Vec::new(),
        filter: census::Filter::default(),
        threads: 3,
        scenes: PathBuf::from("tools/render-check/scenes.json"),
        shots_only: None,
        home: install::cache_home(),
        accept: false,
        tol: shots::Tol::default(),
    };
    let mut it = Words::new(args, USAGE);
    while let Some(o) = it.word() {
        match o {
            "--cfg" => a.cfgs.push(PathBuf::from(it.value(o)?)),
            "--root" => a.roots.push(PathBuf::from(it.value(o)?)),
            "--title" => a.filter.titles.push(it.value(o)?.to_string()),
            "--what" => {
                let w = it.value(o)?;
                a.filter.what = Some(What::parse(w).ok_or_else(|| format!("--what {w}: cars or courses"))?);
            }
            "--only" => a.filter.only.extend(it.value(o)?.split(',').map(|s| s.trim().to_string())),
            "--threads" => a.threads = it.parsed(o)?,
            "--scenes" => a.scenes = PathBuf::from(it.value(o)?),
            "--shots-only" => a.shots_only = Some(it.value(o)?.to_string()),
            "--home" => a.home = PathBuf::from(it.value(o)?),
            "--accept" => a.accept = true,
            "--changed" => a.tol.changed = it.parsed(o)?,
            "--holes" => a.tol.holes = it.parsed(o)?,
            "--step" => a.tol.step = it.parsed(o)?,
            other => return Err(it.unknown(other)),
        }
    }
    if a.cfgs.is_empty() && a.roots.is_empty() {
        a.cfgs = install::DEFAULT_CFGS.iter().map(PathBuf::from).collect();
    }
    Ok(a)
}

/// `YYYYMMDD-HHMMSS` (UTC) for run folders.
fn stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    // civil from days (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn copy(from: &Path, to: &Path) -> Res<()> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))
}

/// Runs `cmd` (`census`, `shots` or `run`) with its options; true: new failures against the baseline.
pub fn run(cmd: &str, args: &[String]) -> Res<bool> {
    let a = parse(cmd, args)?;
    let t0 = Instant::now();
    let roots = install::roots(&a.cfgs, &a.roots)?;
    let mut installs = Vec::new();
    let mut report = String::from("# ref-check report\n\n");
    let mut skipped = Vec::new();
    for r in &roots {
        if !r.is_dir() {
            skipped.push(format!("{} (missing)", r.display()));
            continue;
        }
        match install::open(r) {
            Ok(i) => installs.push(i),
            Err(e) => skipped.push(e),
        }
    }
    if installs.is_empty() {
        return Err(format!("no install could be opened from {roots:?}"));
    }
    let run_dir = a.home.join("runs").join(stamp());
    let base_dir = a.home.join("baseline");
    std::fs::create_dir_all(&run_dir).map_err(|e| format!("{}: {e}", run_dir.display()))?;
    report.push_str(&format!("Run: `{}`\n\nInstalls:\n\n", run_dir.display()));
    for i in &installs {
        report.push_str(&format!("* `{}` ({} items)\n", i.root.display(), i.items.len()));
    }
    for s in &skipped {
        report.push_str(&format!("* skipped: {s}\n"));
    }
    report.push('\n');
    let mut failed = false;

    if a.cmd != "shots" {
        let t = Instant::now();
        let rows = census::run(&installs, &a.filter, a.threads, true);
        let dir = run_dir.join("census");
        census::write(&dir, &rows)?;
        let bpath = base_dir.join("census-items.tsv");
        let regs = match census::read_baseline(&bpath) {
            Ok(b) => Some(census::compare(&rows, &b)),
            Err(_) => None,
        };
        failed |= regs.as_ref().is_some_and(|r| !r.is_empty());
        report.push_str(&census::summary(&rows, regs.as_deref(), 20));
        report.push_str(&format!(
            "\nCensus: {} items in {:.0} s; files `{}` (items.tsv, keys.tsv, causes.tsv).\n\n",
            rows.len(),
            t.elapsed().as_secs_f64(),
            dir.display()
        ));
        // a filtered census never replaces the whole baseline
        let whole = a.filter.titles.is_empty() && a.filter.what.is_none() && a.filter.only.is_empty();
        if (regs.is_none() || a.accept) && whole {
            copy(&dir.join("items.tsv"), &bpath)?;
            report.push_str(&format!("Census baseline saved: `{}`\n\n", bpath.display()));
        }
    }

    if a.cmd != "census" {
        let t = Instant::now();
        let repo = std::env::current_dir().map_err(|e| e.to_string())?;
        let (mut list, menu) = shots::load_scenes(&a.scenes, &repo)?;
        if let Some(f) = &a.shots_only {
            list.retain(|s| s.name.contains(f.as_str()));
        }
        let legacy_used: Vec<String> = list
            .iter()
            .filter(|s| s.legacy.is_some())
            .map(|s| s.name.trim_start_matches("legacy-").to_string())
            .collect();
        let dirs = shots::Dirs {
            run: run_dir.clone(),
            baseline: base_dir.clone(),
        };
        let results = shots::run(&installs, &list, menu.as_ref(), &dirs, a.tol)?;
        let sheet = shots::diff_sheet(&dirs, &results, 40)?;
        failed |= results.iter().any(|r| !r.failed.is_empty());
        report.push_str(&shots::summary(&results, &legacy_used, 20));
        report.push_str(&format!(
            "\nShots: {} in {:.0} s; diff sheet `{}` and `{}`; pictures `{}`.\n",
            results.len(),
            t.elapsed().as_secs_f64(),
            sheet.display(),
            run_dir.join("diff-sheet.png").display(),
            run_dir.join("shots").display()
        ));
        if !legacy_used.is_empty() {
            report.push_str(&format!("\nLegacy references used: {}.\n", legacy_used.join(", ")));
        }
        if a.accept {
            for r in &results {
                let from = run_dir.join("shots").join(format!("{}.png", r.name));
                if from.is_file() {
                    copy(&from, &base_dir.join("shots").join(format!("{}.png", r.name)))?;
                    let m = base_dir.join("shots").join(format!("{}.holes", r.name));
                    std::fs::write(&m, format!("{}\n", r.holes)).map_err(|e| e.to_string())?;
                }
            }
            report.push_str("\nShot baselines replaced by this run (--accept).\n");
        }
    }

    report.push_str(&format!(
        "\n**Result: {}.** Total time {:.0} s.\n",
        if failed {
            "new failures against the baseline"
        } else {
            "no new failures"
        },
        t0.elapsed().as_secs_f64()
    ));
    let rp = run_dir.join("report.md");
    std::fs::write(&rp, &report).map_err(|e| format!("{}: {e}", rp.display()))?;
    std::fs::write(a.home.join("latest.txt"), format!("{}\n", run_dir.display())).map_err(|e| e.to_string())?;
    println!("{report}");
    eprintln!("{NAME}: report {}", rp.display());
    Ok(failed)
}
