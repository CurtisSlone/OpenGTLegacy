//! Arcade Mode (the Race Card, with
//! the pickers as the Garage page looks). One card holds the whole race: a mode row, a COURSE card, a
//! CAR card, the setting chips and START RACE. A on a card opens its picker over the card (title tabs, a sort, two-line
//! rows, the highlighted item large with its facts and, for a car, its power graph); A on START RACE shows the
//! starting grid; GO drives through Loading and Race, and the drive comes back here.
//! `menu::arcade` draws it from a [`Shot`].
//!
//! G6: Single Race, Time Trial and Rally drive (Split Screen is shown, marked NOT YET, with a note). **Rally**
//! (in Free Run's place) is GT2's Arcade Rally: the time trial on the dirt courses, one car against
//! the clock with the ghost. The dirt and snow courses ([`CoursePick::rally`]) are listed under Rally only, and
//! Rally lists only them; the card keeps a course for each ([`Arcade::set_mode`]). The chips: the physics (Classic
//! or Modern, the pause menu's switch), a Single Race's laps (GT2's Arcade laps, 1 to 99) and its rivals' level
//! (Easy, Normal, Difficult: the event row), and in a Time Trial and a Rally the ghost (Off or Best lap; GHOST): a
//! Single Race has no Ghost chip. A Single Race's starting grid shows the five rivals the game picked on the card's
//! field seed (Y: another): as GT2's Arcade does, or cars of every title as fast as those.
//!
//! **The course list** ([`left_out`]): every installed course but a title's license courses and its test course,
//! and of GT2's own courses only those GT2's Arcade offers (its own lists, which
//! the GT2 install reads from the disc). The rule reads the catalog's own facts.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub use catalog::courses::{NO_FINISH, left_out};
use engine_core::units::disc_ps_w;
use input::{Dir, MenuAction};
use input::prompt::{CIRCLE, CROSS, L1_R1, START, TRIANGLE};
use menu::arcade::{
    CardItem, Chip, GridRow, GridShot, Icon, Item, LIST_ROWS, ModeTile, PickerShot, PowerCurve, Shot,
    Spot, Tab,
};
use menu::garage::{Units, layout_word, mass_text, power_text};
use ovol::io::Ovol;
use ovol::models::records::catalog::{CourseLayout, edition_tag};
use ovol::models::records::course::Ground;
use ovol::models::records::spec::Layout as DriveLayout;

/// One car: content ID, title (`gt1` .. `gt4`), name, maker (maker id and name) and the catalog's facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pick {
    pub id: String,
    pub title: String,
    pub label: String,
    pub maker: String,
    pub maker_name: String,
    pub year: Option<u16>,
    pub layout: Option<DriveLayout>,
    pub power_w: Option<f64>,
    pub torque_nm: Option<f64>,
    pub mass_kg: Option<f64>,
    /// The edition it belongs to and the label shown with it (`aspec`, `A-Spec`); None: the game's own car.
    pub edition: Option<(String, String)>,
}

/// One course: content ID, title, name, length (meters) and the catalog's layout, direction and ground.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoursePick {
    pub id: String,
    pub title: String,
    pub label: String,
    pub length_m: Option<f64>,
    pub layout: Option<CourseLayout>,
    /// The course this one runs in reverse.
    pub reverse_of: Option<String>,
    /// The main ground as a word (`Tarmac`, `Dirt`, `Snow`; None: not known).
    pub surface: Option<&'static str>,
    /// A dirt or snow course: Rally's, and no other mode's ([`Lists::rally`]; a GT2 course by GT2's own dirt list).
    pub rally: bool,
    /// The mod it belongs to, as its label shows it (`A-Spec`); None: the game's own course.
    pub edition: Option<String>,
}

/// The modes of the mode row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    SingleRace,
    TimeTrial,
    Rally,
    SplitScreen,
}

const MODES: [Mode; 4] = [Mode::SingleRace, Mode::TimeTrial, Mode::Rally, Mode::SplitScreen];

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Mode::SingleRace => "Single Race",
            Mode::TimeTrial => "Time Trial",
            Mode::Rally => "Rally",
            Mode::SplitScreen => "Split Screen",
        }
    }

    fn sub(self) -> [&'static str; 2] {
        match self {
            Mode::SingleRace => ["You and rivals", "laps, a result"],
            Mode::TimeTrial => ["Beat your best lap", "and your ghost"],
            Mode::Rally => ["Dirt and snow", "beat your ghost"],
            Mode::SplitScreen => ["2 to 4 players", "on one screen"],
        }
    }

    fn icon(self) -> Icon {
        match self {
            Mode::SingleRace => Icon::Flag,
            Mode::TimeTrial => Icon::Watch,
            Mode::Rally => Icon::Road,
            Mode::SplitScreen => Icon::Players,
        }
    }

    /// One car against the clock, with the ghost (GT2 builds both as its time trial).
    fn timed(self) -> bool {
        matches!(self, Mode::TimeTrial | Mode::Rally)
    }

    fn word(self) -> &'static str {
        match self {
            Mode::SingleRace => "single",
            Mode::TimeTrial => "time",
            Mode::Rally => "rally",
            Mode::SplitScreen => "split",
        }
    }
}

/// The card's chips: the physics, then laps and rivals (each live in the modes that use it), and the ghost's number
/// (a Time Trial and a Rally have it, the others do not).
const GHOST_CHIP: usize = 3;

/// What a picker picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Course,
    Car,
}

/// A picker's sort orders.
const COURSE_SORTS: [&str; 3] = ["Title order", "Name", "Length"];
const CAR_SORTS: [&str; 6] = ["Title order", "Name", "Maker", "Power", "Weight", "Year"];
/// A picker's tabs (`garage` only for cars).
const TITLES: [&str; 4] = ["gt1", "gt2", "gt3", "gt4"];

/// A picker open over the card.
#[derive(Clone, Debug, PartialEq)]
pub struct Picker {
    pub kind: PickKind,
    /// The tab: courses 0 ALL, 1.. GT1..GT4; cars 0 GARAGE, 1 ALL, 2.. GT1..GT4.
    pub tab: usize,
    pub sort: usize,
    /// The sort chip has the focus (else the rows).
    pub on_sort: bool,
    /// The highlighted item (an index into `shown`) and the first on screen.
    pub sel: usize,
    pub top: usize,
    /// The items shown: indices into the courses or cars (in the garage tab: into `home`).
    pub shown: Vec<usize>,
}

/// A race set up on the card (by content ID, so it survives the lists being read again).
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub mode: Mode,
    pub course: Option<String>,
    pub car: Option<String>,
    /// The garage car (its garage index) when the car came from the GARAGE tab.
    pub owned: Option<usize>,
}

/// Arcade Mode: the lists (read once) and the card.
#[derive(Clone)]
pub struct Arcade {
    pub cars: Vec<Pick>,
    pub courses: Vec<CoursePick>,
    /// The Home Garage: the player's cars (garage index, content ID), the current car first; set by the game
    /// whenever the garage changes.
    pub home: Vec<(usize, String)>,
    /// Each garage car as it is owned (its look and figures), by garage index (left out of the dump, as the colors were before it).
    pub looks: Vec<menu::arcade::Look>,
    /// Power, weight and length units (the Controls setting; set by the game).
    pub units: Units,
    /// The name of the physics the drives run ([`physics::PhysicsChoice::name`]; set by the game from the session).
    pub physics: &'static str,
    /// What the Ghost chip shows (GHOST; set by the game, which owns the setting). Left out of the dump: the
    /// state is the same with the ghost on or off.
    pub ghost: crate::ghost::GhostShow,
    pub mode: Mode,
    /// The card's course and car (indices into the lists) and the garage car when it came from the garage.
    pub course: Option<usize>,
    pub car: Option<usize>,
    pub owned: Option<usize>,
    /// The course the other kind of mode goes back to: a rally course while the card has a road course, else a road
    /// course ([`Arcade::set_mode`]).
    pub other: Option<usize>,
    pub spot: Spot,
    pub picker: Option<Picker>,
    /// The starting grid is shown.
    pub grid: bool,
    /// START RACE goes to the page before the race ([`crate::prerace`]) and not to the starting grid (set by the game from
    /// the session; left out of the dump).
    pub page: bool,
    /// Why the last choice did not go on; cleared by the next action.
    pub note: Option<String>,
    /// The last race driven from here (Y loads it again).
    pub last: Option<Setup>,
    /// When the car the view shows last changed (game seconds).
    pub since: f64,
    /// G6: Single Race's laps (GT2's Arcade laps option: 1 to 99, 2 at first), its level (the event row) and the
    /// field seed the rivals are picked on (a new one after every Single Race, and on Y at the starting grid).
    pub laps: u8,
    pub level: crate::race::Level,
    pub seed: u32,
    /// The rivals the starting grid shows (content ID, name), front of the grid first; set by the game when the
    /// grid opens.
    pub rivals: Vec<(String, String)>,
    /// The level says how quick they are ([`crate::difficulty`]); in a recording from before it did not.
    pub by_level: bool,
    /// Split screen's lobby while it is open, and the rules it had last.
    pub lobby: Option<crate::lobby::Lobby>,
    pub split: Option<crate::split::Rules>,
}

/// The courses the installer makes of a disc's own, which recordings from before them do not
/// have in their lists ([`Controls::own_courses`](crate::pad::Controls::own_courses)).
pub const OWN_COURSES: [&str; 1] = ["gt1-special-stage-city"];

