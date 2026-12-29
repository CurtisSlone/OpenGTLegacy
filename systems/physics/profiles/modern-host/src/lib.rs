//! The modern core as a [`PhysicsModel`]. The race around the car (the pad path, the race flow, the road probe's
//! rules, the render pose) is Classic's world, run at the core's world rate (four world ticks per game tick at
//! 120 Hz). The physics stages run [`modern_core`] in place of GT2's, and the core writes Classic's components
//! back after every step, so every reader of that world sees the modern car. [`CarState`] takes the core's own
//! f64 pose, speed and engine speed.

use std::sync::Arc;

use classic_core::units::Classic;
use modern_core::settings::ModernGlobals;
use modern_core::state::{ModernPhysics, modern_of};
use physics::ModelKind;
use physics::model::{CarState, DriverInput, PhysicsModel, ProfileModel, RaceView, TickResult};
use profile_classic::input::PadCommand;
use profile_classic::session::{FrameRecord, Runner};
use profile_classic::world::World;
use profile_classic_model::ClassicModel;

/// A race on the modern core.
#[derive(Clone)]
pub struct ModernModel {
    inner: ClassicModel,
    /// A race with a ghost driven by recorded input (a rally): the same race on classic physics, stepped alongside.
    /// The input only makes the recorded run on the physics it was driven on, so the ghost's car is taken from there
    /// after each tick.
    shadow: Option<Box<(World<Classic>, Runner)>>,
}

impl ModernModel {
    /// The core put into `world` before its first tick, at `rate` steps a second with `settings`. `seed` is the
    /// race's start seed, carried for the record only: the core draws no random numbers. Err: a rate the race
    /// cannot run ([`modern_core::state::check_rate`]).
    pub fn new(
        mut world: World<Classic>,
        rate: u32,
        settings: ModernGlobals,
        seed: u64,
    ) -> Result<ModernModel, String> {
        modern_core::state::check_rate(rate)?;
        let ghosts = world.cars.entrant.rows.iter().any(|e| e.ghost);
        let shadow = ghosts.then(|| Box::new((world.clone(), Runner::new())));
        let m = ModernPhysics::with_globals(rate, seed, settings);
        modern_core::state::select(&mut world, Some(m));
        Ok(ModernModel {
            inner: ClassicModel::new(world),
            shadow,
        })
    }

    /// The core's state (always there after [`ModernModel::new`]).
    pub fn modern(&self) -> Option<&ModernPhysics> {
        modern_of(&self.inner.world.race.modern)
    }
}

impl PhysicsModel for ModernModel {
    fn tick(&mut self, inputs: &[DriverInput]) -> TickResult {
        let r = self.inner.tick(inputs);
        if let Some(s) = self.shadow.as_mut().filter(|_| r.ticked) {
            let (w, runner) = &mut **s;
            runner.frame(w, FrameRecord::default());
            let cars = &mut self.inner.world.cars;
            for i in (0..cars.entrant.rows.len()).filter(|&i| w.cars.entrant.rows[i].ghost) {
                cars.copy_car(&w.cars, i);
                // (after its finish GT2's AI parks it)
                cars.entrant.rows[i].autopilot = w.cars.entrant.rows[i].autopilot;
            }
        }
        r
    }

    fn cars(&self) -> Vec<CarState> {
        let mut cars = profile_classic_model::cars(&self.inner.world);
        if let Some(m) = self.modern() {
            let ghost = |i: usize| self.shadow.is_some() && self.inner.world.cars.entrant.rows[i].ghost;
            for (_, (c, mc)) in cars.iter_mut().zip(&m.cars).enumerate().filter(|(i, _)| !ghost(*i)) {
                let f = modern_core::car::forward(mc.heading);
                c.position = mc.pos;
                c.heading = mc.heading;
                c.pitch = mc.ground_pitch + mc.pitch;
                c.roll = mc.ground_roll + mc.roll;
                c.speed = mc.vel[0] * f[0] + mc.vel[1] * f[1];
                c.rpm = mc.engine_omega * 60.0 / std::f64::consts::TAU;
            }
        }
        cars
    }

    fn race(&self) -> RaceView {
        profile_classic_model::race_view(&self.inner.world)
    }

    fn dump(&self) -> String {
        let mut s = profile_classic_model::dump(&self.inner.world, &self.inner.runner);
        if let Some(m) = self.modern() {
            // (a car without tire heat, or with no shift button pressed, reads as one from before those fields)
            let cars = format!("{:?}", m.cars).replace(", heat: None", "").replace(", shift_press: None", "");
            s.push_str(&format!(
                "modern rate {} steps {} takeovers {}\nmodern cars {cars}\n",
                m.rate, m.steps, m.takeovers
            ));
        }
        s
    }
}

impl ProfileModel for ModernModel {
    fn kind(&self) -> ModelKind {
        ModelKind::Modern
    }

    fn world(&self) -> &World<Classic> {
        &self.inner.world
    }

    fn runner(&self) -> &Runner {
        &self.inner.runner
    }

    fn parts_mut(&mut self) -> (&mut World<Classic>, &mut Runner) {
        (&mut self.inner.world, &mut self.inner.runner)
    }

    /// The run goes to the classic race stepped alongside; a race without a ghost has none and takes no run.
    fn set_ghost(&mut self, run: Arc<[PadCommand]>) {
        if let Some(s) = &mut self.shadow {
            s.1.ghost = run;
        }
    }

    fn boxed(&self) -> Box<dyn ProfileModel> {
        Box::new(self.clone())
    }
}
