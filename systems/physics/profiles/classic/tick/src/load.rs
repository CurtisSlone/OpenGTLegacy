//! The GT2 edge at race load: GT2's integer race structures built from OVol's `Gt2Classic` records
//! and nothing else. It reads the records: the program tables (`gt2-classic`), the car rows and model boxes
//! (`gt2-classic-cars`), the event records (`gt2-classic-event-rules`), the demos (`gt2-classic-demos`) and each
//! course's block.

use std::sync::Arc;

use ovol::models::records::gt2_classic as rec;
use ovol::models::records::gt2_rows::CarRows;

use super::ai::lines::LineFallback;
use super::camera::{CameraTables, ChaseOffset, OnboardRow};
use cardb::RaceSpec;
use cardb::build;
use cardb::from_rows;
use cardb::gearbox::race_init_refill;
use cardb::tune::Tune;
use super::classic::ClassicTables;
use super::components::car::{ControlSource, Entrant};
use super::components::spec::DamperClick;
use super::course::Course;
use super::ids::{CarId, CourseKey, GridSlot};
use race::grid::{self, GT2, MOST};
use race::ids::PlayerId;
use super::physics::classic::start::CarModelFacts;
use super::physics::race_tables;
use super::physics::spec_expand::{self, OverlayTables, SpecContext, SpecDriver};
use super::resources::{
    AiSeedRow, DriverKind, EntrySetup, RaceSetup, SeedBlock, Session, SetupOrigin, TireWear, TuneRef, TwoPlayerOptions,
    WallSpeedLoss, damage_class,
};
use race::resources::{CourseTiming, EventRules, HudFrameCounter, LapTable, RaceKind, TickRate};
use super::world::{SplitRules, World};
use classic_core::units::{Classic, CourseDistanceQ, Fields};

/// Why a race could not be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError(pub String);

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LoadError {}

fn err(s: impl Into<String>) -> LoadError {
    LoadError(s.into())
}

/// GT2's program tables in the shapes the classic tick reads, from the `gt2-classic` record.
#[derive(Clone, Debug)]
pub struct Tables {
    pub classic: Arc<ClassicTables>,
    pub overlay: OverlayTables,
    pub seed: SeedBlock,
    pub line_fallback: LineFallback,
    pub pedal_steps: [i16; 16],
    pub analog_curve: Vec<(i16, i16)>,
    pub smoke_fade: [i16; 16],
    pub camera: CameraTables,
}

impl Tables {
    /// From the record's tables part.
    pub fn new(t: &rec::RaceTables) -> Tables {
        Tables {
            classic: Arc::new(ClassicTables {
                sine: t.sine.clone(),
                atan: t.atan.clone(),
                atan_mirror: t.atan_mirror,
                atan_base: t.atan_base,
            }),
            overlay: OverlayTables {
                spring_map: t.spring_range,
                lsd_letters: t.lsd_letters,
                gear_fill: t.gear_fill,
            },
            seed: seed_block(&t.seed),
            line_fallback: LineFallback(t.line_fallback),
            pedal_steps: t.pedal_steps,
            analog_curve: t.analog_curve.iter().map(|p| (p.x, p.y)).collect(),
            smoke_fade: t.smoke_fade,
            camera: CameraTables {
                chase: t.chase.map(|c| ChaseOffset { up: c.up, back: c.back }),
                split_chase: t.split_chase.map(|c| ChaseOffset { up: c.up, back: c.back }),
                fov_h: t.fov_h,
                onboard: t.onboard.map(|o| OnboardRow {
                    offset: o.offset,
                    turn: o.turn,
                    tilt: o.tilt,
                }),
            },
        }
    }
}

