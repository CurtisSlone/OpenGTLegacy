//! The contract the game drives a race through: [`PhysicsModel`] (a race's cars stepped a tick at a time), what it
//! is given ([`DriverInput`]) and what it gives back in real units ([`CarState`], [`RaceView`], [`HudView`]).
//! [`Physics`] holds the model of the profile a race runs; the profiles' own crates make it.

use std::sync::Arc;

use crate::RaceParts;
use crate::choice::ModelKind;
use classic_core::units::Classic;
use profile_classic::input::PadCommand;
use profile_classic::session::{FrameRecord, Runner};
use profile_classic::world::World;
use race::components::HudMessageCode;
use race::kind::FinishRule;
use race::resources::DrivePhase;

/// One car's controls for a tick, in plain terms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DriverInput {
    /// Steering, -1 full left to 1 full right.
    pub steer: f32,
    /// Throttle, 0 to 1.
    pub throttle: f32,
    /// Brake, 0 to 1.
    pub brake: f32,
    pub shift_up: bool,
    pub shift_down: bool,
    pub handbrake: bool,
    pub reverse: bool,
    /// The race buttons (pause, the pause menu's moves and confirm, the finish skip).
    pub pause: bool,
    pub menu_up: bool,
    pub menu_down: bool,
    pub confirm: bool,
    /// The frame's record as GT2's pad path made it from a controller; when given, the plain fields above are
    /// not read.
    pub record: Option<FrameRecord>,
    /// The view-change control held this frame (GT2's logical slot 8, R1 on the default set-up):
    /// the race camera cycles its player view on the press (chase near, chase far, in-car; the game hands it on as
    /// `race_state::Controls`). Camera only: the physics never reads it.
    pub view_change: bool,
    /// The look-back control held this frame (GT2's logical slot 9, L1 on the default set-up): the camera looks back
    /// while it is held. Camera only, as the view change.
    pub look_back: bool,
}

/// One car as the rest of the game sees it, in real units (m, m/s, rad, rpm).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarState {
    /// Position in course space, meters (x, y up, z).
    pub position: [f64; 3],
    /// Heading, radians.
    pub heading: f64,
    pub pitch: f64,
    pub roll: f64,
    /// Speed along the heading, m/s.
    pub speed: f64,
    /// Engine speed, rpm.
    pub rpm: f64,
    /// Gear: 0 reverse, 1 first, 2 second, ... (GT2's order: the gear ratios' index, ratio 0 the reverse; GT2 has no
    /// neutral; [`CarState::gear_label`]).
    pub gear: u8,
    pub lap: i16,
    /// Distance along the route from the line, meters, 0 to the route's length.
    pub distance_m: f64,
    /// The course section the car is on (the course's own numbering); `None` when it is on none.
    pub section: Option<u32>,
    /// Where the car is drawn: its place in course space, meters (the course record's axes), and its rotation
    /// (rows: the car's axes in course space).
    pub draw_position: [f64; 3],
    pub draw_rotation: [[f64; 3]; 3],
    /// The wheels: front left, front right, rear left, rear right.
    pub wheels: [WheelPose; 4],
    /// What GT2's car draw is given besides the poses (ovl0 `800140A4` car_draw_prepare).
    pub look: CarLook,
}

/// What GT2's car draw is given each frame besides the poses (ovl0 `800140A4` car_draw_prepare, CarDrawInfo +1..+4
/// and +0x70; read only).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarLook {
    /// The course's car light row: the majority of the road's shade classes under the four wheels (0, 1, 2;
    /// CarDrawInfo +1).
    pub light_row: u8,
    /// The brake pedal is down: the brake lamps lit (car+0x63E != 0; CarDrawInfo +2).
    pub braking: bool,
    /// The reflection's strength, 0..1: GT2's 0..96, falling with the dirt (car+0x684; CarDrawInfo +4).
    pub shine: f64,
    /// The shadow's place and rotation (rows: its axes), the road's plane under the car (car+0x83C;
    /// CarDrawInfo +0x70), as `draw_position` and `draw_rotation`.
    pub shadow_position: [f64; 3],
    pub shadow_rotation: [[f64; 3]; 3],
    /// The race's tires, front and rear (car+0x410 / +0x418 / +0x41C, the sizes the race builds the wheels with;
    /// ovl0 `80017F2C`).
    pub tires: [TireSize; 2],
}

