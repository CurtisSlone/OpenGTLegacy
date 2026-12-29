//! Classic's world as a [`PhysicsModel`]: GT2's race stepped a game tick at a time, with a driver's input turned
//! into GT2's pad record and the cars and the race read back in real units. Both kinds of physics run in this
//! world, so [`cars`], [`race_view`] and [`dump`] also serve a model that puts its own car physics into it.

mod look;

use std::sync::Arc;

use classic_core::units::{Classic, Quantity};
use physics::model::{CarState, DriverInput, PhysicsModel, ProfileModel, RacePhase, RaceView, TickResult, WheelPose};
use physics::ModelKind;
use profile_classic::input::PadCommand;
use profile_classic::session::{FrameRecord, Runner};
use profile_classic::world::World;
use race::pause::Buttons;
use race::resources::{DriveEnd, DrivePhase};

pub use look::{light_row_of, shine_of};

/// GT2's classic physics as a [`PhysicsModel`]: the world and its frame runner.
#[derive(Clone)]
pub struct ClassicModel {
    pub world: World<Classic>,
    pub runner: Runner,
}

impl ClassicModel {
    pub fn new(world: World<Classic>) -> ClassicModel {
        ClassicModel {
            world,
            runner: Runner::new(),
        }
    }

    /// A driver's input as GT2's pad record and race pad word (the logical buttons: 0x10
    /// handbrake, 0x20 reverse, 0x40 shift up, 0x80 shift down; analog steering, the byte below 128 to the left, and
    /// analog pedals, with the three analog flags set).
    pub fn pad_record(i: &DriverInput, finishing_skip: bool) -> FrameRecord {
        let steer = ((i.steer.clamp(-1.0, 1.0) * 127.0).round() as i32 + 128).clamp(0, 255) as u8;
        let step = |v: f32| (v.clamp(0.0, 1.0) * 15.0).round() as u8;
        let mut buttons = 0u8;
        for (on, bit) in [
            (i.handbrake, 0x10u8),
            (i.reverse, 0x20),
            (i.shift_up, 0x40),
            (i.shift_down, 0x80),
        ] {
            if on {
                buttons |= bit;
            }
        }
        let mut held = 0u32;
        for (on, b) in [
            (i.pause, Buttons::START),
            (i.menu_up, Buttons::UP),
            (i.menu_down, Buttons::DOWN),
        ] {
            if on {
                held |= b.0;
            }
        }
        if i.confirm || finishing_skip {
            held |= 0x0800;
        }
        FrameRecord {
            command: PadCommand {
                flags: 7,
                buttons,
                steer,
                throttle_step: step(i.throttle),
                brake_step: step(i.brake),
            },
            race_held: held,
        }
    }
}

/// The finish sequence's skip is pressed.
fn skip_of(w: &World<Classic>, i: &DriverInput) -> bool {
    Runner::finishing(w) && i.confirm
}

impl PhysicsModel for ClassicModel {
    fn tick(&mut self, inputs: &[DriverInput]) -> TickResult {
        let i = inputs.first().copied().unwrap_or_default();
        let skip = skip_of(&self.world, &i);
        let rec = i.record.unwrap_or_else(|| ClassicModel::pad_record(&i, skip));
        let step = match inputs {
            // split screen: each player's controls, and anyone's race buttons (GT2 takes player 1's only)
            [_, others @ ..] if !others.is_empty() => {
                let mut rec = rec;
                let records: Vec<FrameRecord> = others
                    .iter()
                    .map(|o| o.record.unwrap_or_else(|| ClassicModel::pad_record(o, skip_of(&self.world, o))))
                    .collect();
                rec.race_held |= records.iter().fold(0, |h, r| h | r.race_held);
                let commands: Vec<PadCommand> = records.iter().map(|r| r.command).collect();
                self.runner.frame_of(&mut self.world, rec, &commands)
            }
            _ => self.runner.frame(&mut self.world, rec),
        };
        TickResult {
            ticked: step.outcome.ticked,
            ended: step.outcome.ended.map(|e| e == DriveEnd::Quit),
        }
    }

    fn cars(&self) -> Vec<CarState> {
        cars(&self.world)
    }

    fn race(&self) -> RaceView {
        race_view(&self.world)
    }

    fn dump(&self) -> String {
        dump(&self.world, &self.runner)
    }
}

