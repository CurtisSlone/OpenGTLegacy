//! The four wheels' dynamic state, split by writer (ECS-SKETCH O9 settled: one component per writer, each a
//! [`PerWheel`] in GT2's FL, FR, RL, RR order). GT2: WHEEL wheel+0x08..+0x64.

use crate::ids::PerWheel;
use classic_core::units::{UnitSystem, Vec3};

/// Wheel yaw (steer + toe + damage misalignment). Writer: `Controls` (T6, Ackermann car+0x90 / +0x92, toe
/// car+0x398). GT2: wheel+0x0C. (the misalignment wheel+0x22 has
/// its own writer, the wall step: [`WheelDamage`].)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelSteer<U: UnitSystem> {
    pub yaw: PerWheel<U::Angle>,
}

/// Wall-hit damage per wheel. Writer: `Dynamics` (T9 wall step, damage class 2: `800342CC`); cleared by the pit
/// service. GT2: wheel+0x22 misalignment (wheel yaw units added at T6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WheelDamage {
    pub misalignment: PerWheel<u8>,
}

/// Tires. Writer: `Tires` (T3 grip and wear, T4 slip direction, T6 slip ratio, T8 forces). GT2: wheel+0x34 grip,
/// +0x38 wear grip factor, +0x3A, +0x3C, +0x3E / +0x3F wear rate / gauge, +0x44 slip ratio, +0x46 lateral cap,
/// +0x50 slip direction, +0x52 fade, +0x54 lateral force, +0x58 / +0x5C longitudinal forces, +0x64 wear.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TireState<U: UnitSystem> {
    pub grip: PerWheel<U::Force>,
    pub wear_grip: PerWheel<U::Factor>,
    pub load_table_value: PerWheel<i16>,
    pub lateral_slip_force_abs: PerWheel<i16>,
    pub wear_rate: PerWheel<u8>,
    /// HUD tire panel.
    pub wear_gauge: PerWheel<i8>,
    pub wear: PerWheel<i32>,
    pub slip_ratio: PerWheel<U::Factor>,
    pub lateral_force_cap: PerWheel<i16>,
    pub slip_direction: PerWheel<U::Angle>,
    pub slide_fade: PerWheel<U::Factor>,
    pub lateral_force: PerWheel<U::Force>,
    pub long_force_drive: PerWheel<U::Force>,
    pub long_force_brake: PerWheel<U::Force>,
    /// Low-grip flag for the AI's pit request (car+0x7B9 bit 2, written by the tires).
    pub low_grip: bool,
    /// Which force the slip ratio feeds: the drive-side force wheel+0x58 or the brake-side wheel+0x5C (GT2 scratch
    /// T+0x10, written by the slip ratio `8003943C` at T6, read by the tire forces at T8).
    /// (the scratch word lives from A7 to A9, so it is a component field.)
    pub slip_side: PerWheel<SlipSide>,
    /// The longitudinal force's sign (GT2 scratch T+0x12: -1, 0, +1; written at T6, read at T8).
    pub slip_sign: PerWheel<i8>,
}

/// Which longitudinal force a wheel's slip ratio feeds (GT2 scratch T+0x10). `Drive`: the wheel turns faster than
/// the ground moves under it (the ratio is over the spin speed, the force is the drive-side wheel+0x58); `Brake`:
/// slower or at rest (over the ground speed, the brake side wheel+0x5C). GT2 starts each wheel at 0 and every path
/// sets -1 or 1, so `None` is only the value before the first tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SlipSide {
    #[default]
    None = 0,
    Brake = -1,
    Drive = 1,
}

impl SlipSide {
    pub const fn code(self) -> i8 {
        self as i8
    }
    pub const fn from_code(c: i8) -> SlipSide {
        match c {
            1 => SlipSide::Drive,
            -1 => SlipSide::Brake,
            _ => SlipSide::None,
        }
    }
}

/// Suspension and the contact patch. Writer: `Dynamics` (T11: F1 stroke, load, forces; F4 patch velocity and
/// offsets). GT2: wheel+0x08 load, +0x10 stroke, +0x12 stroke speed, +0x24 offsets, +0x2A load-speed blend,
/// +0x2C / +0x30 patch velocity, +0x40 / +0x42 bump terms, +0x48 spring, +0x4C damper
/// (CAR-RECORD rows 0x2C / 0x30: written by `80044DC4`, F4).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Suspension<U: UnitSystem> {
    pub load: PerWheel<U::Force>,
    pub stroke: PerWheel<U::Length>,
    pub stroke_speed: PerWheel<U::Speed>,
    pub offset: PerWheel<Vec3<U::Length>>,
    pub load_speed_factor: PerWheel<U::Factor>,
    pub patch_velocity_long: PerWheel<U::Speed>,
    pub patch_velocity_lat: PerWheel<U::Speed>,
    pub spring_force: PerWheel<U::Force>,
    pub damper_force: PerWheel<U::Force>,
}

