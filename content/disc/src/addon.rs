//! A set of cars and courses put beside an installed title's own, under a tag and a label (an edition).
//! This is the half that does not know where they come from: whoever has finished records
//! (a title's disc reader, [`Adder::car`] and [`Adder::course`]) hands them in one at a time. Each is compared with
//! what is installed by what it is, never by what it is called, and only what differs is renamed `<id>~<tag>` and
//! passed on as a content file. Nothing here reads a disc or writes a file.
//!
//! **A course's identity**, in [`course_parts`]:
//!
//! | Part | What it holds |
//! |---|---|
//! | `road` | the road and walls with their surfaces, the route and its length (GT2: the classic block's sections) |
//! | `lines` | the start, the grid, the timing lines and the AI's and pit lines |
//! | `model` | what is drawn of the course: cells, materials, the groups beside the sky, what is hidden from where |
//! | `textures` | its textures |
//! | `sky` | the sky, the light, the time of day |
//! | `map` | its map |
//!
//! Left out: its ID, its names and its number in the disc's table.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::codec::{Codec, encode_blocks};
use ovol::format::{Error, sha256};
use ovol::insert::{Decided, Editions};
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::catalog::{
    CATALOG_ID, CarLine, Catalog, CourseLine, NOT_OFFERED, Region, SAME_LOOK, SETTING_LABEL, SETTING_TAG, SourceFacts,
};
use ovol::models::records::course::{Cell, Course, Group, Physics};
use ovol::models::records::engine_sound::{self, BankRole, EngineSound};
use ovol::models::records::gt2_classic::{ClassicSection, Gt2Classic};
use ovol::models::records::model::SoundRef;
use ovol::models::records::origin::{Found, Input, Origin, Part, Sha, Step, Tool};
use ovol::models::records::race_lines::Liner;
use ovol::models::records::texture::TexSet;
use ovol::models::records::tuning::Tuning;
use ovol::models::records::ui2d::Ui2d;

use crate::edition::{
    Class, Edition, Encoded, Item, Line, Outcome, banks_hash, differ, key, part, record, sound_hash, tag_of,
};

/// Which of the cars that are not the installed game's own are added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Which {
    /// The ones the game does not offer and the ones that look different.
    #[default]
    NewOrRestyled,
    Every,
}

/// Whether a car that differs from the installed one of its code in `diff` (None: there is none) is added; `offered`:
/// the installed game offers that one.
pub fn wanted(which: Which, diff: Option<&[String]>, offered: bool) -> bool {
    let looks = |d: &[String]| d.iter().any(|r| r.starts_with("model.") || r == "paint");
    which == Which::Every || !offered || diff.is_none_or(looks)
}

fn bytes_of<T: Codec>(out: &mut Vec<u8>, v: &T) -> Result<(), Error> {
    out.extend(encode_blocks(v).map_err(|e| Error(e.0))?);
    Ok(())
}

/// A texture set's bytes without its textures' names: a name says where on the disc a texture was, not what it shows.
fn texels(b: &mut Vec<u8>, set: &TexSet) -> Result<(), Error> {
    bytes_of(b, &(set.textures.len() as u32))?;
    for t in &set.textures {
        bytes_of(b, &t.width)?;
        bytes_of(b, &t.height)?;
        bytes_of(b, &t.mips)?;
        bytes_of(b, &t.pixels)?;
    }
    Ok(())
}

/// A car's identity parts: its spec and box facts, its drawing, its textures; `sound` the hash of its engine sound set
/// (None: no set). Its names, its paints' names, its maker and its price are not in it.
pub fn car_parts(car: &Car, textures: &TexSet, sound: Option<Sha>) -> Result<Vec<Part>, Error> {
    let mut day = car.visual.clone();
    let night = day.night.take();
    for p in &mut day.paints {
        p.name.clear();
        p.code.clear();
    }
    let (mut drawn, mut dark, mut paint, mut spec) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    bytes_of(&mut drawn, &day)?;
    bytes_of(&mut drawn, &car.draw)?;
    bytes_of(&mut drawn, &car.paint_lighting)?;
    bytes_of(&mut dark, &night)?;
    texels(&mut paint, textures)?;
    bytes_of(&mut spec, &car.spec)?;
    bytes_of(&mut spec, &car.facts)?;
    Ok(vec![
        part("model.day", &drawn),
        part("model.night", &dark),
        part("paint", &paint),
        part("sound", &sound.map(|s| s.to_vec()).unwrap_or_default()),
        part("spec", &spec),
    ])
}

