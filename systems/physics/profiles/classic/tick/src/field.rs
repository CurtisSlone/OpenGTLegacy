//! The field: GT2's opponent pick and its race builders, on OVol's `Gt2Classic` records
//! (version 4: the opponent records, the pick tables, the Arcade part rows, the car colors).
//!
//! The earlier port's code this follows:
//!
//! * the opponent draw: gt2-events `build.rs` (`draw_field`, the `Field` source of `classic_core::rng::pick_opponent`)
//!   and `carinfo.rs` (`CarCatalog`, `sold_in`, `color_by_letter`, GT2's search that answers entry 0 for a car it
//!   lacks);
//! * the opponent's set-up: gt2-cardb `build.rs` `enemy_setup` and `db.rs` `CAR_RECORD_SLOT` (the record's part
//!   order to the set-up's), gt2-game `tune.rs` `entry_tune_in` (Arcade opponents on Arcade's own parts);
//! * the races: gt2-events `build.rs` `build_event` (GT Mode: six picks, grid 5 - slot, slot 0 the player's) and
//!   `arcade/mod.rs` `RoadRaceBuilder` (kind 4: the level and class's event, the player at grid 5, five picks) and
//!   `TimeTrialBuilder` (kind 6: one car, a rolling start, 100 laps), gt2-game `start.rs` (`start_jingle`,
//!   `jingle_hold`).

use classic_core::rng::Taken;
use race::field::{Catalog, GhostCar, Level, Pick, REGION_US, TitleRace, draw_field};
use ovol::models::records::gt2_classic as rec;
use ovol::models::records::gt2_rows::CarRows;

use cardb::build;
use cardb::fit::Fitter;
use cardb::shop::{DIRT_TIRES, kind_of};
use cardb::tune::{FrontRear, PartKind, PartStages, SetupFlags, Tune};
use super::load::{ClassicData, EntryCar, LoadError, RaceBuild, RaceOptions, RaceStart, base_hold, event_rules};
use super::resources::{DriverKind, Session, TireWear};
use race::resources::{MachineTest, RaceKind};

fn err(s: impl Into<String>) -> LoadError {
    LoadError(s.into())
}

/// Where each set-up slot's part index sits in an opponent record (slot k = `PartKind::ALL[k]`;
/// byte offsets).
const CAR_RECORD_SLOT: [usize; 27] = [
    0x04, 0x06, 0x08, 0x0A, 0x10, 0x1E, 0x28, 0x2A, 0x26, 0x30, 0x32, 0x0C, 0x0E, 0x12, 0x14, 0x16, 0x18, 0x1A, 0x1C,
    0x20, 0x22, 0x24, 0x2E, 0x2C, 0x34, 0x36, 0x38,
];

/// An opponent record's parts in the set-up's slot order.
pub fn record_parts(o: &rec::OpponentCar) -> PartStages {
    let mut p = PartStages::default();
    for (k, off) in PartKind::ALL.iter().zip(CAR_RECORD_SLOT) {
        p.set(*k, o.parts[(off - 4) / 2]);
    }
    p
}

/// `80076E6C`: an opponent's set-up: the stock set-up of its parts, its own settings and power multiplier, the
/// opponent flag.
pub fn opponent_tune(rows: &CarRows, o: &rec::OpponentCar) -> Result<Tune, LoadError> {
    let mut t = cardb::build::stock_setup_parts(rows, record_parts(o), o.final_drive as u8)
        .map_err(|e| err(format!("opponent {:#x}: {e}", o.car)))?;
    let s = &mut t.settings;
    s.final_drive = o.final_drive;
    s.auto_gear_level = o.auto_level;
    s.lsd_initial = FrontRear::new(o.lsd[0], o.lsd[3]);
    s.lsd_accel = FrontRear::new(o.lsd[1], o.lsd[4]);
    s.lsd_decel = FrontRear::new(o.lsd[2], o.lsd[5]);
    s.downforce = FrontRear::new(o.downforce[0], o.downforce[1]);
    s.camber = FrontRear::new(o.camber[0], o.camber[1]);
    s.toe = FrontRear::new(o.toe[0], o.toe[1]);
    s.ride_height = FrontRear::new(o.ride_height[0], o.ride_height[1]);
    s.spring = FrontRear::new(o.springs[0], o.springs[1]);
    s.dampers = o.dampers;
    s.stabilizer = FrontRear::new(o.stabilizers[0], o.stabilizers[1]);
    s.asc = o.asc;
    s.tcs = o.tcs;
    t.power_multiplier = o.power_multiplier;
    t.write_back.flags.0 |= SetupFlags::OPPONENT;
    Ok(t)
}

