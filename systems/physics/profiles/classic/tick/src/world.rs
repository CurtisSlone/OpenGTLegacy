//! The world of one drive: two tables (cars, smoke) and the resources. A system
//! gets `&mut` to the columns it writes and `&` to the rest by splitting the struct's fields, so the single-writer
//! rule is visible in every system's signature and checked by the borrow checker.

use crate::components::car::{
    AeroForces, AssistMeasures, CarDt, Contacts, ControlInput, EffectiveControl, Entrant, Ground, GroundPlane,
    MoveVector, Powertrain, RigidBody, SteeringState, Surroundings, TimeScale,
};
use crate::components::effects::SmokePool;
use crate::components::presentation::{AudioInputs, Dirt, RenderPose, Rumble};
use race::components::{HudCar, HudMessage};
use crate::components::race::AiState;
use race::components::{CarRaceState, CourseProgress, LapProgress, LicenceStatus};
use crate::components::spec::CarSpec;
use crate::components::wheel::{Suspension, TireState, WheelDamage, WheelGround, WheelSpin, WheelSteer};
use race::events::EventQueue;
use crate::resources::{
    AiTable, ContactHistory, DrawOrder, LastCarDt, PadRumble, PhysicsConstants, RaceSetup, RngStreams,
    RubberBandParams, SurfaceTables,
};
use race::resources::{
    Countdown, CourseTiming, DriveEnd, DrivePhase, EventRules, FinishSequence, HudFrameCounter, PauseState,
    RaceClock, RaceHold, RaceResult, ReplayMode, RunningOrder, SectorBoards, TickRate,
};
use engine_core::entity::Column;
use classic_core::units::{RaceTimeMs, UnitSystem};

/// The cars table: one column per component, row = [`race::ids::CarIndex`]. Any number of rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cars<U: UnitSystem> {
    // constants of the drive
    pub entrant: Column<Entrant>,
    pub spec: Column<CarSpec<U>>,
    // controls
    pub control: Column<ControlInput<U>>,
    pub steering: Column<SteeringState<U>>,
    pub wheel_steer: Column<WheelSteer<U>>,
    /// The wall-hit misalignment (T9).
    pub wheel_damage: Column<WheelDamage>,
    pub effective: Column<EffectiveControl<U>>,
    /// The assists' measures (T7 -> T8).
    pub assist_measures: Column<AssistMeasures<U>>,
    // time step
    pub dt: Column<CarDt<U>>,
    pub time_scale: Column<TimeScale<U>>,
    // drivetrain, tires, body
    pub powertrain: Column<Powertrain<U>>,
    pub wheel_spin: Column<WheelSpin<U>>,
    pub tires: Column<TireState<U>>,
    pub aero: Column<AeroForces<U>>,
    pub body: Column<RigidBody<U>>,
    pub suspension: Column<Suspension<U>>,
    pub move_vector: Column<MoveVector<U>>,
    pub contacts: Column<Contacts<U>>,
    pub surroundings: Column<Surroundings<U>>,
    pub ground: Column<Ground<U>>,
    pub ground_plane: Column<GroundPlane<U>>,
    pub wheel_ground: Column<WheelGround<U>>,
    // race and AI
    pub progress: Column<CourseProgress<U>>,
    pub laps: Column<LapProgress>,
    pub licence: Column<LicenceStatus>,
    pub race_state: Column<CarRaceState>,
    pub ai: Column<AiState<U>>,
    // presentation
    pub render: Column<RenderPose<U>>,
    pub dirt: Column<Dirt>,
    pub audio_inputs: Column<AudioInputs>,
    /// The rumble levels (T11 emitter).
    pub rumble: Column<Rumble>,
    pub hud: Column<HudCar>,
    pub hud_message: Column<HudMessage>,
}

impl<U: UnitSystem> Cars<U>
where
    Cars<U>: Clone,
{
    /// Car `i`'s whole state (all but who it is and its spec) taken from `from`, a race with the same cars.
    pub fn copy_car(&mut self, from: &Cars<U>, i: usize) {
        macro_rules! copy {
            ($($c:ident),*) => {$(
                if let (Some(to), Some(v)) = (self.$c.rows.get_mut(i), from.$c.rows.get(i)) {
                    to.clone_from(v);
                }
            )*};
        }
        copy!(control, steering, wheel_steer, wheel_damage, effective, assist_measures, dt, time_scale, powertrain, wheel_spin, tires, aero, body, suspension, move_vector, contacts, surroundings, ground, ground_plane, wheel_ground, progress, laps, licence, race_state, ai, render, dirt, audio_inputs, rumble, hud, hud_message);
    }
}