/// The hash two things with the same parts share.
pub fn hash(parts: &[Part]) -> Sha {
    let o = Origin { parts: parts.to_vec(), ..Origin::default() };
    o.content_hash().unwrap_or_default()
}

/// The records of one course as they are installed (its racing lines are made from them).
pub struct CourseRecords {
    pub course: Course,
    pub physics: Physics,
    pub textures: TexSet,
    pub cells: Vec<Cell>,
    /// Its map (GT2).
    pub map: Option<Ui2d>,
    /// Its classic block (GT2).
    pub classic: Option<Gt2Classic>,
}

impl CourseRecords {
    /// Installed course `id`'s.
    pub fn read(vol: &Volume, id: &str) -> Result<CourseRecords, Error> {
        fn maybe<T: ovol::models::records::Record>(vol: &Volume, id: &str, kind: Kind) -> Result<Option<T>, Error> {
            vol.find(&key(id, kind)).map(|_| record(vol, id, kind)).transpose()
        }
        let course: Course = record(vol, id, Kind::Course)?;
        let cell = |k: usize| -> Result<Cell, Error> {
            let at = Key { sub: k as u32, ..key(id, Kind::Cell) };
            vol.read_record(&at)
                .ok_or_else(|| Error(format!("{id}: no cell {k} in the installed volume")))?
                .map_err(|e| Error(format!("{id}: cell {k}: {e}")))
        };
        Ok(CourseRecords {
            cells: (0..course.cells.len()).map(cell).collect::<Result<_, _>>()?,
            course,
            physics: record(vol, id, Kind::Physics)?,
            textures: record(vol, id, Kind::TexSet)?,
            map: maybe(vol, id, Kind::Ui2d)?,
            classic: maybe(vol, id, Kind::Gt2Classic)?,
        })
    }

    /// It under content ID `id`.
    fn rename(&mut self, id: &str) {
        self.course.id = id.to_string();
        self.physics.id = id.to_string();
        self.map.iter_mut().for_each(|m| m.id = id.to_string());
        self.classic.iter_mut().for_each(|c| c.id = id.to_string());
    }
}

/// Whether a resident group is of the sky (`sky`, GT2's and GT3's `parallax`).
fn of_sky(g: &Group) -> bool {
    g.name == "sky" || g.name == "parallax"
}

/// A sky group's extras without GT2's note of the two flat colors behind the dome (`Scene.sky` has them).
fn without_fills(extras: &str) -> &str {
    extras.split("\"horizon_fill\"").next().unwrap_or_default()
}

