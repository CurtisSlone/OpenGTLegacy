//! The race's cameras in the game: the race world the cameras
//! read, filled from the physics after each tick, and the title-neutral race cameras ([`camera::RaceCameras`])
//! stepped on it. The drawing and the sound take each view's shot from here, never from the physics.
//!
//! The game writes the clock, each view's controls, the standings and the course's row; [`physics::race_world`]
//! writes the cars and [`physics::outputs`] their sound inputs, contacts, wheel effects and feel. A view's view
//! change is a press: held this tick and not the tick before, and not while paused.

use camera::{ChaseOffset, Floor, PlayerView, RaceCameras, RaceSetup, Travel};
use race_state::{Controls, Phase, RaceWorld, Shot, ShotKind, Standing};
use ovol::models::records::gt2_classic::CarModelBox;
use physics::{DriverInput, Physics, PhysicsModel, race_world};
use profile_classic::camera::CameraTables;

/// GT2's fields a second (its hold and its time step count fields).
const FIELDS: f64 = 60.0;

/// The chase cameras' floor under the modern physics (m): the eye stays this high over the course behind the car.
/// GT2's classic camera has none.
pub const MODERN_FLOOR_M: f64 = 0.3;

/// Where a view hears from: the eye, the camera's right axis and how fast the eye moves (m/s; 0 at a cut).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Listener {
    pub place: [f64; 3],
    pub right: [f64; 3],
    pub velocity: [f64; 3],
}

/// The race world and the race cameras of one race.
#[derive(Clone, Debug)]
pub struct RaceCamera {
    pub world: RaceWorld,
    pub cameras: RaceCameras,
    pub setup: RaceSetup,
    /// Each view's view change held at the last tick.
    held: Vec<bool>,
    /// The hold's whole length.
    hold_s: f64,
    listeners: Vec<Option<Listener>>,
}

impl RaceCamera {
    /// The cameras of a race of `views` views on `model` before its first tick, with the title's camera tables, the
    /// cars' model boxes and the chase option (`lag`: 0 with the car, 1 with its travel).
    pub fn new(
        model: &Physics,
        tables: &CameraTables,
        boxes: &[CarModelBox],
        views: usize,
        lag: u8,
    ) -> Result<RaceCamera, String> {
        let views = views.max(1);
        let cars = model.cars().len();
        let mut world = RaceWorld::new(cars, views).map_err(|e| format!("the race world: {e}"))?;
        let w = model.world();
        world.course.track.length_m = f64::from(w.race.timing.length.0) / 65536.0;
        world.course.track.dirt = w.race.course.as_ref().is_some_and(|c| c.dirt);
        for (row, m) in world.vehicle.body.rows.iter_mut().zip(boxes) {
            *row = race_world::body_of(m);
        }
        let offset = |c: &profile_classic::camera::ChaseOffset| {
            let (up_m, back_m) = c.meters();
            ChaseOffset { up_m, back_m }
        };
        let mut setup = RaceSetup::gt2(
            tables.chase.each_ref().map(offset),
            tables.split_chase.each_ref().map(offset),
            f64::from(tables.fov_h[1]),
        );
        setup.travel = (lag == 1).then(Travel::default);
        setup.floor = w.race.modern.is_some().then_some(Floor {
            height_m: MODERN_FLOOR_M,
        });
        let mut c = RaceCamera {
            world,
            cameras: RaceCameras::new(views, PlayerView::ChaseNear),
            setup,
            held: vec![false; views],
            hold_s: f64::from(w.race.hold.fields_left.0) / FIELDS,
            listeners: vec![None; views],
        };
        c.read(model, 0)?;
        c.step_cameras(model);
        c.listen();
        Ok(c)
    }

    /// The cameras set up again on the model as it is now, as at a race's start (a race taken up in the middle):
    /// every view on chase near, the lag springs settled behind the cars.
    pub fn begin(&mut self, model: &Physics) -> Result<(), String> {
        let views = self.cameras.views.len();
        self.cameras = RaceCameras::new(views, PlayerView::ChaseNear);
        self.held = vec![false; views];
        self.listeners = vec![None; views];
        let tick = self.world.game.clock.tick;
        self.read(model, tick)?;
        self.step_cameras(model);
        self.listen();
        Ok(())
    }

    /// The cameras' step, with the course's height under them.
    fn step_cameras(&mut self, model: &Physics) {
        let w = model.world();
        let ground = |car: usize, place: [f64; 3]| race_world::ground_m(w, car, place);
        self.cameras.step_on(&self.setup, &mut self.world, &ground);
    }

    /// After a tick of the model: the world from it, the players' controls from `drives` (`paused`: the race was
    /// paused before the tick), and the cameras stepped.
    pub fn step(&mut self, model: &Physics, drives: &[DriverInput], paused: bool) -> Result<(), String> {
        for (v, held) in self.held.iter_mut().enumerate() {
            let d = drives.get(v).copied().unwrap_or_default();
            let was = std::mem::replace(held, d.view_change);
            self.world.input.controls.rows[v] = Controls {
                view_change: d.view_change && !was && !paused,
                look_back: d.look_back && !paused,
                ..Controls::default()
            };
        }
        let tick = self.world.game.clock.tick + 1;
        self.read(model, tick)?;
        self.step_cameras(model);
        self.listen();
        Ok(())
    }