impl ProfileModel for ClassicModel {
    fn kind(&self) -> ModelKind {
        ModelKind::Classic
    }

    fn world(&self) -> &World<Classic> {
        &self.world
    }

    fn runner(&self) -> &Runner {
        &self.runner
    }

    fn parts_mut(&mut self) -> (&mut World<Classic>, &mut Runner) {
        (&mut self.world, &mut self.runner)
    }

    fn set_ghost(&mut self, run: Arc<[PadCommand]>) {
        self.runner.ghost = run;
    }

    fn boxed(&self) -> Box<dyn ProfileModel> {
        Box::new(self.clone())
    }
}

/// Every car from Classic's components, in real units (Classic's own state; under modern, what modern wrote
/// back).
pub fn cars(world: &World<Classic>) -> Vec<CarState> {
    {
        let c = &world.cars;
        (0..world.car_count())
            .map(|k| {
                let b = &c.body.rows[k];
                let p = &c.powertrain.rows[k];
                let t = &c.render.rows[k].transform;
                let (steer, spin, sus) = (&c.wheel_steer.rows[k], &c.wheel_spin.rows[k], &c.suspension.rows[k]);
                let (spec, render) = (&c.spec.rows[k], &c.render.rows[k]);
                CarState {
                    position: [b.position.x.to_si(), b.position.y.to_si(), b.position.z.to_si()],
                    heading: b.heading.to_si(),
                    pitch: b.pitch.to_si(),
                    roll: b.roll.to_si(),
                    speed: b.speed.to_si(),
                    rpm: p.rpm.to_si() * 60.0 / std::f64::consts::TAU,
                    gear: p.gear,
                    lap: c.laps.rows[k].lap,
                    distance_m: c.progress.rows[k].distance.to_si(),
                    section: u32::try_from(render.section).ok(),
                    draw_position: [
                        t.translation.x.to_si(),
                        t.translation.y.to_si(),
                        t.translation.z.to_si(),
                    ],
                    draw_rotation: t.rotation.map(|row| row.map(|v| v.to_si())),
                    wheels: core::array::from_fn(|w| WheelPose {
                        steer: steer.yaw.0[w].to_si(),
                        spin: spin.spin_angle.0[w].to_si(),
                        stroke: sus.stroke.0[w].to_si(),
                        place: core::array::from_fn(|a| f64::from(render.wheel_contacts.0[w][a]) / 4096.0),
                        camber: spec.alignment.camber.0[w >> 1].to_si(),
                    }),
                    look: look::car_look(world, k),
                }
            })
            .collect()
    }
}

/// The race as the game's Race state reads it.
pub fn race_view(world: &World<Classic>) -> RaceView {
    {
        let r = &world.race;
        RaceView {
            phase: match r.phase {
                DrivePhase::Holding => RacePhase::Holding,
                DrivePhase::Racing => RacePhase::Racing,
                DrivePhase::Finishing => RacePhase::Finishing,
                DrivePhase::Ended(_) => RacePhase::Ended,
            },
            paused: r.pause.paused,
            pause_cursor: r.pause.cursor,
            clock: r.clock.units.to_si(),
            hold_left: f64::from(r.hold.fields_left.0) / 60.0,
            laps_done: world.cars.laps.rows.first().map_or(0, |l| (l.lap - 1).max(0)),
            best_lap: r
                .result
                .lap_tables
                .first()
                .and_then(|t| t.best.time)
                .map(|t| f64::from(t.0) / 1000.0),
        }
    }
}

/// The values the state hash is made of, as text: the frame and tick counts, the race's phase, pause, clock and
/// hold, and every car's body, powertrain, laps, progress and race state.
pub fn dump(world: &World<Classic>, runner: &Runner) -> String {
    {
        let c = &world.cars;
        let r = &world.race;
        format!(
            "frames {} ticks {}\nphase {:?} pause {:?} clock {:?} hold {:?}\nbody {:?}\npowertrain {:?}\n\
             laps {:?}\nprogress {:?}\nrace_state {:?}\n",
            runner.frames,
            runner.ticks,
            r.phase,
            r.pause,
            r.clock,
            r.hold,
            c.body.rows,
            c.powertrain.rows,
            c.laps.rows,
            c.progress.rows,
            c.race_state.rows,
        )
    }
}