/// The record's seed block in the tick's shape (its named effect bytes back in their stored order: the emitter
/// reads them as a row).
pub fn seed_block(s: &rec::SeedBlock) -> SeedBlock {
    let e = &s.effects;
    let mut fx = vec![
        e.squeal_side_gain,
        e.squeal_side_cap,
        e.squeal_spin_gain,
        e.squeal_lock_gain,
        e.squeal_slip_cap,
        e.squeal_slip_base,
        e.squeal_cap,
        e.squeal_floor,
        e.squeal_bump_gain,
    ];
    fx.extend(e.unread_a);
    for p in [
        e.smoke_angle_gain,
        e.smoke_angle_cap,
        e.smoke_spin_gain,
        e.smoke_lock_gain,
        e.smoke_slip_cap,
        e.smoke_slip_base,
        e.smoke_cap,
        e.smoke_floor,
        e.smoke_pulse,
    ] {
        fx.extend(p);
    }
    fx.extend([e.smoke_bump_gain, e.smoke_bump_cap]);
    fx.extend(e.unread_b);
    let mut effects = [0u8; 40];
    for (d, v) in effects.iter_mut().zip(fx) {
        *d = v;
    }
    let r = &s.pedal_ramps;
    SeedBlock {
        air_factor_tenths: s.air_factor_tenths,
        slipstream_floor_tenths: s.slipstream_floor_tenths,
        wall_speed_loss: WallSpeedLoss {
            tarmac: s.wall_speed_loss_tarmac,
            dirt: s.wall_speed_loss_dirt,
        },
        unread_6: s.unread_a,
        rolling_curve_points: s.rolling_curve_points,
        rolling_curve_speed: s.rolling_curve_speed,
        rolling_curve_factor: s.rolling_curve_factor,
        bump_amplitude: s.bump_amplitude,
        rolling_resistance: s.rolling_resistance,
        bump_frequency: s.bump_frequency,
        off_road: s.off_road,
        ai_rows: s.ai_rows.map(|a| AiSeedRow {
            brake_margin: a.brake_margin,
            corner_gain_pct: a.corner_gain_pct,
            corner_offset_kmh: a.corner_offset_kmh,
            steering_gain_pct: a.steering_gain_pct,
            over_limit_throttle_cut_pct: a.over_limit_throttle_cut_pct,
            over_limit_brake_add_pct: a.over_limit_brake_add_pct,
            lookahead_full_speed_kmh: a.lookahead_full_speed_kmh,
            lookahead_min_m: a.lookahead_min_m,
            lookahead_max_m: a.lookahead_max_m,
            asc_gain_pct: a.asc_gain_pct,
            asc_threshold_pct: a.asc_threshold_pct,
            tcs_slope_tenths: a.tcs_slope_tenths,
            tcs_knee_pct: a.tcs_knee_pct,
            tcs_gain_tenths: a.tcs_gain_tenths,
            grip_mix_pct: a.grip_mix_pct,
            unread: a.unread,
        }),
        effects,
        pedal_ramp_centis: [
            r.throttle_up,
            r.throttle_down,
            r.brake_up,
            r.brake_down,
            r.handbrake_up,
            r.handbrake_down,
        ],
        unread_186: s.unread_b,
        steering: [s.steering.spring, s.steering.damping_tenths, s.steering.centering],
    }
}

/// A course's classic block as the tick's course (moved to the `course` crate at G5: `course::gt2::from_block`).
pub use course::gt2::from_block as course;

/// An event record's rules in the tick's shape (points by place are the race kind's, not the record's).
pub fn event_rules(r: &rec::EventRules) -> EventRules {
    EventRules {
        start_speed_kmh: r.start_speed_kmh,
        laps: r.laps,
        test_kind: r.test_kind,
        licence_required: r.licence_required,
        ai_grip: r.ai_grip,
        ai_throttle_cap: r.ai_throttle_cap,
        ai_brake_margin: r.ai_brake_margin,
        rubber_band: r.rubber_band,
        tire_wear: r.tire_wear,
        stop_box: r.stop_box,
        spare_38: r.spare,
        licence_targets: r.licence_targets,
        near_miss_limit: r.near_miss_limit,
        rally: r.rally,
        eligible_list: r.eligible_list,
        drivetrain: r.drivetrain,
        points: Vec::new(),
        prizes: r.prizes_hundreds.iter().map(|&p| u32::from(p) * 100).collect(),
    }
}

/// The model box values race start reads, after the level's scale: (z low, z high).
fn scaled_z(m: &rec::CarModelBox) -> (i32, i32) {
    let sh = i32::from(m.scale) - 16;
    let (z0, z1) = (i32::from(m.z[0]), i32::from(m.z[1]));
    if sh >= 0 {
        (z0 << sh, z1 << sh)
    } else {
        (z0 >> -sh, z1 >> -sh)
    }
}

/// The track from a wheel center's x and the tire's width code.
fn track_mm(width_code: u8, wheel_x: i16) -> i32 {
    let t = (i32::from(width_code) * 40960 + 20480) / 1000;
    let a = i32::from(wheel_x).abs();
    (((a - (t >> 1)) * 1000) >> 12) << 1
}

/// Race init's changes to a spec in the player's slot: the gearbox refill, then the box and both tracks from the
/// car's model.
pub fn race_init_spec(mut spec: RaceSpec, gear_fill: &[[u8; 6]; 8], m: &rec::CarModelBox) -> RaceSpec {
    race_init_refill(&mut spec, gear_fill);
    let (z0, z1) = scaled_z(m);
    spec.body.box_length.0 = ((z0.wrapping_neg().wrapping_mul(125) as u32) >> 9) as i16 as i32;
    spec.body.box_width.0 = ((z1.wrapping_mul(125) as u32) >> 9) as i16 as i32;
    spec.body.track[0].0 = track_mm(spec.tires[0].size.width_code, m.wheel_x[0]) as i16 as i32;
    spec.body.track[1].0 = track_mm(spec.tires[1].size.width_code, m.wheel_x[1]) as i16 as i32;
    spec
}

