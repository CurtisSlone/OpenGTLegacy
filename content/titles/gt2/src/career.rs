//! GT2's events and licenses as the generic career records: a
//! pure function from the event records `Gt2Classic` already decodes ([`ClassicEvent`], the opponent lists and the
//! pick tables of `gt2-classic-event-rules`) to [`Event`], [`License`] and [`Award`] records, with cars and courses
//! as content IDs. The installer writes GT Mode's events, the license tests and the licenses ([`installed`]; item
//! version 15) and leaves Arcade's 15 records out (EP3: no career rule reads them). The `career` test maps a
//! disc's events and reads prizes, bonuses, prize cars and entry rules back from the generic records against
//! the earlier port's tables.
//!
//! Six facts GT2's career rules read are not in `Gt2Classic`: they are program tables and two database blocks
//! ([`CareerTables`], read by [`career_tables`] from the same disc files the installer already opens). The
//! mapping takes them as its second input, so no `Gt2Classic` change is needed.
//!
//! How GT2's records become generic ones:
//!
//! * a single race, rally, free race or machine test: one [`Event`] with one [`Race`];
//! * a championship (`GT305`: five records `GT30501` to `GT30505`): one [`Event`] of kind `Series` with a race per
//!   record. GT2 pays every round from race 01's record and builds every round from race 01's cars and rules, so
//!   the rewards and entry rules are race 01's; a later round gives its course, laps and native ID;
//! * a license (`LIx00` in the race database holds only its prize car): one [`License`] whose `rewards` hold the
//!   all-gold car, with its ten tests as `LicenseTest` events;
//! * GT2 has no completion award (its completion figure pays nothing), so no [`Award`] is made.
//!
//! Parameter names used (lowercase, raw values as GT2 stores them unless noted):
//!
//! | Where | Name | Value |
//! |---|---|---|
//! | `Event.rules` | `power_max`, `power_unit` | the limit and its unit (`ps`) |
//! | | `drivetrain` | `FF`, `FR`, `MR`, `RR`, `4WD` |
//! | | `aspiration` | `na` or `turbo` |
//! | | `tuning` | `no_racing_modification`, `racing_modification`, `none` |
//! | | `tires` | `dirt` (a rally: dirt tires owned) |
//! | | `cars` | the eligible cars, a list of content IDs |
//! | | `requires_place` | the place the `requires` events need (1: won) |
//! | `Event.params` | `source`, `native_id` | `gt_mode`, `license` or `arcade`; GT2's ID (a series: its prefix) |
//! | | `page` | the menu page GT Mode's event is entered on ([`eventnames::PAGES`]) |
//! | `Race.params` | `native_id`, `start_speed_kmh` | the round's GT2 ID (the key of its `ClassicEvent`), the start |
//! | | `car`, `target_unit`, `test_kind`, `stop_box_from_m`, `stop_box_length_m`, `near_miss_limit` | license tests |
//! | `Rewards.params` | `scale` | credits per stored unit (100) |
//! | `License.params` | `held_rule`, `native_prefix` | `all_passed`; `LJB` |

use std::collections::BTreeSet;

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::event::{Award, Event, EventKind, License, Param, Prize, Race, Rewards};
use ovol::models::records::gt2_classic::{ClassicEvent, EventSource, Gt2Classic};
use ovol::models::records::model::RowRef;
use ovol::models::records::value::Value;

use crate::classic::EVENT_FILES;
use crate::eventnames;
use crate::rows::car_code;
use crate::ui2d::{OVL, overlay};

/// GT2's license levels in ladder order, lowest first, with the test ID prefix of each.
pub const LICENSES: [(&str, &str); 6] =
    [("B", "LJB"), ("A", "LJA"), ("IC", "LIC"), ("IB", "LIB"), ("IA", "LIA"), ("S", "LIS")];
