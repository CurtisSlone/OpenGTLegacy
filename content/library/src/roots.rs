//! The OVol roots: installed content by folder (one per title install, or one root holding several volumes).
//!
//! A root that is missing or cannot be read is reported and skipped; a volume whose install did not finish is
//! reported too (`Ovol::open`'s `incomplete`). The lines go to the caller's log.

use std::path::PathBuf;

use ovol::io::Ovol;

/// An opened OVol root.
pub struct Root {
    pub path: PathBuf,
    pub ovol: std::sync::Arc<Ovol>,
}

/// Opens every root; failures and unfinished installs are lines for `log`, not errors.
pub fn open_roots(paths: &[PathBuf], mut log: impl FnMut(&str)) -> Vec<Root> {
    let mut out = Vec::new();
    for p in paths {
        match Ovol::shared(p) {
            Ok(o) if o.volumes.is_empty() && o.incomplete.is_empty() => {
                log(&format!(
                    "OVol root {}: no volume folders (gt1 .. gt4, gtl, meta) there (skipped)",
                    p.display()
                ));
            }
            Ok(o) => {
                for i in &o.incomplete {
                    log(&format!("{}: {i}", p.display()));
                }
                let vols: Vec<&str> = o.volumes.iter().map(|(n, _)| n.dir()).collect();
                log(&format!("OVol root {}: volumes {vols:?}", p.display()));
                out.push(Root {
                    path: p.clone(),
                    ovol: o,
                });
            }
            Err(e) => log(&format!("OVol root {}: {e} (skipped)", p.display())),
        }
    }
    out
}

#[cfg(test)]
mod tests;
