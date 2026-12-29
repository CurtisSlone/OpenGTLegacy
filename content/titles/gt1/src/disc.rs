//! A GT1 disc read in place (installer step 1). GT1 has no game volume: its data is loose ISO files
//! (`CARINF.DAT`, `COURSE.DAT`, `GTMAIN.EXE`, ...), so [`Gt1Disc`] serves the disc's own files by their ISO names,
//! with one change: a file the XA attributes mark Form 2 (`MUSIC.DAT`, `STREAM.DAT`) is served as `<name>.xa` in the
//! the earlier port's `PSX-XA` container (a 32-byte header, then every sector's 2336 bytes from its subheader;
//! [`xa_file`]), the name and bytes the earlier port's extract (`~/.cache/gt1/disc/files`) and the earlier port's
//! OVol's disc parts use.
//!
//! Cars and courses are read from three files ([`FILES`]), so an image without them is an error; nothing else is
//! asked of it. The serial ([`serial`]) is only recorded.

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;
pub use title_disc::disc::serial;
pub use title_disc::image::xa_file;
use title_disc::image::{Image, XA_HEADER};

/// The files that make a disc GT1: the data every program loads.
pub const FILES: [&str; 3] = ["SYSTEM.DAT", "CARINF.DAT", "COURSE.DAT"];

/// The name suffix of a Form 2 file in its container.
pub const XA_SUFFIX: &str = ".xa";

/// Whether `img` looks like a GT1 disc (all of [`FILES`] in its root).
pub fn is_gt1(img: &Image) -> bool {
    FILES.iter().all(|f| img.files.contains_key(*f))
}

/// A GT1 disc: its files by the names the installer stores them under.
pub struct Gt1Disc<'a> {
    img: &'a Image,
    /// The serial (`SCUS-94194`).
    pub serial: String,
    /// Served name -> ISO name (`MUSIC.DAT.xa` -> `MUSIC.DAT`; Form 1 files by their own name).
    pub files: BTreeMap<String, String>,
}

impl<'a> Gt1Disc<'a> {
    /// Opens `img` as a GT1 disc: [`FILES`] present.
    pub fn open(img: &'a Image) -> Result<Gt1Disc<'a>, Error> {
        if let Some(f) = FILES.iter().find(|f| !img.files.contains_key(**f)) {
            return Err(Error(format!("{f}: not in this image")));
        }
        let serial = serial(img);
        let mut files = BTreeMap::new();
        for (n, f) in &img.files {
            let served = if f.form2 { format!("{n}{XA_SUFFIX}") } else { n.clone() };
            if files.insert(served.clone(), n.clone()).is_some() {
                return Err(Error(format!("{served}: two disc files give this name")));
            }
        }
        Ok(Gt1Disc { img, serial, files })
    }

    /// The image read.
    pub fn image(&self) -> &Image {
        self.img
    }

    fn iso(&self, path: &str) -> Option<(&str, bool)> {
        let n = self.files.get(path)?;
        Some((n.as_str(), self.img.files.get(n)?.form2))
    }
}

impl DiscFiles for Gt1Disc<'_> {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        match self.iso(path)? {
            (n, true) => xa_file(self.img, n).ok(),
            (n, false) => self.img.file(n),
        }
    }
    fn paths(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
    fn range(&self, path: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        match self.iso(path)? {
            // The image reads Form 2 files whole only.
            (_, true) => {
                let f = self.file(path)?;
                let a = usize::try_from(off).unwrap_or(usize::MAX).min(f.len());
                Some(f[a..a.saturating_add(len).min(f.len())].to_vec())
            }
            (n, false) => self.img.range(n, off, len),
        }
    }
    fn size(&self, path: &str) -> Option<u64> {
        match self.iso(path)? {
            (n, true) => Some(XA_HEADER as u64 + self.img.size(n)?),
            (n, false) => self.img.size(n),
        }
    }
}