/// The race's resources.
#[derive(Clone, Debug, PartialEq)]
pub struct Race<U: UnitSystem> {
    pub setup: RaceSetup,
    pub rules: EventRules,
    pub tick_rate: TickRate,
    pub replay: ReplayMode,
    pub clock: RaceClock,
    /// The length of a race by the clock that is not GT2's 2 hours; None: GT2's rule. Set at load.
    pub time_limit: Option<classic_core::units::ClockUnits>,
    pub hold: RaceHold,
    pub countdown: Countdown,
    pub finish: FinishSequence,
    pub pause: PauseState,
    pub order: RunningOrder,
    pub boards: SectorBoards,
    pub timing: CourseTiming<U>,
    pub result: RaceResult,
    pub surfaces: SurfaceTables,
    pub constants: PhysicsConstants,
    pub ai_table: AiTable,
    pub rubber_band: RubberBandParams,
    pub contact_history: ContactHistory,
    pub rng: RngStreams,
    pub draw_order: DrawOrder,
    pub hud_frames: HudFrameCounter,
    /// Classic only (quirks K3, C1); `None` in a modern world.
    pub last_car_dt: Option<LastCarDt<U>>,
    /// Classic only: A9's per-car temporaries of the last tick, by car (GT2 leaves them in its scratchpad blocks
    /// `0x1F800000 + 0x90 i`, where C after the tick reads some; the bridge writes them back). Empty
    /// until the motion stage runs; nothing in the typed world reads them.
    pub wheel_work: Vec<crate::physics::classic::WheelWork>,
    /// Classic only: T10's road probes of the last tick, by car (each wheel's probe point and result: GT2's 24-byte
    /// probe records at `0x1F800004 + 96 i + 24 w`, which the Gouraud clipper's spare vertices read after the tick).
    /// Empty until the probe stage runs on a course; nothing in the typed world reads them.
    pub wheel_probes: Vec<(
        [crate::course::CoursePoint; 4],
        [crate::course::ProbeHit; 4],
    )>,
    /// Classic only: T11's suspension blocks of the last tick, by car (`None`: the step did not run; GT2's scratch
    /// `0x1F800000 + 52 i`). Nothing in the typed world reads them.
    pub suspension_work: Vec<Option<crate::physics::classic::body::SuspensionWork>>,
    /// The input streams: the pads' commands, the replay / ghost stream objects, the time trial's lap ring
    /// (`8003C1FC`'s state).
    pub streams: crate::streams::InputStreams,
    /// The drive's phase (State pattern).
    pub phase: DrivePhase,
    /// How the drive is to end, once something asked for it (GT2's exit code: Exit in the pause menu, the replay
    /// stream's end). Checked at the frame's end.
    pub exit: Option<DriveEnd>,
    /// The session's best lap record (GT2 ctx+0x24, kept across the drives of a session; the time trial and
    /// replays show it).
    pub session_best_lap: Option<RaceTimeMs>,
    /// The time trial's session record (the lap entry ctx+0x24 points at; `80013824` copies a new best lap's entry
    /// into it) and its "new record" flag (save +0xC509). `None` outside a time trial.
    /// (found when the lap ring's ticks were first compared.)
    pub session_record: Option<race::resources::LapRecord>,
    pub new_record: u8,
    /// The course's AI lines (task VS-12 builds them from the course file; the slice from RAM).
    pub ai_lines: crate::ai::lines::AiLines,
    /// The classic lookup tables (sine, atan) read at load from the player's executable; the classic AI and physics
    /// need them (`None`: not loaded; the classic AI then leaves the AI-driven cars to the hooks).
    pub classic_tables: Option<std::sync::Arc<crate::classic::ClassicTables>>,
    /// The course (read from the course file at load; the road probe, the course distance and the AI
    /// lines' fill read it). `None`: not loaded (the slices that take the probe from a capture).
    pub course: Option<std::sync::Arc<crate::course::Course>>,
    /// BIG-COURSES' wide math for this race's course ([`crate::range`]: the split product's top part not
    /// clamped): set at load from the built course
    /// (here it is the race's data). Off on GT2's own courses.
    pub wide_math: bool,
    /// The car-to-car step's state across ticks (GT2 `801C8060` .. `801C81A0`; T9).
    /// (the typed form of `ContactHistory`'s pair state.)
    pub pairs: crate::physics::classic::collisions::PairState,
    /// The players' pad rumble words (T14 writes them for the player cars; the device adapter reads them).
    pub pad_rumble: [PadRumble; 2],
    /// Split screen's rules, which GT2 has for two cars only.
    pub split: SplitRules,
    /// What the AI's cars get beside GT2's rules: an imported course's race only ([`crate::load::RaceBuild::own_ai`]).
    pub own_ai: Option<Box<crate::ai::recovery_fix::OwnAi>>,
    /// A car the AI's rescue sets down behind the lap line does not win a lap by it ([`race::laps::set_down`]).
    /// Set at load; off in recordings from before (the session's generation 3 and older).
    pub rescue_keeps_laps: bool,
    /// GT2's reversing state of an AI car ends once its way has been ahead for half a second
    /// ([`crate::ai::recovery_fix::FixCar::way_ahead`]): on modern everywhere, on classic on imported courses only. Set
    /// at load; off in recordings from before (generation 4 and older).
    pub reversing_ends: bool,
    /// The AI's rescue puts a car on a road at the place on the course it means, or at the road's middle there
    /// ([`crate::ai::systems::reset_on_line`]), and its clock knows that an open course's cars start behind the
    /// line. Set at load; off in recordings from before (generation 4 and older).
    pub rescue_checks_place: bool,
    /// Cars that get away slowly do under the computer drivers: GT2's own clutch rule for the 1-speed
    /// box ([`crate::input::one_speed_clutch`]) in both, and in the game's own a slow launch that still gains is no car
    /// that is stuck. Set at load; off in recordings from before (a start file without `slow-cars`).
    pub slow_cars: bool,
    /// The weakest cars' pull is measured with the clutch let slip (`computer_driver::grip`), so a race with one
    /// keeps the game's driver. Set at load; off in recordings from before (a start file without `weak-cars`).
    pub weak_cars: bool,
    /// WORLD-120: the world tick of GT2's tick that runs now (`count` 1 outside a modern drive at the modern world
    /// rate; [`crate::resources::SubTick`]). Set by [`crate::run::run_classic_tick`]; back to one between ticks.
    pub sub: crate::resources::SubTick,
    /// SETUP-MODERN (modern only; classic never reads it): per car, per axle, where the set-up's bound and rebound
    /// damper settings sit on their rows ([`crate::components::spec::DamperClick`]), for modern's damper range
    /// (`ModernGlobals::damper_range`). Filled by the race start from the tunes; empty or zeros = unknown, GT2's curve.
    pub damper_clicks: Vec<[[crate::components::spec::DamperClick; 2]; 2]>,
    /// The game's own computer driver, put in at load once the physics is chosen. None: GT2's has every car, as in
    /// license tests, demonstrations and recordings from before.
    pub drivers: Option<Box<dyn crate::hooks::OwnDrivers>>,
    /// The field still on its way to the line of a rolling start ([`crate::rolling`]; the file itself is the race flow's,
    /// `race::rolling`). None: a race that starts from its grid, and every race once all are over the line.
    pub rolling: Option<Box<crate::rolling::Rolling>>,
    /// The modern physics strategy's state: `None` runs the
    /// classic strategy (GT2 exactly); `Some` runs the modern one in the physics stages' place
    /// (the physics crate's `modern::select`).
    pub modern: Option<Box<dyn crate::hooks::Modern>>,
}