/// A course's identity parts (module docs), sorted by role.
pub fn course_parts(c: &CourseRecords) -> Result<Vec<Part>, Error> {
    let (h, p) = (&c.course, &c.physics);
    let classic = c.classic.as_ref().and_then(|c| c.course.as_ref());
    macro_rules! of {
        ($($v:expr),* $(,)?) => {{
            let mut b = Vec::new();
            $(bytes_of(&mut b, &$v)?;)*
            b
        }};
    }
    let mut road = of!(
        p.length_m, p.length_raw, p.unit_m, p.road_points, p.road_tris, p.road_surface, p.road_flags, p.road_section,
        p.walls, p.sections, p.surfaces, p.road_shade, p.snow,
    );
    let mut lines = of!(
        p.timing, p.grid, p.starts, p.grid_unit_m, p.grid_heading_raw, p.ai_lines, p.route_marks, p.pit_lines,
        p.sector_sets,
    );
    if let Some(k) = classic {
        let sections: &Vec<ClassicSection> = &k.sections;
        road.extend(of!(k.length, *sections, k.dirt, k.point_to_point));
        lines.extend(of!(k.splits, k.grid_heading, k.grid_slots, k.ai_lines));
    }
    let mut model = of!(h.length_m, h.cells, h.materials, h.shared, h.lods, h.look, h.resident_draw, c.cells);
    let mut sky = of!(h.lighting, h.exposure, h.time, h.sky_light);
    for g in &h.resident {
        if of_sky(g) {
            let mut g = g.clone();
            g.instances.iter_mut().for_each(|i| i.extras = without_fills(&i.extras).to_string());
            bytes_of(&mut sky, &g)?;
        } else {
            bytes_of(&mut model, g)?;
        }
    }
    if let Some(s) = &h.scene {
        bytes_of(&mut model, &s.draw)?;
        // (the sky's number and the course's are places in the disc's tables)
        // (nor do the two flat colors behind GT2's sky dome count: the dome covers them)
        sky.extend(of!(s.crs_flags, s.car_light, s.reflection, s.parallax));
    }
    let mut tex = Vec::new();
    texels(&mut tex, &c.textures)?;
    let map = match &c.map {
        Some(m) => of!(m.images, m.fonts, m.pieces, m.dials),
        None => Vec::new(),
    };
    Ok(vec![
        part("lines", &lines),
        part("map", &map),
        part("model", &model),
        part("road", &road),
        part("sky", &sky),
        part("textures", &tex),
    ])
}

/// What the installed volume of a title says a set is compared with.
pub struct Installed<'a> {
    pub vol: &'a Volume,
    /// The disc it was installed from.
    pub disc: String,
    pub catalog: Catalog,
    /// The editions installed: tag, the disc it was made from.
    pub editions: BTreeMap<String, String>,
}

impl<'a> Installed<'a> {
    /// Reads it. An error says what to do when there is no install of `title` (`GT4`), or one by another version of
    /// its installer `tool` (its items are not built the way this version builds them, so they cannot be compared).
    /// `whole`: the item whose origin says so (None: the first car).
    pub fn open(vol: &'a Volume, title: &str, tool: &Tool, whole: Option<&str>) -> Result<Installed<'a>, Error> {
        let again = format!("install {title} from your own disc first, then add the mod");
        let none = |e: Error| Error(format!("no {title} install here ({}): {again}", e.0));
        let catalog: Catalog = record(vol, CATALOG_ID, Kind::Catalog).map_err(none)?;
        let first = catalog.cars.iter().find(|c| tag_of(&c.id).is_none()).map(|c| c.id.as_str());
        let first = whole.or(first).ok_or_else(|| Error(format!("the {title} install has no cars: {again}")))?;
        let origin: Origin = record(vol, first, Kind::Origin).map_err(none)?;
        if !origin.made_by.iter().any(|s| s.tool == *tool) {
            return Err(Error(format!(
                "the {title} install was made by another version of the installer (not {} {}): {again}",
                tool.name,
                tool.version.unwrap_or_default()
            )));
        }
        let disc = origin.found_on.first().map(|f| f.disc.clone()).unwrap_or_default();
        let mut editions = BTreeMap::new();
        let ids = catalog.cars.iter().map(|c| &c.id).chain(catalog.courses.iter().map(|c| &c.id));
        for id in ids {
            if let Some(t) = tag_of(id)
                && !editions.contains_key(t)
            {
                let o: Origin = record(vol, id, Kind::Origin)?;
                let from = o.found_on.first().map(|f| f.disc.clone()).unwrap_or_default();
                editions.insert(t.to_string(), from);
            }
        }
        Ok(Installed { vol, disc, catalog, editions })
    }
}

/// A car handed in: whole, under the ID the title gives its code, with its engine sound apart.
pub struct CarIn {
    pub code: String,
    pub car: Car,
    pub textures: TexSet,
    pub origin: Origin,
    /// The record its engine sound is (the installed one's ID, or `<id>~<tag>` of one the set brings) and the hash of
    /// its banks.
    pub sound: Option<(String, Sha)>,
}

/// A course handed in: whole, under the ID the title gives its code, with its catalog line.
pub struct CourseIn {
    pub code: String,
    pub records: CourseRecords,
    pub origin: Origin,
    pub line: CourseLine,
    /// Whether the Arcade Mode it comes from offers it (None: not known).
    pub offered: Option<bool>,
}

/// What [`Adder`] compares and adds with.
pub struct With<'a> {
    pub ed: &'a Edition,
    pub which: Which,
    /// The title's installer step, as a plain install's origins name it.
    pub step: Step,
    /// A car's part options.
    pub tune: &'a dyn Fn(&Car) -> Option<Tuning>,
    /// A course's racing lines (None: the title's courses carry theirs, GT2).
    pub line: Option<Liner<'a>>,
    /// Every car and course handed in is added, also one that is the same as an installed one or that [`wanted`]
    /// would leave out (a mod folder: what it hands in is what its player changed; the disc readers say false).
    pub always: bool,
    /// What the installers take from the `game` volume (the editions' cars' makers among it).
    pub decided: &'a Decided,
}

