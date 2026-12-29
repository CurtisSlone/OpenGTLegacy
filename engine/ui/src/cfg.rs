//! Settings, the cache folder and the log.
//!
//! A tool reads `<name>.cfg` next to its executable: `key = value` lines, `#` comments, any key any number of times
//! ([`lines`] is the one reader of that form). A key may name folders (one line each); relative paths are from the
//! file's folder; Windows paths to the WSL side (`\\wsl.localhost\<distro>\home\...`) work as they are, and an
//! argument given any number of times replaces the file's lines ([`Cfg::paths`]).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The executable's folder (else the working folder).
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// What an app calls its cache folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheNames<'a> {
    /// The environment variable that names the folder outright.
    pub env: &'a str,
    /// The app's name as a folder on Windows and macOS (`My Game`).
    pub name: &'a str,
    /// Its folder name elsewhere (`my-game`).
    pub folder: &'a str,
}

/// An app's cache folder in the player's data (made again when missing or stale; nothing in it is needed):
/// `app.env` when set, else `%LOCALAPPDATA%\<name>\cache` on Windows, `~/Library/Caches/<name>` on macOS,
/// `$XDG_CACHE_HOME/<folder>` (or `~/.cache/<folder>`) elsewhere. None: no such folder known.
pub fn cache_dir(app: &CacheNames<'_>) -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = env(app.env) {
        return Some(d);
    }
    if cfg!(windows) {
        env("LOCALAPPDATA").map(|d| d.join(app.name).join("cache"))
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|d| d.join("Library").join("Caches").join(app.name))
    } else {
        env("XDG_CACHE_HOME")
            .or_else(|| env("HOME").map(|h| h.join(".cache")))
            .map(|d| d.join(app.folder))
    }
}

/// The `key = value` lines of `text` (`#` comments and empty lines dropped, a leading byte order mark too), and
/// the lines that are none of it.
pub fn lines(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for l in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        match l.split_once('=') {
            _ if l.starts_with('#') || l.is_empty() => {}
            Some((k, v)) => good.push((k.trim().to_string(), v.trim().to_string())),
            None => bad.push(l.to_string()),
        }
    }
    (good, bad)
}

/// [`lines`] of the file `path` (no file: none; a byte that is no UTF-8 spoils its own line only).
pub fn read_lines(path: &Path) -> (Vec<(String, String)>, Vec<String>) {
    lines(&String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()))
}

/// `key = value` settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cfg {
    /// The lines in file order.
    pub lines: Vec<(String, String)>,
    /// The folder relative paths are taken from.
    pub dir: PathBuf,
}

impl Cfg {
    /// The settings in `text`; relative paths from `dir`.
    pub fn parse(text: &str, dir: &Path) -> Cfg {
        Cfg {
            lines: lines(text).0,
            dir: dir.to_path_buf(),
        }
    }

    /// The file `path` (no file: no settings; relative paths from its folder).
    pub fn read(path: &Path) -> Cfg {
        Cfg {
            lines: read_lines(path).0,
            dir: path.parent().map(Path::to_path_buf).unwrap_or_default(),
        }
    }

    /// `<name>.cfg` next to the executable.
    pub fn for_tool(name: &str) -> Cfg {
        Cfg::read(&exe_dir().join(format!("{name}.cfg")))
    }

    /// The last value of `key`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// Every value of `key`, in order.
    pub fn all(&self, key: &str) -> Vec<&str> {
        self.lines
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    /// The last value of `key` as a path (relative to the file's folder).
    pub fn path(&self, key: &str) -> Option<PathBuf> {
        self.get(key).map(|v| self.dir.join(v))
    }

    /// Folders: every `arg DIR` pair of `args` when there are any, else every `key` line.
    pub fn paths(&self, args: &[String], arg: &str, key: &str) -> Vec<PathBuf> {
        let from_args: Vec<PathBuf> = flags(args, arg).into_iter().map(PathBuf::from).collect();
        if !from_args.is_empty() {
            return from_args;
        }
        self.all(key).into_iter().map(|v| self.dir.join(v)).collect()
    }
}

/// Every value after a `name` in `args`, in order (a flag given any number of times).
pub fn flags(args: &[String], name: &str) -> Vec<String> {
    args.windows(2).filter(|w| w[0] == name).map(|w| w[1].clone()).collect()
}

/// The value after the first `name` in `args`.
pub fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

struct LogFile {
    name: String,
    file: Option<std::fs::File>,
}

static LOG: Mutex<Option<LogFile>> = Mutex::new(None);

/// Starts `<name>.log` next to the executable (emptied) with a first line, before anything else can fail.
pub fn log_start(name: &str, args: &[String]) {
    log_start_in(&exe_dir(), name, args);
}

/// [`log_start`] with the log in `dir`.
pub fn log_start_in(dir: &Path, name: &str, args: &[String]) {
    let path = dir.join(format!("{name}.log"));
    let file = match std::fs::File::create(&path) {
        Ok(f) => Some(f),
        Err(e) => {
            eprintln!("{name}: cannot write {}: {e}", path.display());
            None
        }
    };
    if let Ok(mut g) = LOG.lock() {
        *g = Some(LogFile {
            name: name.to_string(),
            file,
        });
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    log(&format!(
        "{name} started (unix time {secs}), arguments {args:?}, folder {}",
        exe_dir().display()
    ));
}

/// A line to stderr and to the log file (flushed at once, so a Windows user sees it after a crash).
pub fn log(msg: &str) {
    use std::io::Write;
    let Ok(mut g) = LOG.lock() else {
        eprintln!("{msg}");
        return;
    };
    match g.as_mut() {
        Some(l) => {
            eprintln!("{}: {msg}", l.name);
            if let Some(f) = l.file.as_mut() {
                let _ = writeln!(f, "{msg}");
                let _ = f.flush();
            }
        }
        None => eprintln!("{msg}"),
    }
}

#[cfg(test)]
mod tests;