impl<U: UnitSystem> Race<U> {
    /// The rate of the world tick that runs now: GT2's tick rate times the world ticks per GT2 tick (30 in classic,
    /// 120 in a modern drive at 120 Hz). The clock step, the line fractions and the license's stop time use it;
    /// values kept in ticks (timers, priorities) stay in `tick_rate` ticks.
    pub fn sim_rate(&self) -> TickRate {
        TickRate(self.tick_rate.0 * self.sub.count.max(1) as u16)
    }
}

/// A race with several local players, the cars at the front of the world's list (one: every other race, GT2's rules
/// as they are).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitRules {
    /// The players' cars are 0 to `players` - 1.
    pub players: u8,
    /// GT2's slow car boost between the players (None: off).
    pub catch_up: Option<RubberBandParams>,
}

impl Default for SplitRules {
    fn default() -> Self {
        SplitRules { players: 1, catch_up: None }
    }
}

/// One drive's world.
#[derive(Clone, Debug, PartialEq)]
pub struct World<U: UnitSystem> {
    pub cars: Cars<U>,
    /// The smoke puffs (classic: GT2's pool).
    pub smoke: SmokePool<U>,
    pub race: Race<U>,
    pub events: EventQueue<U>,
    /// Ticks run in this drive.
    pub tick: u32,
}