/// Whether the Arcade of a session with controls `c` can list course `id`: [`OWN_COURSES`] and [`NO_FINISH`], by the session's
/// own rules or its recording's. A mod's copy of a course goes as the course.
pub fn offers(id: &str, c: &crate::pad::Controls) -> bool {
    let id = id.split('~').next().unwrap_or(id);
    (c.own_courses || !OWN_COURSES.contains(&id)) && (c.generation < 5 || !NO_FINISH.contains(&id))
}

/// The first field seed of a session (the next ones follow GT2's own generator).
pub const FIRST_SEED: u32 = 0x75AA;

impl std::fmt::Debug for Arcade {
    /// The card and where the focus is (the lists are the catalog's: their sizes only).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Arcade {{ mode: {:?}, course: {:?}, car: {:?}, owned: {:?}, spot: {:?}, grid: {}, cars: {}, courses: {}",
            self.mode,
            self.course_pick().map(|c| c.id.as_str()),
            self.car_pick().map(|c| c.id.as_str()),
            self.owned,
            self.spot,
            self.grid,
            self.cars.len(),
            self.courses.len()
        )?;
        if let Some(p) = &self.picker {
            write!(
                f,
                ", picker: {:?} tab {} sort {} on sort {} sel {} of {}",
                p.kind,
                p.tab,
                p.sort,
                p.on_sort,
                p.sel,
                p.shown.len()
            )?;
        }
        if let Some(l) = &self.last {
            write!(f, ", last: {:?} {:?}", l.course, l.car)?;
        }
        // G6: the race settings
        write!(
            f,
            ", laps: {}, level: {:?}, seed: {:#x}",
            self.laps, self.level, self.seed
        )?;
        if !self.rivals.is_empty() {
            let ids: Vec<&str> = self.rivals.iter().map(|r| r.0.as_str()).collect();
            write!(f, ", rivals: {ids:?}")?;
        }
        if let Some(l) = &self.lobby {
            write!(f, ", lobby: {l:?}")?;
        }
        match &self.note {
            Some(n) => write!(f, ", note: {:?} }}", input::prompt::dumped(n)),
            None => write!(f, " }}"),
        }
    }
}

/// What an action did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Stay on the page.
    Stay,
    /// Out of the page to the side menu (B on the card, Left from its left edge).
    Leave,
    /// Drive car `car` on course `course` (content IDs); `owned`: the garage car picked (its set-up drives).
    Drive {
        car: String,
        course: String,
        owned: Option<usize>,
        /// G6: a Single Race (laps, level, seed), a time trial or a rally.
        mode: crate::race::RaceMode,
    },
    /// G6: open the starting grid of the card's Single Race: the game picks its rivals ([`Arcade::show_grid`]).
    Grid,
    /// The physics chip: switch Classic and Modern (the game owns the session's physics).
    SwitchPhysics,
    /// The Ghost chip: Off and Best lap (the game owns the setting; GHOST).
    SwitchGhost,
    /// Split Screen was chosen: its lobby opens ([`crate::lobby`]); the mode and course the card had.
    Lobby { before: Mode, course: Option<usize> },
    /// The lobby's players are ready: their race.
    Split,
}

/// What the Arcade lists, read from the catalog of the OVol roots (every car file opened): the cars (every car not
/// marked "not in game" and [`offered`]; GT2's only when GT2's car database has it) and every installed course (the
/// Arcade leaves some out: [`left_out`]). Read once a session, on a worker from the menu's first tick
/// ([`crate::Game`]); the page joins it when it opens, so what it shows is the same whenever the read finished.
#[derive(Clone, Debug, Default)]
pub struct Lists {
    pub cars: Vec<Pick>,
    pub courses: Vec<catalog::courses::Entry>,
    /// The courses GT2's own Arcade offers, in its order, and whether each is in its dirt list (the GT2 install reads
    /// them from the disc; empty: no GT2, or an install from before it did, then every GT2 course is listed).
    pub gt2_arcade: Vec<(String, bool)>,
    /// The dirt and snow courses that are not GT2's ([`rally_ground`]).
    pub rally: BTreeSet<String>,
    /// The rally courses run on snow (their physics record's flag).
    pub snow: BTreeSet<String>,
    /// The labels of the mods' courses, by content ID.
    pub labels: BTreeMap<String, String>,
}

/// The label edition course `id` was installed with (else its tag), and whether it is a new one that its own game's Arcade
/// Mode does not offer; None: the game's own course.
fn course_label(id: &str, o: &Ovol) -> Option<(String, bool)> {
    use ovol::models::container::{key::Key, kind::Kind};
    use ovol::models::records::catalog::{NOT_OFFERED, SETTING_LABEL};
    let tag = edition_tag(id)?;
    let key = Key { id: id.into(), kind: Kind::Origin.tag(), sub: 0 };
    let from = o.read_record::<ovol::models::records::origin::Origin>(&key).and_then(Result::ok);
    let said = |key: &str| from.iter().flat_map(|f| &f.made_by).flat_map(|s| &s.settings).find(|(k, _)| k == key);
    let label = said(SETTING_LABEL).map(|(_, v)| v.clone());
    Some((label.unwrap_or_else(|| tag.to_string()), said(NOT_OFFERED).is_some()))
}

/// Whether installed course `e` (not one of `gt2_arcade`: GT2's own dirt list says) is a rally course: GT2's dirt course flag on
/// its physics record ([`course::present::record_dirt`]: more loose road than paved, by area), the flag the race
/// itself runs with. The catalog's main ground alone is not enough: it names the ground with the most area, and
/// GT3's Smokey Mountain has more grass than dirt. It does save reading the paved courses. `Some(snow)`: a rally
/// course, and whether its loose ground is snow.
/// A GT2 mod's course is one by the dirt flag of its own block, GT2's own for the course.
fn rally_ground(e: &catalog::courses::Entry, o: &Ovol, gt2_arcade: &[(String, bool)]) -> Option<bool> {
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    if e.volume.dir() == "gt2" && edition_tag(&e.line.id).is_some() {
        let stem = e.line.id.strip_prefix("gt2-")?;
        return profile_classic::load::read_course_block(o, stem).ok().filter(|b| b.dirt).map(|_| false);
    }
    if (e.volume.dir() == "gt2" && !gt2_arcade.is_empty()) || e.line.surface == Some(Ground::Tarmac) {
        return None;
    }
    let key = Key {
        id: e.line.id.clone(),
        kind: Kind::Physics.tag(),
        sub: 0,
    };
    o.read_record::<ovol::models::records::course::Physics>(&key)
        .and_then(|p| p.ok())
        .filter(course::present::record_dirt)
        .map(|p| p.snow)
}

/// Whether the Arcade offers a car of the catalog (its content ID and catalog mass), so that every car it lists
/// starts a free drive:
/// * not a GT1 arcade body: an arcade body copies a CAR.DAT body (its `variant_of`, listed on its own) and is offered
///   through that body, as the earlier port does and as the presenter refuses it ([`vehicle::gt1::is_arcade_body`]);
/// * a GT1, GT3 or GT4 car only with a mass of its own: the presenter refuses a record with none (GT1's race bodies,
///   offered through the road car's racing modification, and its bodies with no SPEC row; GT3's and GT4's blank
///   records). The catalog's mass is the record's `spec.body.mass_kg`.
pub fn offered(id: &str, mass_kg: Option<f64>) -> bool {
    let presented = ["gt1-", "gt3-", "gt4-"].iter().any(|p| id.starts_with(p));
    !vehicle::gt1::is_arcade_body(id) && (!presented || mass_kg.is_some())
}

impl Lists {
    pub fn read(roots: &[PathBuf]) -> Lists {
        let opened: Vec<(PathBuf, std::sync::Arc<Ovol>)> = roots
            .iter()
            .filter_map(|r| Ovol::shared(r).ok().map(|o| (r.clone(), o)))
            .collect();
        let croots: Vec<catalog::Root<'_>> = opened.iter().map(|(p, o)| catalog::Root { path: p, ovol: o }).collect();
        let gt2 = opened.iter().find_map(|(_, o)| Some((o, profile_classic::load::ClassicData::read(o).ok()?)));
        let gt2_rows = gt2.as_ref().map(|(_, d)| rows_of(d)).unwrap_or_default();
        let gt2_arcade: Vec<(String, bool)> = gt2
            .iter()
            .flat_map(|(_, d)| d.arcade_courses.iter().map(|c| (c.id.clone(), c.dirt)))
            .collect();
        let inst = catalog::cars::Installed::read_with_editions(&croots);
        // (an edition's cars by its own rows, and which of them are no different from the game's)
        let mut editions: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
        let mut twins: BTreeSet<String> = BTreeSet::new();
        for tag in editions_of(&inst) {
            let read = gt2.as_ref().and_then(|(o, d)| Some((*o, d, d.edition(o, &tag).ok()?)));
            let Some((o, game, own)) = read else { continue };
            let cars = inst.cars.iter().filter(|c| edition_tag(&c.id) == Some(&tag));
            twins.extend(cars.filter(|c| same_car(o, game, &own, &c.id)).map(|c| c.id.clone()));
            editions.insert(tag, rows_of(&own));
        }
        let cars: Vec<Pick> = inst
            .cars
            .iter()
            .filter(|e| !e.not_in_game)
            .filter(|e| offered(&e.id, e.mass_kg) && !twins.contains(&e.id))
            .filter(|e| match e.id.strip_prefix("gt2-") {
                Some(code) => {
                    let (code, rows) = match code.split_once('~') {
                        Some((code, tag)) => (code, editions.get(tag)),
                        None => (code, Some(&gt2_rows)),
                    };
                    cardb::ids::CarId::from_code(code)
                        .is_some_and(|c| rows.is_some_and(|r| r.contains(&c.0)))
                }
                None => true,
            })
            .map(|e| {
                let maker = e.description.maker.clone().unwrap_or_default();
                Pick {
                    id: e.id.clone(),
                    title: e.title.clone(),
                    label: catalog::cars::Installed::car_label(e),
                    maker_name: if maker.is_empty() {
                        "Other".into()
                    } else {
                        inst.maker_name(&maker)
                    },
                    maker,
                    year: e.description.year,
                    layout: e.layout,
                    power_w: e.power_w,
                    torque_nm: e.torque_nm,
                    mass_kg: e.mass_kg,
                    edition: edition_tag(&e.id).map(|t| {
                        let label = e.description.label.clone().unwrap_or_else(|| t.to_string());
                        (t.to_string(), label)
                    }),
                }
            })
            .collect();
        let (courses, _) = catalog::courses::courses(&croots);
        let (mut rally, mut snow) = (BTreeSet::new(), BTreeSet::new());
        for e in &courses {
            if let Some(s) = opened.get(e.root).and_then(|(_, o)| rally_ground(e, o, &gt2_arcade)) {
                rally.insert(e.line.id.clone());
                if s {
                    snow.insert(e.line.id.clone());
                }
            }
        }
        let label = |e: &catalog::courses::Entry| {
            let (_, o) = opened.get(e.root)?;
            Some((e.line.id.clone(), course_label(&e.line.id, o)?))
        };
        let said: Vec<(String, (String, bool))> = courses.iter().filter_map(label).collect();
        let courses = courses.into_iter().filter(|e| !said.iter().any(|(id, (_, not))| *not && *id == e.line.id)).collect();
        let labels = said.into_iter().map(|(id, (label, _))| (id, label)).collect();
        Lists { cars, courses, gt2_arcade, rally, snow, labels }
    }
}

