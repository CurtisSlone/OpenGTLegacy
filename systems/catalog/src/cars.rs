//! Every installed car of every root: the content volumes' catalogs (one `Catalog` record per volume), and the
//! makers' names where a `meta` volume holds the `Makers` record (else the maker's id). The catalog line gives
//! the list; the car itself is read when it is shown. Each car's `Origin` gives what the insertion files marked:
//! the car its data comes from and the "not in game" note.

use ovol::insert::{Field, NOT_IN_GAME, inserted};
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Description;
use ovol::models::records::catalog::{CATALOG_ID, Catalog, CourseLine, edition_tag};
use ovol::models::records::meta::{MAKERS_ID, Makers};
use ovol::models::records::model::Names;
use ovol::models::records::origin::Origin;

use crate::{Root, log};

/// One car in the list.
#[derive(Clone, Debug)]
pub struct CarEntry {
    /// The root it is in (an index into the opened roots).
    pub root: usize,
    pub id: String,
    /// The volume's folder name: `gt1` .. `gt4`, `gtl`.
    pub title: String,
    pub description: Description,
    /// The car whose data this car file shows (its `Origin`'s inserted `data_from`), by content ID.
    pub data_from: Option<String>,
    /// Marked "not in game" in its `Origin` (an inserted note).
    pub not_in_game: bool,
    /// The catalog line's facts: rated power (W), torque (N m), mass (kg) and drive layout, where the title has them.
    pub power_w: Option<f64>,
    pub torque_nm: Option<f64>,
    pub mass_kg: Option<f64>,
    pub layout: Option<ovol::models::records::spec::Layout>,
}

/// One course (for the finish settings that take a course's light, map or row).
#[derive(Clone, Debug)]
pub struct CourseEntry {
    pub root: usize,
    pub id: String,
    pub title: String,
    pub name: String,
}

/// The US English name, else the first.
pub fn name_of(n: &Names) -> Option<&str> {
    n.iter()
        .find(|(l, _)| l == "en-US")
        .or_else(|| n.first())
        .map(|(_, s)| s.as_str())
        .filter(|s| !s.trim().is_empty())
}