/// Compares what it is handed with the install and passes on what is new.
pub struct Adder<'a> {
    with: With<'a>,
    stock: &'a Installed<'a>,
    decided: Editions,
    by_hash: BTreeMap<Sha, Vec<String>>,
    theirs: BTreeMap<String, Vec<Part>>,
    /// The banks' hash of each installed sound set seen.
    sounds: BTreeMap<String, Sha>,
    offered: BTreeSet<String>,
    /// The identity of each installed course looked at.
    courses: BTreeMap<String, Vec<Part>>,
    cars_added: Vec<CarLine>,
    courses_added: Vec<CourseLine>,
    /// The source files of everything added, by name.
    pub inputs: BTreeSet<String>,
    /// What was found so far; [`Adder::finish`] completes its catalog.
    pub out: Outcome,
}

fn enc<T: Codec>(v: &T, kind: Kind, id: &str) -> Result<Encoded, Error> {
    let d = encode_blocks(v).map_err(|e| Error(format!("{id}: {}", e.0)))?;
    Ok((id.to_string(), kind, 0, d))
}

impl<'a> Adder<'a> {
    /// Ready for courses; cars need [`Adder::read_cars`] first.
    pub fn new(with: With<'a>, stock: &'a Installed<'a>) -> Result<Adder<'a>, Error> {
        let decided = with.decided.editions();
        Ok(Adder {
            with,
            stock,
            decided,
            by_hash: BTreeMap::new(),
            theirs: BTreeMap::new(),
            sounds: BTreeMap::new(),
            offered: BTreeSet::new(),
            courses: BTreeMap::new(),
            cars_added: Vec::new(),
            courses_added: Vec::new(),
            inputs: BTreeSet::new(),
            out: Outcome::default(),
        })
    }

    /// The installer step of everything added: the title's with the tag and the label.
    pub fn step(&self) -> Step {
        let ed = self.with.ed;
        let mut s = self.with.step.clone();
        s.settings.push((SETTING_TAG.to_string(), ed.tag.clone()));
        s.settings.push((SETTING_LABEL.to_string(), ed.label.clone()));
        s
    }

    /// Takes the identities of the game's own cars (a car's own facts cleared of its code by `bare`) and which of
    /// them the installed game offers.
    pub fn read_cars(
        &mut self,
        bare: &dyn Fn(&mut Car),
        offers: &dyn Fn(&CarLine, &Origin) -> bool,
    ) -> Result<(), Error> {
        let vol = self.stock.vol;
        // (not another edition's: it can be taken out, and this one keeps what it brought)
        for line in self.stock.catalog.cars.iter().filter(|c| tag_of(&c.id).is_none()) {
            let from: Origin = record(vol, &line.id, Kind::Origin)?;
            if offers(line, &from) {
                self.offered.insert(line.id.clone());
            }
            let mut car: Car = record(vol, &line.id, Kind::Car)?;
            bare(&mut car);
            let tex: TexSet = record(vol, &line.id, Kind::TexSet)?;
            let set = car.engine_sound.as_ref().map(|s| self.sound_of(&s.part)).transpose()?;
            let parts = car_parts(&car, &tex, set)?;
            self.by_hash.entry(hash(&parts)).or_default().push(line.id.clone());
            self.theirs.insert(line.id.clone(), parts);
        }
        Ok(())
    }

    fn sound_of(&mut self, id: &str) -> Result<Sha, Error> {
        if let Some(h) = self.sounds.get(id) {
            return Ok(*h);
        }
        let h = sound_hash(self.stock.vol, id)?;
        self.sounds.insert(id.to_string(), h);
        Ok(h)
    }

    /// The record a sound set with stock ID `id` and banks of hash `h` is: the installed one when that is the same,
    /// else the edition's own.
    pub fn sound(&mut self, id: String, h: Sha) -> Result<(String, Sha), Error> {
        let there = self.sounds.contains_key(&id) || self.stock.vol.find(&key(&id, Kind::EngineSound)).is_some();
        let same = there && self.sound_of(&id)? == h;
        Ok((if same { id } else { self.with.ed.id(&id) }, h))
    }

    /// Compares car `c` and adds it when it is one to add (true); `bare` as in [`Adder::read_cars`].
    pub fn car(
        &mut self,
        c: CarIn,
        bare: &dyn Fn(&mut Car),
        each: &mut dyn FnMut(Item) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        let (ed, stock) = (self.with.ed, self.stock);
        let CarIn { code, mut car, textures, mut origin, sound } = c;
        let own = {
            let facts = car.facts.clone();
            bare(&mut car);
            let parts = car_parts(&car, &textures, sound.as_ref().map(|s| s.1))?;
            car.facts = facts;
            parts
        };
        let stock_id = car.id.clone();
        let mut line = Line {
            code: code.clone(),
            class: Class::New,
            filled: true,
            name: car.description.names.first().map(|(_, n)| n.clone()).unwrap_or_default(),
            maker: None,
            maker_from: "",
            added: false,
        };
        let same = self.by_hash.get(&hash(&own)).filter(|_| !self.with.always);
        if let Some(id) = same.and_then(|v| v.iter().find(|i| **i == stock_id).or_else(|| v.first()).cloned()) {
            self.out.also.entry(id.clone()).or_default().push(code);
            line.class = Class::Same(id);
            self.out.lines.push(line);
            return Ok(false);
        }
        let diff = self.theirs.get(&stock_id).map(|t| differ(t, &own));
        line.added = self.with.always || wanted(self.with.which, diff.as_deref(), self.offered.contains(&stock_id));
        let id = ed.id(&stock_id);
        let twin = stock.catalog.cars.iter().find(|c| c.id == stock_id);
        (line.maker, line.maker_from) = match (self.decided.maker_of(&id), car.description.maker.take()) {
            (Some(m), _) => (Some(m.to_string()), "decided"),
            (None, Some(m)) => (Some(m), "row or name"),
            (None, None) => match twin {
                Some(c) if c.description.maker.is_some() => (c.description.maker.clone(), "stock car"),
                _ => (None, "none"),
            },
        };
        let (added, maker) = (line.added, line.maker.clone());
        let looks = diff.as_ref().is_some_and(|d| *d == ["spec"]);
        line.class = diff.map_or(Class::New, Class::Changed);
        self.out.lines.push(line);
        if !added {
            return Ok(false);
        }
        car.id = id.clone();
        car.description.maker = maker;
        car.description.label = Some(ed.label.clone());
        car.engine_sound = sound.map(|s| SoundRef { part: s.0, file: 0 });
        car.tuning = (self.with.tune)(&car);
        origin.parts = own;
        let mut step = self.step();
        if looks {
            step.settings.push((SAME_LOOK.to_string(), stock_id.clone()));
        }
        origin.made_by = vec![step];
        origin.made_by.extend(self.decided.step(&id));
        self.inputs.extend(origin.inputs.iter().map(|i| i.name.clone()));
        each(Item::Records(
            format!("cars/{id}.ovf"),
            vec![enc(&car, Kind::Car, &id)?, enc(&textures, Kind::TexSet, &id)?, enc(&origin, Kind::Origin, &id)?],
        ))?;
        let s = &car.spec;
        let disc = origin.found_on.first().map(|f| f.disc.split('#').next().unwrap_or_default().to_string());
        self.cars_added.push(CarLine {
            id,
            power_w: s.engine.rated.power_w,
            torque_nm: s.engine.rated.torque_nm,
            mass_kg: s.body.mass_kg,
            length_m: s.body.length_m,
            displacement_cc: s.engine.rated.displacement_cc,
            layout: s.drivetrain.layout,
            source: SourceFacts {
                edition_of: twin.map(|_| stock_id),
                region: disc.and_then(|d| Region::of_serial(&d)),
            },
            description: car.description,
        });
        Ok(true)
    }

    fn installed_course(&mut self, id: &str) -> Result<Vec<Part>, Error> {
        if let Some(p) = self.courses.get(id) {
            return Ok(p.clone());
        }
        let parts = course_parts(&CourseRecords::read(self.stock.vol, id)?)?;
        self.courses.insert(id.to_string(), parts.clone());
        Ok(parts)
    }

    /// A course known to be installed course `id` without its records being made (the same source files).
    pub fn same_course(&mut self, code: &str, id: &str) {
        self.out.courses.push(CourseFound {
            code: code.to_string(),
            name: self.stock.catalog.courses.iter().find(|c| c.id == id).map(name_of).unwrap_or_default(),
            class: Class::Same(id.to_string()),
            added: false,
        });
    }

    /// Compares course `c` and adds it when no course of the game's own is the same (true).
    pub fn course(&mut self, c: CourseIn, each: &mut dyn FnMut(Item) -> Result<(), Error>) -> Result<bool, Error> {
        let (ed, stock) = (self.with.ed, self.stock);
        let CourseIn { code, mut records, mut origin, mut line, offered } = c;
        let own = course_parts(&records)?;
        let stock_id = line.id.clone();
        let twin = stock.catalog.courses.iter().find(|c| c.id == stock_id);
        let mut found = CourseFound { code, name: name_of(&line), class: Class::New, added: false };
        // its own ID first; then every course of the game of its length (the same course has the same)
        let bits = |l: &CourseLine| l.length_m.map(f64::to_bits);
        let near = stock
            .catalog
            .courses
            .iter()
            .filter(|l| tag_of(&l.id).is_none() && l.id != stock_id && bits(l) == bits(&line));
        for id in twin.into_iter().chain(near).map(|l| l.id.clone()) {
            let theirs = self.installed_course(&id)?;
            let diff = differ(&theirs, &own);
            // (a mod folder's course is what its player changed, though the parts compared here leave out a
            // name or a sky fill color)
            if diff.is_empty() && !self.with.always {
                found.class = Class::Same(id);
                self.out.courses.push(found);
                return Ok(false);
            }
            if id == stock_id {
                found.class = Class::Changed(diff);
            }
        }
        let id = ed.id(&stock_id);
        records.rename(&id);
        let mut recs = vec![
            enc(&records.course, Kind::Course, &id)?,
            enc(&records.physics, Kind::Physics, &id)?,
            enc(&records.textures, Kind::TexSet, &id)?,
        ];
        if let Some(m) = &records.map {
            recs.push(enc(m, Kind::Ui2d, &id)?);
        }
        if let Some(k) = &records.classic {
            recs.push(enc(k, Kind::Gt2Classic, &id)?);
        }
        for s in &mut origin.made_by {
            if s.tool == self.with.step.tool {
                *s = self.step();
                if twin.is_none() && offered == Some(false) {
                    self.out.not_offered.insert(id.clone());
                    s.settings.push((NOT_OFFERED.to_string(), "arcade".to_string()));
                }
            }
        }
        origin.parts = own;
        match self.with.line.map(|l| l(&records.physics)) {
            Some(Ok(l)) => {
                recs.push(enc(&l, Kind::RaceLines, &id)?);
                origin.made_by.push(l.step());
            }
            Some(Err(e)) => self.out.notes.push(format!("course {id}: no racing lines: {e}")),
            None => {}
        }
        recs.push(enc(&origin, Kind::Origin, &id)?);
        for (k, c) in records.cells.iter().enumerate() {
            let (i, kind, _, d) = enc(c, Kind::Cell, &id)?;
            recs.push((i, kind, k as u32, d));
        }
        each(Item::Records(format!("courses/{id}.ovf"), recs))?;
        self.inputs.extend(origin.inputs.iter().map(|i| i.name.clone()));
        line.id = id;
        line.source.edition_of = twin.map(|_| stock_id);
        if let Some(t) = twin {
            // (what the installer's file says of the course of this code holds for this one too: the disc does not
            // say it)
            line.layout = line.layout.or(t.layout);
        }
        self.courses_added.push(line);
        found.added = true;
        self.out.courses.push(found);
        Ok(true)
    }

    /// The engine sound sets `used` that the set brings (GT3's and GT4's, named by [`engine_sound::bank_name`]) and
    /// then every disc part that holds a source file of what was added, to `each`.
    pub fn files(
        &mut self,
        sounds: &Banks,
        (disc, part_of): (&str, &BTreeMap<String, String>),
        part_id: fn(&str, &str) -> String,
        contents: &dyn Fn(&str) -> Option<Vec<u8>>,
        each: &mut dyn FnMut(Item) -> Result<(), Error>,
    ) -> Result<(), Error> {
        for n in &sounds.used {
            self.inputs.extend(sounds.files.get(n).into_iter().flatten().map(|b| b.1.clone()));
        }
        // each part's files in order: what the sound records number their banks by
        let mut by_part: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for f in &self.inputs {
            let p = part_of.get(f).ok_or_else(|| Error(format!("{f}: not in this image")))?;
            by_part.entry(p.clone()).or_default().push(f.clone());
        }
        if !sounds.used.is_empty() {
            let (own, notes) = engine_sound::sets(&by_part, &|p| part_id(disc, p), contents, sounds.prefix);
            self.out.notes.extend(notes);
            self.sounds(own, disc, each)?;
        }
        for (p, names) in by_part {
            each(Item::Part(part_id(disc, &p), p, names))?;
        }
        Ok(())
    }

    /// The engine sound sets the set brings (with the files each is from), as its sound file, to `each`.
    pub fn sounds(
        &mut self,
        sets: Vec<(EngineSound, Vec<String>)>,
        disc: &str,
        each: &mut dyn FnMut(Item) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut recs = Vec::new();
        for (mut e, from) in sets {
            let id = self.with.ed.id(&e.id);
            let o = Origin {
                made_by: vec![self.step()],
                inputs: from.into_iter().map(|name| Input { name, sha: None }).collect(),
                parts: Vec::new(),
                found_on: vec![Found { disc: disc.to_string(), code: std::mem::replace(&mut e.id, id.clone()) }],
            };
            recs.push(enc(&e, Kind::EngineSound, &id)?);
            recs.push(enc(&o, Kind::Origin, &id)?);
            self.out.sets += 1;
        }
        each(Item::Records(self.with.ed.sound_file(), recs))
    }

    /// What was found, with the catalog of the install and the set together.
    pub fn finish(mut self) -> Outcome {
        let ed = self.with.ed;
        let mut c = self.stock.catalog.clone();
        c.cars.retain(|l| !ed.holds(&l.id));
        c.courses.retain(|l| !ed.holds(&l.id));
        let added: BTreeSet<String> = self.courses_added.iter().map(|l| l.id.clone()).collect();
        for l in &mut self.courses_added {
            // the course it reverses: the set's own when it brings one
            let of = l.reverse_of.take();
            l.reverse_of = of.map(|r| if added.contains(&ed.id(&r)) { ed.id(&r) } else { r });
        }
        c.cars.append(&mut self.cars_added);
        c.courses.append(&mut self.courses_added);
        c.cars.sort_by(|a, b| a.id.cmp(&b.id));
        c.courses.sort_by(|a, b| a.id.cmp(&b.id));
        self.out.catalog = c;
        self.out
    }
}

/// A course's US English name, else its first.
fn name_of(l: &CourseLine) -> String {
    let us = l.names.iter().find(|(l, _)| l == "en-US").or_else(|| l.names.first());
    us.map(|(_, n)| n.clone()).unwrap_or_default()
}

/// The engine sound banks on a GT3 or GT4 disc by set, what each set is ([`Adder::sound`]), and the sets of their own
/// that added cars use.
pub struct Banks {
    prefix: &'static str,
    files: BTreeMap<u32, Vec<(BankRole, String)>>,
    made: BTreeMap<u32, Option<(String, Sha)>>,
    pub used: BTreeSet<u32>,
}

impl Banks {
    /// The banks among the disc's files `names`.
    pub fn new<'n>(prefix: &'static str, names: impl Iterator<Item = &'n String>) -> Banks {
        let mut files: BTreeMap<u32, Vec<(BankRole, String)>> = BTreeMap::new();
        for n in names {
            if let Some((set, role)) = engine_sound::bank_name(n) {
                files.entry(set).or_default().push((role, n.clone()));
            }
        }
        Banks { prefix, files, made: BTreeMap::new(), used: BTreeSet::new() }
    }