/// The race options a race reads from the player's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaceOptions {
    /// The set-up's race options bytes (language, Arcade damage and laps, tire damage, battle damage and laps,
    /// handicap, slow-car boost), as GT2 copies them from the save.
    pub options: [u8; 8],
    /// Pad vibration, players 1 and 2.
    pub vibration: [bool; 2],
}

impl Default for RaceOptions {
    /// A new game's settings: vibration on.
    fn default() -> Self {
        RaceOptions {
            options: [0; 8],
            vibration: [true; 2],
        }
    }
}

/// One car of a race: its car, its spec as race init hands it to the expansion, the model box and the
/// transmission (0 automatic, 1 manual).
#[derive(Clone, Debug)]
pub struct EntryCar {
    pub car: u32,
    pub spec: RaceSpec,
    pub model: rec::CarModelBox,
    pub transmission: u8,
    pub driver: DriverKind,
    /// Where the set-up's damper settings sit on their rows (modern's damper range reads them; classic does not).
    /// All unknown (position 0) for a stored spec.
    pub clicks: [[DamperClick; 2]; 2],
    /// The grid slot (None: the entry's index, as a free drive puts its one car on slot 0).
    pub grid: Option<u8>,
    /// The color letter code (0 for a car whose color is not picked).
    pub color: u8,
    /// A GT2 car's engine sound variant (set-up +0x78: the muffler stage, + 4 with a turbo kit); 0 otherwise. Sound only.
    pub sound: u8,
}

/// The set-up's damper settings on their rows (SETUP-MODERN): per axle,
/// bound then rebound, the low-speed step, the row's default and step count, when the spec's damper forces are the
/// rows' at the tune's settings (else unknown).
pub fn damper_clicks(db: &CarRows, tune: &Tune, spec: &RaceSpec) -> [[DamperClick; 2]; 2] {
    match build::fitted_rows(db, tune) {
        Ok(f) => damper_clicks_fitted(&f, tune, spec),
        Err(_) => [[DamperClick::default(); 2]; 2],
    }
}

/// [`damper_clicks`] on rows already found.
pub fn damper_clicks_fitted(f: &vehicle::PartRows, tune: &Tune, spec: &RaceSpec) -> [[DamperClick; 2]; 2] {
    let mut out = [[DamperClick::default(); 2]; 2];
    // bound front, rebound front, bound rear, rebound rear
    let rows = vehicle::fields::dampers(&f.suspension);
    let st = &tune.settings.dampers;
    for (a, axle) in out.iter_mut().enumerate() {
        for (d, click) in axle.iter_mut().enumerate() {
            let row = rows[2 * a + d];
            let steps = row.steps;
            let (lo, hi) = (st[4 * a + 2 * d], st[4 * a + 2 * d + 1]);
            let sd = if d == 0 {
                &spec.suspension[a].bound
            } else {
                &spec.suspension[a].rebound
            };
            if steps >= 2
                && sd.low_force == vehicle::fit::interp(row.low.min, row.low.max, steps, lo)
                && sd.high_force == vehicle::fit::interp(row.high.min, row.high.max, steps, hi)
            {
                *click = DamperClick {
                    step: lo,
                    default: row.low.default,
                    steps,
                };
            }
        }
    }
    out
}

/// A race to build: the set-up, the rules and the cars, on a course.
#[derive(Clone, Debug)]
pub struct RaceBuild {
    pub kind: RaceKind,
    pub course_stem: String,
    pub event_id: String,
    pub board_set: String,
    pub standing_start: bool,
    pub rules: EventRules,
    pub options: RaceOptions,
    pub licence: Option<(u8, u8)>,
    pub entries: Vec<EntryCar>,
    /// BIG-COURSES' wide math (psx-host `course_range.rs`): the split product's top part
    /// not clamped, on a course whose road reaches past GT2's +-2,048 m (`course::present::Presented::wide`). Off on
    /// GT2's own courses.
    pub wide_math: bool,
    /// The AI's cars get [`super::ai::recovery_fix::OwnAi`] (an imported course's race).
    pub own_ai: bool,
    /// With `own_ai`: [`super::ai::recovery_fix::OwnAi::pits`].
    pub pit_rescue: bool,
    /// With `own_ai`: [`super::ai::recovery_fix::OwnAi::pits_two`].
    pub pits_two: bool,
    /// With `own_ai`: [`super::ai::recovery_fix::OwnAi::brake_two`].
    pub early_braking: bool,
    /// The race is as long as its laps say: GT2's end after 2 hours, which it gives every race of 99 laps, is off.
    pub full_distance: bool,
    /// The race is by the clock: each car finishes at its first lap line after so many minutes, whatever
    /// `rules.laps` says. None: by laps, or GT2's own 2 hours.
    pub minutes: Option<u16>,
    /// Tire wear and cold tires: GT2's rule ([`TireWear::Event`]: the event's bytes), or the
    /// player's choice for this race.
    pub tire_wear: TireWear,
    /// The session, the race hold, the event and the boards' seed ([`RaceStart::default`] for a free drive or a
    /// license test: GT Mode's session, the base hold, no event).
    pub start: RaceStart,
}

