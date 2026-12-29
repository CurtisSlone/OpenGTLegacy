//! Which installs to check: the `ovol_root` lines of the Showroom's and CourseRunner's cfg files (or roots given
//! on the command line), and the cars and courses each install's catalogs list.

use std::path::{Path, PathBuf};

use ovol::io::Ovol;

use crate::common::{Item, items, open_root};

/// The default cfg files, from the repository's root.
pub const DEFAULT_CFGS: [&str; 2] = [
    "apps/showroom/data/showroom.cfg",
    "apps/courserunner/data/courserunner.cfg",
];

/// A cfg path as this machine sees it: a `\\wsl.localhost\<distro>\...` path becomes `/...`, a `C:\...` path
/// `/mnt/c/...` (read only), backslashes become slashes. Relative paths are from the cfg's folder.
pub fn local_path(raw: &str, cfg_dir: &Path) -> PathBuf {
    let s = raw.trim();
    let lower = s.to_ascii_lowercase();
    for pre in [r"\\wsl.localhost\", r"\\wsl$\"] {
        if lower.starts_with(pre) {
            let rest = &s[pre.len()..];
            // drop the distro name
            let rest = rest.split_once('\\').map(|x| x.1).unwrap_or("");
            return PathBuf::from(format!("/{}", rest.replace('\\', "/")));
        }
    }
    let b = s.as_bytes();
    if b.len() > 2 && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
        let drive = (b[0] as char).to_ascii_lowercase();
        return PathBuf::from(format!("/mnt/{drive}/{}", s[3..].replace('\\', "/")));
    }
    let p = PathBuf::from(s.replace('\\', "/"));
    if p.is_absolute() { p } else { cfg_dir.join(p) }
}

/// The `ovol_root` lines of a cfg file (comments and other keys skipped).
pub fn roots_of_cfg(cfg: &Path) -> Result<Vec<PathBuf>, String> {
    let text = std::fs::read_to_string(cfg).map_err(|e| format!("{}: {e}", cfg.display()))?;
    let dir = cfg.parent().unwrap_or(Path::new("."));
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim() == "ovol_root")
        .map(|(_, v)| local_path(v, dir))
        .collect())
}

/// Every root of the cfgs, each once, in order.
pub fn roots(cfgs: &[PathBuf], extra: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut out: Vec<PathBuf> = Vec::new();
    for c in cfgs {
        for r in roots_of_cfg(c)? {
            if !out.contains(&r) {
                out.push(r);
            }
        }
    }
    for r in extra {
        if !out.contains(r) {
            out.push(r.clone());
        }
    }
    Ok(out)
}

/// An opened install and its items.
pub struct Install {
    pub root: PathBuf,
    pub ovol: Ovol,
    pub items: Vec<Item>,
}

/// Opens `root` and lists its catalogs' cars and courses (every volume's).
pub fn open(root: &Path) -> Result<Install, String> {
    let ovol = open_root(root)?;
    let items = items(&ovol).map_err(|e| format!("{}: {e}", root.display()))?;
    Ok(Install { root: root.to_path_buf(), ovol, items })
}

/// `~/.cache/gt-legacy/ref-check`, the default home of baselines and runs.
pub fn cache_home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".cache/gt-legacy/ref-check")
}

#[cfg(test)]
mod tests;