/// A tire's size, meters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TireSize {
    pub radius: f64,
    pub width: f64,
    pub sidewall: f64,
}

/// One wheel as the drawing reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelPose {
    /// Steering yaw, radians.
    pub steer: f64,
    /// Rolling angle, radians (0 to one turn).
    pub spin: f64,
    /// Suspension stroke, meters.
    pub stroke: f64,
    /// Where the wheel's center is drawn, meters, in the car's frame (x across, y up, z along; car+0x7C4: the half
    /// track, the axle's reference stroke less the stroke, the model's wheel z).
    pub place: [f64; 3],
    /// The axle's static camber, radians (car+0x394; the car draw tilts the left wheels by minus it).
    pub camber: f64,
}

impl CarState {
    /// The gear as a driver reads it: R, 1, 2, ....
    pub fn gear_label(&self) -> String {
        match self.gear {
            0 => "R".into(),
            g => g.to_string(),
        }
    }

    /// Speed in km/h.
    pub fn kmh(&self) -> f64 {
        self.speed * 3.6
    }
}

/// Where the race is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RacePhase {
    #[default]
    Holding,
    Racing,
    Finishing,
    Ended,
}

/// The race as the game's Race state reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RaceView {
    pub phase: RacePhase,
    pub paused: bool,
    /// The pause menu's cursor: 0 Continue, 1 Exit.
    pub pause_cursor: u8,
    /// The race clock, seconds.
    pub clock: f64,
    /// The start hold left, seconds.
    pub hold_left: f64,
    /// Player 1's laps completed.
    pub laps_done: i16,
    /// Player 1's best lap, seconds.
    pub best_lap: Option<f64>,
}

/// What player 1's HUD reads at a tick (read only; GT2's own fields where GT2's HUD reads them): the
/// speedometer (mph x 100, car+0x6DA), the tach's rpm, rev limit and redline (the dial's scale and its red zone), the
/// gear and the clutch, the pedals (car+0x63C / +0x63E, the bars of GT2's replay pedals), the laps and their times
/// from the lap table, and whether the HUD is hidden (Select).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudView {
    /// Speedometer, mph x 100.
    pub speed_mph100: u32,
    pub rpm: u32,
    pub rev_limit_rpm: u32,
    pub redline_rpm: u32,
    /// GT2's gear index: 0 reverse, 1 first, ...
    pub gear: u8,
    /// The clutch engaged (GT2 draws the gear dim otherwise).
    pub engaged: bool,
    /// The applied throttle and brake, 1/4096 (0..4096; car+0x63C, car+0x63E).
    pub throttle: u16,
    pub brake: u16,
    /// The lap being driven (0 on the grid before the first line).
    pub lap: i16,
    /// The race clock, ms.
    pub clock_ms: u32,
    /// The current lap's time so far, ms (None before the clock runs).
    pub lap_ms: Option<u32>,
    /// The finished laps' times (the lap table's last ten), oldest first; a lap without a time is left out.
    pub lap_list: Vec<u32>,
    /// The best lap: its time (ms) and its top speed (mph x 100).
    pub best: Option<(u32, u32)>,
    /// The HUD hidden by Select (GT2's toggle, part of the race's pause state).
    pub hidden: bool,
    /// GT2's tire panel (its `8002DE38`), shown when the race wears or heats tires or bends wheels (damage
    /// class 2): each wheel's misalignment and wear gauge (FL, FR, RL, RR).
    pub tires: Option<[(u8, i8); 4]>,
    /// The race's message to the driver (wrong way, the pit's).
    pub message: Option<HudMessageCode>,
    /// The finish sequence runs and waits for a press before the results.
    pub finish_waits: bool,
}

/// The frames of the finish sequence before a prompt to press shows (a failed license test stops at 29).
const FINISH_PROMPT: i16 = 29;

/// Player 1's HUD values from Classic's world (both models: modern writes Classic's components back).
pub fn hud_view(world: &World<Classic>) -> HudView {
    hud_view_of(world, 0)
}