/// What a field's race sets beside its cars (G6;`arcade/mod.rs` and gt2-game
/// `start.rs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RaceStart {
    pub session: Session,
    /// The race hold, fields (None: [`base_hold`]); a race with a start jingle holds for the jingle
    /// (`jingle_hold`).
    pub hold: Option<u16>,
    pub event: Option<super::ids::EventId>,
    pub event_index: i16,
    pub board_seed: u32,
    /// Split screen: GT2's slow car boost between the players (0 off, 1 or 2: the two-player race's option).
    pub catch_up: u8,
}

/// The lap limit of a race by the clock: the lap table and the HUD stop there, and the race ends at it
/// whatever the clock says. A day's race is on a course long enough (the game's test
/// `a_race_by_the_clock_ends_by_the_clock`).
const BY_THE_CLOCK: u16 = 999;

/// The hold before the start: 180 fields, 120 in a license test, 0 for a rolling start.
pub fn base_hold(kind: RaceKind, standing_start: bool) -> u16 {
    if !standing_start {
        0
    } else if kind == RaceKind::Licence {
        120
    } else {
        180
    }
}

/// GT2's course key: the stem hash (`h = rotl32(h, 6) + c`), as the set-up holds it.
pub fn course_key(stem: &str) -> u32 {
    ovol::models::records::codes::course_key(stem)
}

