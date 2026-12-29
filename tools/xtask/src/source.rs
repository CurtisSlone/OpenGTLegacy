//! The source checks: every rule of `crate::rules::RULES` over the workspace's files, against the baselines.

use crate::Result;
use crate::glob;
use crate::rules::{Level, RULES, Rule, SKIP_DIRS};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// The folder of the baseline files, from the workspace root.
const BASELINE_DIR: &str = "tools/xtask/baseline";

/// The most hit lines shown for one file.
const SHOWN: usize = 10;

/// A rule's hits: the line numbers (from 1) per file.
type Hits = BTreeMap<String, Vec<usize>>;

pub fn check(root: &Path) -> Result {
    let files = text_files(root)?;
    let mut failed = 0;
    for rule in RULES.iter().filter(|r| r.level != Level::Off) {
        let hits = find(rule, &files);
        let base = if rule.baseline {
            read_baseline(root, rule)?
        } else {
            BTreeMap::new()
        };
        let mut out = String::new();
        let mut bad = 0;
        let mut lower = Vec::new();
        for (path, lines) in &hits {
            let allowed = base.get(path).copied().unwrap_or(0);
            if lines.len() > allowed {
                bad += 1;
                let was = if rule.baseline {
                    format!(" (baseline {allowed})")
                } else {
                    String::new()
                };
                let _ = writeln!(out, "  {path}: {} line(s){was}", lines.len());
                for n in lines.iter().take(SHOWN) {
                    let _ = writeln!(out, "    {path}:{n}");
                }
                if lines.len() > SHOWN {
                    let _ = writeln!(out, "    ... and {} more", lines.len() - SHOWN);
                }
            } else if lines.len() < allowed {
                lower.push(path.as_str());
            }
        }
        lower.extend(base.keys().filter(|p| !hits.contains_key(*p)).map(String::as_str));
        let total: usize = hits.values().map(Vec::len).sum();
        if bad == 0 {
            let note = if rule.baseline { ", all in the baseline" } else { "" };
            println!("{}: ok ({total} line(s) in {} file(s){note})", rule.name, hits.len());
        } else if rule.level == Level::Warn {
            println!("{}: warning: {}\n{out}", rule.name, rule.message);
        } else {
            failed += 1;
            println!("{}: FAILED: {}\n{out}", rule.name, rule.message);
        }
        if !lower.is_empty() {
            lower.sort_unstable();
            println!(
                "  note: {} file(s) are under their baseline (run `cargo xtask baseline` to lower it):",
                lower.len()
            );
            lower.iter().take(SHOWN).for_each(|p| println!("    {p}"));
        }
    }
    match failed {
        0 => Ok(()),
        n => Err(format!(
            "{n} source rule(s) failed (fix the lines shown; a baseline is only for lines already in the tree)"
        )),
    }
}

/// Rewrites the baseline file of every rule that keeps one, from the tree as it is.
pub fn write_baselines(root: &Path) -> Result {
    let files = text_files(root)?;
    let dir = root.join(BASELINE_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not make {}: {e}", dir.display()))?;
    for rule in RULES.iter().filter(|r| r.baseline && r.level != Level::Off) {
        let hits = find(rule, &files);
        let mut text = format!(
            "# Baseline of the `{}` source rule (tools/xtask/src/rules.rs): lines accepted per file.\n\
             # `cargo xtask check` fails when a file has more, or a file not listed has any.\n\
             # Rewritten by `cargo xtask baseline`. Each line: path, a space, the count.\n",
            rule.name
        );
        for (path, lines) in &hits {
            let _ = writeln!(text, "{path} {}", lines.len());
        }
        let file = baseline_file(root, rule);
        std::fs::write(&file, text).map_err(|e| format!("could not write {}: {e}", file.display()))?;
        let total: usize = hits.values().map(Vec::len).sum();
        println!(
            "{}: {} file(s), {total} line(s) -> {BASELINE_DIR}/{}.txt",
            rule.name,
            hits.len(),
            rule.name
        );
    }
    Ok(())
}

fn baseline_file(root: &Path, rule: &Rule) -> std::path::PathBuf {
    root.join(BASELINE_DIR).join(format!("{}.txt", rule.name))
}

fn read_baseline(root: &Path, rule: &Rule) -> Result<BTreeMap<String, usize>> {
    let file = baseline_file(root, rule);
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("could not read {}: {e}", file.display())),
    };
    let mut base = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parsed = line
            .rsplit_once(' ')
            .and_then(|(p, n)| Some((p.to_string(), n.parse::<usize>().ok()?)));
        let Some((path, count)) = parsed else {
            return Err(format!(
                "{}:{}: expected `path count`, found `{line}`",
                file.display(),
                i + 1
            ));
        };
        base.insert(path, count);
    }
    Ok(base)
}

/// `rule`'s hits in `files` (path, text).
fn find(rule: &Rule, files: &[(String, String)]) -> Hits {
    let mut hits = Hits::new();
    for (path, text) in files {
        if !glob::any(rule.files, path) || glob::any(rule.allowed, path) {
            continue;
        }
        let mut lines: Vec<usize> = text
            .lines()
            .enumerate()
            .filter(|(_, l)| rule.find.hits(l))
            .map(|(i, _)| i + 1)
            .collect();
        if rule.find.hits_file(path) {
            lines.push(1);
        }
        if !lines.is_empty() {
            hits.insert(path.clone(), lines);
        }
    }
    hits
}

/// Every file under `root` that some rule looks at: its path from the root (with `/`) and its text. Folders
/// named in `SKIP_DIRS` and links are left out; a file that holds a zero byte is taken as binary and has no text.
fn text_files(root: &Path) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        let read = std::fs::read_dir(&dir).map_err(|e| format!("could not read {}: {e}", dir.display()))?;
        for entry in read {
            let entry = entry.map_err(|e| format!("could not read {}: {e}", dir.display()))?;
            let kind = entry
                .file_type()
                .map_err(|e| format!("{}: {e}", entry.path().display()))?;
            let name = entry.file_name();
            let path = entry.path();
            if kind.is_dir() {
                if !SKIP_DIRS.iter().any(|s| name == *s) {
                    todo.push(path);
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let Ok(rel) = path.strip_prefix(root) else { continue };
            let rel = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if !RULES.iter().any(|r| r.level != Level::Off && glob::any(r.files, &rel)) {
                continue;
            }
            let bytes = std::fs::read(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
            let text = if bytes.contains(&0) { String::new() } else { String::from_utf8_lossy(&bytes).into_owned() };
            out.push((rel, text));
        }
    }
    out.sort();
    Ok(out)
}