/// The cars with rows in GT2's car data.
fn rows_of(d: &profile_classic::load::ClassicData) -> BTreeSet<u32> {
    d.cars.cars.iter().map(|c| c.id).collect()
}

/// Whether an edition's car looks, sounds and drives as the game's own: its install says the first two
/// ([`SAME_LOOK`](ovol::models::records::catalog::SAME_LOOK)), and the entries a race builds from both discs' rows
/// are the same. What differs is then something no race reads (a part sold for it, a setting without effect), so the
/// Arcade lists the game's alone; by its ID the car is there as before.
pub(crate) fn same_car(
    o: &Ovol,
    game: &profile_classic::load::ClassicData,
    own: &profile_classic::load::ClassicData,
    id: &str,
) -> bool {
    use ovol::models::records::{catalog::SAME_LOOK, origin::Origin};
    use cardb::{build, ids::CarId};
    let kind = ovol::models::container::kind::Kind::Origin.tag();
    let key = ovol::models::container::key::Key { id: id.into(), kind, sub: 0 };
    let Some(Ok(from)) = o.read_record::<Origin>(&key) else { return false };
    let mut set = from.made_by.iter().flat_map(|s| &s.settings);
    let Some((_, stock)) = set.find(|(k, _)| k == SAME_LOOK) else { return false };
    let spec = |d: &profile_classic::load::ClassicData, id: &str| {
        let code = id.strip_prefix("gt2-")?.split('~').next()?;
        let row = build::car_row(&d.cars, CarId::from_code(code)?.0).ok()?;
        let tune = build::stock_setup(&d.cars, row).ok()?;
        Some(build::race_spec(&d.cars, &tune).ok()?.0)
    };
    spec(game, stock).is_some_and(|s| spec(own, id) == Some(s))
}

/// The editions the installed cars belong to, sorted.
fn editions_of(inst: &catalog::cars::Installed) -> Vec<String> {
    let tags: BTreeSet<&str> = inst.cars.iter().filter_map(|c| edition_tag(&c.id)).collect();
    tags.into_iter().map(str::to_string).collect()
}

/// The editions with cars and those with courses installed in `roots`, for [`Session::editions`](crate::Session::editions)
/// and [`Session::course_editions`](crate::Session::course_editions).
pub fn installed_editions(roots: &[PathBuf]) -> [Vec<String>; 2] {
    use ovol::models::records::catalog::{CATALOG_ID, Catalog};
    let key = ovol::models::container::key::Key {
        id: CATALOG_ID.into(),
        kind: ovol::models::container::kind::Kind::Catalog.tag(),
        sub: 0,
    };
    let (mut tags, mut tracks) = (BTreeSet::new(), BTreeSet::new());
    for o in roots.iter().filter_map(|r| Ovol::shared(r).ok()) {
        for (_, c) in o.read_each::<Catalog>(&key) {
            let Ok(c) = c else { continue };
            tags.extend(c.cars.iter().filter_map(|c| edition_tag(&c.id)).map(str::to_string));
            tracks.extend(c.courses.iter().filter_map(|c| edition_tag(&c.id)).map(str::to_string));
        }
    }
    [tags, tracks].map(|t| t.into_iter().collect())
}

/// The key a mod's mark is kept under, from one of its cars' or courses' IDs: the game and the tag (`gt4-niss0034~blue` gives
/// `gt4:blue`). A tag is unique within one game's install only, so two games' mods of one tag are two keys.
pub fn edit_key(car_id: &str) -> Option<String> {
    let tag = edition_tag(car_id)?;
    Some(format!("{}:{tag}", car_id.split('-').next().unwrap_or_default()))
}

/// The mods in `roots` that were made from a folder of the player's: (game and tag as
/// [`edit_key`] gives them, the mark of what it changed, the name it is shown under). The mark is the `edit`
/// setting of its cars' and courses' install step: another edit under the same tag is another mark. A mod from a disc has
/// none and is not listed.
pub fn edition_edits(roots: &[PathBuf]) -> Vec<(String, String, String)> {
    use ovol::models::container::{key::Key, kind::Kind};
    use ovol::models::records::catalog::{CATALOG_ID, Catalog};
    use ovol::models::records::origin::Origin;
    let key = |id: &str, kind: Kind| Key { id: id.into(), kind: kind.tag(), sub: 0 };
    let mut out: BTreeMap<String, (String, String)> = BTreeMap::new();
    for o in roots.iter().filter_map(|r| Ovol::shared(r).ok()) {
        for (_, c) in o.read_each::<Catalog>(&key(CATALOG_ID, Kind::Catalog)) {
            let Ok(c) = c else { continue };
            // (a mod of tracks alone has no car: its courses carry the same step)
            for id in c.cars.iter().map(|c| &c.id).chain(c.courses.iter().map(|c| &c.id)) {
                let Some(mod_key) = edit_key(id).filter(|k| !out.contains_key(k)) else { continue };
                let tag = edition_tag(id).unwrap_or_default();
                let Some(Ok(origin)) = o.read_record::<Origin>(&key(id, Kind::Origin)) else { continue };
                let settings: Vec<(String, String)> = origin.made_by.into_iter().flat_map(|s| s.settings).collect();
                let of = |k: &str| settings.iter().find(|s| s.0 == k).map(|s| s.1.clone());
                if let Some(edit) = of("edit") {
                    out.insert(mod_key, (edit, of("label").unwrap_or_else(|| tag.to_string())));
                }
            }
        }
    }
    out.into_iter().map(|(tag, (edit, label))| (tag, edit, label)).collect()
}

/// A title's word as shown (`gt2` gives `GT2`).
fn title_tag(t: &str) -> String {
    t.to_ascii_uppercase()
}

/// A length as shown: miles (US) or kilometers.
pub fn length_text(m: f64, u: Units) -> String {
    match u {
        Units::Us => format!("{:.2} mi", m / 1609.344),
        Units::Metric => format!("{:.2} km", m / 1000.0),
    }
}

fn layout_name(l: CourseLayout) -> &'static str {
    match l {
        CourseLayout::Circuit => "Circuit",
        CourseLayout::PointToPoint => "Point to point",
        CourseLayout::Oval => "Oval",
        CourseLayout::Test => "Test course",
    }
}

impl Arcade {
    /// The lists of the catalog of `roots` ([`Lists::read`], then [`Arcade::of`]).
    pub fn read(roots: &[PathBuf]) -> Arcade {
        Arcade::of(Lists::read(roots))
    }

    /// The page over lists `l`: the cars as read; the courses the Arcade lists ([`left_out`]) in title order (GT1,
    /// GT2 in GT2's Arcade order, GT3, GT4, then any other volume), then the mods' in the same order.
    pub fn of(l: Lists) -> Arcade {
        let gt2 = &l.gt2_arcade;
        let gt2_ids: BTreeSet<String> = gt2.iter().map(|(id, _)| id.clone()).collect();
        let pick = |e: &catalog::courses::Entry, dirt: Option<bool>| CoursePick {
            id: e.line.id.clone(),
            title: e.volume.dir().to_string(),
            label: e.name(),
            length_m: e.line.length_m,
            layout: e.line.layout,
            reverse_of: e.line.reverse_of.clone(),
            surface: match dirt {
                Some(true) => Some("Dirt"),
                Some(false) => Some("Tarmac"),
                None if l.snow.contains(&e.line.id) => Some("Snow"),
                None if l.rally.contains(&e.line.id) => Some("Dirt"),
                // (the ground with the most area may be a circuit's gravel traps: a course that is no rally one is not dirt)
                None => e.line.surface.filter(|g| *g == Ground::Tarmac).map(|_| "Tarmac"),
            },
            rally: dirt.unwrap_or_else(|| l.rally.contains(&e.line.id)),
            edition: l.labels.get(&e.line.id).cloned(),
        };
        let base = |e: &catalog::courses::Entry| catalog::courses::base_name(&e.line, l.courses.iter().map(|c| &c.line));
        let listed = l.courses.iter().filter(|e| left_out(e, &gt2_ids, base(e).as_deref()).is_none());
        let (added, kept): (Vec<&catalog::courses::Entry>, Vec<_>) =
            listed.partition(|e| edition_tag(&e.line.id).is_some());
        let mut courses = Vec::new();
        for t in TITLES {
            if t == "gt2" && !gt2.is_empty() {
                for (id, dirt) in gt2 {
                    if let Some(e) = kept.iter().find(|e| e.line.id == *id) {
                        courses.push(pick(e, Some(*dirt)));
                    }
                }
            } else {
                courses.extend(kept.iter().filter(|e| e.volume.dir() == t).map(|e| pick(e, None)));
            }
        }
        courses.extend(
            kept.iter()
                .filter(|e| !TITLES.contains(&e.volume.dir()))
                .map(|e| pick(e, None)),
        );
        // (a GT2 mod's road courses say Tarmac as GT2's do)
        courses.extend(added.iter().map(|e| pick(e, (e.volume.dir() == "gt2").then(|| l.rally.contains(&e.line.id)))));
        Arcade::new(l.cars, courses)
    }