    /// Set `n`'s record and the hash of its banks (None: the disc has no engine bank for it); `read` gives a file as it
    /// is stored.
    pub fn set(
        &mut self,
        n: u32,
        add: &mut Adder,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<Option<(String, Sha)>, Error> {
        if let Some(s) = self.made.get(&n) {
            return Ok(s.clone());
        }
        let files = self.files.get(&n).map(Vec::as_slice).unwrap_or_default();
        let s = if files.iter().any(|b| b.0 == BankRole::Engine) {
            let mut h = Vec::new();
            for (role, f) in files {
                h.push((*role, sha256(&read(f).ok_or_else(|| Error(format!("{f}: unreadable")))?)));
            }
            Some(add.sound(engine_sound::id(self.prefix, n), banks_hash(h))?)
        } else {
            None
        };
        self.made.insert(n, s.clone());
        Ok(s)
    }
}

/// One course of the set, for the installer's report.
pub struct CourseFound {
    pub code: String,
    pub name: String,
    pub class: Class,
    pub added: bool,
}

/// `f`'s result; a panic in it (a file that is not laid out as a reader expects) is an error like any other, so one
/// damaged piece of a disc costs that piece alone.
pub fn guard<T>(f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|e| {
        let text = e.downcast_ref::<String>().map(String::as_str).or(e.downcast_ref::<&str>().copied());
        Err(Error(format!("not laid out as expected ({})", text.unwrap_or("no reason given"))))
    })
}