/// Player `k`'s (from 0; its car has the same number).
pub fn hud_view_of(world: &World<Classic>, k: usize) -> HudView {
    let c = &world.cars;
    let r = &world.race;
    let Some(body) = c.body.rows.get(k) else {
        return HudView::default();
    };
    let p = &c.powertrain.rows[k];
    let spec = &c.spec.rows[k];
    let lap = c.laps.rows.get(k).map_or(0, |l| l.lap);
    let clock_ms = r.clock.units.0 / 3;
    let line = c.laps.rows.get(k).map_or(0, |l| l.line_time.0);
    let table = r.result.lap_tables.get(k);
    HudView {
        speed_mph100: u32::from(body.speedometer.0),
        rpm: p.rpm.0.max(0) as u32,
        rev_limit_rpm: spec.engine.rev_limit.0.max(0) as u32,
        redline_rpm: spec.drivetrain.shift_rpm.0.max(0) as u32,
        gear: p.gear,
        engaged: p.clutch == profile_classic::components::car::ClutchPhase::Engaged,
        throttle: pedal(c.control.rows.get(k).map(|k| k.throttle.0)),
        brake: pedal(c.control.rows.get(k).map(|k| k.brake.0)),
        lap,
        clock_ms,
        lap_ms: (r.clock.units.0 > 0).then(|| clock_ms.saturating_sub(line)),
        lap_list: table
            .map(|t| t.entries.iter().filter_map(|e| e.time.map(|x| x.0)).collect())
            .unwrap_or_default(),
        best: table.and_then(|t| t.best.time.map(|x| (x.0, u32::from(t.best.top_speed.0)))),
        hidden: r.pause.hud_hidden,
        tires: tire_panel(world, k),
        message: c.hud_message.rows.get(k).and_then(|m| HudMessageCode::from_code(m.kind)),
        finish_waits: r.phase == DrivePhase::Finishing
            && r.setup.kind.finish_rule() != FinishRule::Plain
            && r.finish.frames.is_some_and(|f| f >= FINISH_PROMPT),
    }
}

/// Player `k`'s tire panel ([`HudView::tires`]).
fn tire_panel(world: &World<Classic>, k: usize) -> Option<[(u8, i8); 4]> {
    let c = &world.cars;
    let bends = c.contacts.rows.get(k).is_some_and(|x| x.damage_class == 2);
    let heats = world.race.modern().is_some_and(|m| m.globals.tire_heat);
    if world.race.constants.tire_wear.is_none() && !bends && !heats {
        return None;
    }
    let wear = c.tires.rows.get(k)?.wear_gauge.0;
    let bent = c.wheel_damage.rows.get(k).map_or([0; 4], |d| d.misalignment.0);
    Some(std::array::from_fn(|k| (bent[k], wear[k])))
}

/// A pedal (1/4096) kept to 0..4096 for the HUD.
fn pedal(v: Option<i16>) -> u16 {
    v.unwrap_or(0).clamp(0, 4096) as u16
}

/// What a tick ended with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TickResult {
    pub ticked: bool,
    /// The drive ended this tick: true when the player quit from the pause menu.
    pub ended: Option<bool>,
}

/// A physics model: one race's cars stepped a game tick at a time (30 Hz).
pub trait PhysicsModel {
    /// One tick with each player's input.
    fn tick(&mut self, inputs: &[DriverInput]) -> TickResult;
    fn cars(&self) -> Vec<CarState>;
    fn race(&self) -> RaceView;
    /// Every value the model holds, as text (the game's state dump and its hash).
    fn dump(&self) -> String;
}

/// How far a player is in the race.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerRace {
    /// Laps completed.
    pub laps_done: i16,
    /// The best lap and, once finished, the place and the race time (ms).
    pub best_ms: Option<u32>,
    pub finish: Option<(u8, u32)>,
}