    /// The card over these lists: a Single Race on Laguna Seca (GT2's, else the first road course), no car yet. The
    /// first rally course is Smokey Mountain North (GT2's, else the first).
    pub fn new(cars: Vec<Pick>, courses: Vec<CoursePick>) -> Arcade {
        let first = |id: &str, rally: bool| {
            courses
                .iter()
                .position(|c| c.id == id && c.rally == rally)
                .or_else(|| courses.iter().position(|c| c.rally == rally))
        };
        let course = first("gt2-laguna", false);
        let other = first("gt2-no_name_dirt", true);
        Arcade {
            cars,
            courses,
            home: Vec::new(),
            looks: Vec::new(),
            units: Units::Us,
            physics: "Classic",
            ghost: crate::ghost::GhostShow::default(),
            mode: Mode::SingleRace,
            course,
            car: None,
            owned: None,
            other,
            spot: Spot::Start,
            picker: None,
            grid: false,
            note: None,
            last: None,
            since: 0.0,
            laps: 2,
            level: crate::race::Level::Normal,
            seed: FIRST_SEED,
            rivals: Vec::new(),
            by_level: false,
            lobby: None,
            split: None,
            page: false,
        }
    }

    /// The drive mode of the card.
    pub fn race_mode(&self) -> crate::race::RaceMode {
        use crate::race::RaceMode;
        match self.mode {
            Mode::SingleRace => RaceMode::Single {
                laps: self.laps,
                level: self.level,
                seed: self.seed,
            },
            Mode::TimeTrial => RaceMode::TimeTrial,
            Mode::Rally => RaceMode::Rally,
            // (the lobby's own: [`crate::lobby`])
            Mode::SplitScreen => RaceMode::Split(self.split.unwrap_or_default()),
        }
    }

    /// Puts mode `m` on the card. From a road mode to Rally or back the course changes too: each kind keeps its own.
    fn set_mode(&mut self, m: Mode) {
        if (m == Mode::Rally) != (self.mode == Mode::Rally) {
            std::mem::swap(&mut self.course, &mut self.other);
        }
        self.mode = m;
        // (a Single Race has no Ghost chip)
        if let Spot::Chip(k) = self.spot {
            self.spot = Spot::Chip(k.min(self.chip_count() - 1));
        }
    }

    /// Whether the card's mode lists course `k`: the rally courses under Rally, the others under the other modes, every
    /// one in Split Screen.
    pub(crate) fn lists_course(&self, k: usize) -> bool {
        let all = self.mode == Mode::SplitScreen;
        self.courses.get(k).is_some_and(|c| all || c.rally == (self.mode == Mode::Rally))
    }

    /// The card's course and car as content IDs.
    pub fn picked(&self) -> Option<(String, String)> {
        Some((self.course_pick()?.id.clone(), self.car_pick()?.id.clone()))
    }

    /// The starting grid with the rivals the game picked (content ID and name, front of the grid first), or
    /// why there is no race (the note).
    pub fn show_grid(&mut self, rivals: Result<Vec<(String, String)>, String>) {
        match rivals {
            Ok(r) => {
                self.rivals = r;
                self.grid = true;
            }
            Err(e) => {
                self.rivals.clear();
                self.refused(e);
            }
        }
    }

    /// The next field seed (GT2's generator stepped once from the last).
    pub(crate) fn next_seed(&mut self) {
        self.seed = race::field::next_seed(self.seed);
    }

    /// The Home Garage changed: the card takes the current car when it has none yet.
    pub fn set_home(&mut self, home: Vec<(usize, String)>, looks: Vec<menu::arcade::Look>) {
        self.home = home;
        self.looks = looks;
        if self.car.is_none()
            && let Some((k, id)) = self.home.first()
            && let Some(c) = self.cars.iter().position(|c| c.id == *id)
        {
            self.car = Some(c);
            self.owned = Some(*k);
        }
    }

    /// Garage car `k` was sold: the card and the last setup keep the car as any of its model, and their garage
    /// numbers past it move down.
    pub fn car_sold(&mut self, k: usize) {
        let last = self.last.as_mut().map(|l| &mut l.owned);
        for o in std::iter::once(&mut self.owned).chain(last) {
            *o = match *o {
                Some(c) if c == k => None,
                Some(c) if c > k => Some(c - 1),
                c => c,
            };
        }
    }

    pub fn course_pick(&self) -> Option<&CoursePick> {
        self.course.and_then(|k| self.courses.get(k))
    }

    pub fn car_pick(&self) -> Option<&Pick> {
        self.car.and_then(|k| self.cars.get(k))
    }

    /// The car on the card (the old dump's name).
    pub fn car(&self) -> Option<&Pick> {
        self.car_pick()
    }

