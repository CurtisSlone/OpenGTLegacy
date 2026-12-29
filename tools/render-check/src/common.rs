//! What the commands share: opening a root, the catalogs' cars and courses, typed record reads, the loaders,
//! option parsing, PNG shots and the worker threads of the two censuses.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use draw::{CarOptions, CourseOptions, DrawableCar, DrawableCourse};
use engine_render::Renderer;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::Record;
use ovol::models::records::catalog::{CATALOG_ID, Catalog};

use crate::probe::Probe;

pub type Res<T> = Result<T, String>;

/// The tool's name in its messages.
pub const NAME: &str = "render-check";

/// A car or a course.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum What {
    Car,
    Course,
}

impl What {
    pub fn name(self) -> &'static str {
        match self {
            What::Car => "car",
            What::Course => "course",
        }
    }

    /// `car` or `cars`, `course` or `courses`.
    pub fn parse(s: &str) -> Option<What> {
        match s {
            "car" | "cars" => Some(What::Car),
            "course" | "courses" => Some(What::Course),
            _ => None,
        }
    }
}

/// A car or course of an install.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Item {
    /// `gt1`..`gt4` (the volume's folder).
    pub title: String,
    pub what: What,
    pub id: String,
}

/// Opens the OVol root `root`. A volume whose install did not finish is a line on standard error.
pub fn open_root(root: &Path) -> Res<Ovol> {
    let o = Ovol::open(root).map_err(|e| format!("{}: {e}", root.display()))?;
    for i in &o.incomplete {
        eprintln!("{NAME}: {i}");
    }
    Ok(o)
}

/// Every volume's catalog: (the volume's folder, the catalog).
pub fn catalogs(o: &Ovol) -> Res<Vec<(String, Catalog)>> {
    let key = Key { id: CATALOG_ID.into(), kind: Kind::Catalog.tag(), sub: 0 };
    let each = o.read_each::<Catalog>(&key).into_iter();
    each.map(|(vol, cat)| Ok((vol.dir().to_string(), cat.map_err(|e| format!("{} catalog: {e}", vol.dir()))?)))
        .collect()
}

/// The cars, then the courses, of every volume's catalog.
pub fn items(o: &Ovol) -> Res<Vec<Item>> {
    let mut out = Vec::new();
    for (title, cat) in catalogs(o)? {
        let item = |what, id: &String| Item { title: title.clone(), what, id: id.clone() };
        out.extend(cat.cars.iter().map(|c| item(What::Car, &c.id)));
        out.extend(cat.courses.iter().map(|c| item(What::Course, &c.id)));
    }
    Ok(out)
}

/// The record of `kind` under `id` and `sub` (None: the root has none).
pub fn read<T: Record>(o: &Ovol, id: &str, kind: Kind, sub: u32) -> Res<Option<T>> {
    let key = Key { id: id.to_string(), kind: kind.tag(), sub };
    match o.read_record::<T>(&key) {
        None => Ok(None),
        Some(Ok(t)) => Ok(Some(t)),
        Some(Err(e)) => Err(format!("{id} {kind:?} {sub}: {e}")),
    }
}

/// A car through the draw system's adapter.
pub fn load_car(r: &mut dyn Renderer, o: &Ovol, id: &str, opts: &CarOptions) -> Res<DrawableCar> {
    draw::load_car(r, o, id, opts).map_err(|e| e.to_string())
}

/// A course through the draw system's adapter.
pub fn load_course(r: &mut dyn Renderer, o: &Ovol, id: &str, opts: &CourseOptions) -> Res<DrawableCourse> {
    draw::load_course(r, o, id, opts).map_err(|e| e.to_string())
}

/// `WxH` as (width, height); `option` names it in the error.
pub fn size(s: &str, option: &str) -> Res<(u32, u32)> {
    let bad = || format!("{option} {s}: WxH");
    let (w, h) = s.split_once('x').ok_or_else(bad)?;
    Ok((w.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?))
}

/// Command-line words read in order: positional words, options and their values.
pub struct Words<'a> {
    rest: std::slice::Iter<'a, String>,
    usage: &'a str,
}

impl<'a> Words<'a> {
    pub fn new(args: &'a [String], usage: &'a str) -> Words<'a> {
        Words { rest: args.iter(), usage }
    }

    /// The next word (None: no more).
    pub fn word(&mut self) -> Option<&'a str> {
        self.rest.next().map(String::as_str)
    }

    /// The next word; without one, the usage is the error.
    pub fn need(&mut self) -> Res<&'a str> {
        self.word().ok_or_else(|| self.usage.to_string())
    }

    /// The value of `option`.
    pub fn value(&mut self, option: &str) -> Res<&'a str> {
        self.word().ok_or_else(|| format!("{option} wants a value"))
    }

    /// The value of `option`, parsed.
    pub fn parsed<T: std::str::FromStr<Err: std::fmt::Display>>(&mut self, option: &str) -> Res<T> {
        self.value(option)?.parse().map_err(|e| format!("{option}: {e}"))
    }

    /// The error for an option no command has.
    pub fn unknown(&self, option: &str) -> String {
        format!("unknown option {option}\n{}", self.usage)
    }
}

/// The value after `name` among `args`, parsed (None: not given).
pub fn flag<T: std::str::FromStr>(args: &[String], name: &str) -> Res<Option<T>> {
    match args.iter().position(|a| a == name) {
        None => Ok(None),
        Some(i) => {
            let v = args.get(i + 1).ok_or_else(|| format!("{name}: no value"))?;
            v.parse().map(Some).map_err(|_| format!("{name}: bad value {v:?}"))
        }
    }
}

/// Writes RGBA rows as an RGBA PNG; the folder is made when missing.
pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Res<()> {
    engine_ui::shot::save_png_rgba(path, width, height, rgba)
}

/// `f` on every item of `work`, on `threads` threads with a [`Probe`] each. The results come in no fixed order.
pub fn on_threads<T, R, F>(work: &[T], threads: usize, f: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&mut Probe, usize, &T) -> R + Sync,
{
    let next = AtomicUsize::new(0);
    let out = Mutex::new(Vec::with_capacity(work.len()));
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                let mut p = Probe::default();
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = work.get(k) else { break };
                    let row = f(&mut p, k, item);
                    out.lock().unwrap_or_else(|e| e.into_inner()).push(row);
                }
            });
        }
    });
    out.into_inner().unwrap_or_else(|e| e.into_inner())
}