/// Their names, in the same order.
pub const LICENSE_NAMES: [&str; 6] = [
    "B License",
    "A License",
    "International C License",
    "International B License",
    "International A License",
    "Super License",
];
/// The drivetrain an entry needs, by GT2's rule value (1 to 5).
pub const DRIVETRAINS: [&str; 5] = ["FF", "FR", "MR", "RR", "4WD"];
/// Credits per stored prize unit.
pub const CREDIT_SCALE: i64 = 100;

/// What GT2's career rules read that `Gt2Classic` does not hold: program tables of the GT Mode overlay and the
/// race overlay, the race database's eligible-car lists and the license database's cars.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CareerTables {
    /// Championship points by place (race overlay `8002F478`).
    pub points: Vec<u32>,
    /// The course name that means "drawn from the random list" (`none`).
    pub random_course_name: String,
    /// The random course list's stems (GT Mode overlay `80050BD0`).
    pub random_courses: Vec<String>,
    /// The ID prefixes of the pro leagues, and the races they need won (`80050B38`).
    pub pro_league_prefixes: Vec<String>,
    /// See `pro_league_prefixes`.
    pub pro_league_needs: Vec<String>,
    /// The World Cup's ID prefix, and the races it needs won (`80050B7C`).
    pub world_cup_prefix: String,
    /// See `world_cup_prefix`.
    pub world_cup_needs: Vec<String>,
    /// The machine test IDs.
    pub machine_tests: Vec<String>,
    /// The free race ID prefixes.
    pub free_race_prefixes: Vec<String>,
    /// The eligible-car lists (race database block 2; an event's `eligible_list` is 1-based), GT2's car codes.
    pub eligible: Vec<Vec<u32>>,
    /// The license database's cars (block 31; a test's car word names one 1-based), GT2's car codes.
    pub licence_cars: Vec<u32>,
    /// The rally events' opponents: the event's ID and the car its ghost file brings.
    pub ghosts: Vec<(String, GhostCar)>,
}

/// The car of a rally's ghost, from its file's stored race set-up (entry 0 at +0x5C, which GT2 makes the race's
/// second car).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GhostCar {
    /// The file in GT2's volume (`dirt/aa_pikes`): the run's `file` in `gt2-rally-ghosts`.
    pub file: String,
    /// The car's code (a racing modification's body where it has one).
    pub car: u32,
    /// Its color's letter, its grid place and its transmission (0 automatic, 1 manual), as stored.
    pub color: u8,
    pub grid: u8,
    pub transmission: u8,
}

// Where the tables are: the GT Mode overlay is GT2.OVL member 4, the race overlay
// member 0, both run at 0x80010000.
const OVERLAY_BASE: u32 = 0x8001_0000;
const GT_MODE_OVERLAY: usize = 4;
const RACE_OVERLAY: usize = 0;
/// Entry 0 of the race set-up a rally ghost's file starts with.
const GHOST_ENTRY: usize = 0x5C;
const O4_RANDOM: u32 = 0x8005_0BD0;
const O4_RANDOM_NAME: u32 = 0x8002_2998;
const O4_UNLOCK_LEAGUES: u32 = 0x8005_0B38;
const O4_UNLOCK_WORLD: u32 = 0x8005_0B7C;
const O4_PRO: [u32; 2] = [0x8002_2E50, 0x8002_2E54];
const O4_WORLD: u32 = 0x8002_2F08;
const O4_FREE: [u32; 2] = [0x8002_2F24, 0x8002_2F30];
const O4_MACHINE: [u32; 3] = [0x8002_2F0C, 0x8002_2F14, 0x8002_2F1C];
const O0_POINTS: u32 = 0x8002_F478;
/// The files [`career_tables`] reads besides the overlays.
const RACE_DB: &str = "carparam/usa_gtmode_race.dat";
const LICENCE_DB: &str = "carparam/usa_license_data.dat";
const ELIGIBLE_BLOCK: usize = 2;
const ELIGIBLE_RECORD: usize = 128;
const LICENCE_CAR_BLOCK: usize = 31;
const CAR_RECORD: usize = 96;