    /// The race can start: a course, a car and a built mode.
    fn ready(&self) -> Result<(), &'static str> {
        if self.mode == Mode::Rally && !self.courses.iter().any(|c| c.rally) {
            return Err("No rally course is installed: the dirt courses come with GT2, GT3 and GT4.");
        }
        if self.course_pick().is_none() {
            return Err("Choose a course first ([cross] on the COURSE card).");
        }
        if self.car_pick().is_none() {
            return Err("Choose a car first ([cross] on the CAR card).");
        }
        Ok(())
    }

    /// The drive of the card (remembered as the last setup).
    fn drive(&mut self) -> Outcome {
        if let Err(e) = self.ready() {
            self.note = Some(e.into());
            return Outcome::Stay;
        }
        let (Some(course), Some(car)) = (self.course_pick(), self.car_pick()) else {
            return Outcome::Stay;
        };
        let (course, car) = (course.id.clone(), car.id.clone());
        self.last = Some(self.setup());
        self.grid = false;
        let mode = self.race_mode();
        if self.mode == Mode::SingleRace {
            self.next_seed();
            self.rivals.clear();
        }
        Outcome::Drive {
            car,
            course,
            owned: self.owned,
            mode,
        }
    }

    fn setup(&self) -> Setup {
        Setup {
            mode: self.mode,
            course: self.course_pick().map(|c| c.id.clone()),
            car: self.car_pick().map(|c| c.id.clone()),
            owned: self.owned,
        }
    }

    /// Y on the card: the last race's course and car again.
    fn load_last(&mut self) {
        let Some(l) = self.last.clone() else {
            self.note = Some("No race yet this session: the last setup comes after your first drive.".into());
            return;
        };
        self.set_mode(l.mode);
        if let Some(k) = l
            .course
            .as_ref()
            .and_then(|id| self.courses.iter().position(|c| c.id == *id))
            .filter(|k| self.lists_course(*k))
        {
            self.course = Some(k);
        }
        if let Some(k) = l.car.as_ref().and_then(|id| self.cars.iter().position(|c| c.id == *id)) {
            self.car = Some(k);
            self.owned = l.owned;
        }
        self.note = Some("The last setup is on the card.".into());
    }

    /// X on the CAR card: the garage's current car.
    fn current_car(&mut self) {
        match self.home.first() {
            Some((k, id)) => match self.cars.iter().position(|c| c.id == *id) {
                Some(c) => {
                    self.car = Some(c);
                    self.owned = Some(*k);
                }
                None => self.note = Some("Your current car is not one the Arcade offers.".into()),
            },
            None => self.note = Some("No current car: import a GT2 save on the Garage page.".into()),
        }
    }

    // ---- the card

    fn chip_count(&self) -> usize {
        GHOST_CHIP + usize::from(self.mode.timed())
    }

    fn card_move(&mut self, d: Dir) -> Outcome {
        let last_chip = self.chip_count() - 1;
        let to = match (self.spot, d) {
            (Spot::Mode(0), Dir::Left) | (Spot::Course, Dir::Left) | (Spot::Chip(0), Dir::Left) => {
                return Outcome::Leave;
            }
            (Spot::Mode(k), Dir::Left) => Spot::Mode(k - 1),
            (Spot::Mode(k), Dir::Right) => Spot::Mode((k + 1).min(MODES.len() - 1)),
            (Spot::Mode(k), Dir::Down) => {
                if k < 2 {
                    Spot::Course
                } else {
                    Spot::Car
                }
            }
            (Spot::Mode(k), Dir::Up) => Spot::Mode(k),
            (Spot::Course, Dir::Right) => Spot::Car,
            (Spot::Car, Dir::Left) => Spot::Course,
            (Spot::Course | Spot::Car, Dir::Up) => Spot::Mode(MODES.iter().position(|m| *m == self.mode).unwrap_or(0)),
            (Spot::Course, Dir::Down) => Spot::Chip(0),
            (Spot::Car, Dir::Down) => Spot::Start,
            (Spot::Car, Dir::Right) => Spot::Car,
            (Spot::Chip(k), Dir::Left) => Spot::Chip(k - 1),
            (Spot::Chip(k), Dir::Right) => {
                if k >= last_chip {
                    Spot::Start
                } else {
                    Spot::Chip(k + 1)
                }
            }
            (Spot::Chip(_), Dir::Up) => Spot::Course,
            (Spot::Start, Dir::Up) => Spot::Car,
            (Spot::Start, Dir::Left) => Spot::Chip(last_chip),
            (s, _) => s,
        };
        self.spot = to;
        Outcome::Stay
    }

    /// A on a chip: the physics switches; in a Single Race the laps go up by one (99 back to 1, GT2's Arcade laps;
    /// X goes down) and the rivals' level steps Easy, Normal, Difficult; the others say why they are dim.
    fn chip_select(&mut self, k: usize) -> Outcome {
        let single = self.mode == Mode::SingleRace;
        match k {
            0 => return Outcome::SwitchPhysics,
            1 if single && self.one_run() => self.note = Some("This course runs point to point: one run.".into()),
            1 if single => self.laps = self.laps % 99 + 1,
            1 if self.one_run() => self.note = Some("This course runs point to point: one run.".into()),
            1 => {
                self.note = Some(format!(
                    "{} has no lap count: drive laps until you stop (Start, Quit race).",
                    self.mode.label()
                ))
            }
            2 if single => {
                use crate::race::Level;
                self.level = match self.level {
                    Level::Easy => Level::Normal,
                    Level::Normal => Level::Difficult,
                    Level::Difficult => Level::Easy,
                };
                self.rivals.clear();
            }
            2 => {
                self.note = Some(format!(
                    "{} is a drive alone: rivals race in Single Race.",
                    self.mode.label()
                ))
            }
            _ if self.mode.timed() => return Outcome::SwitchGhost,
            _ => {}
        }
        Outcome::Stay
    }

    /// The picked course runs from one end to the other: a Single Race on it is one run, whatever the Laps chip was
    /// set to (kept for the next circuit).
    pub(crate) fn one_run(&self) -> bool {
        self.course_pick()
            .is_some_and(|c| c.layout == Some(CourseLayout::PointToPoint))
    }

    /// The laps a Single Race on the picked course has.
    fn race_laps(&self) -> u8 {
        if self.one_run() { 1 } else { self.laps }
    }

    /// X on the Laps chip of a Single Race: one lap less (1 back to 99).
    fn laps_down(&mut self) {
        if self.one_run() {
            return;
        }
        self.laps = if self.laps <= 1 { 99 } else { self.laps - 1 };
    }

    fn card_apply(&mut self, a: MenuAction) -> Outcome {
        match a {
            MenuAction::Move(d) => self.card_move(d),
            MenuAction::Select => match self.spot {
                Spot::Mode(k) => {
                    let (m, before, course) = (MODES[k.min(MODES.len() - 1)], self.mode, self.course);
                    self.set_mode(m);
                    if m == Mode::SplitScreen { Outcome::Lobby { before, course } } else { Outcome::Stay }
                }
                Spot::Course => {
                    self.open(PickKind::Course);
                    Outcome::Stay
                }
                Spot::Car => {
                    self.open(PickKind::Car);
                    Outcome::Stay
                }
                Spot::Chip(k) => self.chip_select(k),
                Spot::Start if self.page => self.drive(),
                Spot::Start => match self.ready() {
                    // a Single Race's grid shows its rivals: the game picks them
                    Ok(()) if self.mode == Mode::SingleRace => Outcome::Grid,
                    Ok(()) => {
                        self.grid = true;
                        Outcome::Stay
                    }
                    Err(e) => {
                        self.note = Some(e.into());
                        Outcome::Stay
                    }
                },
            },
            // START from anywhere on the card races at once
            MenuAction::Start => self.drive(),
            MenuAction::ButtonY => {
                self.load_last();
                Outcome::Stay
            }
            MenuAction::ButtonX if self.spot == Spot::Car => {
                self.current_car();
                Outcome::Stay
            }
            MenuAction::ButtonX if self.spot == Spot::Chip(1) && self.mode == Mode::SingleRace => {
                self.laps_down();
                Outcome::Stay
            }
            MenuAction::Back => Outcome::Leave,
            _ => Outcome::Stay,
        }
    }

    fn grid_apply(&mut self, a: MenuAction) -> Outcome {
        match a {
            MenuAction::Select | MenuAction::Start => self.drive(),
            MenuAction::Back => {
                self.grid = false;
                Outcome::Stay
            }
            // a new field seed: other rivals
            MenuAction::ButtonY if self.mode == Mode::SingleRace => {
                self.next_seed();
                Outcome::Grid
            }
            MenuAction::ButtonY => {
                self.note = Some(format!("No rivals to reroll: {} is a drive alone.", self.mode.label()));
                Outcome::Stay
            }
            _ => Outcome::Stay,
        }
    }

    // ---- the pickers

    fn tab_count(kind: PickKind) -> usize {
        match kind {
            PickKind::Course => 1 + TITLES.len(),
            PickKind::Car => 2 + TITLES.len(),
        }
    }

    /// The title a tab keeps (None: all; `Some("garage")`: the garage).
    fn tab_title(kind: PickKind, tab: usize) -> Option<&'static str> {
        match (kind, tab) {
            (PickKind::Course, 0) | (PickKind::Car, 1) => None,
            (PickKind::Car, 0) => Some("garage"),
            (PickKind::Course, k) => TITLES.get(k - 1).copied(),
            (PickKind::Car, k) => TITLES.get(k - 2).copied(),
        }
    }

    fn tab_label(kind: PickKind, tab: usize) -> String {
        match Self::tab_title(kind, tab) {
            None => "ALL".into(),
            Some("garage") => "GARAGE".into(),
            Some(t) => title_tag(t),
        }
    }

    /// The items of tab `tab` before the search (indices into the list; the garage tab into `home`).
    fn tab_items(&self, kind: PickKind, tab: usize) -> Vec<usize> {
        let t = Self::tab_title(kind, tab);
        match kind {
            PickKind::Course => (0..self.courses.len())
                .filter(|&k| self.lists_course(k) && t.is_none_or(|t| self.courses[k].title == t))
                .collect(),
            PickKind::Car if t == Some("garage") => (0..self.home.len())
                .filter(|&k| self.cars.iter().any(|c| c.id == self.home[k].1))
                .collect(),
            PickKind::Car => (0..self.cars.len())
                .filter(|&k| t.is_none_or(|t| self.cars[k].title == t))
                .collect(),
        }
    }

    /// The car of a picker item (the garage tab's items are garage entries).
    fn item_car(&self, p: &Picker, item: usize) -> Option<usize> {
        if Self::tab_title(PickKind::Car, p.tab) == Some("garage") {
            let id = &self.home.get(item)?.1;
            self.cars.iter().position(|c| c.id == *id)
        } else {
            Some(item)
        }
    }

    /// The shown items for the picker's tab and sort.
    fn refilter(&mut self) {
        let Some(mut p) = self.picker.take() else {
            return;
        };
        let mut shown: Vec<usize> = self.tab_items(p.kind, p.tab);
        match p.kind {
            PickKind::Course => {
                let c = &self.courses;
                match p.sort {
                    1 => shown.sort_by(|a, b| c[*a].label.to_lowercase().cmp(&c[*b].label.to_lowercase())),
                    2 => shown.sort_by(|a, b| c[*a].length_m.unwrap_or(0.0).total_cmp(&c[*b].length_m.unwrap_or(0.0))),
                    _ => {}
                }
            }
            PickKind::Car => {
                let car = |k: usize| self.item_car(&p, k).and_then(|c| self.cars.get(c));
                // (a garage car's with its parts on)
                let own = |k: usize| self.item_owned(&p, k).and_then(|o| self.looks.get(o));
                let power = |k: usize| own(k).and_then(|l| l.power_w).or(car(k).and_then(|c| c.power_w)).unwrap_or(0.0);
                let mass = |k: usize| own(k).and_then(|l| l.mass_kg).or(car(k).and_then(|c| c.mass_kg)).unwrap_or(0.0);
                match p.sort {
                    1 => shown.sort_by_key(|k| car(*k).map(|c| c.label.to_lowercase())),
                    2 => shown.sort_by_key(|k| car(*k).map(|c| (c.maker_name.to_lowercase(), c.label.to_lowercase()))),
                    // power and weight: the most first
                    3 => shown.sort_by(|a, b| power(*b).total_cmp(&power(*a))),
                    4 => shown.sort_by(|a, b| mass(*b).total_cmp(&mass(*a))),
                    5 => shown.sort_by_key(|k| std::cmp::Reverse(car(*k).and_then(|c| c.year))),
                    _ => {}
                }
            }
        }
        p.shown = shown;
        p.sel = p.sel.min(p.shown.len().saturating_sub(1));
        self.picker = Some(p);
        self.keep_visible();
    }

    /// The first item on screen keeps the highlighted one on screen.
    fn keep_visible(&mut self) {
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        let n = p.shown.len();
        if p.sel < p.top {
            p.top = p.sel;
        } else if p.sel >= p.top + LIST_ROWS {
            p.top = p.sel + 1 - LIST_ROWS;
        }
        p.top = p.top.min(n.saturating_sub(LIST_ROWS));
    }

    /// Opens the picker of `kind` on the card's item (its title's tab for a garage car, else ALL).
    pub(crate) fn open(&mut self, kind: PickKind) {
        let tab = match kind {
            PickKind::Car if self.owned.is_some() => 0,
            PickKind::Car => 1,
            PickKind::Course => 0,
        };
        self.picker = Some(Picker {
            kind,
            tab,
            sort: 0,
            on_sort: false,
            sel: 0,
            top: 0,
            shown: Vec::new(),
        });
        self.refilter();
        // the highlight on the card's item
        let at = match kind {
            PickKind::Course => self.course,
            PickKind::Car if tab == 0 => self.owned.and_then(|o| self.home.iter().position(|(k, _)| *k == o)),
            PickKind::Car => self.car,
        };
        if let (Some(at), Some(p)) = (at, self.picker.as_mut())
            && let Some(i) = p.shown.iter().position(|&k| k == at)
        {
            p.sel = i;
        }
        self.keep_visible();
    }

    /// The picker's highlighted item chosen: on the card, the picker closed.
    fn choose(&mut self) {
        let Some(p) = self.picker.take() else {
            return;
        };
        let Some(&item) = p.shown.get(p.sel) else {
            self.picker = Some(p);
            return;
        };
        match p.kind {
            PickKind::Course => {
                self.course = Some(item);
                self.spot = Spot::Course;
            }
            PickKind::Car => {
                let garage = Self::tab_title(PickKind::Car, p.tab) == Some("garage");
                self.car = self.item_car(&p, item);
                self.owned = if garage {
                    self.home.get(item).map(|(k, _)| *k)
                } else {
                    None
                };
                self.spot = Spot::Car;
            }
        }
    }

    /// The next (`1`) or previous (`-1`) tab with items.
    fn turn_tab(&mut self, dir: i32) {
        let Some(p) = self.picker.as_ref() else {
            return;
        };
        let (kind, n, from) = (p.kind, Self::tab_count(p.kind) as i32, p.tab as i32);
        let mut t = from;
        for _ in 0..n {
            t = (t + dir).rem_euclid(n);
            if !self.tab_items(kind, t as usize).is_empty() {
                break;
            }
        }
        if let Some(p) = self.picker.as_mut() {
            p.tab = t as usize;
            p.sel = 0;
            p.top = 0;
        }
        self.refilter();
    }

    fn sorts(kind: PickKind) -> &'static [&'static str] {
        match kind {
            PickKind::Course => &COURSE_SORTS,
            PickKind::Car => &CAR_SORTS,
        }
    }

    /// The rows: Up / Down move (Up from the first row to the sort chip), LB / RB the title tabs, A chooses, B goes
    /// back to the card. On the sort chip A takes the next order and Down goes back to the rows.
    pub(crate) fn picker_apply(&mut self, a: MenuAction) -> Outcome {
        let Some(p) = self.picker.as_ref() else {
            return Outcome::Stay;
        };
        let (n, on_sort, sel, kind) = (p.shown.len(), p.on_sort, p.sel, p.kind);
        match (on_sort, a) {
            (_, MenuAction::Back) => self.picker = None,
            (_, MenuAction::PagePrev) => self.turn_tab(-1),
            (_, MenuAction::PageNext) => self.turn_tab(1),
            (true, MenuAction::Move(Dir::Down)) if n > 0 => self.set_on_sort(false),
            (true, MenuAction::Select) => {
                if let Some(p) = self.picker.as_mut() {
                    p.sort = (p.sort + 1) % Self::sorts(kind).len();
                    p.sel = 0;
                    p.top = 0;
                }
                self.refilter();
            }
            (false, MenuAction::Move(Dir::Up)) if sel == 0 => self.set_on_sort(true),
            (false, MenuAction::Move(d @ (Dir::Up | Dir::Down))) => {
                let to = match d {
                    Dir::Up => sel - 1,
                    _ => (sel + 1).min(n.saturating_sub(1)),
                };
                if let Some(p) = self.picker.as_mut() {
                    p.sel = to;
                }
                self.keep_visible();
            }
            (false, MenuAction::Select | MenuAction::Start) => self.choose(),
            _ => {}
        }
        Outcome::Stay
    }

    fn set_on_sort(&mut self, on: bool) {
        if let Some(p) = self.picker.as_mut() {
            p.on_sort = on;
        }
    }

    // ---- input

    /// The content ID of the car the view shows (the picker's highlighted car, else the card's).
    pub(crate) fn shown_car_id(&self) -> Option<String> {
        match &self.picker {
            Some(p) if p.kind == PickKind::Car => p
                .shown
                .get(p.sel)
                .and_then(|&i| self.item_car(p, i))
                .and_then(|k| self.cars.get(k))
                .map(|c| c.id.clone()),
            Some(_) => None,
            None => self.car_pick().map(|c| c.id.clone()),
        }
    }

    /// The car the view shows as it is owned, when it is a garage car (the GARAGE tab's highlighted car, else the card's).
    fn shown_look(&self) -> Option<&menu::arcade::Look> {
        let k = match &self.picker {
            Some(p) if p.kind == PickKind::Car => {
                p.shown.get(p.sel).and_then(|&i| self.item_owned(p, i))
            }
            Some(_) => None,
            None => self.owned,
        }?;
        self.looks.get(k)
    }

    /// Car `c` with the figures of garage car `k` (its parts on), when it is one.
    pub(crate) fn owned_pick(&self, c: &Pick, k: Option<usize>) -> Pick {
        let l = k.and_then(|k| self.looks.get(k));
        Pick {
            power_w: l.and_then(|l| l.power_w).or(c.power_w),
            mass_kg: l.and_then(|l| l.mass_kg).or(c.mass_kg),
            ..c.clone()
        }
    }

    /// The garage car of item `item` on the picker's GARAGE tab.
    fn item_owned(&self, p: &Picker, item: usize) -> Option<usize> {
        (Self::tab_title(p.kind, p.tab) == Some("garage"))
            .then(|| self.home.get(item).map(|(k, _)| *k))
            .flatten()
    }

    /// Applies a menu action at game time `now`.
    pub fn apply(&mut self, a: MenuAction, now: f64) -> Outcome {
        let before = self.shown_car_id();
        // the pointer is the menu's (the side menu's items stay clickable)
        if matches!(
            a,
            MenuAction::PointerMove { .. }
                | MenuAction::PointerPress(_)
                | MenuAction::PointerWheel(_)
                | MenuAction::PointerLeft
        ) {
            return Outcome::Stay;
        }
        self.note = None;
        let out = if self.picker.is_some() {
            self.picker_apply(a)
        } else if self.grid {
            self.grid_apply(a)
        } else {
            self.card_apply(a)
        };
        if self.shown_car_id() != before {
            self.since = now;
        }
        out
    }

    /// A script step (ARCADE2): `car ID`, `course ID` (on the card), `mode WORD` (single, time, rally, split; before `course`,
    /// which takes only the courses the mode lists),
    /// `open course|car`, `tab WORD` (all, garage, gt1 .. gt4), `sort WORD` (as the sort chip shows it, spaces as
    /// `-`: `title-order`, `name`, `power`), `close` (the picker or the grid, nothing changed), `start` (the starting
    /// grid), `go` (drive), `last` (the last setup). CARLIST took out `search` and `view` with the search and the grid.
    pub fn script(&mut self, step: &str, now: f64) -> Result<Outcome, String> {
        let before = self.shown_car_id();
        let (verb, arg) = step.split_once(' ').unwrap_or((step, ""));
        let arg = arg.trim();
        self.note = None;
        let mut out = Outcome::Stay;
        match verb {
            "car" => {
                let k = self
                    .cars
                    .iter()
                    .position(|c| c.id == arg)
                    .ok_or_else(|| format!("arcade: no car {arg:?}"))?;
                self.car = Some(k);
                self.owned = None;
                self.picker = None;
                self.grid = false;
                self.spot = Spot::Car;
            }
            "course" => {
                let k = self
                    .courses
                    .iter()
                    .position(|c| c.id == arg)
                    .ok_or_else(|| format!("arcade: no course {arg:?} in the Arcade's list"))?;
                if !self.lists_course(k) {
                    let only = if self.courses[k].rally { "a rally course" } else { "not a rally course" };
                    return Err(format!("arcade: course {arg:?} is {only}: the mode is {}", self.mode.word()));
                }
                self.course = Some(k);
                self.picker = None;
                self.grid = false;
                self.spot = Spot::Course;
            }
            "mode" => {
                let k = MODES
                    .iter()
                    .position(|m| m.word() == arg)
                    .ok_or_else(|| format!("arcade: mode {arg:?}: single, time, rally or split"))?;
                self.picker = None;
                self.grid = false;
                self.spot = Spot::Mode(k);
                out = self.card_apply(MenuAction::Select);
            }
            "open" => {
                self.grid = false;
                match arg {
                    "course" => self.open(PickKind::Course),
                    "car" => self.open(PickKind::Car),
                    _ => return Err(format!("arcade: open {arg:?}: course or car")),
                }
            }
            "tab" | "sort" => {
                let Some(p) = self.picker.as_ref() else {
                    return Err(format!("arcade: {verb}: no picker open"));
                };
                let kind = p.kind;
                match verb {
                    "tab" => {
                        let t = (0..Self::tab_count(kind))
                            .find(|&t| Self::tab_label(kind, t).eq_ignore_ascii_case(arg))
                            .ok_or_else(|| format!("arcade: no tab {arg:?}"))?;
                        if let Some(p) = self.picker.as_mut() {
                            p.tab = t;
                        }
                    }
                    _ => {
                        let s = Self::sorts(kind)
                            .iter()
                            .position(|s| s.to_lowercase().replace(' ', "-") == arg)
                            .ok_or_else(|| format!("arcade: no sort {arg:?}"))?;
                        if let Some(p) = self.picker.as_mut() {
                            p.sort = s;
                        }
                    }
                }
                if let Some(p) = self.picker.as_mut() {
                    p.sel = 0;
                    p.top = 0;
                    p.on_sort = false;
                }
                self.refilter();
            }
            "close" => {
                self.picker = None;
                self.grid = false;
            }
            "start" => {
                self.picker = None;
                self.spot = Spot::Start;
                self.ready().map_err(|e| format!("arcade: start: {e}"))?;
                if self.mode == Mode::SingleRace {
                    // as A on START RACE: the game picks the rivals and shows the grid
                    out = Outcome::Grid;
                } else {
                    self.grid = true;
                }
            }
            "laps" => {
                self.laps = arg
                    .parse::<u8>()
                    .ok()
                    .filter(|n| (1..=99).contains(n))
                    .ok_or_else(|| format!("arcade: laps {arg:?}: 1 to 99"))?;
            }
            "go" => {
                self.picker = None;
                out = self.drive();
                if out == Outcome::Stay {
                    return Err(format!("arcade: go: {}", self.note.clone().unwrap_or_default()));
                }
            }
            "last" => self.load_last(),
            _ => {
                return Err(format!(
                    "arcade: {step:?}: car, course, mode, laps, open, tab, sort, close, start, go or last"
                ));
            }
        }
        if self.shown_car_id() != before {
            self.since = now;
        }
        Ok(out)
    }

    /// A pick that did not start: the card with the reason shown.
    pub fn refused(&mut self, why: String) {
        self.grid = false;
        self.note = Some(why);
    }

    // ---- the shot

    pub(crate) fn course_item(&self, c: &CoursePick) -> CardItem {
        let mut facts = Vec::new();
        if let Some(m) = c.length_m {
            facts.push(("Length".to_string(), length_text(m, self.units)));
        }
        if let Some(l) = c.layout {
            facts.push(("Layout".to_string(), layout_name(l).to_string()));
        }
        if let Some(s) = c.surface {
            facts.push(("Surface".to_string(), s.to_string()));
        }
        if c.reverse_of.is_some() {
            facts.push(("Direction".to_string(), "Reverse".to_string()));
        }
        CardItem {
            id: c.id.clone(),
            title: title_tag(&c.title),
            name: c.label.clone(),
            facts,
            badge: c.edition.clone(),
        }
    }

    pub(crate) fn car_item(&self, c: &Pick, garage: bool) -> CardItem {
        let mut facts = vec![("Maker".to_string(), c.maker_name.clone())];
        if let Some(w) = c.power_w {
            facts.push(("Power".to_string(), power_text(w)));
        }
        if let Some(m) = c.mass_kg {
            facts.push(("Weight".to_string(), mass_text(m, self.units)));
        }
        if let Some(l) = c.layout {
            facts.push(("Drive".to_string(), layout_word(l).to_string()));
        }
        let name = crate::garage::with_year(&c.label, c.year);
        CardItem {
            id: c.id.clone(),
            title: title_tag(&c.title),
            name,
            facts,
            badge: match &c.edition {
                _ if garage => Some("GARAGE".to_string()),
                e => e.as_ref().map(|(_, label)| label.clone()),
            },
        }
    }

    fn chips(&self) -> Vec<Chip> {
        let mut v = vec![
            Chip {
                label: "Physics".into(),
                value: self.physics.into(),
                on: true,
            },
            Chip {
                label: "Laps".into(),
                value: match self.mode {
                    Mode::SingleRace => self.race_laps().to_string(),
                    _ if self.one_run() => "1".into(),
                    _ => "Open".into(),
                },
                on: self.mode == Mode::SingleRace && !self.one_run(),
            },
            Chip {
                label: "Rivals".into(),
                value: match self.mode {
                    Mode::SingleRace => self.level.name().into(),
                    _ => "None".into(),
                },
                on: self.mode == Mode::SingleRace,
            },
        ];
        if self.mode.timed() {
            v.push(Chip {
                label: "Ghost".into(),
                value: self.ghost.label().into(),
                on: true,
            });
        }
        v
    }

    fn picker_shot(&self, p: &Picker) -> PickerShot {
        let kind = p.kind;
        let garage_tab = kind == PickKind::Car && Self::tab_title(kind, p.tab) == Some("garage");
        let items: Vec<Item> = p
            .shown
            .iter()
            .skip(p.top)
            .take(LIST_ROWS)
            .filter_map(|&k| match kind {
                PickKind::Course => {
                    let c = self.courses.get(k)?;
                    let mut sub = vec![match &c.edition {
                        Some(label) => format!("{} {label}", title_tag(&c.title)),
                        None => title_tag(&c.title),
                    }];
                    sub.extend(c.layout.map(|l| layout_name(l).to_string()));
                    sub.extend(c.surface.map(str::to_string));
                    if c.reverse_of.is_some() {
                        sub.push("Reverse".into());
                    }
                    Some(Item {
                        id: c.id.clone(),
                        title: title_tag(&c.title),
                        name: c.label.clone(),
                        right: c.length_m.map(|m| length_text(m, self.units)).unwrap_or_default(),
                        sub: sub.join(" / "),
                        garage: false,
                        chosen: self.course == Some(k),
                    })
                }
                PickKind::Car => {
                    let ci = self.item_car(p, k)?;
                    let c = self.cars.get(ci)?;
                    let mut sub = vec![c.maker_name.clone()];
                    sub.extend(c.year.map(|y| y.to_string()));
                    sub.push(match &c.edition {
                        Some((_, label)) => format!("{} {label}", title_tag(&c.title)),
                        None => title_tag(&c.title),
                    });
                    sub.extend(c.layout.map(|l| layout_word(l).to_string()));
                    let owned = self.item_owned(p, k);
                    let power = self.owned_pick(c, owned).power_w;
                    Some(Item {
                        id: c.id.clone(),
                        title: title_tag(&c.title),
                        name: c.label.clone(),
                        right: power.map(power_text).unwrap_or_default(),
                        sub: sub.join(" / "),
                        garage: garage_tab,
                        chosen: self.car == Some(ci) && (!garage_tab || owned == self.owned),
                    })
                }
            })
            .collect();
        let sel = (p.sel >= p.top && p.sel < p.top + LIST_ROWS && !items.is_empty()).then(|| p.sel - p.top);
        let car = p
            .shown
            .get(p.sel)
            .filter(|_| kind == PickKind::Car)
            .and_then(|&k| Some(self.owned_pick(self.cars.get(self.item_car(p, k)?)?, self.item_owned(p, k))));
        let car = car.as_ref();
        let preview = p.shown.get(p.sel).and_then(|&k| match kind {
            PickKind::Course => self.courses.get(k).map(|c| self.course_item(c)),
            PickKind::Car => car.map(|c| self.car_item(c, garage_tab)),
        });
        let tabs = (0..Self::tab_count(kind))
            .map(|t| Tab {
                label: Self::tab_label(kind, t),
                count: self.tab_items(kind, t).len(),
                on: t == p.tab,
            })
            .collect();
        let noun = match kind {
            PickKind::Car => "cars",
            PickKind::Course if self.mode == Mode::Rally => "rally courses",
            PickKind::Course => "courses",
        };
        PickerShot {
            cars: kind == PickKind::Car,
            title: if kind == PickKind::Car { "Choose a Car" } else { "Choose a Course" }.into(),
            info: format!("{} {noun}", p.shown.len()),
            tabs,
            sort: Chip {
                label: "Sort".into(),
                value: Self::sorts(kind).get(p.sort).copied().unwrap_or("").into(),
                on: true,
            },
            sort_focus: p.on_sort,
            items,
            first: p.top,
            total: p.shown.len(),
            sel,
            preview,
            power: car.and_then(|c| c.power_w).map(power_text),
            units: self.units,
        }
    }

    fn hints(&self) -> Vec<(String, String)> {
        let v: Vec<(&str, &str)> = if let Some(p) = &self.picker {
            let noun = if p.kind == PickKind::Car { "Car" } else { "Course" };
            if p.on_sort {
                vec![(CROSS, "Next order"), ("Down", noun), (L1_R1, "Title"), (CIRCLE, "Back to card")]
            } else if p.sel == 0 {
                vec![("Up", "Sort"), (CROSS, "Choose"), (L1_R1, "Title"), (CIRCLE, "Back to card")]
            } else {
                vec![("Up / Down", noun), (CROSS, "Choose"), (L1_R1, "Title"), (CIRCLE, "Back to card")]
            }
        } else if self.grid && self.mode == Mode::SingleRace {
            vec![(CROSS, "Go"), (TRIANGLE, "Other rivals"), (CIRCLE, "Edit the card")]
        } else if self.grid {
            vec![(CROSS, "Go"), (CIRCLE, "Edit the card")]
        } else {
            match self.spot {
                Spot::Chip(_) => vec![
                    (CROSS, "Change"),
                    (TRIANGLE, "Last setup"),
                    (START, "Race now"),
                    (CIRCLE, "Side menu"),
                ],
                Spot::Start => vec![
                    (CROSS, "Starting grid"),
                    (TRIANGLE, "Last setup"),
                    (START, "Race now"),
                    (CIRCLE, "Side menu"),
                ],
                _ => vec![
                    (CROSS, "Select"),
                    (TRIANGLE, "Last setup"),
                    (START, "Race now"),
                    (CIRCLE, "Side menu"),
                ],
            }
        };
        v.into_iter().map(|(k, w)| (k.to_string(), w.to_string())).collect()
    }

    /// What the page shows.
    pub fn shot(&self) -> Shot {
        let modes = MODES
            .iter()
            .map(|m| ModeTile {
                label: m.label().into(),
                sub: m.sub().map(str::to_string),
                icon: m.icon(),
                on: true,
                chosen: *m == self.mode,
            })
            .collect();
        let course = self.course_pick().map(|c| self.course_item(c));
        let card = self.car_pick().map(|c| self.owned_pick(c, self.owned));
        let car = card.as_ref().map(|c| self.car_item(c, self.owned.is_some()));
        let info = self.last.as_ref().map(|l| {
            let name = |id: &Option<String>, of_car: bool| {
                id.as_ref()
                    .and_then(|id| {
                        if of_car {
                            self.cars.iter().find(|c| c.id == *id).map(|c| c.label.clone())
                        } else {
                            self.courses.iter().find(|c| c.id == *id).map(|c| c.label.clone())
                        }
                    })
                    .unwrap_or_default()
            };
            format!("Last time: {}, {}", name(&l.course, false), name(&l.car, true))
        });
        let grid = self.grid.then(|| {
            let mut rows = Vec::new();
            // G6: a Single Race's rivals ahead, the player last (GT2's Arcade grid: the player starts 6th)
            if self.mode == Mode::SingleRace {
                for (k, (id, name)) in self.rivals.iter().enumerate() {
                    let c = self.cars.iter().find(|c| c.id == *id);
                    rows.push(GridRow {
                        place: (k + 1).to_string(),
                        name: c.map_or_else(|| name.clone(), |c| self.car_item(c, false).name),
                        title: c.map_or_else(|| "GT2".into(), |c| title_tag(&c.title)),
                        value: c
                            .and_then(|c| c.power_w)
                            .map(power_text)
                            .unwrap_or_default(),
                        you: false,
                    });
                }
            }
            if let Some(c) = &card {
                rows.push(GridRow {
                    place: (rows.len() + 1).to_string(),
                    name: format!("YOU  {}", self.car_item(c, false).name),
                    title: title_tag(&c.title),
                    value: c.power_w.map(power_text).unwrap_or_default(),
                    you: true,
                });
            }
            GridShot {
                info: format!(
                    "{} / {} physics",
                    self.mode.label(),
                    self.physics
                ),
                rows,
                course: self.course_pick().map(|c| self.course_item(c)),
                lines: match self.mode {
                    Mode::SingleRace => vec![
                        format!(
                            "Single Race: {} {} against {} rivals, {} level.",
                            self.race_laps(),
                            if self.race_laps() == 1 { "lap" } else { "laps" },
                            if self.rivals.len() == 5 { "five".into() } else { self.rivals.len().to_string() },
                            self.level.name()
                        ),
                        match self.by_level && self.level != crate::race::Level::Easy {
                            true => "Quicker than the rivals GT2's Arcade picks.".into(),
                            false => "As fast as the rivals GT2's Arcade picks.".into(),
                        },
                    ],
                    Mode::TimeTrial => vec![
                        "Time Trial: you drive alone from a rolling start; every lap is timed.".into(),
                        "Your best lap here is kept in your save.".into(),
                    ],
                    Mode::Rally => vec![
                        "Rally: you drive alone on a loose surface; every run is timed.".into(),
                        "Your best time here is kept in your save.".into(),
                    ],
                    Mode::SplitScreen => Vec::new(),
                },
            }
        });
        Shot {
            focus: true,
            title: "Quick Race".into(),
            info,
            modes,
            course,
            car,
            car_since: self.since,
            look: self.shown_look().cloned(),
            chips: self.chips(),
            ready: self.ready().is_ok(),
            spot: self.spot,
            note: self.note.clone(),
            picker: self.picker.as_ref().map(|p| self.picker_shot(p)),
            grid,
            lobby: None,
            hints: self.hints(),
        }
    }
}

