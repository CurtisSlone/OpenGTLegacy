//! The save folder: the save file is the truth, with one backup.
//!
//! A [`Store`] is a folder. [`Store::write`] writes a whole file atomically: the bytes go to `NAME.tmp`, a copy of
//! the file as it is (if any) to `NAME.bak.tmp`, both whole on the disk; then that copy takes the place of the one
//! backup `NAME.bak`, and then `NAME.tmp` that of `NAME`, each in one step. `NAME` is never missing in between: a
//! crash or a step that fails leaves the old file or the new one in place, and the backup always holds a whole
//! earlier file. A read ([`Store::read_again`]) hands `NAME` to the caller's check (the format's own version and
//! CRC); when the file is missing or the check refuses it, the backup is tried, and the result says which one is
//! used. Formats are the callers'.
//!
//! [`writer`] is the other way to the disk: a thread that appends to files and runs write jobs in the order they
//! were handed in, so a caller never waits for the disk, with the time each write took. The kinds of file are the
//! callers'.
//!
//! [`Store::load`] is the read a session starts with: it tries a few times while another program holds the file,
//! then moves what the check refused aside ([`Store::set_aside`]), so no later write replaces it. [`bytes`] holds
//! the byte rules stored files share (CRC-32, a checked reader, the header with a version and a check). [`mod@keep`]
//! is a value format: values written with the names of their fields and read back over a value built anew.

pub mod bytes;
pub mod keep;
pub mod writer;

use std::path::{Path, PathBuf};

/// Where a read's bytes came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The file itself.
    File,
    /// The backup (the file was missing or refused; the reason is in [`Loaded::refused`]).
    Backup,
}

/// A file read and accepted by the caller's check.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded<T> {
    pub value: T,
    pub from: Origin,
    /// Why the file itself was not used (only when the backup was).
    pub refused: Option<String>,
}

/// What [`Store::load`] found.
#[derive(Clone, Debug, PartialEq)]
pub enum Settled<T> {
    /// Neither the file nor a backup.
    Nothing,
    /// The file itself, accepted.
    File(T),
    /// The file was missing or refused (`why`). `value`: the backup's, when it was accepted. `moved`: where the
    /// refused files are now (the file; with no good backup, the backup too), or why they could not be moved, in
    /// which case they must not be written over.
    Refused {
        value: Option<T>,
        why: String,
        moved: Result<Vec<PathBuf>, String>,
    },
}

/// How many times more [`again`] tries.
const RETRIES: usize = 3;
/// How long [`again`] waits before each of them.
const RETRY_WAIT: std::time::Duration = std::time::Duration::from_millis(100);

/// `f`'s result, tried up to three times more, 0.1 s apart, until `done` accepts it: a virus scanner or a sync tool
/// may hold a file for a moment. The last result when none is accepted.
pub fn again<T>(mut f: impl FnMut() -> T, done: impl Fn(&T) -> bool) -> T {
    let mut r = f();
    for _ in 0..RETRIES {
        if done(&r) {
            break;
        }
        std::thread::sleep(RETRY_WAIT);
        r = f();
    }
    r
}