    /// After a tick of the model that did not step the race (paused): the cars' outputs from it again (what the race
    /// mutes changes), the rest as it was.
    pub fn outputs(&mut self, model: &Physics) -> Result<(), String> {
        physics::outputs::write(model, &mut self.world.physics).map_err(|e| e.to_string())
    }

    /// The world's cars, clock and standings from the model.
    fn read(&mut self, model: &Physics, tick: u64) -> Result<(), String> {
        race_world::write(model, &mut self.world.physics).map_err(|e| e.to_string())?;
        self.outputs(model)?;
        let w = model.world();
        let clock = &mut self.world.game.clock;
        clock.tick = tick;
        clock.dt_s = f64::from(w.race.setup.fields_per_frame.0) / FIELDS;
        clock.phase = if w.race.hold.holding() {
            Phase::Hold
        } else {
            Phase::Running
        };
        clock.paused = w.race.pause.paused;
        clock.hold_left_s = f64::from(w.race.hold.fields_left.0) / FIELDS;
        clock.hold_s = self.hold_s;
        for (k, row) in self.world.race.standing.rows.iter_mut().enumerate() {
            *row = Standing {
                place: w.race.order.place_byte(k),
            };
        }
        Ok(())
    }

    /// Each view's listener from its new shot.
    fn listen(&mut self) {
        let dt = self.world.game.clock.dt_s;
        for (l, shot) in self.listeners.iter_mut().zip(&self.world.camera.shot.rows) {
            *l = shot.map(|s| {
                let velocity = match *l {
                    Some(before) if !s.cut && dt > 0.0 => core::array::from_fn(|i| (s.eye[i] - before.place[i]) / dt),
                    _ => [0.0; 3],
                };
                Listener {
                    place: s.eye,
                    right: core::array::from_fn(|i| s.axes[i][0]),
                    velocity,
                }
            });
        }
    }

    /// The camera dump: per view the controls it read, its
    /// shot, its mirror and its listener, then the cameras' own state (player views, lag springs). Next to the
    /// physics' dump in the game's, never inside it.
    pub fn dump(&self) -> String {
        let w = &self.world;
        let mut s = format!("camera clock {:?} held {:?}\n", w.game.clock, self.held);
        for v in 0..self.cameras.views.len() {
            s += &format!(
                "camera {v} controls {:?}\ncamera {v} shot {:?}\ncamera {v} mirror {:?}\ncamera {v} listener {:?}\n",
                w.input.controls.rows.get(v),
                self.shot(v),
                self.mirror(v),
                self.listener(v),
            );
        }
        s + &self.cameras.dump()
    }

    /// View `v`'s shot (None: no such view, or no car to watch).
    pub fn shot(&self, v: usize) -> Option<Shot> {
        self.world.camera.shot.rows.get(v).copied().flatten()
    }

    /// View `v`'s rear-view mirror's shot (None: it has none).
    pub fn mirror(&self, v: usize) -> Option<Shot> {
        self.world.camera.mirror.rows.get(v).copied().flatten()
    }

    /// View `v`'s eye is in the car it watches (the in-car view, looking back too, or the fly-by's zoom into it).
    pub fn inside(&self, v: usize) -> bool {
        self.cameras.views.get(v).is_some_and(|c| c.inside)
    }

    /// View `v` is drawn from the hood: its eye is in the car, looking forward.
    pub fn hood(&self, v: usize) -> bool {
        self.cameras.views.get(v).is_some_and(|c| c.inside && !c.look_back)
    }

    /// The player view `v` is on.
    pub fn view(&self, v: usize) -> Option<PlayerView> {
        self.cameras.views.get(v).map(|c| c.view)
    }

    /// View `v`'s listener.
    pub fn listener(&self, v: usize) -> Option<Listener> {
        self.listeners.get(v).copied().flatten()
    }

    /// Every view's listener, in order.
    pub fn listeners(&self) -> impl Iterator<Item = Listener> + '_ {
        self.listeners.iter().filter_map(|l| *l)
    }
}

/// A shot's kind as a number and an index (for the drawing's camera mode: a change is a cut).
pub fn kind_code(k: ShotKind) -> (u8, u8) {
    match k {
        ShotKind::Free => (0, 0),
        ShotKind::Chase(n) => (1, n),
        ShotKind::OnBoard(n) => (2, u8::try_from(n).unwrap_or(u8::MAX)),
        ShotKind::Course(n) => (3, u8::try_from(n).unwrap_or(u8::MAX)),
        ShotKind::FlyBy => (4, 0),
    }
}

#[cfg(test)]
mod tests;
