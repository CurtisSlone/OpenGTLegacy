//! The shared components. Meters, seconds, radians, course space (x, y up, z), unless a field says otherwise.

/// A point or a direction, meters, course space.
pub type V3 = [f64; 3];
/// A rotation, `m[row][column]`: its columns are the body's axes in course space (right, up, back; the front is minus
/// the back axis).
pub type M3 = [[f64; 3]; 3];

/// A car where it is drawn this tick. Written by physics, whichever model runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub position: V3,
    pub rotation: M3,
    /// Front left, front right, rear left, rear right.
    pub wheels: [Wheel; 4],
}

/// One wheel as drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wheel {
    /// The wheel's center in the car's frame (x across, y up, z along).
    pub place: V3,
    /// Steering angle.
    pub steer: f64,
    /// Rolling angle, 0 to one turn.
    pub spin: f64,
    /// Suspension stroke.
    pub stroke: f64,
    pub camber: f64,
}

/// How far a car is around the course. Written by physics.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    /// The lap the car is on: 0 before it first crosses the line.
    pub lap: i32,
    /// Distance along the route from the line, meters, 0 to the route's length.
    pub distance_m: f64,
    /// The course section the car is in (the course's own numbering); `None` when it is on none.
    pub section: Option<u32>,
}

/// A car's place in the race. Written by the race.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    /// 1 is first.
    pub place: u8,
}

/// A car's size. Written by the vehicle once per race.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    /// The radius of the car model's bounding sphere.
    pub radius_m: f64,
    /// Half the car's width.
    pub half_width_m: f64,
}

/// What the drawing needs from a car besides its pose. Written by physics.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// The course's light row for the car, from the road's shade under the wheels.
    pub light_row: u8,
    /// The brake lamps are lit.
    pub braking: bool,
    /// The reflection's strength, 0..1.
    pub shine: f64,
    /// The shadow: the road's plane under the car, as a position and a rotation.
    pub shadow_position: V3,
    pub shadow_rotation: M3,
    /// The tires, front and rear.
    pub tires: [Tire; 2],
}

/// A tire's size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tire {
    pub radius_m: f64,
    pub width_m: f64,
    pub sidewall_m: f64,
}

/// One view's controls this tick. Written by input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Controls {
    /// Change the car view (chase near, chase far, in the car, ...): pressed this tick.
    pub view_change: bool,
    /// Look back: held.
    pub look_back: bool,
    /// Replays: switch between course cameras and car views, pressed this tick.
    pub camera_mode: bool,
    /// Replays: watch the car one place ahead or behind, pressed this tick.
    pub car_ahead: bool,
    pub car_behind: bool,
}

/// What a view's camera shows. Written by the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub eye: V3,
    /// The camera's axes, as every [`M3`]: columns right, up, back (the camera looks along minus its back axis).
    pub axes: M3,
    /// Vertical field of view.
    pub fov_y: f64,
    /// Where the picture's center looks, off the axis, as tangents (x, y): 0 for a centered lens.
    pub shift: [f64; 2],
    /// How much wider than square a pixel is drawn (1.0: square).
    pub x_scale: f64,
    /// The level of detail's zoom: the tangent of half the lens's wider field of view (GT2's race lens: 0.74).
    pub lod_zoom: f64,
    /// Which camera made it.
    pub kind: ShotKind,
    /// The car the camera watches, by car row.
    pub target: u32,
    /// The picture jumps here (a cut): never blended with the shot before it.
    pub cut: bool,
}

/// Which camera made a shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShotKind {
    /// Behind the car, near (0) or far (1).
    Chase(u8),
    /// A mount on the car (in the car, the hood, the bumper, beside it), by mount row.
    OnBoard(u16),
    /// A course camera, by camera row.
    Course(u16),
    /// The start's fly-by.
    FlyBy,
    /// A camera moved by a tool (turntable, orbit, film).
    Free,
}