/// GT2's Arcade list of a car (0 S, 1 A, 2 B, 3 C, 6 race and rally cars), by its first list (None: not in GT2's
/// Arcade lists).
pub fn arcade_class(t: &rec::PickTables, car: u32) -> Option<u8> {
    t.arcade_classes
        .iter()
        .position(|l| {
            l.iter()
                .any(|c| cardb::ids::CarId::from_code(c).is_some_and(|id| id.0 == car))
        })
        .map(|k| k as u8)
}

/// The event column of an Arcade list: S, A, B, C as listed; the race and rally cars race class S's event (GT2's
/// Arcade reads class 0 for them).
pub fn event_class(list: u8) -> u8 {
    if list <= 3 { list } else { 0 }
}

/// A car's shown power per tonne in GT2's stored unit (PS / t; the garage's peak power), None when its spec has no
/// torque curve or no weight.
pub fn power_per_tonne(spec: &cardb::race_spec::RaceSpec) -> Option<f64> {
    if cardb::engine::engine_block(spec).omega.is_empty() || spec.body.weight.0 <= 0 {
        return None;
    }
    let ps = cardb::engine::shown_power(spec).power_ps;
    Some(f64::from(ps) * 1000.0 / f64::from(spec.body.weight.0))
}

impl ClassicData {
    fn picks_tables(&self) -> Result<&rec::PickTables, LoadError> {
        self.picks
            .as_ref()
            .ok_or_else(|| err("gt2-classic-event-rules: no pick tables (install GT2 item version 11 or later)"))
    }

    fn opponent_list(&self, source: rec::EventSource) -> Result<&[rec::OpponentCar], LoadError> {
        self.opponents
            .iter()
            .find(|l| l.source == source)
            .map(|l| l.cars.as_slice())
            .ok_or_else(|| err("gt2-classic-event-rules: no opponent records (install GT2 item version 11 or later)"))
    }