/// The world of a race, every car on its grid slot, on `course`: a GT2 course's
/// block ([`course`], `course::gt2::from_block`) or an imported course presented as GT2's (`course::present`). No
/// start jingle (free drive and license tests have none).
pub fn build_world(t: &Tables, course: &Course, b: &RaceBuild) -> Result<World<Classic>, LoadError> {
    if b.entries.is_empty() {
        return Err(err("a race with no car"));
    }
    if b.entries.len() > MOST {
        return Err(err(format!(
            "{} cars: {} at most",
            b.entries.len(),
            MOST
        )));
    }
    if course.sections.is_empty() || course.grid_slots.len() < b.entries.len().min(GT2) {
        return Err(err(format!(
            "course {}: no sections or too few grid slots",
            b.course_stem
        )));
    }
    let o = b.options.options;
    let (licence_class, licence_test) = b.licence.unwrap_or((5, 0));
    let entries: Vec<EntrySetup> = b
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| EntrySetup {
            car: CarId(e.car),
            color: e.color,
            grid: GridSlot(grid::slot(e.grid, i)),
            driver: e.driver,
            tune: TuneRef(i as u32),
            transmission: e.transmission,
        })
        .collect();
    let setup = RaceSetup {
        kind: b.kind,
        course: CourseKey(format!("{:08X}", course_key(&b.course_stem))),
        laps: if b.minutes.is_some() { BY_THE_CLOCK } else { u16::from(b.rules.laps) },
        standing_start: b.standing_start,
        tick_rate: TickRate::CLASSIC,
        fields_per_frame: Fields(2),
        entries,
        event: b.start.event,
        board_seed: b.start.board_seed,
        handicap: o[6],
        two_player: TwoPlayerOptions {
            boost: o[7],
            tire_wear: o[3],
        },
        origin: SetupOrigin {
            session: b.start.session,
            options: o,
            event_name: b.event_id.clone(),
            board_set: b.board_set.clone(),
            course_stem: b.course_stem.clone(),
            licence_class,
            licence_test,
            garage: -1,
            garage_slot: -1,
            event_index: if b.start.event.is_some() {
                b.start.event_index
            } else {
                -1
            },
            not_rally: true,
            ..SetupOrigin::default()
        },
    };
    let course = course.clone();
    let built = race_tables::build(&t.seed, t.line_fallback, &setup, &b.rules, course.dirt);
    let mut w = World::<Classic>::new(setup, built.rules.clone());
    let r = &mut w.race;
    r.surfaces = built.surfaces.clone();
    r.constants = built.constants.clone();
    r.ai_table = built.ai_table.clone();
    r.rubber_band = built.rubber_band;
    r.classic_tables = Some(t.classic.clone());
    // the race's tire wear switch: GT2's rule left as built, or the player's choice
    match b.tire_wear {
        TireWear::Event => {}
        TireWear::Off => r.constants.tire_wear = None,
        TireWear::On(bytes) => {
            if r.constants.tire_wear.is_none() {
                let forced = EventRules {
                    tire_wear: bytes,
                    ..EventRules::default()
                };
                r.constants.tire_wear = race_tables::tire_wear(&forced, course.dirt);
            }
        }
    }
    r.constants.pedal_steps = t.pedal_steps;
    r.constants.analog_curve = t.analog_curve.clone();
    r.constants.smoke_fade = t.smoke_fade;
    r.constants.vibration = b.options.vibration;
    let s = &r.setup;
    r.constants.race_damage_class = damage_class(
        s.kind.code(),
        s.origin.options[1],
        s.origin.options[4],
        s.origin.session.code(),
        course.dirt,
    );
    r.rules.points = race::results::CLASSIC_POINTS.to_vec();
    r.timing = CourseTiming {
        length: CourseDistanceQ(course.length),
        sector_lines: course.splits.iter().map(|&d| CourseDistanceQ(d)).collect(),
        point_to_point: course.point_to_point,
        dirt: course.dirt,
    };
    r.ai_lines = super::ai::lines::build_from_course(&course, &r.ai_table.line_fallback, &t.classic, [0; 10]);
    let rolling = race_tables::rolling_for_spec(&built.surfaces);
    let mut models = Vec::new();
    for (i, e) in b.entries.iter().enumerate() {
        let source = match e.driver {
            DriverKind::Ai => ControlSource::Ai,
            DriverKind::Ghost => ControlSource::Ghost,
            DriverKind::Player1 => ControlSource::Player(PlayerId(0)),
            DriverKind::Player2 => ControlSource::Player(PlayerId(1)),
            DriverKind::Player3 => ControlSource::Player(PlayerId(2)),
            DriverKind::Player4 => ControlSource::Player(PlayerId(3)),
        };
        let entrant = Entrant {
            car: CarId(e.car),
            grid: GridSlot(grid::slot(e.grid, i)),
            source,
            ghost: e.driver == DriverKind::Ghost,
            autopilot: false,
        };
        let cx = SpecContext {
            driver: if source == ControlSource::Ai {
                SpecDriver::Ai
            } else {
                SpecDriver::Other
            },
            event_ai_grip: built.rules.ai_grip,
            ai_grip_mix: built.ai_table.classes.map(|k| k.grip_mix.0 as i16),
            dirt_course: course.dirt,
            air_factor: built.constants.air_factor.0,
            rolling: &rolling,
            overlay: &t.overlay,
            tables: &t.classic,
        };
        let car_spec = spec_expand::expand(&e.spec, &cx);
        models.push(CarModelFacts {
            z_low: scaled_z(&e.model).0,
            wheel_z: e.model.wheel_z,
        });
        super::physics::classic::start::push_car(&mut w.cars, entrant, car_spec, e.transmission);
    }
    let n = w.car_count();
    w.race.damper_clicks = b.entries.iter().map(|e| e.clicks).collect();
    w.race.course = Some(Arc::new(course));
    w.race.wide_math = b.wide_math;
    w.race.own_ai = b.own_ai.then(|| {
        let own = super::ai::recovery_fix::OwnAi { pits: b.pit_rescue, brake_two: b.early_braking, pits_two: b.pits_two, ..Default::default() };
        Box::new(own)
    });
    super::physics::classic::start::place_cars(&mut w, &models);
    let players = w.cars.entrant.rows.iter().filter_map(|e| e.player()).map(|p| p.0 + 1).max().unwrap_or(1);
    w.race.split = SplitRules {
        players,
        catch_up: race_tables::catch_up(b.start.catch_up),
    };
    w.race.result.lap_tables = vec![LapTable::cleared(); usize::from(players).max(2)];
    w.race.result.series_totals = vec![0; n];
    w.race.hud_frames = HudFrameCounter(0);
    w.smoke.reset();
    w.smoke.fade_counter = 0;
    let hold = b
        .start
        .hold
        .unwrap_or_else(|| base_hold(w.race.setup.kind, w.race.setup.standing_start));
    race::drive::race_init(&mut race::world::RaceWorld::flow(&mut w), Fields(i32::from(hold)));
    w.race.clock.time_limit_armed &= !b.full_distance;
    if let Some(m) = b.minutes {
        w.race.time_limit = Some(race::clock::minutes(m));
        w.race.clock.time_limit_armed = true;
    }
    Ok(w)
}

/// The tire compound rows of the dirt tires, front and rear.
const DIRT_COMPOUNDS: [usize; 2] = [12, 13];