/// An overlay's bytes at the addresses it runs at.
struct Overlay(Vec<u8>);

impl Overlay {
    fn at(&self, addr: u32, n: usize) -> Result<&[u8], Error> {
        let o = addr.wrapping_sub(OVERLAY_BASE) as usize;
        self.0
            .get(o..o.saturating_add(n))
            .ok_or_else(|| Error(format!("{OVL}: {addr:#010x}+{n:#x} past an overlay's end")))
    }
    fn u32(&self, addr: u32) -> Result<u32, Error> {
        let b = self.at(addr, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// A NUL-ended string (at most 64 bytes).
    fn cstr(&self, addr: u32) -> Result<String, Error> {
        let o = addr.wrapping_sub(OVERLAY_BASE) as usize;
        let b = self
            .0
            .get(o..)
            .ok_or_else(|| Error(format!("{OVL}: {addr:#010x} past an overlay's end")))?;
        Ok(b.iter().take(64).take_while(|&&c| c != 0).map(|&c| char::from(c)).collect())
    }
    /// A NULL-ended list of string pointers.
    fn strings(&self, addr: u32) -> Result<Vec<String>, Error> {
        let mut out = Vec::new();
        for i in 0..512 {
            let p = self.u32(addr + 4 * i)?;
            if p == 0 {
                break;
            }
            out.push(self.cstr(p)?);
        }
        Ok(out)
    }
}

fn data_file(disc: &dyn DiscFiles, f: &str) -> Result<Vec<u8>, Error> {
    let d = disc
        .file(&format!("{f}.gz"))
        .or_else(|| disc.file(f))
        .ok_or_else(|| Error(format!("{f}: not in this image")))?;
    crate::gz::maybe_gunzip(d).map_err(|e| Error(format!("{f}: {}", e.0)))
}

/// The career tables of a disc, and the files read.
pub fn career_tables(disc: &dyn DiscFiles) -> Result<(CareerTables, Vec<String>), Error> {
    let ovl = disc
        .file(OVL)
        .ok_or_else(|| Error(format!("{OVL}: not in this image")))?;
    let (_, _, build) = crate::program::read(disc)?;
    let o4 = Overlay(overlay(&ovl, GT_MODE_OVERLAY)?);
    let o0 = Overlay(overlay(&ovl, RACE_OVERLAY)?);
    let race = data_file(disc, RACE_DB)?;
    let blocks = crate::rows::gtdt(&race).map_err(|e| Error(format!("{RACE_DB}: {}", e.0)))?;
    let words = |r: &[u8]| -> Vec<u32> {
        r.chunks_exact(4)
            .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
            .take_while(|&c| c != 0)
            .collect()
    };
    let eligible = blocks
        .get(ELIGIBLE_BLOCK)
        .ok_or_else(|| Error(format!("{RACE_DB}: no block {ELIGIBLE_BLOCK}")))?
        .chunks_exact(ELIGIBLE_RECORD)
        .map(words)
        .collect();
    let lic = data_file(disc, LICENCE_DB)?;
    let blocks = crate::rows::gtdt(&lic).map_err(|e| Error(format!("{LICENCE_DB}: {}", e.0)))?;
    let licence_cars = blocks
        .get(LICENCE_CAR_BLOCK)
        .ok_or_else(|| Error(format!("{LICENCE_DB}: no block {LICENCE_CAR_BLOCK}")))?
        .chunks_exact(CAR_RECORD)
        .map(|r| u32::from_le_bytes([r[0], r[1], r[2], r[3]]))
        .collect();
    let mut ghosts = Vec::new();
    let mut inputs = vec![OVL.to_string(), RACE_DB.to_string(), LICENCE_DB.to_string()];
    for (event, file) in crate::classic::rally_files(disc).map_err(|e| Error(e.0))? {
        let d = data_file(disc, &file)?;
        let e = d
            .get(GHOST_ENTRY..GHOST_ENTRY + 0x90)
            .ok_or_else(|| Error(format!("{file}: {} bytes, too short for a rally ghost", d.len())))?;
        ghosts.push((
            event,
            GhostCar {
                file: file.clone(),
                car: u32::from_le_bytes([e[0], e[1], e[2], e[3]]),
                color: e[4],
                grid: e[0x8D],
                transmission: e[0x8F],
            },
        ));
        inputs.push(file);
    }
    let each = |a: &[u32]| a.iter().map(|&p| o4.cstr(build.overlay(GT_MODE_OVERLAY, p))).collect::<Result<Vec<_>, _>>();
    Ok((
        CareerTables {
            points: o0.at(build.overlay(RACE_OVERLAY, O0_POINTS), 6)?.iter().map(|&p| u32::from(p)).collect(),
            random_course_name: o4.cstr(build.overlay(GT_MODE_OVERLAY, O4_RANDOM_NAME))?,
            random_courses: o4.strings(build.overlay(GT_MODE_OVERLAY, O4_RANDOM))?,
            pro_league_prefixes: each(&O4_PRO)?,
            pro_league_needs: o4.strings(build.overlay(GT_MODE_OVERLAY, O4_UNLOCK_LEAGUES))?,
            world_cup_prefix: o4.cstr(build.overlay(GT_MODE_OVERLAY, O4_WORLD))?,
            world_cup_needs: o4.strings(build.overlay(GT_MODE_OVERLAY, O4_UNLOCK_WORLD))?,
            machine_tests: each(&O4_MACHINE)?,
            free_race_prefixes: each(&O4_FREE)?,
            eligible,
            licence_cars,
            ghosts,
        },
        inputs,
    ))
}

/// The generic career records of a title.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CareerRecords {
    /// The events, GT Mode's in GT2's event order, then the license tests, then Arcade's.
    pub events: Vec<Event>,
    /// The licenses, lowest first.
    pub licenses: Vec<License>,
    /// The completion awards (none in GT2).
    pub awards: Vec<Award>,
}

/// The records the installer writes: GT Mode's events and the license tests, and the licenses (Arcade's event
/// records left out, EP3).
pub fn installed(classic: &Gt2Classic, t: &CareerTables) -> Result<CareerRecords, Error> {
    let mut r = career_records(classic, t)?;
    let arcade = Value::Text(source_name(EventSource::Arcade).into());
    r.events
        .retain(|e| !e.params.iter().any(|p| p.name == "source" && p.value == arcade));
    Ok(r)
}

/// A GT2 car code's content ID (as the car records': `gt2-` and the 5-character code).
pub fn car_id(code: u32) -> String {
    format!("gt2-{}", car_code(code))
}

/// A GT2 event's content ID.
pub fn event_id(native: &str) -> String {
    format!("gt2-event-{}", native.to_ascii_lowercase())
}

/// A GT2 license's content ID (`level`: `B` to `S`).
pub fn license_id(level: &str) -> String {
    format!("gt2-license-{}", level.to_ascii_lowercase())
}

/// Whether an event's tire wear bytes turn wear on, the way GT2's race set-up reads them (rules[29..35]): a
/// maximum wear, with the start values under their limits. Ordinary races carry bytes here too, with wear off.
/// The dirt course test of the same set-up is covered by the rally kind before this is asked.
fn tire_wear_on(w: &[u8; 7]) -> bool {
    w[0] != 0 && w[5] < w[0] && w[6] < w[1] && w[2] < w[1]
}

/// `<prefix><count:2><race:2>` with count 2 or more and race 1 or more: a championship's round (GT2's
/// `80018970`): the series' native ID and the round, 1-based. `G1000` and `LJB00` are not rounds.
pub fn series_of(id: &str) -> Option<(&str, u32)> {
    let b = id.as_bytes();
    if b.len() < 5 || !b[b.len() - 4..].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n = |i: usize| u32::from(b[i] - b'0') * 10 + u32::from(b[i + 1] - b'0');
    let (count, race) = (n(b.len() - 4), n(b.len() - 2));
    (count >= 2 && race >= 1).then(|| (&id[..id.len() - 2], race))
}

fn text(name: &str, v: &str) -> Param {
    Param {
        name: name.into(),
        value: Value::Text(v.into()),
    }
}

fn int(name: &str, v: i64) -> Param {
    Param {
        name: name.into(),
        value: Value::Int(v),
    }
}

fn source_name(s: EventSource) -> &'static str {
    match s {
        EventSource::GtMode => "gt_mode",
        EventSource::Licence => "license",
        EventSource::Arcade => "arcade",
    }
}