impl<U: UnitSystem> World<U> {
    /// An empty world for a set-up (no cars yet: race init fills the tables).
    pub fn new(setup: RaceSetup, rules: EventRules) -> Self {
        let tick_rate = setup.tick_rate;
        World {
            cars: Cars::default(),
            smoke: SmokePool::default(),
            race: Race {
                setup,
                rules,
                tick_rate,
                replay: ReplayMode::Live,
                clock: RaceClock::default(),
                time_limit: None,
                hold: RaceHold::default(),
                countdown: Countdown::default(),
                finish: FinishSequence::default(),
                pause: PauseState::default(),
                order: RunningOrder::default(),
                boards: SectorBoards::default(),
                timing: CourseTiming::default(),
                result: RaceResult::default(),
                surfaces: SurfaceTables::default(),
                constants: PhysicsConstants::default(),
                ai_table: AiTable::default(),
                rubber_band: RubberBandParams::default(),
                contact_history: ContactHistory::default(),
                rng: RngStreams::default(),
                draw_order: DrawOrder::default(),
                hud_frames: HudFrameCounter::default(),
                last_car_dt: None,
                wheel_work: Vec::new(),
                wheel_probes: Vec::new(),
                suspension_work: Vec::new(),
                streams: Default::default(),
                phase: DrivePhase::Holding,
                exit: None,
                session_best_lap: None,
                session_record: None,
                new_record: 0,
                ai_lines: Default::default(),
                classic_tables: None,
                course: None,
                wide_math: false,
                pairs: Default::default(),
                pad_rumble: Default::default(),
                split: Default::default(),
                own_ai: None,
                rescue_keeps_laps: false,
                rescue_checks_place: false,
                slow_cars: false,
                weak_cars: false,
                reversing_ends: false,
                sub: Default::default(),
                damper_clicks: Vec::new(),
                drivers: None,
                rolling: None,
                modern: None,
            },
            events: EventQueue::default(),
            tick: 0,
        }
    }

    /// Cars in this drive.
    pub fn car_count(&self) -> usize {
        self.cars.entrant.len()
    }
}

/// The race flow's view of a classic world: its state lent from the cars and race tables, the car reads from the
/// physics columns, and GT2's driver taking a car whose license test ended.
impl race::world::RaceWorld for World<classic_core::units::Classic> {
    fn flow(&mut self) -> race::world::Flow<'_> {
        let rate = self.race.sim_rate();
        let cars = self.car_count();
        let World { cars: c, race: r, events, .. } = self;
        race::world::Flow {
            cars,
            laps: &mut c.laps.rows,
            progress: &mut c.progress.rows,
            licence: &mut c.licence.rows,
            race_state: &mut c.race_state.rows,
            hud: &mut c.hud.rows,
            hud_message: &mut c.hud_message.rows,
            clock: &mut r.clock,
            hold: &mut r.hold,
            countdown: &mut r.countdown,
            finish: &mut r.finish,
            pause: &mut r.pause,
            order: &mut r.order,
            boards: &mut r.boards,
            result: &mut r.result,
            hud_frames: &mut r.hud_frames,
            phase: &mut r.phase,
            exit: &mut r.exit,
            session_best_lap: &mut r.session_best_lap,
            session_record: &mut r.session_record,
            new_record: &mut r.new_record,
            rolling: r.rolling.as_deref_mut().map(|x| &mut x.file),
            events,
            setup: race::world::Setup {
                kind: r.setup.kind,
                laps: r.setup.laps,
                fields_per_frame: r.setup.fields_per_frame,
            },
            rules: &r.rules,
            timing: &r.timing,
            replay: r.replay,
            time_limit: r.time_limit,
            rate,
            players: r.split.players,
        }
    }

    fn seat(&self, i: usize) -> race::world::Seat {
        self.cars.entrant.rows[i].seat()
    }

    fn motion(&self, i: usize) -> race::world::CarMotion {
        let b = &self.cars.body.rows[i];
        let c = &self.cars.contacts.rows[i];
        race::world::CarMotion {
            speedometer: b.speedometer,
            speed: b.speed,
            lateral_speed: b.lateral_speed,
            contact: c.wall || c.car,
        }
    }

    fn stop_motion(&self, i: usize) -> ([i32; 3], u8) {
        let v = self.cars.body.rows[i].velocity;
        let off = self.cars.wheel_ground.rows[i].surface.0.iter().filter(|s| s.is_off_road()).count() as u8;
        ([v.x.0, v.y.0, v.z.0], off)
    }

    fn licence_ended(&mut self, car: race::ids::CarIndex, new: race::components::RaceState) {
        let i = car.0 as usize;
        let frozen = self.race.hold.fields_left.0 != 0;
        let World { cars, race, events, .. } = self;
        match crate::ai::systems::ai_context(race) {
            Some(cx) => {
                let (mut ai, mut rs) = (cars.ai.rows[i], cars.race_state.rows[i]);
                {
                    let v = crate::ai::systems::car_view(cars, i, frozen);
                    crate::ai::race_state::set_state(
                        &v,
                        &cx,
                        &mut crate::ai::driver::AiCar {
                            state: &mut ai,
                            race: &mut rs,
                        },
                        new,
                        events,
                        car,
                    );
                }
                cars.ai.rows[i] = ai;
                cars.race_state.rows[i] = rs;
            }
            None => cars.race_state.rows[i].state = new,
        }
    }

    fn set_autopilot(&mut self, i: usize, on: bool) {
        self.cars.entrant.rows[i].autopilot = on;
    }
}