/// The classic records a race reads, found once.
#[derive(Clone, Debug)]
pub struct ClassicData {
    pub tables: Tables,
    pub gear_fill: [[u8; 6]; 8],
    pub models: Vec<rec::CarModelBox>,
    pub events: Vec<rec::ClassicEvent>,
    pub demos: Vec<rec::LicenceDemo>,
    /// The rally events' ghosts (GT2 item version 16; empty on an older install): each the developer's run of an
    /// event, by its `event_id`. Its car's parts are the event's opponent entry's ([`ClassicData::rally_race`]; the file's own spec is left-over
    /// memory).
    pub rally: Vec<rec::LicenceDemo>,
    /// The GT mode car database's rows (the car builder's input, G2b).
    pub cars: ovol::models::records::gt2_rows::CarRows,
    /// G6 (Gt2Classic version 4; empty or None on an older install, which still drives alone): the opponent
    /// records, the pick tables, Arcade's part rows and the car colors.
    pub opponents: Vec<rec::OpponentList>,
    pub picks: Option<rec::PickTables>,
    pub arcade_parts: Option<ovol::models::records::gt2_rows::CarRows>,
    pub car_colors: Option<Vec<rec::CarColors>>,
    /// Arcade Mode's courses in GT2's order (Gt2Classic version 5; empty on an older install).
    pub arcade_courses: Vec<rec::ArcadeCourse>,
    /// GT Mode's one-make course and the XA tracks' sector ranges (the start jingle's hold).
    pub one_make_course: String,
    pub xa_tracks: Vec<(u32, u32)>,
}

impl ClassicData {
    /// From the `gt2-classic`, `gt2-classic-cars`, `gt2-classic-event-rules` and `gt2-classic-demos` records.
    pub fn new(
        tables: &rec::Gt2Classic,
        cars: &rec::Gt2Classic,
        events: &rec::Gt2Classic,
        demos: &rec::Gt2Classic,
    ) -> Result<ClassicData, LoadError> {
        let t = tables
            .tables
            .as_ref()
            .ok_or_else(|| err("gt2-classic: no tables part"))?;
        Ok(ClassicData {
            tables: Tables::new(t),
            gear_fill: t.gear_fill,
            models: cars
                .models
                .clone()
                .ok_or_else(|| err("gt2-classic-cars: no car models (install version 8 or later)"))?,
            events: events
                .events
                .clone()
                .ok_or_else(|| err("gt2-classic-event-rules: no events part"))?,
            demos: demos
                .demos
                .clone()
                .ok_or_else(|| err("gt2-classic-demos: no demos part"))?,
            rally: Vec::new(),
            cars: cars
                .cars
                .clone()
                .ok_or_else(|| err("gt2-classic-cars: no car rows (install version 7 or later)"))?,
            opponents: events.opponents.clone().unwrap_or_default(),
            picks: events.picks.clone(),
            arcade_parts: cars.arcade_parts.clone(),
            car_colors: cars.car_colors.clone(),
            arcade_courses: events.arcade_courses.clone().unwrap_or_default(),
            one_make_course: t.one_make_course.clone(),
            xa_tracks: t.xa_tracks.iter().map(|x| (x.start_sector, x.end_sector)).collect(),
        })
    }

    /// A car's model box.
    pub fn model(&self, car: u32) -> Option<&rec::CarModelBox> {
        self.models
            .binary_search_by_key(&car, |m| m.car)
            .ok()
            .map(|i| &self.models[i])
    }

    /// A license test's event record.
    pub fn licence_test(&self, licence: u8, test: u8) -> Option<&rec::ClassicEvent> {
        self.events
            .iter()
            .find(|e| e.source == rec::EventSource::Licence && e.licence == Some(rec::LicenceTestRef { licence, test }))
    }

    /// The race of a license demo: the test's set-up and rules with the demo's
    /// race options and transmission, the demo's stored spec. Returns the build and the course stem to load.
    pub fn demo_race(&self, d: &rec::LicenceDemo) -> Result<RaceBuild, LoadError> {
        let ev = self
            .licence_test(d.licence, d.test)
            .ok_or_else(|| err(format!("{}: no license test {}-{}", d.file, d.licence, d.test)))?;
        let model = self
            .model(d.car)
            .ok_or_else(|| err(format!("{}: no model box for car {:#x}", d.file, d.car)))?;
        let rules = event_rules(&ev.rules);
        let spec = race_init_spec(from_rows::race_spec(&d.spec), &self.gear_fill, model);
        Ok(RaceBuild {
            kind: RaceKind::Licence,
            course_stem: ev.course.clone(),
            event_id: ev.event_id.clone(),
            board_set: ev.board_set.clone(),
            standing_start: rules.start_speed_kmh == 0,
            rules,
            options: RaceOptions {
                options: d.options,
                ..RaceOptions::default()
            },
            licence: Some((d.licence, d.test)),
            wide_math: false,
            own_ai: false,
            pit_rescue: false,
            pits_two: false,
            early_braking: false,
            full_distance: false,
            minutes: None,
            tire_wear: TireWear::Event,
            start: RaceStart::default(),
            entries: vec![EntryCar {
                car: d.car,
                spec,
                model: *model,
                transmission: d.transmission,
                driver: DriverKind::Player1,
                clicks: Default::default(),
                grid: None,
                color: 0,
                sound: 0,
            }],
        })
    }