fn row(e: &ClassicEvent, index: usize) -> RowRef {
    let (_, file, block) = EVENT_FILES
        .iter()
        .find(|f| f.0 == e.source)
        .copied()
        .unwrap_or(EVENT_FILES[0]);
    RowRef {
        file: file.to_string(),
        table: block.to_string(),
        row: Some(index as u32),
        sha: None,
    }
}

/// One record's race: its course (or the random list), laps, listed opponents and start.
fn race(e: &ClassicEvent, classic: &Gt2Classic, t: &CareerTables) -> Result<Race, Error> {
    let random = e.course == t.random_course_name;
    let mut params = vec![
        text("native_id", &e.event_id),
        int("start_speed_kmh", i64::from(e.rules.start_speed_kmh)),
    ];
    let mut opponents = Vec::new();
    let mut targets = Vec::new();
    if e.source == EventSource::Licence {
        let w = e
            .cars
            .first()
            .ok_or_else(|| Error(format!("{}: a license test with no car", e.event_id)))?;
        let car = (w.entry as usize)
            .checked_sub(1)
            .and_then(|i| t.licence_cars.get(i))
            .ok_or_else(|| Error(format!("{}: car entry {} is not in the license database", e.event_id, w.entry)))?;
        params.push(text("car", &car_id(*car)));
        // as stored: (minutes x 100 + seconds) x 100 + hundredths
        targets = e
            .rules
            .licence_targets
            .iter()
            .map(|b| i64::from(b[0]) * 100 + i64::from(b[1]))
            .collect();
        params.push(text("target_unit", "gt2_mss_hh"));
        params.push(int("test_kind", i64::from(e.rules.test_kind)));
        if e.rules.test_kind == 2 {
            params.push(int("stop_box_from_m", i64::from(e.rules.stop_box[0]) * 10));
            params.push(int("stop_box_length_m", i64::from(e.rules.stop_box[1])));
        }
        params.push(int("near_miss_limit", i64::from(e.rules.near_miss_limit)));
    } else if let Some((_, g)) = t.ghosts.iter().find(|(id, _)| *id == e.event_id) {
        // a rally: GT2 drops the drawn field and races the car of the ghost's file
        opponents.push(car_id(g.car));
        params.push(text("ghost_run", &g.file));
        params.push(int("ghost_color", i64::from(g.color)));
        params.push(int("ghost_grid", i64::from(g.grid)));
        params.push(int("ghost_transmission", i64::from(g.transmission)));
    } else if let Some(list) = classic
        .opponents
        .as_ref()
        .and_then(|o| o.iter().find(|l| l.source == e.source))
    {
        for w in &e.cars {
            // GT2's pick reads the entry's low 16 bits
            let c = ((w.entry & 0xFFFF) as usize)
                .checked_sub(1)
                .and_then(|i| list.cars.get(i))
                .ok_or_else(|| Error(format!("{}: car entry {} is not in its database", e.event_id, w.entry)))?;
            opponents.push(car_id(c.car));
        }
    }
    Ok(Race {
        course: (!random).then(|| crate::course::id(&e.course)),
        courses: if random {
            t.random_courses.iter().map(|c| crate::course::id(c)).collect()
        } else {
            Vec::new()
        },
        laps: (e.rules.laps != 255).then_some(u32::from(e.rules.laps)),
        opponents,
        targets,
        params,
    })
}

