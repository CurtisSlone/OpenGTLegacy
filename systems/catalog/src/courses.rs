//! Every installed course of every title, from each root's catalogs (one per content volume), and the same as
//! engine-ui library items.

use std::collections::BTreeSet;

use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::VolumeName;
use ovol::models::records::catalog::{CATALOG_ID, Catalog, CourseLayout, CourseLine, edition_tag};
use ovol::models::records::model::Names;

use crate::Root;

/// One installed course.
#[derive(Clone, Debug)]
pub struct Entry {
    /// The root holding it (an index into the opened roots).
    pub root: usize,
    /// The volume whose catalog lists it.
    pub volume: VolumeName,
    pub line: CourseLine,
}

impl Entry {
    /// The display name (US English first, then any English, then any; the ID when none).
    pub fn name(&self) -> String {
        display_name(&self.line.names).unwrap_or_else(|| self.line.id.clone())
    }
}

/// Two of GT4's courses the Arcade has nothing to do on: a strip and a slalom whose finish line is at the end of their
/// length, where the grid stands too, a few meters behind the start. A race is over as soon as a car has rolled off the grid, and
/// a time trial never gets a time. Recordings from before input generation 5
/// have them in their lists.
pub const NO_FINISH: [&str; 2] = ["gt4-fisco-slalom", "gt4-lasvegas"];

/// Why the Arcade leaves installed course `e` out (None: it is listed). `gt2_arcade`: the content IDs of GT2's own
/// Arcade lists. The rule (ARCADE2), from the catalog's own facts:
/// * **a license course**: GT3's license files (its code starts `l-`, GT3's own prefix: `gt3-l-laguna1`), or a
///   course whose title names it in its license form (`L_` names: GT1's `L_A-2` copies, GT2's `L_circle30`);
/// * **the test course**: a course named the Test Course or a top speed run on it (GT1 `TEST COURSE` and
///   `MAX SPEED TEST`, GT2 `Test Course` and `Max Speed Attack`, GT3 `Test Course`, GT4 `Test Course` and its
///   `Test Course - 100m` to `- 1000m` runs);
/// * **a GT2 course GT2's Arcade does not offer** (its 2P copies, its license and developer courses): GT2's own
///   Arcade lists say which (`gt2_arcade`; with none every GT2 course stays);
/// * **a GT1 copy or dev course**: its `2p-`, `arcade-` and `hifi-` copies of the main courses,
///   `END` and `rogo-test`;
/// * **a GT4 Photo Travel spot**: codes starting `ss-`.
///
/// A mod's course goes as the game's own course of its code does; a GT2 one whose code the game does not have is
/// left out when it is a 2P copy, a license or a test course by its code, and when its own disc's Arcade Mode does not
/// offer it ([`NOT_OFFERED`](ovol::models::records::catalog::NOT_OFFERED), by who lists them).
///
/// `base`: the shown name of the installed course a mod's course is an edition of ([`base_name`]; None: it is no
/// edition of an installed one). A player names a mod's track, so such a course goes by its name only when its base's
/// name says the same: `Max Speed Tsukuba` on Tsukuba is listed, and a disc mod's track in a test course's place
/// stays listed as it was.
///
/// Left out of the Arcade list only: the courses stay installed in the OVol for later use.
pub fn left_out(e: &Entry, gt2_arcade: &BTreeSet<String>, base: Option<&str>) -> Option<&'static str> {
    let id = e.line.id.split('~').next().unwrap_or_default();
    let code = id.split_once('-').map_or(id, |(_, c)| c);
    let new = edition_tag(&e.line.id).is_some() && e.line.source.edition_of.is_none();
    let name = e.name();
    let license = |n: &str| n.starts_with("L_");
    let test = |n: &str| {
        let lower = n.to_ascii_lowercase();
        lower.contains("test course") || lower.contains("max speed")
    };
    if code.starts_with("l-") || (license(&name) && base.is_none_or(license)) {
        return Some("license course");
    }
    if test(&name) && base.is_none_or(test) {
        return Some("test course");
    }
    if e.volume.dir() == "gt2" && new {
        let hidden = ["2p_", "lic_", "test_"].iter().any(|p| code.starts_with(p));
        return hidden.then_some("a mod's 2P, license or test course");
    }
    if e.volume.dir() == "gt2" && !gt2_arcade.is_empty() && !gt2_arcade.contains(id) {
        return Some("not in GT2's Arcade");
    }
    if e.volume.dir() == "gt1"
        && (["2p-", "arcade-", "hifi-"].iter().any(|p| code.starts_with(p)) || code == "end" || code == "rogotest")
    {
        return Some("GT1 copy or dev course");
    }
    if e.volume.dir() == "gt4" && code.starts_with("ss-") {
        return Some("GT4 Photo Travel spot");
    }
    None
}

/// The shown name of the installed course that `line` is an edition of, among `all` the catalog's lines.
pub fn base_name<'a>(line: &CourseLine, all: impl IntoIterator<Item = &'a CourseLine>) -> Option<String> {
    let of = line.source.edition_of.as_deref()?;
    let base = all.into_iter().find(|l| l.id == of)?;
    Some(display_name(&base.names).unwrap_or_else(|| base.id.clone()))
}

/// A layout's plain name.
pub fn layout_name(l: CourseLayout) -> &'static str {
    match l {
        CourseLayout::Circuit => "circuit",
        CourseLayout::PointToPoint => "point to point",
        CourseLayout::Oval => "oval",
        CourseLayout::Test => "test course",
    }
}

/// A name from `names`: `en-US`, else any `en`, else the first.
pub fn display_name(names: &Names) -> Option<String> {
    names
        .iter()
        .find(|(l, _)| l.eq_ignore_ascii_case("en-US"))
        .or_else(|| names.iter().find(|(l, _)| l.to_ascii_lowercase().starts_with("en")))
        .or_else(|| names.first())
        .map(|(_, n)| n.clone())
}

/// Every course listed by every catalog of every root, by volume then ID; a catalog that cannot be read is
/// reported and skipped. An ID listed by two roots is kept once (the first root's).
pub fn courses(roots: &[Root<'_>]) -> (Vec<Entry>, Vec<String>) {
    let key = Key {
        id: CATALOG_ID.into(),
        kind: Kind::Catalog.tag(),
        sub: 0,
    };
    let mut out: Vec<Entry> = Vec::new();
    let mut problems = Vec::new();
    for (k, r) in roots.iter().enumerate() {
        let path = &r.path;
        for (volume, cat) in r.ovol.read_each::<Catalog>(&key) {
            match cat {
                Ok(c) => {
                    for line in c.courses {
                        if out.iter().any(|e| e.line.id == line.id) {
                            problems.push(format!(
                                "{}: {} listed again; the first root's kept",
                                path.display(),
                                line.id
                            ));
                            continue;
                        }
                        out.push(Entry { root: k, volume, line });
                    }
                }
                Err(e) => problems.push(format!("{} {}: catalog: {e}", path.display(), volume.dir())),
            }
        }
    }
    out.sort_by(|a, b| (a.volume, &a.line.id).cmp(&(b.volume, &b.line.id)));
    (out, problems)
}

#[cfg(test)]
mod tests;