/// A maker id as words (`aston_martin` to `Aston Martin`) when no `Makers` record names it.
pub fn maker_words(id: &str) -> String {
    id.split(['_', '-', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The installed cars and courses, and the makers' names.
#[derive(Default)]
pub struct Installed {
    pub cars: Vec<CarEntry>,
    pub courses: Vec<CourseEntry>,
    pub makers: Option<Makers>,
}

impl Installed {
    /// Reads every root's catalogs. A catalog that does not read is logged and skipped; a car ID in two roots is
    /// listed once (the first root's). The cars of editions (another disc's, beside the game's own) are left
    /// out: what is drawn from this list (opponents, dealers, prizes) is the same with and without them.
    pub fn read(roots: &[Root<'_>]) -> Installed {
        Self::read_where(roots, |id| edition_tag(id).is_none())
    }

    /// [`Installed::read`] with the cars of editions: for a list a person picks any car from.
    pub fn read_with_editions(roots: &[Root<'_>]) -> Installed {
        let mut out = Self::read_where(roots, |_| true);
        // (the makers only their cars have: the installed record, which the dealers read, has the games' own)
        match ovol::io::game::decided(&ovol::io::game::dir()) {
            Ok(d) => {
                let theirs = d.editions_makers.makers;
                out.makers.iter_mut().for_each(|m| m.makers.extend(theirs.iter().cloned()));
            }
            Err(e) => log(&format!("editions' makers (the game volume): {e}")),
        }
        out
    }

    /// [`Installed::read`] keeping only the cars whose ID `keep` takes (each kept car's `Origin` is read; the
    /// others' are not: the Garage reads only the cars owned).
    pub fn read_where(roots: &[Root<'_>], keep: impl Fn(&str) -> bool) -> Installed {
        let mut out = Installed::default();
        let key = Key {
            id: CATALOG_ID.into(),
            kind: Kind::Catalog.tag(),
            sub: 0,
        };
        let mkey = Key {
            id: MAKERS_ID.into(),
            kind: Kind::Makers.tag(),
            sub: 0,
        };
        let mut seen = std::collections::HashSet::new();
        for (ri, r) in roots.iter().enumerate() {
            for (vol, cat) in r.ovol.read_each::<Catalog>(&key) {
                let cat = match cat {
                    Ok(c) => c,
                    Err(e) => {
                        log(&format!("{} {}: catalog: {e}", r.path.display(), vol.dir()));
                        continue;
                    }
                };
                for c in cat.cars {
                    if keep(&c.id) && seen.insert(c.id.clone()) {
                        let (data_from, not_in_game) = marks(r, &c.id);
                        out.cars.push(CarEntry {
                            root: ri,
                            id: c.id,
                            title: vol.dir().to_string(),
                            description: c.description,
                            data_from,
                            not_in_game,
                            power_w: c.power_w,
                            torque_nm: c.torque_nm,
                            mass_kg: c.mass_kg,
                            layout: c.layout,
                        });
                    }
                }
                for c in cat.courses {
                    out.courses.push(course(ri, vol.dir(), c));
                }
            }
            if out.makers.is_none()
                && let Some(m) = r.ovol.read_record::<Makers>(&mkey)
            {
                match m {
                    Ok(m) => out.makers = Some(m),
                    Err(e) => log(&format!("{}: makers: {e}", r.path.display())),
                }
            }
        }
        out.cars
            .sort_by(|a, b| (a.title.as_str(), a.id.as_str()).cmp(&(b.title.as_str(), b.id.as_str())));
        out.courses
            .sort_by(|a, b| (a.title.as_str(), a.id.as_str()).cmp(&(b.title.as_str(), b.id.as_str())));
        log(&format!(
            "{} cars, {} courses, makers {}",
            out.cars.len(),
            out.courses.len(),
            if out.makers.is_some() { "named" } else { "by id" }
        ));
        out
    }

    /// The maker's display name for a maker id.
    pub fn maker_name(&self, id: &str) -> String {
        self.makers
            .as_ref()
            .and_then(|m| m.makers.iter().find(|x| x.id == id))
            .and_then(|m| name_of(&m.names).map(str::to_string))
            .unwrap_or_else(|| maker_words(id))
    }

    /// The car's display name: its US English name, else its short name, else its ID.
    pub fn car_label(e: &CarEntry) -> String {
        let d = &e.description;
        name_of(&d.names)
            .or_else(|| d.short_names.as_ref().and_then(name_of))
            .map(str::to_string)
            .unwrap_or_else(|| e.id.clone())
    }

    /// The display name of the car `e`'s data comes from (`data_from`), else its ID.
    pub fn data_from_label(&self, e: &CarEntry) -> Option<String> {
        let id = e.data_from.as_deref()?;
        Some(
            self.cars
                .iter()
                .find(|c| c.id == id)
                .map(Self::car_label)
                .unwrap_or_else(|| id.to_string()),
        )
    }

    /// The detail line a list shows under a car: its year, grade, the mod it is from, the "not in game" mark (or
    /// a missing name), the car its data comes from.
    pub fn detail(&self, e: &CarEntry) -> String {
        let d = &e.description;
        let mut detail = Vec::new();
        if let Some(y) = d.year {
            detail.push(y.to_string());
        }
        if let Some(g) = d.grade.as_ref().and_then(name_of) {
            detail.push(g.to_string());
        }
        // (a mod's car beside the game's own of the same name)
        if edition_tag(&e.id).is_some() {
            detail.extend(d.label.clone());
        }
        if e.not_in_game {
            detail.push(NOT_IN_GAME.into());
        } else if name_of(&d.names).is_none() {
            detail.push("no name in the record".into());
        }
        if let Some(f) = self.data_from_label(e) {
            detail.push(format!("data from {f}"));
        }
        detail.join(", ")
    }
}

/// What car `id`'s `Origin` marks as inserted: the car its data comes from, and whether it is not in game.
/// No origin, or one that does not read: neither.
fn marks(r: &Root<'_>, id: &str) -> (Option<String>, bool) {
    let key = Key {
        id: id.into(),
        kind: Kind::Origin.tag(),
        sub: 0,
    };
    match r.ovol.read_record::<Origin>(&key) {
        Some(Ok(o)) => (
            inserted(&o, Field::DataFrom).first().map(|s| s.to_string()),
            inserted(&o, Field::Note).contains(&NOT_IN_GAME),
        ),
        _ => (None, false),
    }
}

fn course(root: usize, title: &str, c: CourseLine) -> CourseEntry {
    CourseEntry {
        root,
        name: name_of(&c.names).map(str::to_string).unwrap_or_else(|| c.id.clone()),
        id: c.id,
        title: title.to_string(),
    }
}

#[cfg(test)]
mod tests;