    /// The race of a license test as a player drives it: the demo's car on its stored spec, the test's rules,
    /// the player's options, automatic transmission. GT2 builds the same car from its license database, but for the
    /// dirt tires: six demos carry an older compound, in place of which the player gets the
    /// database's own.
    pub fn licence_race(&self, d: &rec::LicenceDemo, options: RaceOptions) -> Result<RaceBuild, LoadError> {
        let mut b = self.demo_race(d)?;
        b.options = options;
        for e in &mut b.entries {
            e.transmission = 0;
            for (t, row) in e.spec.tires.iter_mut().zip(DIRT_COMPOUNDS) {
                let c = self.cars.tire_compound.get(row);
                let c = c.ok_or_else(|| err(format!("the tire compound table has no row {row}")))?;
                let own = build::tire(&Default::default(), c);
                let known = |c| build::tire(&Default::default(), c).slip == t.slip;
                if (own.compound_grip, own.lateral, own.load) == (t.compound_grip, t.lateral, t.load)
                    && !self.cars.tire_compound.iter().any(known)
                {
                    t.slip = own.slip;
                }
            }
        }
        Ok(b)
    }

    /// A free drive: one car with a stored spec on a course, GT2's free run (race kind 1: no
    /// rubber band, no tire wear), no lap limit, a standing start with the base hold, no jingle.
    pub fn free_drive(
        &self,
        car: u32,
        spec: &ovol::models::records::gt2_rows::RaceSpec,
        course_stem: &str,
        options: RaceOptions,
    ) -> Result<RaceBuild, LoadError> {
        self.free_drive_spec(car, car, from_rows::race_spec(spec), course_stem, options, 0)
    }

    /// The race spec GT2's race init hands the expansion for a car's tune (G2b):
    /// the builder's spec on the car rows, the gearbox refill, the box and tracks of the model
    /// raced (`body`).
    pub fn tuned_spec(&self, body: u32, tune: &Tune) -> Result<RaceSpec, LoadError> {
        let (spec, _) = build::race_spec(&self.cars, tune).map_err(|e| err(e.to_string()))?;
        let model = self
            .model(body)
            .ok_or_else(|| err(format!("no model box for car {body:#x}")))?;
        Ok(race_init_spec(spec, &self.gear_fill, model))
    }

    /// A free drive with a car built from its tune (G2b): `car` the car's code, `body` the model raced (a racing
    /// modification's body, else the car), `transmission` 0 automatic, 1 manual.
    pub fn free_drive_tuned(
        &self,
        car: u32,
        body: u32,
        tune: &Tune,
        course_stem: &str,
        options: RaceOptions,
        transmission: u8,
    ) -> Result<RaceBuild, LoadError> {
        let (spec, back) = build::race_spec(&self.cars, tune).map_err(|e| err(e.to_string()))?;
        let mut b = self.free_drive_spec(car, body, spec, course_stem, options, transmission)?;
        for e in b.entries.iter_mut() {
            e.clicks = damper_clicks(&self.cars, tune, &e.spec);
            e.sound = back.muffler_sound;
        }
        Ok(b)
    }

    /// A free drive with an imported car presented to GT2: its stock set-up on its own rows, race init's
    /// gearbox refill and the model fix-ups on its fitted model box, `transmission` 0 automatic, 1 manual.
    pub fn free_drive_presented(
        &self,
        p: &vehicle::Presented,
        course_stem: &str,
        options: RaceOptions,
        transmission: u8,
    ) -> Result<RaceBuild, LoadError> {
        self.free_drive_own(p, &build::stock_setup_set(&p.rows), course_stem, options, transmission)
    }

    /// [`ClassicData::free_drive_presented`] on the set-up `tune` (the garage's: `cardb::own`).
    pub fn free_drive_own(
        &self,
        p: &vehicle::Presented,
        tune: &Tune,
        course_stem: &str,
        options: RaceOptions,
        transmission: u8,
    ) -> Result<RaceBuild, LoadError> {
        let (spec, _) = build::race_spec_fitted(&p.rows.parts, tune);
        let clicks = damper_clicks_fitted(&p.rows.parts, tune, &spec);
        let mut spec = race_init_spec(spec, &self.gear_fill, &p.model);
        if let Some(rs) = p.rows.race_start {
            spec.body.weight.0 += rs.mass_add_kg;
            if let Some(u) = rs.unsprung_x4 {
                spec.suspension[0].unsprung_mass_x4 = u[0];
                spec.suspension[1].unsprung_mass_x4 = u[1];
            }
        }
        Ok(RaceBuild {
            kind: RaceKind::TestRun,
            course_stem: course_stem.to_string(),
            event_id: String::new(),
            board_set: String::new(),
            standing_start: true,
            rules: EventRules::default(),
            options,
            licence: None,
            entries: vec![EntryCar {
                car: p.car_code,
                spec,
                model: p.model,
                transmission,
                driver: DriverKind::Player1,
                clicks,
                grid: None,
                color: 0,
                sound: 0,
            }],
            wide_math: false,
            own_ai: false,
            pit_rescue: false,
            pits_two: false,
            early_braking: false,
            full_distance: false,
            minutes: None,
            tire_wear: TireWear::Event,
            start: RaceStart::default(),
        })
    }