/// A profile's model as [`Physics`] holds it. Every profile runs its cars in Classic's world, so the world and
/// its frame runner are part of what a model gives.
pub trait ProfileModel: PhysicsModel + Send {
    fn kind(&self) -> ModelKind;
    /// The race world (read only).
    fn world(&self) -> &World<Classic>;
    fn runner(&self) -> &Runner;
    /// The world and the runner, to change.
    fn parts_mut(&mut self) -> (&mut World<Classic>, &mut Runner);
    /// The ghost's recorded run (a rally's opponent): one command a tick, from the race's first.
    fn set_ghost(&mut self, run: Arc<[PadCommand]>);
    /// A copy of the model.
    fn boxed(&self) -> Box<dyn ProfileModel>;
}

/// The physics a race runs: the chosen profile's model.
pub struct Physics(Box<dyn ProfileModel>);

impl Clone for Physics {
    fn clone(&self) -> Physics {
        Physics(self.0.boxed())
    }
}

impl Physics {
    /// A profile's model, as the profile's crate made it.
    pub fn of(model: impl ProfileModel + 'static) -> Physics {
        Physics(Box::new(model))
    }

    pub fn kind(&self) -> ModelKind {
        self.0.kind()
    }

    /// Player 1's HUD values at this tick ([`hud_view`]).
    pub fn hud(&self) -> HudView {
        hud_view(self.world())
    }

    /// Player `k`'s (from 0).
    pub fn hud_of(&self, k: usize) -> HudView {
        hud_view_of(self.world(), k)
    }

    /// How far player `k` is.
    pub fn player_race(&self, k: usize) -> PlayerRace {
        let w = self.world();
        let t = w.race.result.lap_tables.get(k);
        PlayerRace {
            laps_done: w.cars.laps.rows.get(k).map_or(0, |l| (l.lap - 1).max(0)),
            best_ms: t.and_then(|t| t.best.time).map(|t| t.0),
            finish: t.and_then(|t| Some((t.place?.0.get(), t.total?.0))),
        }
    }

    /// The race world (read only).
    pub fn world(&self) -> &World<Classic> {
        self.0.world()
    }

    /// The frame runner (read only).
    pub fn runner(&self) -> &Runner {
        self.0.runner()
    }

    /// The world and the runner, to change: for a saved race taken up.
    pub(crate) fn parts_mut(&mut self) -> (&mut World<Classic>, &mut Runner) {
        self.0.parts_mut()
    }

    /// The ghost's recorded run (a rally's opponent): one command a tick, from the race's first.
    pub fn set_ghost(&mut self, run: Arc<[PadCommand]>) {
        self.0.set_ghost(run);
    }

    /// Player 1 driven by a recorded run (a license demonstration; made on classic physics, and only right there).
    pub fn set_demo(&mut self, run: Arc<[PadCommand]>) {
        self.0.parts_mut().1.demo = Some(run);
    }

    /// The race world to change, for tests and the measuring tools only.
    pub fn world_mut(&mut self) -> &mut World<Classic> {
        self.0.parts_mut().0
    }

    /// What the AI gets on an imported course, for tests of its rules (None: GT2's own course, or a saved race
    /// that has none).
    pub fn own_ai(&mut self) -> Option<&mut profile_classic::ai::recovery_fix::OwnAi> {
        self.world_mut().race.own_ai.as_deref_mut()
    }

    /// The AI's cars put back on the road so far.
    pub fn ai_resets(&self) -> u64 {
        let r = &self.world().race;
        r.modern().map_or(r.own_ai.as_ref().map_or(0, |a| a.resets), |m| m.ai_resets)
    }

    /// The players' cars driven by the classic AI (GT2's autopilot, as after the finish) or by the pad again: for
    /// headless runs that need a race driven to its end.
    pub fn set_autopilot(&mut self, on: bool) {
        let w = self.world_mut();
        let players = usize::from(w.race.split.players);
        if let Some(r) = w.race.rolling.as_deref_mut() {
            return r.file.autopilot(players, on);
        }
        for e in w.cars.entrant.rows.iter_mut().take(players) {
            e.autopilot = on;
        }
    }
}

impl PhysicsModel for Physics {
    fn tick(&mut self, inputs: &[DriverInput]) -> TickResult {
        self.0.tick(inputs)
    }

    fn cars(&self) -> Vec<CarState> {
        self.0.cars()
    }

    fn race(&self) -> RaceView {
        self.0.race()
    }

    fn dump(&self) -> String {
        self.0.dump()
    }
}

#[cfg(test)]
mod tests;