// What a race saved in the middle keeps (`physics::kept`). What the race is built from again, what is empty or at rest between
// ticks, and what nothing in the world reads is skipped, and named as that.
mod kept {
    use super::*;
    use engine_storage::keep::{In, Keep, Out, Shape, Why, get_each};
    use classic_core::units::Classic;

    engine_storage::keep!(Race<Classic> as Race {
        clock, hold, countdown, finish, pause, order, boards, result, contact_history, rng, draw_order, hud_frames, last_car_dt, phase, exit,
        session_best_lap, session_record, new_record, pairs, pad_rumble, own_ai;
        // the race as built
        skip setup, rules, tick_rate, replay, time_limit, timing, surfaces, constants, ai_table, rubber_band, ai_lines, classic_tables,
        course, wide_math, split, rescue_keeps_laps, reversing_ends, rescue_checks_place, slow_cars, weak_cars, damper_clicks,
        // a tick's own, read by nothing after it, and the input streams
        wheel_work, wheel_probes, suspension_work, streams, sub,
        // a rolling start: the player is over the line long before a stop, and a race taken up has none (`physics::kept`)
        rolling,
        // (`physics::kept` has these two itself)
        drivers, modern
    });

    macro_rules! keep_cars {
        ($($c:ident),* $(,)?; skip $($s:ident),*) => {
            impl Keep for Cars<Classic> {
                fn put(&self, o: &mut Out) {
                    let Cars { $($c,)* $($s: _,)* } = self;
                    o.fields(<[&str]>::len(&[$(stringify!($c)),*]) as u16);
                    $(o.each(stringify!($c), &$c.rows);)*
                }
                fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
                    i.fields(&[$(stringify!($c)),*], &mut |k, i| {
                        let mut at = 0usize;
                        $(
                            if k == at {
                                return get_each(&mut self.$c.rows, i);
                            }
                            at += 1;
                        )*
                        let _ = at;
                        Ok(())
                    })
                }
                fn shape(s: &mut Shape) -> String {
                    fn kind<T: Keep>(_: fn(&Cars<Classic>) -> &Column<T>, s: &mut Shape) -> String {
                        T::shape(s)
                    }
                    s.of("Cars", |s| vec![$(format!("Cars.{} [{}]", stringify!($c), kind(|v| &v.$c, s))),*])
                }
            }
        };
    }
    keep_cars!(
        entrant, control, steering, wheel_steer, wheel_damage, effective, assist_measures, dt, time_scale, powertrain, wheel_spin, tires,
        aero, body, suspension, move_vector, contacts, surroundings, ground, ground_plane, wheel_ground, progress, laps, race_state, ai,
        render, dirt, audio_inputs, rumble, hud, hud_message;
        skip spec, licence
    );
}
