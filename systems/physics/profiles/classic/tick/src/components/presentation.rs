//! What the tick writes for the camera, renderer, sound and HUD (H10 resolved: each is its own component with its
//! own writer, so the physics does not write presentation state by offset).

use crate::ids::PerWheel;
use classic_core::units::{Transform, UnitSystem, Vec3};

/// The pose for drawing and for the cameras. Writer: `RenderTransform` (T14, stage I `800133F0`; also once per car at
/// race init). GT2: CAR.RENDER car+0x7C4 wheel contact points, +0x81C render matrix (translation +0x830 = world
/// position), +0x83C the ground plane's matrix, +0x85C last tick's translation, +0x868 render velocity
/// (the cameras read this, not the physics state). (typed and exact;
/// the ground matrix, previous translation, section word and the head flag joined; the velocity is course units per
/// tick, not a speed.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RenderPose<U: UnitSystem> {
    /// car+0x81C: rotation from the body basis (4.12), translation = position x 16 (course units) plus the
    /// center-of-gravity offset along the matrix's third column.
    pub transform: Transform<U::Factor, U::CourseLength>,
    /// car+0x83C: the ground plane's basis at last tick's position and ground height (translation +0x850, offset
    /// as above).
    pub ground_transform: Transform<U::Factor, U::CourseLength>,
    /// car+0x85C: last tick's render translation.
    pub previous_translation: Vec3<U::CourseLength>,
    /// car+0x868: this tick's translation minus last tick's (before the offset is added), course units per tick.
    pub velocity: Vec3<U::CourseLength>,
    /// car+0x7C4 + 16 w: per wheel [x, contact y, z, pad] in the car frame, then the static point [x, y, z, pad] set at
    /// race init (`8001286C`); each tick copies the static x, z and writes y = the axle's reference stroke minus the
    /// wheel's stroke.
    pub wheel_contacts: PerWheel<[i16; 8]>,
    /// car+0x14: the probe's section word (car+0x62C as s32) for the draw.
    pub section: i32,
    /// car+0x0E: a head byte set at race init (1 for every car seen; read here only) and car+0x0F, cleared each tick
    /// while car+0x0E is set (no other writer found in the race). Name candidates, logged.
    pub head_0e: u8,
    pub head_0f: u8,
}

/// Dirt on the body (car+0x684; initial value from the garage car, gap G8). Writer: `Effects` (T11 emitter: the off-road
/// smoke term x dt / 65536, capped at 0x75300 unsigned; halved on a `.crsinfo` dirt course).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dirt(pub i32);

/// The physics' inputs to the car sound. Writer: `Effects` (T11, F2 `8004269C`). GT2: CAR.SOUND car+0x783 / +0x784
/// mix bytes (two-tick averages), wheel+0x1D / +0x1F squeal bytes, wheel+0x1C / +0x1E smoke intensity and pulse.
/// The turbo bytes are the drivetrain's ([`crate::components::car::Powertrain::turbo_sound`]).
/// (Written by the typed emitter; `mix_load` = car+0x783 (layer A: the throttle shape x
/// the gear weight), `mix_throttle` = car+0x784 (layer B); a car with the 1-speed box (gear count 1) skips the mix
/// bytes, and GT2's RAM then holds A9's `turbo_sound[0..1]`.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioInputs {
    pub mix_load: u8,
    pub mix_throttle: u8,
    /// [wheel+0x1D volume, wheel+0x1F pitch].
    pub squeal: PerWheel<[u8; 2]>,
    /// [wheel+0x1C intensity (>= 128 spawns a puff at T14), wheel+0x1E pulse counter].
    pub smoke: PerWheel<[u8; 2]>,
}

/// The rumble levels the physics computes for the pad (the Observer's `RumbleLevels`). Writer: `Effects`
/// (T11 emitter); T14 copies them into the players' pad words. GT2: car+0x78E big motor level, +0x78F small motor
/// (1 for the first fifth of a hit's timer), +0x764 the hit hold (the impact, held until the hit timer runs low),
/// +0x78C the jogcon level (zeroed at car init, no race writer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rumble {
    pub big: u8,
    pub small: u8,
    pub hit_hold: u16,
    pub jog: u16,
}

// what a race saved in the middle keeps (`physics::kept`)
mod kept {
    use super::*;
    use classic_core::units::Classic;
    use engine_storage::{keep, keep_inside};

    keep!(RenderPose<Classic> as RenderPose {
        transform, ground_transform, previous_translation, velocity, wheel_contacts, section, head_0e, head_0f
    });
    keep_inside!(Dirt);
    keep!(AudioInputs { mix_load, mix_throttle, squeal, smoke });
    keep!(Rumble { big, small, hit_hold, jog });
}