/// [`guard`], the error naming `what`.
pub fn piece<T>(what: &str, f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    guard(f).map_err(|e| Error(format!("{what}: {}", e.0)))
}

/// The source files of a volume by name: the SHA-256 of each as it is stored, for the disc `disc` (part IDs
/// `part_id(disc, ...)`).
pub fn sources(vol: &Volume, parts: &str) -> BTreeMap<String, Sha> {
    let mut out = BTreeMap::new();
    let Ok(dir) = std::fs::read_dir(vol.dir.join("discs")) else { return out };
    for f in dir.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".ovf").filter(|n| n.starts_with(parts)) else { continue };
        let Ok(o) = record::<Origin>(vol, id, Kind::Origin) else { continue };
        for (k, i) in o.inputs.into_iter().enumerate() {
            if let Some(r) = vol.find(&Key { sub: k as u32, ..key(id, Kind::Source) }) {
                out.insert(i.name, r.sha_unpacked);
            }
        }
    }
    out
}

/// Whether the files in `now` (name, bytes as stored) are the installed ones.
pub fn same_sources(had: &BTreeMap<String, Sha>, now: &[(String, Vec<u8>)]) -> bool {
    !now.is_empty() && now.iter().all(|(n, b)| had.get(n).is_some_and(|h| *h == sha256(b)))
}

#[cfg(test)]
mod tests;