/// Wheel rotation. Writer: `Drivetrain` (T8 axle differentials `80046500`; T11 rolling step `8003066C` for free
/// wheels, with the last car's dt in classic: quirk K3). GT2: wheel+0x16 spin step, +0x18 spin speed, +0x20 spin
/// angle, +0x63 flags (bit 0 no load, bit 1 brake torque applied: written whole by A9's first loop; bits 2 / 3 the
/// driven axle, or-ed in by `80045A08`; see [`WheelSpin::NO_LOAD`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelSpin<U: UnitSystem> {
    pub spin_step: PerWheel<i16>,
    pub spin_speed: PerWheel<U::Speed>,
    pub spin_angle: PerWheel<U::Angle>,
    pub flags: PerWheel<u8>,
}

impl<U: UnitSystem> WheelSpin<U> {
    /// wheel+0x63 bit 0: the wheel carries no load.
    pub const NO_LOAD: u8 = 1;
    /// bit 1: a brake torque acts on the wheel this tick.
    pub const BRAKED: u8 = 2;
    /// bit 2: driven through the center coupling's other axle (4WD codes 2..6).
    pub const DRIVEN_COUPLED: u8 = 4;
    /// bit 3: on the gearbox's axle.
    pub const DRIVEN: u8 = 8;
}

/// The ground under each wheel. Writer: `RoadProbe` (T10, C-E). GT2: wheel+0x00 ground height, +0x04 probe height,
/// +0x14 surface (0..5; 2..5 off-road), +0x15 surface attribute / shade class.
/// (the bump terms wheel+0x40 / +0x42 moved here from [`Suspension`]: `800432A8` and `80043498`
/// write them, T10.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelGround<U: UnitSystem> {
    /// The ground height (wheel+0x00 = (this + last tick's probe height) >> 5: their mean, in physics length).
    pub ground_height: PerWheel<U::Length>,
    /// The probe's height this tick (wheel+0x04, course units = physics x 16; a missed probe keeps the last one).
    pub probe_height: PerWheel<U::Length>,
    pub surface: PerWheel<Surface>,
    /// The face's shade class (wheel+0x15: the car's lighting row).
    pub surface_attr: PerWheel<u8>,
    /// The bump's speed factor (wheel+0x40: the patch speed x 82, capped at 1.0).
    pub bump_speed_factor: PerWheel<i16>,
    /// The surface bump's height (wheel+0x42, physics length; the suspension adds it to the ground).
    pub bump_height: PerWheel<i16>,
}

/// A road surface class (wheel+0x14: 0 tarmac, 1 kerb, 2..4 grass / sand / gravel, 5 dirt; 6 read as 5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Surface(pub u8);

impl Surface {
    pub const fn is_off_road(self) -> bool {
        self.0 >= 2
    }
}

// what a race saved in the middle keeps (`physics::kept`)
mod kept {
    use super::*;
    use classic_core::units::Classic;
    use engine_storage::{keep, keep_inside, keep_words};

    keep!(WheelSteer<Classic> as WheelSteer { yaw });
    keep!(WheelDamage { misalignment });
    keep!(TireState<Classic> as TireState {
        grip, wear_grip, load_table_value, lateral_slip_force_abs, wear_rate, wear_gauge, wear, slip_ratio, lateral_force_cap,
        slip_direction, slide_fade, lateral_force, long_force_drive, long_force_brake, low_grip, slip_side, slip_sign
    });
    keep_words!(SlipSide { None, Brake, Drive });
    keep!(Suspension<Classic> as Suspension {
        load, stroke, stroke_speed, offset, load_speed_factor, patch_velocity_long, patch_velocity_lat, spring_force, damper_force
    });
    keep!(WheelSpin<Classic> as WheelSpin { spin_step, spin_speed, spin_angle, flags });
    keep!(WheelGround<Classic> as WheelGround { ground_height, probe_height, surface, surface_attr, bump_speed_factor, bump_height });
    keep_inside!(Surface);
}