/// A record's entry rules.
fn rules(e: &ClassicEvent, t: &CareerTables) -> Result<Vec<Param>, Error> {
    let bad = |what: &str, v: u8| Error(format!("{}: {what} {v} is not a value GT2's entry check knows", e.event_id));
    let mut out = Vec::new();
    if e.power_limit_ps != 0 {
        out.push(int("power_max", i64::from(e.power_limit_ps)));
        out.push(text("power_unit", "ps"));
    }
    match e.rules.drivetrain {
        0 => {}
        d @ 1..=5 => out.push(text("drivetrain", DRIVETRAINS[usize::from(d) - 1])),
        d => return Err(bad("drivetrain", d)),
    }
    match e.car_kind {
        0 => {}
        1 => out.push(text("aspiration", "na")),
        2 => out.push(text("aspiration", "turbo")),
        k => return Err(bad("car kind", k)),
    }
    match e.modification {
        0 => {}
        1 => out.push(text("tuning", "no_racing_modification")),
        2 => out.push(text("tuning", "racing_modification")),
        3 => out.push(text("tuning", "none")),
        m => return Err(bad("modification", m)),
    }
    // GT2 reads the rally byte only for GT Mode's events (set on 8 tests, not read there)
    if e.rules.rally != 0 && e.source == EventSource::GtMode {
        out.push(text("tires", "dirt"));
    }
    if e.rules.eligible_list != 0 {
        let list = t
            .eligible
            .get(usize::from(e.rules.eligible_list) - 1)
            .ok_or_else(|| Error(format!("{}: no eligible list {}", e.event_id, e.rules.eligible_list)))?;
        if !list.is_empty() {
            out.push(Param {
                name: "cars".into(),
                value: Value::List(list.iter().map(|&c| Value::Text(car_id(c))).collect()),
            });
        }
    }
    Ok(out)
}