/// Course `id`'s outline from above (the draw side's; ARCADE2): the middle of its road as the HUD map draws it
/// ([`course::center`]; GT2's own course block for a GT2 course, else the course physics presented as a race presents
/// it, on the install's racing lines), x and z in meters. None: no route installed.
pub fn outline(roots: &[(PathBuf, std::sync::Arc<Ovol>)], id: &str) -> Option<menu::arcade::Outline> {
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    let course = match id.strip_prefix("gt2-") {
        Some(stem) => roots
            .iter()
            .find_map(|(_, o)| profile_classic::load::read_course(o, stem).ok())?,
        None => {
            let key = Key {
                id: id.to_string(),
                kind: Kind::Physics.tag(),
                sub: 0,
            };
            let (_, o) = roots.iter().find(|(_, o)| o.which(&key).is_some())?;
            let p = o
                .read_record::<ovol::models::records::course::Physics>(&key)?
                .ok()?;
            let lines = o
                .read_record::<course::race_lines::RaceLines>(&Key { kind: Kind::RaceLines.tag(), ..key })
                .and_then(Result::ok);
            let given = lines.and_then(|l| course::race_lines::present_with(&p, &l, false).ok());
            // (without finished lines its sections are drawn)
            let bare = || {
                let o = course::present::PresentOptions {
                    ai_lines: course::present::AiLinesMode::Off,
                    line_walk: false,
                    ..Default::default()
                };
                course::present::present(&p, &o).ok()
            };
            given.or_else(bare)?.course
        }
    };
    let c = course::center::center(&course);
    (c.points.len() >= 2).then(|| menu::arcade::Outline {
        points: c.points.iter().map(|p| p.map(|v| v as f32)).collect(),
        closed: c.closed,
    })
}

