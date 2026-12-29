//! GT4's own course names: the GT Mode project's menu text,
//! `GT4.VOL/projects/gtmode/<region>/rtext.rt2` (`RT03`, layouts `Rt03Header`, `Rt03Page`, `RtextPair`), page
//! `CourseName`, keyed by the course file's name (`suzuka`, `r_seattle`). Every region folder the disc holds is read;
//! the folder gives the language (`US` US English).

use std::collections::BTreeMap;

use ovol::format::Error;
use ovol::models::records::model::Names;

use crate::vol::Gt4Disc;

/// The text files' folder and name: `<PREFIX><region>/<FILE>`.
pub const PREFIX: &str = "GT4.VOL/projects/gtmode/";
/// The text file's name in each region folder.
pub const FILE: &str = "rtext.rt2";
/// The page of full course names.
pub const PAGE: &str = "CourseName";

/// Region folders and their language tags, US English first.
pub const REGIONS: [(&str, &str); 8] = [
    ("US", "en-US"),
    ("GB", "en-GB"),
    ("FR", "fr"),
    ("DE", "de"),
    ("IT", "it"),
    ("ES", "es"),
    ("JP", "ja"),
    ("KR", "ko"),
];

fn u32_at(d: &[u8], o: usize) -> Result<usize, Error> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        .ok_or_else(|| Error(format!("RT03: no u32 at {o:#x}")))
}

fn cstr(d: &[u8], o: usize) -> Result<String, Error> {
    let s = d
        .get(o..)
        .ok_or_else(|| Error(format!("RT03: string at {o:#x} past the end")))?;
    let e = s
        .iter()
        .position(|&c| c == 0)
        .ok_or_else(|| Error(format!("RT03: string at {o:#x} not ended")))?;
    String::from_utf8(s[..e].to_vec()).map_err(|_| Error(format!("RT03: string at {o:#x} not UTF-8")))
}

/// An `RT03` text file's page `page`: key -> text, in the file's order (the first of a key kept). Empty when the
/// file has no such page.
pub fn page(d: &[u8], page: &str) -> Result<BTreeMap<String, String>, Error> {
    if d.get(..4) != Some(b"RT03") {
        return Err(Error("not an RT03 text file".into()));
    }
    let n = u32_at(d, 0x0C)?;
    let mut out = BTreeMap::new();
    for i in 0..n {
        let p = 0x10 + 16 * i;
        if cstr(d, u32_at(d, p)?)? != page {
            continue;
        }
        let (count, at) = (u32_at(d, p + 4)?, u32_at(d, p + 8)?);
        if at.checked_add(count.saturating_mul(8)).is_none_or(|end| end > d.len()) {
            return Err(Error(format!("RT03 page {page}: {count} pairs past the end")));
        }
        for k in 0..count {
            let key = cstr(d, u32_at(d, at + 8 * k)?)?;
            let text = cstr(d, u32_at(d, at + 8 * k + 4)?)?;
            out.entry(key).or_insert(text);
        }
    }
    Ok(out)
}

/// GT4's course names as the disc gives them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseNames {
    /// Per region folder read ([`REGIONS`] order): (language tag, the file's path, course file name -> name).
    pub regions: Vec<(String, String, BTreeMap<String, String>)>,
    /// What could not be read, one line each.
    pub notes: Vec<String>,
}

impl CourseNames {
    /// Reads every region folder's `rtext.rt2` the disc holds. A folder not in [`REGIONS`], or a file that does not
    /// read, is noted and skipped.
    pub fn read(gt4: &Gt4Disc) -> CourseNames {
        let mut n = CourseNames::default();
        let mut found: Vec<(usize, String)> = Vec::new();
        for p in gt4.members.keys() {
            let Some(region) = p.strip_prefix(PREFIX).and_then(|r| r.strip_suffix(&format!("/{FILE}"))) else {
                continue;
            };
            match REGIONS.iter().position(|(r, _)| *r == region) {
                Some(k) => found.push((k, p.clone())),
                None => n.notes.push(format!("{p}: region {region} has no language tag here")),
            }
        }
        found.sort();
        for (k, p) in found {
            match gt4.contents(&p).and_then(|d| page(&d, PAGE)) {
                Ok(m) => n.regions.push((REGIONS[k].1.to_string(), p, m)),
                Err(e) => n.notes.push(format!("{p}: {}", e.0)),
            }
        }
        if n.regions.is_empty() {
            n.notes.push(format!("no {PREFIX}<region>/{FILE} read"));
        }
        n
    }

    /// Course file `code`'s names, one per region that names it.
    pub fn names(&self, code: &str) -> Names {
        self.regions
            .iter()
            .filter_map(|(lang, _, m)| {
                let t = m.get(code)?.trim();
                (!t.is_empty()).then(|| (lang.clone(), t.to_string()))
            })
            .collect()
    }

    /// The text files that named course file `code`.
    pub fn sources(&self, code: &str) -> Vec<String> {
        self.regions
            .iter()
            .filter(|(_, _, m)| m.get(code).is_some_and(|t| !t.trim().is_empty()))
            .map(|(_, p, _)| p.clone())
            .collect()
    }
}

/// The course file a course file runs in reverse: `r_<code>` -> `<code>` when `codes` holds it (the text names the
/// pair "<name>" and "<name> Reverse").
pub fn reverse_of(code: &str, codes: &[String]) -> Option<String> {
    let f = code.strip_prefix("r_")?;
    codes.iter().any(|c| c == f).then(|| f.to_string())
}

#[cfg(test)]
mod tests;
