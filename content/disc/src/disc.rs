//! A title's disc files by their disc path (`carparam/usa_gtmode_data.dat.gz`, `GT4.VOL/specdb/...`), as a title's
//! install code reads them: from a disc part's stored source files (the converter) or from a player's disc.

/// Disc files by path.
pub trait DiscFiles {
    /// The file's bytes as stored (None: not on this disc).
    fn file(&self, path: &str) -> Option<Vec<u8>>;
    /// Every file path, sorted.
    fn paths(&self) -> Vec<String>;
    /// `len` bytes of the file from byte `off`, clipped to its end (None: not on this disc). Sources backed by a
    /// disc image read only the range; the default reads the whole file.
    fn range(&self, path: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        let f = self.file(path)?;
        let a = usize::try_from(off).unwrap_or(usize::MAX).min(f.len());
        let b = a.saturating_add(len).min(f.len());
        Some(f[a..b].to_vec())
    }
    /// The file's size in bytes (None: not on this disc).
    fn size(&self, path: &str) -> Option<u64> {
        self.file(path).map(|f| f.len() as u64)
    }
}

/// The name of the program file `SYSTEM.CNF` boots, `BOOT2` (PS2) or else `BOOT` (PS1):
/// `cdrom0:\SCES_502.94;1` -> `SCES_502.94`.
pub fn boot_file(disc: &dyn DiscFiles) -> Option<String> {
    let cnf = disc.file("SYSTEM.CNF")?;
    let text = String::from_utf8_lossy(&cnf);
    let line = |key: &str| {
        text.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            k.trim().eq_ignore_ascii_case(key).then(|| v.trim().to_string())
        })
    };
    let boot = line("BOOT2").or_else(|| line("BOOT"))?;
    let name = boot.rsplit(['\\', ':', '/']).next().unwrap_or(&boot);
    let name = name.split(';').next().unwrap_or(name).trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The serial of a disc that names none.
pub const NO_SERIAL: &str = "DISC";

/// The disc's serial from its boot file's name ([`boot_file`]): `SCES_502.94` -> `SCES-50294`. It only says where
/// content came from; nothing is decided by it, so a disc without one is [`NO_SERIAL`], not an error.
pub fn serial(disc: &dyn DiscFiles) -> String {
    let read = || {
        let name = boot_file(disc)?;
        let (stem, rest) = name.split_once('_')?;
        let digits: String = rest.chars().filter(char::is_ascii_digit).collect();
        let plain = !stem.is_empty() && stem.chars().all(|c| c.is_ascii_alphanumeric());
        (plain && !digits.is_empty()).then(|| format!("{}-{digits}", stem.to_ascii_uppercase()))
    };
    read().unwrap_or_else(|| NO_SERIAL.to_string())
}

/// Disc files held in memory (tests, small tools).
#[derive(Clone, Debug, Default)]
pub struct InMemory(pub std::collections::BTreeMap<String, Vec<u8>>);

impl DiscFiles for InMemory {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.0.get(path).cloned()
    }
    fn paths(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }
}

/// A root structure in an item's own files (a course's header in its course file): the structure's name, the file
/// region its offsets count from, and where the root instance sits in it. A title's row source finds these; the
/// generated fill reads the root and follows its offset links within `file`.
#[derive(Clone, Debug)]
pub struct Root {
    /// The structure (a layout name of the title).
    pub structure: String,
    /// The region the structure's offsets count from (a course file, a runway section).
    pub file: Vec<u8>,
    /// The root instance's offset in `file`.
    pub at: usize,
}

#[cfg(test)]
mod tests;