/// The power curve of car `id` for the car picker's graph (CARLIST), from the title's own engine data. None: the
/// car has no curve to draw.
/// * **A GT2 car** (`classic`: GT2's car database): GT2's own shown power and torque (resident `800755CC`,
///   [`cardb::engine::shown_power`], what GT2's garage and tune sheet show) on the car's stock
///   set-up: the points at the curve's own rpm, and GT2's peaks (walked every 100 rpm up to the rev limit).
///   An edition's car is read from its own disc's rows.
/// * **Any other car** (GT1, GT3, GT4, imports): the record's torque curve (`spec.engine.torque_curve`, rpm and N.m,
///   from the title's engine table), walked every 100 rpm by straight lines between its points up to the rev limit
///   (else the curve's last point); power = torque x rpm x 2 pi / 60. The peaks are the walk's.
pub fn power_curve(
    roots: &[(PathBuf, std::sync::Arc<Ovol>)],
    classic: Option<&profile_classic::load::ClassicData>,
    id: &str,
) -> Option<PowerCurve> {
    if let (Some(d), Some(code)) = (classic, id.strip_prefix("gt2-")) {
        use cardb::{build, engine, ids::CarId};
        let (code, tag) = code.split_once('~').map_or((code, None), |(c, t)| (c, Some(t)));
        let edition;
        let d = match tag {
            Some(t) => {
                edition = roots.iter().find_map(|(_, o)| d.edition(o, t).ok())?;
                &edition
            }
            None => d,
        };
        let code = CarId::from_code(code)?.0;
        let row = build::car_row(&d.cars, code).ok()?;
        let tune = build::stock_setup(&d.cars, row).ok()?;
        let (spec, _) = build::race_spec(&d.cars, &tune).ok()?;
        let sp = engine::shown_power(&spec);
        let points: Vec<[f32; 3]> = sp
            .rpm
            .iter()
            .zip(sp.ps_at.iter().zip(&sp.torque_at))
            .filter_map(|(&r, (ps, t))| {
                Some([
                    r as f32,
                    disc_ps_w(f64::from((*ps)?)) as f32,
                    (f64::from((*t)?) / 10.0 * 9.806_65) as f32,
                ])
            })
            .collect();
        return (points.len() >= 2 && sp.power_ps > 0).then(|| PowerCurve {
            points,
            peak_w: [(sp.power_kw() * 1000.0) as f32, f32::from(sp.power_rpm)],
            peak_nm: [sp.torque_nm() as f32, f32::from(sp.torque_rpm)],
        });
    }
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    let key = Key {
        id: id.to_string(),
        kind: Kind::Car.tag(),
        sub: 0,
    };
    let (_, o) = roots.iter().find(|(_, o)| o.which(&key).is_some())?;
    let car = o.read_record::<ovol::models::records::car::Car>(&key)?.ok()?;
    torque_walk(&car.spec.engine)
}