    /// The pick's catalog for a database's opponents.
    pub fn catalog(&self, source: rec::EventSource) -> Result<Catalog<'_>, LoadError> {
        Ok(Catalog {
            opponents: self.opponent_list(source)?,
            colors: self
                .car_colors
                .as_deref()
                .ok_or_else(|| err("gt2-classic-cars: no car colors (install GT2 item version 11 or later)"))?,
            letters: &self.picks_tables()?.color_letters,
            region: REGION_US,
        })
    }

    /// The part rows a database's opponents are built on: GT Mode's car database, or Arcade's own parts.
    pub fn parts_of(&self, source: rec::EventSource) -> Result<&CarRows, LoadError> {
        match source {
            rec::EventSource::Arcade => self
                .arcade_parts
                .as_ref()
                .ok_or_else(|| err("gt2-classic-cars: no Arcade part rows (install GT2 item version 11 or later)")),
            _ => Ok(&self.cars),
        }
    }

    /// An event record by source and ID.
    pub fn event(&self, source: rec::EventSource, id: &str) -> Option<&rec::ClassicEvent> {
        self.events.iter().find(|e| e.source == source && e.event_id == id)
    }

    /// The event column for a car GT2's Arcade does not list (G6's rule): the class
    /// (S, A, B, C) whose Normal event's listed opponents, on their own set-ups, have the mean power per tonne nearest the
    /// player's car. Class B when nothing can be measured.
    pub fn class_by_power(&self, player: &EntryCar) -> u8 {
        let Some(own) = power_per_tonne(&player.spec) else {
            return 2;
        };
        let Ok(t) = self.picks_tables() else {
            return 2;
        };
        let src = rec::EventSource::Arcade;
        let (Ok(list), Ok(rows)) = (self.opponent_list(src), self.parts_of(src)) else {
            return 2;
        };
        let mut best: Option<(f64, u8)> = None;
        for class in 0..4u8 {
            let id = t
                .arcade_events
                .get(Level::Normal as usize)
                .and_then(|r| r.get(usize::from(class)))
                .cloned()
                .unwrap_or_default();
            let Some(ev) = self.event(src, &id) else { continue };
            let ratios: Vec<f64> = ev
                .cars
                .iter()
                .take(16)
                .filter_map(|w| usize::from(w.entry as u16).checked_sub(1).and_then(|k| list.get(k)))
                .filter_map(|o| opponent_tune(rows, o).ok())
                .filter_map(|tune| cardb::build::race_spec(rows, &tune).ok())
                .filter_map(|(spec, _)| power_per_tonne(&spec))
                .collect();
            if ratios.is_empty() {
                continue;
            }
            let mean = ratios.iter().sum::<f64>() / ratios.len() as f64;
            let d = (mean - own).abs();
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, class));
            }
        }
        best.map_or(2, |(_, c)| c)
    }

    /// The event column a player's car races in Arcade's road race: its Arcade list's ([`arcade_class`],
    /// [`event_class`]), else [`ClassicData::class_by_power`].
    pub fn player_class(&self, player: &EntryCar) -> u8 {
        match self.picks.as_ref().and_then(|t| arcade_class(t, player.car)) {
            Some(l) => event_class(l),
            None => self.class_by_power(player),
        }
    }

    /// An opponent's car as a race entry: its set-up on its database's parts, race init's spec on the body raced.
    pub fn opponent_entry(&self, source: rec::EventSource, p: &Pick, grid: u8) -> Result<EntryCar, LoadError> {
        let list = self.opponent_list(source)?;
        let o = usize::from(p.entry)
            .checked_sub(1)
            .and_then(|k| list.get(k))
            .ok_or_else(|| err(format!("no opponent record {}", p.entry)))?;
        let rows = self.parts_of(source)?;
        let tune = opponent_tune(rows, o)?;
        let (spec, back) = cardb::build::race_spec(rows, &tune).map_err(|e| err(e.to_string()))?;
        let model = self
            .model(p.body)
            .ok_or_else(|| err(format!("no model box for car {:#x}", p.body)))?;
        let spec = super::load::race_init_spec(spec, &self.gear_fill, model);
        let clicks = super::load::damper_clicks(rows, &tune, &spec);
        Ok(EntryCar {
            car: p.body,
            spec,
            model: *model,
            transmission: 0,
            driver: DriverKind::Ai,
            clicks,
            grid: Some(grid),
            color: p.color,
            sound: back.muffler_sound,
        })
    }

    /// The start jingle's hold for a race with a hold (`jingle_hold`): track 12 (10 on
    /// GT Mode's one-make course), 60 x its whole seconds; never shorter than the base hold.
    pub fn jingle_hold(&self, hold: u16, session: Session, course_stem: &str) -> u16 {
        if hold == 0 {
            return 0;
        }
        let track = if session == Session::GtMode && course_stem == self.one_make_course {
            10
        } else {
            12
        };
        let j = self
            .xa_tracks
            .get(track)
            .map_or(0, |&(a, b)| (60 * b.wrapping_sub(a).div_ceil(75)) as u16);
        hold.max(j)
    }

    /// A GT Mode event's race: six picks on the field
    /// seed (grid 5 - slot), slot 0 the player's car (`player`, its grid kept), the event's rules, the start jingle's
    /// hold. Returns the build and the picks (slot 0's thrown away, as GT2 does).
    pub fn event_race(
        &self,
        id: &str,
        player: EntryCar,
        seed: u32,
        options: RaceOptions,
    ) -> Result<(RaceBuild, Vec<Pick>), LoadError> {
        let src = rec::EventSource::GtMode;
        let ev = self
            .event(src, id)
            .ok_or_else(|| err(format!("no GT Mode event {id}")))?;
        let cat = self.catalog(src)?;
        let picks = draw_field(&cat, &self.cars, &ev.cars, &[], 6, seed);
        let mut entries = Vec::new();
        for (slot, p) in picks.iter().enumerate() {
            let grid = (5 - slot) as u8;
            if slot == 0 {
                entries.push(EntryCar {
                    grid: Some(grid),
                    driver: DriverKind::Player1,
                    ..player.clone()
                });
            } else {
                entries.push(self.opponent_entry(src, p, grid)?);
            }
        }
        let rules = event_rules(&ev.rules);
        let standing = rules.start_speed_kmh == 0;
        let index = self
            .events
            .iter()
            .filter(|e| e.source == src)
            .position(|e| e.event_id == id)
            .unwrap_or(0);
        let hold = self.jingle_hold(base_hold(RaceKind::Race, standing), Session::GtMode, &ev.course);
        Ok((
            RaceBuild {
                kind: RaceKind::Race,
                course_stem: ev.course.clone(),
                event_id: ev.event_id.clone(),
                board_set: ev.board_set.clone(),
                standing_start: standing,
                rules,
                options,
                licence: None,
                entries,
                wide_math: false,
                own_ai: false,
                pit_rescue: false,
                pits_two: false,
                early_braking: false,
                full_distance: false,
                minutes: None,
                tire_wear: TireWear::Event,
                start: RaceStart {
                    session: Session::GtMode,
                    hold: Some(hold),
                    event: Some(super::ids::EventId(index as u32)),
                    event_index: index as i16,
                    board_seed: 0,
                    catch_up: 0,
                },
            },
            picks,
        ))
    }

    /// [`ClassicData::event_race`] on course `course_stem` over `laps` laps: a course drawn from GT2's random list, or a
    /// championship's round (GT2 builds every round from race 01's record, with the round's course and laps).
    #[allow(clippy::too_many_arguments)]
    pub fn event_race_on(
        &self,
        id: &str,
        course_stem: &str,
        laps: u8,
        player: EntryCar,
        seed: u32,
        options: RaceOptions,
    ) -> Result<(RaceBuild, Vec<Pick>), LoadError> {
        let (mut b, picks) = self.event_race(id, player, seed, options)?;
        b.course_stem = course_stem.to_string();
        b.rules.laps = laps;
        b.start.hold = Some(self.jingle_hold(
            base_hold(RaceKind::Race, b.standing_start),
            Session::GtMode,
            course_stem,
        ));
        Ok((b, picks))
    }

    /// Another title's race on GT2's terms, from what its record gives (`r`): the player last on the grid and an entry
    /// for each opponent, which the caller fills (a copy of the player's car until then); the AI's and the rubber
    /// band's bytes, the points and the boards from GT2's own event `r.like`, which the title has none of.
    pub fn title_race(
        &self,
        r: &TitleRace<'_>,
        course_stem: &str,
        player: EntryCar,
        options: RaceOptions,
    ) -> Result<RaceBuild, LoadError> {
        let src = rec::EventSource::GtMode;
        let ev = self.event(src, r.like).ok_or_else(|| err(format!("no GT Mode event {}", r.like)))?;
        let last = r.cars.checked_sub(1).ok_or_else(|| err(format!("{}: a race of no cars", r.id)))?;
        let mut entries = vec![EntryCar { grid: Some(last), driver: DriverKind::Player1, ..player.clone() }];
        entries.extend((0..last).rev().map(|k| EntryCar { grid: Some(k), driver: DriverKind::Ai, ..player.clone() }));
        let mut rules = event_rules(&ev.rules);
        rules.laps = r.laps;
        rules.start_speed_kmh = r.start_speed_kmh;
        rules.eligible_list = 0;
        rules.drivetrain = 0;
        rules.prizes.clear();
        if !r.tire_wear {
            rules.tire_wear = Default::default();
        }
        let standing = r.start_speed_kmh == 0;
        let hold = self.jingle_hold(base_hold(RaceKind::Race, standing), Session::GtMode, course_stem);
        Ok(RaceBuild {
            kind: RaceKind::Race,
            course_stem: course_stem.to_string(),
            event_id: r.id.to_string(),
            board_set: ev.board_set.clone(),
            standing_start: standing,
            rules,
            options,
            licence: None,
            entries,
            wide_math: false,
            own_ai: false,
            pit_rescue: false,
            pits_two: false,
            early_braking: false,
            full_distance: false,
            minutes: r.minutes,
            tire_wear: TireWear::Event,
            start: RaceStart {
                session: Session::GtMode,
                hold: Some(hold),
                event: None,
                event_index: -1,
                board_seed: 0,
                catch_up: 0,
            },
        })
    }

    /// A GT Mode rally's race (kind 11, the earlier port's `build_event` then the pre-race page's Start Race): the
    /// player's car and the ghost, whose input is the runner's ([`super::session::Runner::ghost`]). As GT2 builds
    /// it: the event's field is drawn as any other's and the ghost file's car (`ghost`) put in slot 1's place, but
    /// slot 1's race spec stays the one built for the drawn opponent (ovl4 `80013108` makes the player's alone
    /// again): the event's own entry, the same car as in the file with its parts for the event (its dirt tires).
    pub fn rally_race(
        &self,
        id: &str,
        player: EntryCar,
        ghost: GhostCar,
        seed: u32,
        options: RaceOptions,
    ) -> Result<RaceBuild, LoadError> {
        let (mut b, _) = self.event_race(id, player, seed, options)?;
        b.kind = RaceKind::Rally;
        b.entries.truncate(2);
        let e = b.entries.get_mut(1).ok_or_else(|| err(format!("{id}: no opponent")))?;
        if e.car != ghost.car {
            // DO70002 alone: the event lists another Peugeot 206 than its run was driven in, and in GT2 the run, played
            // on that one's spec, hits a wall at the start. Here it has its own car, stock
            // on dirt tires, and finishes.
            let bad = |e: &dyn std::fmt::Display| err(format!("{id}: the ghost's car: {e}"));
            let tires = kind_of("tires").ok_or_else(|| bad(&"no tires in GT2's parts"))?;
            let fitter = Fitter::new(&self.cars, &self.gear_fill, ghost.car).map_err(|e| bad(&e))?;
            let row = build::car_row(&self.cars, ghost.car).map_err(|e| bad(&e))?;
            let mut tune = build::stock_setup(&self.cars, row).map_err(|e| bad(&e))?;
            fitter.fit(&mut tune, tires, DIRT_TIRES).map_err(|e| bad(&e))?;
            let own = self.free_drive_tuned(ghost.car, ghost.car, &tune, &b.course_stem, options, ghost.transmission)?;
            *e = own.entries.into_iter().next().ok_or_else(|| bad(&"no entry"))?;
        }
        e.grid = Some(ghost.grid);
        e.color = ghost.color;
        e.transmission = ghost.transmission;
        e.driver = DriverKind::Ghost;
        Ok(b)
    }

    /// Arcade's road race (kind 4): the level and class's event (rules, board set,
    /// opponents), the player at grid 5, five picks on Arcade's own opponents with the player's car in the repeat
    /// check (grid 4 - k), laps from the request. `class`: the player's Arcade class (0 S, 1 A, 2 B, 3 C; a race car
    /// reads class S's event). Returns the build and the picks.
    pub fn arcade_race(
        &self,
        player: EntryCar,
        course_stem: &str,
        level: Level,
        class: u8,
        laps: u8,
        seed: u32,
        options: RaceOptions,
    ) -> Result<(RaceBuild, Vec<Pick>), LoadError> {
        let t = self.picks_tables()?;
        let k = level as usize * 4 + usize::from(class.min(3));
        let id = t
            .arcade_events
            .get(k / 4)
            .and_then(|r| r.get(k % 4))
            .cloned()
            .unwrap_or_default();
        let src = rec::EventSource::Arcade;
        let ev = self
            .event(src, &id)
            .ok_or_else(|| err(format!("no Arcade event {id:?}")))?;
        let cat = self.catalog(src)?;
        let taken = [Taken {
            entry: 0,
            car: player.car,
        }];
        let picks = draw_field(&cat, self.parts_of(src)?, &ev.cars, &taken, 5, seed);
        let mut entries = vec![EntryCar {
            grid: Some(5),
            driver: DriverKind::Player1,
            ..player
        }];
        for (k, p) in picks.iter().enumerate() {
            entries.push(self.opponent_entry(src, p, (4 - k) as u8)?);
        }
        let mut rules = event_rules(&ev.rules);
        rules.laps = laps;
        let standing = rules.start_speed_kmh == 0;
        let hold = self.jingle_hold(base_hold(RaceKind::ArcadeRace, standing), Session::Arcade, course_stem);
        Ok((
            RaceBuild {
                kind: RaceKind::ArcadeRace,
                course_stem: course_stem.to_string(),
                event_id: id,
                board_set: ev.board_set.clone(),
                standing_start: standing,
                rules,
                options,
                licence: None,
                entries,
                wide_math: false,
                own_ai: false,
                pit_rescue: false,
                pits_two: false,
                early_braking: false,
                full_distance: false,
                minutes: None,
                tire_wear: TireWear::Event,
                start: RaceStart {
                    session: Session::Arcade,
                    hold: Some(hold),
                    event: None,
                    event_index: -1,
                    board_seed: 0,
                    catch_up: 0,
                },
            },
            picks,
        ))
    }

    /// GT2's Machine Test `test` (kinds 7 to 9; ovl4 `80012C6C`): the test's own record
    /// (`G400`, `G1000`, `GMAX`) with its course and board set, one lap, a standing start, the player's car alone at
    /// grid 0.
    pub fn machine_test(
        &self,
        test: MachineTest,
        player: EntryCar,
        options: RaceOptions,
    ) -> Result<RaceBuild, LoadError> {
        let id = test.event_id();
        let ev = self
            .event(rec::EventSource::GtMode, id)
            .ok_or_else(|| err(format!("no Machine Test {id}")))?;
        let kind = RaceKind::MachineTest(test);
        let mut rules = event_rules(&ev.rules);
        rules.laps = 1;
        Ok(RaceBuild {
            kind,
            course_stem: ev.course.clone(),
            event_id: ev.event_id.clone(),
            board_set: ev.board_set.clone(),
            standing_start: true,
            rules,
            options,
            licence: None,
            entries: vec![EntryCar {
                grid: Some(0),
                driver: DriverKind::Player1,
                ..player
            }],
            wide_math: false,
            own_ai: false,
            pit_rescue: false,
            pits_two: false,
            early_braking: false,
            full_distance: false,
            minutes: None,
            tire_wear: TireWear::Event,
            start: RaceStart {
                session: Session::GtMode,
                hold: Some(self.jingle_hold(base_hold(kind, true), Session::GtMode, &ev.course)),
                event: None,
                event_index: -1,
                board_seed: 0,
                catch_up: 0,
            },
        })
    }

    /// Arcade's time trial (kind 6): the time trial event's rules and board set, one car
    /// at grid 0, a rolling start (no hold: the clock waits for the first line), 100 laps.
    pub fn time_trial(
        &self,
        player: EntryCar,
        course_stem: &str,
        options: RaceOptions,
    ) -> Result<RaceBuild, LoadError> {
        let id = self
            .picks_tables()
            .map(|t| t.time_trial_event.clone())
            .unwrap_or_default();
        let ev = self.event(rec::EventSource::Arcade, &id);
        let mut rules = ev.map(|e| event_rules(&e.rules)).unwrap_or_default();
        rules.laps = 100;
        Ok(RaceBuild {
            kind: RaceKind::TimeTrial,
            course_stem: course_stem.to_string(),
            event_id: id,
            board_set: ev.map(|e| e.board_set.clone()).unwrap_or_default(),
            standing_start: false,
            rules,
            options,
            licence: None,
            entries: vec![EntryCar {
                grid: Some(0),
                driver: DriverKind::Player1,
                ..player
            }],
            wide_math: false,
            own_ai: false,
            pit_rescue: false,
            pits_two: false,
            early_braking: false,
            full_distance: false,
            minutes: None,
            tire_wear: TireWear::Event,
            start: RaceStart {
                session: Session::Arcade,
                hold: Some(0),
                event: Some(super::ids::EventId(0)),
                event_index: 0,
                board_seed: 0,
                catch_up: 0,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_race_flow_reads_the_racing_modification_where_the_set_up_does() {
        let mut o = rec::OpponentCar::default();
        for (k, p) in o.parts.iter_mut().enumerate() {
            *p = 100 + k as u16;
        }
        assert_eq!(race::field::racing_modify(&o), record_parts(&o).get(PartKind::RacingModify));
    }
}