/// The license an entry needs (GT2's rule value 1 B to 6 S), as a content ID.
fn license_needed(e: &ClassicEvent) -> Result<Option<String>, Error> {
    match e.rules.licence_required {
        0 => Ok(None),
        l @ 1..=6 => Ok(Some(license_id(LICENSES[usize::from(l) - 1].0))),
        l => Err(Error(format!("{}: license level {l}", e.event_id))),
    }
}

fn prizes(e: &ClassicEvent, condition: &str, pick: &str) -> Vec<Prize> {
    e.prize_cars
        .iter()
        .filter(|&&c| c != 0)
        .map(|&c| Prize {
            car: car_id(c),
            condition: condition.into(),
            pick: pick.into(),
        })
        .collect()
}

fn scale() -> Vec<Param> {
    vec![int("scale", CREDIT_SCALE)]
}

/// The generic records of GT2's events and licenses. `classic` is the `gt2-classic-event-rules` record (its
/// `events`, and its `opponents` for the listed cars); `t` the tables it does not hold.
pub fn career_records(classic: &Gt2Classic, t: &CareerTables) -> Result<CareerRecords, Error> {
    let all = classic
        .events
        .as_ref()
        .ok_or_else(|| Error(format!("{}: no event records", classic.id)))?;
    let mut out = CareerRecords::default();
    let license_prize = |id: &str| LICENSES.iter().position(|l| id == format!("{}00", l.1));

    // GT Mode: GT2's event order is the IDs sorted (the overlay's table; the test checks it)
    let mut gt: Vec<(usize, &ClassicEvent)> = all
        .iter()
        .filter(|e| e.source == EventSource::GtMode)
        .enumerate()
        .collect();
    gt.sort_by(|a, b| a.1.event_id.cmp(&b.1.event_id));
    let mut license_prizes: [Option<(usize, &ClassicEvent)>; 6] = [None; 6];
    let mut order = 0u32;
    let mut i = 0;
    while i < gt.len() {
        let (index, e) = gt[i];
        i += 1;
        if let Some(l) = license_prize(&e.event_id) {
            license_prizes[l] = Some((index, e));
            continue;
        }
        let needs = |prefixes: &[String], needs: &[String]| -> Option<Vec<String>> {
            prefixes
                .iter()
                .any(|p| !p.is_empty() && e.event_id.starts_with(p.as_str()))
                .then(|| needs.iter().map(|n| event_id(n)).collect())
        };
        let requires = needs(&t.pro_league_prefixes, &t.pro_league_needs)
            .or_else(|| needs(std::slice::from_ref(&t.world_cup_prefix), &t.world_cup_needs))
            .unwrap_or_default();
        let mut entry = rules(e, t)?;
        if !requires.is_empty() {
            entry.push(int("requires_place", 1));
        }
        let free = t
            .free_race_prefixes
            .iter()
            .any(|p| !p.is_empty() && e.event_id.starts_with(p.as_str()));
        // GT2's cup prefix: the ID without its race digits (`GJL0002`: `GJL`; a championship: its series ID)
        let b = e.event_id.as_bytes();
        let group = match series_of(&e.event_id) {
            Some((series, _)) => series.to_string(),
            None if b.len() >= 7 && b[b.len() - 4..].iter().all(u8::is_ascii_digit) => {
                e.event_id[..b.len() - 4].to_string()
            }
            None => e.event_id.clone(),
        };
        let mut ev = Event {
            id: event_id(&e.event_id),
            names: Vec::new(),
            kind: EventKind::Race,
            group: Some(group),
            order,
            races: vec![race(e, classic, t)?],
            license: license_needed(e)?,
            requires,
            rules: entry,
            rewards: Rewards {
                credits_by_place: e.rules.prizes_hundreds.iter().map(|&p| u32::from(p)).collect(),
                params: scale(),
                ..Default::default()
            },
            params: vec![text("source", source_name(e.source)), text("native_id", &e.event_id)],
            rows: vec![row(e, index)],
        };
        order += 1;
        if let Some((series, round)) = series_of(&e.event_id) {
            if round != 1 {
                return Err(Error(format!("{}: a championship round with no race 01", e.event_id)));
            }
            // the later rounds follow in ID order: each gives its course, laps and ID
            while let Some(&(index, r)) = gt.get(i) {
                match series_of(&r.event_id) {
                    Some((s, k)) if s == series => {
                        if k as usize != ev.races.len() + 1 {
                            return Err(Error(format!("{}: championship rounds out of order", r.event_id)));
                        }
                        ev.races.push(race(r, classic, t)?);
                        ev.rows.push(row(r, index));
                        i += 1;
                    }
                    _ => break,
                }
            }
            ev.id = event_id(series);
            ev.kind = EventKind::Series;
            ev.params[1] = text("native_id", series);
            ev.rewards.points_by_place = t.points.clone();
            ev.rewards.bonus = Some(u32::from(e.championship_bonus_hundreds));
            ev.rewards.prizes = prizes(e, "series_win", "random_one");
        } else {
            ev.kind = if t.machine_tests.contains(&e.event_id) {
                EventKind::MachineTest
            } else if free {
                EventKind::FreeRun
            } else if e.rules.rally != 0 {
                EventKind::Rally
            } else if tire_wear_on(&e.rules.tire_wear) {
                EventKind::Endurance
            } else {
                EventKind::Race
            };
            ev.rewards.prizes = prizes(e, "win", "random_one");
        }
        let native = match &ev.params[1].value {
            Value::Text(t) => t.clone(),
            _ => String::new(),
        };
        if let Some((name, page)) = eventnames::of(&native) {
            ev.names = vec![("en-US".into(), name.into())];
            ev.params.extend(page.map(|p| text("page", p)));
        }
        out.events.push(ev);
    }

    // the licenses and their tests
    let mut tests: Vec<Vec<(u8, String)>> = vec![Vec::new(); 6];
    for (index, e) in all.iter().filter(|e| e.source == EventSource::Licence).enumerate() {
        let l = e
            .licence
            .ok_or_else(|| Error(format!("{}: a license test with no license", e.event_id)))?;
        // record order S, IA, IB, IC, A, B: the ladder's is the reverse
        let level = 5usize
            .checked_sub(usize::from(l.licence))
            .ok_or_else(|| Error(format!("{}: license {}", e.event_id, l.licence)))?;
        let id = event_id(&e.event_id);
        tests[level].push((l.test, id.clone()));
        out.events.push(Event {
            id,
            names: Vec::new(),
            kind: EventKind::LicenseTest,
            group: Some(LICENSES[level].0.to_string()),
            order: u32::from(l.test),
            races: vec![race(e, classic, t)?],
            license: None,
            requires: Vec::new(),
            rules: rules(e, t)?,
            rewards: Rewards::default(),
            params: vec![text("source", source_name(e.source)), text("native_id", &e.event_id)],
            rows: vec![row(e, index)],
        });
    }
    for (level, (name, prefix)) in LICENSES.iter().enumerate() {
        let mut ids = std::mem::take(&mut tests[level]);
        ids.sort();
        let (rewards, rows) = match license_prizes[level] {
            Some((index, e)) => (
                Rewards {
                    // GT2 gives the first car of the prize record (`8004DE24`), never the others
                    prizes: prizes(e, "all_gold", "all").into_iter().take(1).collect(),
                    ..Default::default()
                },
                vec![row(e, index)],
            ),
            None => (Rewards::default(), Vec::new()),
        };
        out.licenses.push(License {
            id: license_id(name),
            names: vec![("en-US".into(), LICENSE_NAMES[level].into())],
            level: name.to_string(),
            order: level as u32,
            requires: level
                .checked_sub(1)
                .map(|p| vec![license_id(LICENSES[p].0)])
                .unwrap_or_default(),
            tests: ids.into_iter().map(|x| x.1).collect(),
            rewards,
            params: vec![text("held_rule", "all_passed"), text("native_prefix", prefix)],
            rows,
        });
    }

    // Arcade
    let picks = classic.picks.as_ref();
    for (index, e) in all.iter().filter(|e| e.source == EventSource::Arcade).enumerate() {
        let road = picks.is_some_and(|p| p.arcade_events.iter().flatten().any(|x| *x == e.event_id));
        let trial = picks.is_some_and(|p| p.time_trial_event == e.event_id);
        let credits: Vec<u32> = e.rules.prizes_hundreds.iter().map(|&p| u32::from(p)).collect();
        let pays = credits.iter().any(|&c| c != 0);
        out.events.push(Event {
            id: event_id(&e.event_id),
            names: Vec::new(),
            kind: if trial {
                EventKind::ArcadeTimeTrial
            } else if road {
                EventKind::ArcadeRace
            } else {
                EventKind::Other("arcade".into())
            },
            group: Some("arcade".into()),
            order: index as u32,
            races: vec![race(e, classic, t)?],
            license: license_needed(e)?,
            requires: Vec::new(),
            rules: rules(e, t)?,
            rewards: Rewards {
                credits_by_place: if pays { credits } else { Vec::new() },
                prizes: prizes(e, "win", "random_one"),
                params: if pays { scale() } else { Vec::new() },
                ..Default::default()
            },
            params: vec![text("source", source_name(e.source)), text("native_id", &e.event_id)],
            rows: vec![row(e, index)],
        });
    }

    let mut seen = BTreeSet::new();
    for id in out.events.iter().map(|e| &e.id).chain(out.licenses.iter().map(|l| &l.id)) {
        if !seen.insert(id.as_str()) {
            return Err(Error(format!("{id}: two records with one content ID")));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