/// [`power_curve`]'s walk of a record's torque curve (rising rpm points only; at least two).
pub fn torque_walk(e: &ovol::models::records::spec::Engine) -> Option<PowerCurve> {
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for p in e.torque_curve.as_ref()? {
        if p[0].is_finite() && p[1].is_finite() && pts.last().is_none_or(|l| p[0] > l[0]) {
            pts.push(*p);
        }
    }
    let (first, last) = (pts.first()?[0], pts.last()?[0]);
    if pts.len() < 2 || first <= 0.0 {
        return None;
    }
    let top = e
        .rev_limit_rpm
        .or(e.redline_rpm)
        .filter(|&r| r > first)
        .map_or(last, |r| r.min(last));
    let at = |r: f64| {
        let i = pts.iter().position(|p| p[0] >= r).unwrap_or(pts.len() - 1).max(1);
        let (a, b) = (pts[i - 1], pts[i]);
        a[1] + (b[1] - a[1]) * ((r - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0)
    };
    let mut points = Vec::new();
    let mut r = first;
    loop {
        let r1 = r.min(top);
        let t = at(r1);
        points.push([r1 as f32, (t * r1 * std::f64::consts::TAU / 60.0) as f32, t as f32]);
        if r1 >= top {
            break;
        }
        r = ((r1 / 100.0).floor() + 1.0) * 100.0;
    }
    let peak = |k: usize| {
        points
            .iter()
            .fold([0.0f32, 0.0f32], |m, q| if q[k] > m[0] { [q[k], q[0]] } else { m })
    };
    let (peak_w, peak_nm) = (peak(1), peak(2));
    (peak_w[0] > 0.0).then_some(PowerCurve {
        points,
        peak_w,
        peak_nm,
    })
}

#[cfg(test)]
mod tests;