    fn free_drive_spec(
        &self,
        car: u32,
        body: u32,
        spec: RaceSpec,
        course_stem: &str,
        options: RaceOptions,
        transmission: u8,
    ) -> Result<RaceBuild, LoadError> {
        let model = self
            .model(body)
            .ok_or_else(|| err(format!("no model box for car {body:#x}")))?;
        let spec = race_init_spec(spec, &self.gear_fill, model);
        Ok(RaceBuild {
            kind: RaceKind::TestRun,
            course_stem: course_stem.to_string(),
            event_id: String::new(),
            board_set: String::new(),
            standing_start: true,
            rules: EventRules::default(),
            options,
            licence: None,
            wide_math: false,
            own_ai: false,
            pit_rescue: false,
            pits_two: false,
            early_braking: false,
            full_distance: false,
            minutes: None,
            tire_wear: TireWear::Event,
            start: RaceStart::default(),
            entries: vec![EntryCar {
                car,
                spec,
                model: *model,
                transmission,
                driver: DriverKind::Player1,
                clicks: Default::default(),
                grid: None,
                color: 0,
                sound: 0,
            }],
        })
    }
}

/// A presented car's stock race spec (GT2's builder on its own rows, before race init) and its stock set-up.
pub fn presented_spec(p: &vehicle::Presented) -> (RaceSpec, Tune) {
    let tune = build::stock_setup_set(&p.rows);
    let (spec, _) = build::race_spec_fitted(&p.rows.parts, &tune);
    (spec, tune)
}

/// A `Gt2Classic` record by ID (the GT2 volume holds each once).
fn classic_record(o: &ovol::io::Ovol, id: &str) -> Result<rec::Gt2Classic, LoadError> {
    use ovol::models::container::{key::Key, kind::Kind};
    let key = Key {
        id: id.to_string(),
        kind: Kind::Gt2Classic.tag(),
        sub: 0,
    };
    o.read_record::<rec::Gt2Classic>(&key)
        .ok_or_else(|| err(format!("{id}: not installed (GT2's classic data, D61)")))?
        .map_err(|e| err(format!("{id}: {e}")))
}

impl ClassicData {
    /// Reads the four classic records from an installed OVol.
    pub fn read(o: &ovol::io::Ovol) -> Result<ClassicData, LoadError> {
        let mut d = ClassicData::new(
            &classic_record(o, rec::TABLES_ID)?,
            &classic_record(o, rec::CARS_ID)?,
            &classic_record(o, rec::EVENT_RULES_ID)?,
            &classic_record(o, rec::DEMOS_ID)?,
        )?;
        // (an install from before version 16 has none: only its rallies cannot be driven)
        if let Ok(r) = classic_record(o, rec::RALLY_ID) {
            d.rally = r.demos.unwrap_or_default();
        }
        Ok(d)
    }
}

impl ClassicData {
    /// This data with the car rows and model boxes of edition `tag` (`gt2-classic-cars~<tag>`) in place of
    /// GT2's: what an edition's car is built from. Everything else (tables, gear fill, events) stays GT2's.
    pub fn edition(&self, o: &ovol::io::Ovol, tag: &str) -> Result<ClassicData, LoadError> {
        let id = format!("{}~{tag}", rec::CARS_ID);
        let r = classic_record(o, &id)?;
        let mut d = self.clone();
        d.cars = r.cars.ok_or_else(|| err(format!("{id}: no car rows")))?;
        d.models = r.models.ok_or_else(|| err(format!("{id}: no car models")))?;
        Ok(d)
    }
}

/// A GT2 course's classic block (`gt2-<stem>`).
pub fn read_course_block(o: &ovol::io::Ovol, stem: &str) -> Result<rec::ClassicCourse, LoadError> {
    let id = course::gt2::block_id(stem);
    classic_record(o, &id)?
        .course
        .ok_or_else(|| err(format!("{id}: no classic course block")))
}

/// A GT2 course from its classic block (`gt2-<stem>`), as [`build_world`] takes it.
pub fn read_course(o: &ovol::io::Ovol, stem: &str) -> Result<Course, LoadError> {
    read_course_block(o, stem).map(|b| course::gt2::from_block(&b))
}
