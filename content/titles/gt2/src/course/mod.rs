//! GT2's courses straight from the disc: the `.tro` read whole ([`tro`]) and the records built from it in memory
//! ([`physics`]), as the converted OVol holds them.

pub mod cameras;
pub mod cells;
pub mod curve;
pub mod exclusive;
pub mod head;
pub mod names;
pub mod parallax;
pub mod physics;
pub mod scene;
pub mod tex;
pub mod tro;
pub mod view;

use std::collections::BTreeSet;

use ovol::format::Error;
use title_disc::disc::DiscFiles;

use crate::gz;

/// The course stems on a disc: every `crsobj/<stem>.tro.gz` with its `.trp.gz`.
pub fn stems(disc: &dyn DiscFiles) -> Vec<String> {
    let paths: BTreeSet<String> = disc.paths().into_iter().collect();
    paths
        .iter()
        .filter_map(|p| p.strip_prefix("crsobj/")?.strip_suffix(".tro.gz"))
        .filter(|c| paths.contains(&format!("crsobj/{c}.trp.gz")))
        .map(str::to_string)
        .collect()
}

/// A course's content ID, its OVol key and the ID inside its records: `gt2-` and its stem, lowercase.
pub fn id(stem: &str) -> String {
    format!("gt2-{}", stem.to_ascii_lowercase())
}

/// A course file (`ext` tro or trp), inflated.
pub fn file(disc: &dyn DiscFiles, stem: &str, ext: &str) -> Result<Vec<u8>, Error> {
    let p = format!("crsobj/{stem}.{ext}.gz");
    let d = disc.file(&p).ok_or_else(|| Error(format!("{p}: not in this image")))?;
    gz::maybe_gunzip(d).map_err(|e| Error(format!("{p}: {}", e.0)))
}

/// A course's parsed `.tro`.
pub fn tro(disc: &dyn DiscFiles, stem: &str) -> Result<tro::Tro, Error> {
    tro::Tro::parse(&file(disc, stem, "tro")?).map_err(|e| Error(format!("{stem}: {}", e.0)))
}