/// The course: the facts more than one system reads. Written by the course once per race.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Track {
    /// The route's length: a lap.
    pub length_m: f64,
    /// The course is a dirt course (its hits sound softer).
    pub dirt: bool,
}

/// What a car's sounds are made from after a tick. Written by physics, whichever model runs. The levels the sound's
/// own rules count in are kept at their scale (named on each field); everything else is in real units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sound {
    /// Where the car is drawn, and its speed (m/s), course space.
    pub place: V3,
    pub velocity: V3,
    /// A ghost: never heard.
    pub ghost: bool,
    /// The tach's rpm.
    pub rpm: f64,
    /// The engine's two mix levels, 0..128: layer A (intake, the load) and layer B (exhaust, the throttle).
    pub mix_load: u8,
    pub mix_throttle: u8,
    pub turbo: Turbo,
    /// The speedometer's speed, m/s.
    pub speed: f32,
    /// How much of the air another car keeps from it, 0..1.
    pub draft: f32,
    /// The tires' widths, front and rear, m.
    pub tire_width: [f32; 2],
    pub mass_kg: f32,
    /// Front left, front right, rear left, rear right.
    pub wheels: [WheelSound; 4],
}

/// A car's turbo as its sound reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turbo {
    /// The car has one.
    pub fitted: bool,
    /// The whine's level, 0..255, and the boost its pitch follows (0..32767, GT2's boost state).
    pub whine: u8,
    pub boost: i16,
    /// The blow-off valve's state as the model keeps it: -1 waiting for full throttle, 0 armed, 1..4096 the strength
    /// on the one tick it blows. None: the model keeps none (the sound runs GT2's rule on `asked` and `delivered`).
    pub blow_off: Option<i16>,
    /// The throttle the blow-off goes by and the turbo's delivered throttle, in 1/4096 (4096: full).
    pub asked: i16,
    pub delivered: i32,
}

/// One wheel as the sound reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelSound {
    /// The course's surface class under it (0 tarmac, 1 curb, 2 grass, 3 gravel and sand, 4 off the road, 5 dirt).
    pub surface: u8,
    /// The tire's squeal: its volume and pitch bytes, 0..255.
    pub squeal: [u8; 2],
    /// The contact patch's speed along the car and across it, and the rim's speed (signed), m/s.
    pub patch_along: f32,
    pub patch_across: f32,
    pub rim: f32,
    /// The steer angle, radians.
    pub steer: f32,
    /// The load on it, N, never negative, and whether it bears one (it is on the ground).
    pub load: f32,
    pub loaded: bool,
}

/// What a car hit this tick. Written by physics.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Contact {
    /// Against a wall, against another car.
    pub wall: bool,
    pub car: bool,
    /// How hard, 0 for none to 1 for the hardest the model counts (1 m/s into a wall is 41/4096).
    pub impact: f64,
}

/// One wheel's smoke and dust inputs. Written by physics.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelEffect {
    /// The course's surface class under it (as [`WheelSound::surface`]).
    pub surface: u8,
    /// The smoke's level, 0..255 (0 on the ticks its pulse skips).
    pub smoke: u8,
    /// The slip ratio (0 rolling; 1 locked or spinning at twice the road).
    pub slip: f32,
}

/// What a car's driver feels in the controller's motors. Written by physics; the race mutes it (none) while paused,
/// past the car's finish, in a replay and for a car no player drives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Feel {
    /// The heavy motor, 0..255, and the light one, on or off.
    pub big: u8,
    pub small: bool,
}

/// The race's clock. Written by the game.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock {
    /// Ticks since the race started.
    pub tick: u64,
    /// The length of this tick.
    pub dt_s: f64,
    pub phase: Phase,
    /// In the hold: the time left until the start (0 once running).
    pub hold_left_s: f64,
    /// The hold's whole length.
    pub hold_s: f64,
    /// Paused: the tick does not move the race.
    pub paused: bool,
}

/// Where the race is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Before the start: the cars wait and the fly-by plays.
    #[default]
    Hold,
    Running,
    Finished,
}