/// A save folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// The save folder `dir` (made at the first write).
    pub fn new(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }

    /// The path of file `name`.
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// The path of file `name`'s backup.
    pub fn backup_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.bak"))
    }

    /// One read of file `name` through `check`, else of its backup. A file the system would not read counts as
    /// refused, so the backup is tried then too.
    pub(crate) fn read<T>(
        &self,
        name: &str,
        check: impl Fn(&[u8]) -> Result<T, String>,
    ) -> Result<Option<Loaded<T>>, String> {
        let main = self.path(name);
        let refused = match read_if(&main) {
            Err(e) => Some(e),
            Ok(None) => None,
            Ok(Some(b)) => match check(&b) {
                Ok(value) => {
                    return Ok(Some(Loaded {
                        value,
                        from: Origin::File,
                        refused: None,
                    }));
                }
                Err(e) => Some(format!("{}: {e}", main.display())),
            },
        };
        let bak = self.backup_path(name);
        let bak_read = match read_if(&bak) {
            Ok(b) => b,
            Err(e) => return Err(format!("{}; backup {e}", refused.unwrap_or_else(|| format!("{}: missing", main.display())))),
        };
        match bak_read {
            None => match refused {
                None => Ok(None),
                Some(e) => Err(format!("{e}; no backup")),
            },
            Some(b) => match check(&b) {
                Ok(value) => Ok(Some(Loaded {
                    value,
                    from: Origin::Backup,
                    refused: Some(refused.unwrap_or_else(|| format!("{}: missing", main.display()))),
                })),
                Err(e) => Err(format!(
                    "{}; backup {}: {e}",
                    refused.unwrap_or_else(|| format!("{}: missing", main.display())),
                    bak.display()
                )),
            },
        }
    }

    /// Reads file `name` through `check`, else its backup, tried again ([`again`]) until there is no file, the file
    /// itself is accepted, or `stop` says so (asked after each read). `Ok(None)`: neither exists (a new player).
    /// An error: a file exists but neither it nor the backup could be read and passes the check (both reasons
    /// given).
    pub fn read_again<T>(
        &self,
        name: &str,
        check: impl Fn(&[u8]) -> Result<T, String>,
        stop: impl Fn() -> bool,
    ) -> Result<Option<Loaded<T>>, String> {
        let settled = |got: &Result<Option<Loaded<T>>, String>| {
            stop() || matches!(got, Ok(None)) || matches!(got, Ok(Some(l)) if l.refused.is_none())
        };
        again(|| self.read(name, &check), settled)
    }

    /// Moves what the read `got` of file `name` refused aside: the file, and its backup too when that gave no
    /// value.
    pub fn settle<T>(&self, name: &str, got: Result<Option<Loaded<T>>, String>) -> Settled<T> {
        let (value, why) = match got {
            Ok(None) => return Settled::Nothing,
            Ok(Some(l)) => match l.refused {
                None => return Settled::File(l.value),
                Some(why) => (Some(l.value), why),
            },
            Err(why) => (None, why),
        };
        let moved = self.set_aside(name, value.is_none());
        Settled::Refused { value, why, moved }
    }

    /// Reads file `name` through `check` ([`Store::read_again`]) and moves what was refused aside
    /// ([`Store::settle`]).
    pub fn load<T>(&self, name: &str, check: impl Fn(&[u8]) -> Result<T, String>) -> Settled<T> {
        let got = self.read_again(name, check, || false);
        self.settle(name, got)
    }

    /// Moves file `name` and, with `backup`, its backup aside, so that no later [`Store::write`] replaces them: each
    /// becomes `NAME.unread-N`, N the first number free. The new paths (a file that is not there: none). An error: a
    /// file could not be moved, and must not be written over.
    pub fn set_aside(&self, name: &str, backup: bool) -> Result<Vec<PathBuf>, String> {
        let mut from = vec![self.path(name)];
        if backup {
            from.push(self.backup_path(name));
        }
        let mut moved = Vec::new();
        for f in from {
            // (asked without following the error: a file that cannot be looked at is not "missing")
            if matches!(f.try_exists(), Ok(false)) {
                continue;
            }
            let to = (1..1000)
                .map(|n| self.dir.join(format!("{name}.unread-{n}")))
                .find(|p| matches!(p.try_exists(), Ok(false)))
                .ok_or_else(|| format!("{}: no free name to set it aside under", f.display()))?;
            std::fs::rename(&f, &to).map_err(|e| format!("{} to {}: {e}", f.display(), to.display()))?;
            moved.push(to);
        }
        Ok(moved)
    }

    /// Whether files can be written here: the folder is made when missing, and a small file written and removed.
    pub fn check_writable(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let p = self.dir.join("write-check.tmp");
        std::fs::write(&p, b"ok").map_err(|e| format!("{}: {e}", p.display()))?;
        std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))
    }

    /// Writes `bytes` as file `name` atomically, keeping the file as it was as the one backup. The folder is made
    /// when missing.
    pub fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.write_by(name, bytes, |from, to| std::fs::rename(from, to))
    }

    /// [`Store::write`] with `rename`, which replaces a file that is there.
    fn write_by(&self, name: &str, bytes: &[u8], rename: impl Fn(&Path, &Path) -> std::io::Result<()>) -> Result<(), String> {
        let main = self.path(name);
        let tmp = self.beside(name, bytes)?;
        if let Some(was) = read_if(&main)? {
            let bak = self.backup_path(name);
            let copy = self.beside(&format!("{name}.bak"), &was)?;
            rename(&copy, &bak).map_err(|e| format!("{} to {}: {e}", copy.display(), bak.display()))?;
        }
        rename(&tmp, &main).map_err(|e| format!("{} to {}: {e}", tmp.display(), main.display()))
    }

    /// Writes `bytes` as file `name` atomically and leaves its backup as it is.
    pub fn rewrite(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let main = self.path(name);
        let tmp = self.beside(name, bytes)?;
        std::fs::rename(&tmp, &main).map_err(|e| format!("{} to {}: {e}", tmp.display(), main.display()))
    }

    /// Writes `bytes` as the new file `name`. An error when there is a file or a backup of that name.
    pub fn create(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        for p in [self.path(name), self.backup_path(name)] {
            // (a file that cannot be looked at counts as there)
            if !matches!(p.try_exists(), Ok(false)) {
                return Err(format!("{}: is there already", p.display()));
            }
        }
        self.rewrite(name, bytes)
    }

    /// Deletes file `name` and its backup. An error when there was neither.
    pub fn remove(&self, name: &str) -> Result<(), String> {
        let mut gone = 0;
        // (the backup first: a stop in between leaves the file itself)
        for p in [self.backup_path(name), self.path(name)] {
            match std::fs::remove_file(&p) {
                Ok(()) => gone += 1,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", p.display())),
            }
        }
        if gone == 0 { Err(format!("{}: not there", self.path(name).display())) } else { Ok(()) }
    }

    /// `bytes` in a file beside file `name`, whole on the disk: its path.
    fn beside(&self, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        use std::io::Write;
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let tmp = self.dir.join(format!("{name}.tmp"));
        let say = |e: std::io::Error| format!("{}: {e}", tmp.display());
        let mut f = std::fs::File::create(&tmp).map_err(say)?;
        f.write_all(bytes).map_err(say)?;
        f.sync_all().map_err(say)?;
        drop(f);
        Ok(tmp)
    }
}

/// Writes `bytes` as `file` in one step, outside a [`Store`] (no backup, no folder made): they go to a file beside
/// it (`file` with the extension `tmp`), whole on the disk, which then takes `file`'s place. On the disk when this
/// returns.
pub fn replace(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = file.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, file)
}

/// The bytes of `p`, None when it does not exist.
fn read_if(p: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(p) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

#[cfg(test)]
mod tests;
