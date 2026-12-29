//! The numbered sets of defaults. A recording names the generation it ran on, so a later generation never changes
//! an older drive.

use super::{BrakeSize, CarModel, DamperRange, ModernGlobals, StabModel, WallModel};

/// The newest generation of defaults: the one a new recording names. A recording that names none ran on
/// generation 1.
pub const DEFAULTS_GENERATION: u8 = 15;

const TAU: f64 = core::f64::consts::TAU;

impl Default for ModernGlobals {
    /// The current defaults generation's knobs ([`DEFAULTS_GENERATION`]).
    fn default() -> Self {
        ModernGlobals::generation(DEFAULTS_GENERATION)
    }
}

impl ModernGlobals {
    /// Generation `generation`'s defaults ([`ModernGlobals::apply_defaults_generation`]); a number out of range
    /// reads as the nearest one.
    pub fn generation(generation: u8) -> Self {
        let generation = generation.clamp(1, DEFAULTS_GENERATION);
        let mut g = ModernGlobals {
            slip_fade_speed: 22760.0 / 4096.0,
            lateral_fade_zero: 1139.0 / 4096.0,
            lateral_fade_full: 11380.0 / 4096.0,
            blend_floor: 0.5,
            blend_speed: 0x1BC88 as f64 / 4096.0,
            stick_speed: 5690.0 / 4096.0,
            stick_force: 2047.0,
            stick_saturation: 2276.0 / 4096.0,
            rest_speed: 1137.0 / 4096.0,
            yaw_rate_limit: TAU,
            slipstream_floor: 0.25,
            shift_lock_time: 0.2,
            load_lag: 0.05,
            cg_height_scale: 1.0,
            max_vertical_g: 3.0,
            heave_frequency: 2.0,
            heave_damping: 0.8,
            bottom_out: 0.08,
            engine_inertia_squared: false,
            wheel_mass_in_body: true,
            momentum_consistent: true,
            wheel_inertia_scale: 1.0,
            drive_inertia_scale: 1.0,
            assist_rate: 30.0,
            abs_target_scale: 1.0,
            asc: true,
            wall_restitution: 0.1,
            wall_friction: 0.35,
            wall_skin: 0.01,
            wall_reach: 6,
            wall_rigid_restitution: [0.05, 0.3, 3.0],
            wall_lever: 0.7,
            wall_turn_limit: 3.0,
            wall_turn_per: 0.15,
            wall_rub: 0.1,
            car_corner: 0.1,
            car_restitution: 0.2,
            car_friction: 0.3,
            rigid_friction: 0.4,
            rigid_restitution: [0.1, 0.45, 3.0],
            rigid_iterations: 4,
            rigid_slop: 0.01,
            rigid_correction: 0.8,
            yaw_inertia_physical: false,
            dynamic_index: 1.0,
            yaw_inertia_gt3: 0.0,
            transfer_gt3: false,
            ai_own_assists: false,
            ai_reaction_time: 0.0,
            ai_recovery: false,
            ai_reset_s: 15.0,
            ai_reset_pit_face: true,
            attitude_dynamics: true,
            roll_damper_pitch_terms: false,
            attitude_rate_limit: 16383.0 * TAU / 65536.0,
            attitude_angle_limit: 512.0 * TAU / 4096.0,
            damper_speed_limit: 1.0,
            damper_window: 0.0,
            damper_scale: 0.6,
            damper_range: DamperRange::Wide,
            damper_wide_ratio: 2.0,
            damper_knee: 0.1,
            stab_model: StabModel::Linear,
            stab_scale: 1.0,
            stab_load_split: true,
            support_tilt: [1.0, 1.0],
            lateral_hold_rate: 0.0,
            basis_hold_rate: 0.0,
            relaxation_length: 0.0,
            heading_quantum: TAU / 4096.0,
            heading_tick: 2184.0 / 65536.0,
            chassis_tilt_ratio: true,
            ground_filter_time: 1.0 / 60.0,
            bump_scale: 1.0,
            chassis_bar_in_loads: true,
            chassis_pitch_scale: 1.0,
            air_pitch_scale: 1.0,
            chassis_bottoming: true,
            wall_model: WallModel::Gt2,
            wall_popup: 1.0,
            wall_yaw_share: 0.0,
            wall_loss_scale: 1.0,
            scrape_decay: 1365.0 / 4096.0,
            car_model: CarModel::Gt2,
            car_yaw_share: 0.0,
            side_push_force: 313_601.0 / 4.0,
            side_push_dt: 1.0 / 120.0,
            car_separation: 1.0,
            takeoff_share: 0.5,
            takeoff_rate: true,
            airborne_droop: true,
            landing_tilt: true,
            center_lock: true,
            control_blend: false,
            control_ramp: 1.0,
            tire_heat: false,
            wear_scale: 1.0,
            wear_races: false,
            wear_cold: 1.0,
            aids: 0.0,
            assists_per_step: true,
            end_of_step_force: true,
            world_rate: 0.0,
            digital_steer_at_tick: true,
            transmission_kinds: true,
            center_ground_speed: true,
            center_lock_hold: true,
            driven_wheel_mass: 0.0,
            braked_wheel_mass: 1.0,
            tire_load_sens: 0.0,
            tire_load_ref: 0.0,
            tire_load_flat: false,
            transfer_physical: false,
            transfer_long: true,
            transfer_cg_body: 0.30,
            transfer_rc_front: 0.55,
            transfer_rc_rear: 0.85,
            transfer_cg: 0.0,
            lsd_preload_sum: false,
            viscous_linear: 0.0,
            active_yaw: false,
            launch_hold: false,
            launch_hold_rise: false,
            shift_clutch_idle: false,
            shift_press: false,
            launch_hold_rise_from: 0,
            brake_fixed: [0.0; 2],
            brake_axle: 0,
            brake_torque_scale: 1.0,
            brake_size: BrakeSize::Real,
            brake_size_margin: 1.2,
            brake_size_speed: 200.0 / 3.6,
            brake_balance_step: 0.0,
            abs_gain_controller: true,
            brake_pedal_limit: 1.0,
            grip_envelope: false,
            grip_scale: 1.0,
            brake_ellipse: 0.0,
            brake_ellipse_axles: 3,
            brake_ebd: false,
            limiter_min_cut: 2184.0 / 65536.0,
        };
        // the defaults of the generation asked for
        g.apply_defaults_generation(generation);
        g
    }

    /// Sets the knobs whose defaults differ between generations to generation `generation`'s values:
    ///
    /// 1. GT2's `k F` on the wheel, the wheel mass term on the driven wheels, GT2's damper curves.
    /// 2. `momentum_consistent` on, `driven_wheel_mass` 0, `stab_load_split` on, `damper_range` wide.
    /// 3. `active_yaw`, `tire_load_flat` with `tire_load_sens` 0.2 and `transfer_physical`, `lsd_preload_sum`,
    ///    `launch_hold`.
    /// 4. `brake_size` Real.
    /// 5. The brake controller as a line-pressure balance of 5 % a step, the ABS gain fixed at GT2's default.
    /// 6. Rigid car contacts, the physical yaw inertia, AI cars on their own assists, the AI's 0.2 s reaction
    ///    time.
    /// 7. GT2's AI recovery made to work under modern (`ai_recovery`).
    /// 8. The stuck reset does not skip a racing car on a pit-lane face (`ai_reset_pit_face` off).
    /// 9. A launch slip below the clutch rpm lets the engine rise to it (`launch_hold_rise`).
    /// 10. `grip_envelope` and `brake_ebd`: stock tires slide less easily, and the car does not fishtail braking
    ///     into a corner.
    /// 11. Walls and cars rigid with cut corners: wall hits can turn the car, side and rear-quarter contacts
    ///     hold.
    /// 12. GT3's handling as the base: `yaw_inertia_gt3`, `transfer_gt3`, a light `aids`.
    /// 13. No `aids` (every car has only its own), and races on tires that start cold and wear slowly
    ///     (`wear_races`).
    /// 14. Classic's clutch rule in a gear change (`shift_clutch_idle`).
    /// 15. One press of a shift button changes one gear (`shift_press`).
    pub fn apply_defaults_generation(&mut self, generation: u8) {
        let new = generation >= 2;
        self.momentum_consistent = new;
        self.driven_wheel_mass = if new { 0.0 } else { 1.0 };
        self.stab_load_split = new;
        self.damper_range = if new { DamperRange::Wide } else { DamperRange::Gt2 };
        let g3 = generation >= 3;
        self.active_yaw = g3;
        self.tire_load_flat = g3;
        self.tire_load_sens = if g3 { 0.2 } else { 0.0 };
        self.transfer_physical = g3;
        self.lsd_preload_sum = g3;
        self.launch_hold = g3;
        self.brake_size = if generation >= 4 {
            BrakeSize::Real
        } else {
            BrakeSize::Gt2
        };
        let g5 = generation >= 5;
        self.brake_balance_step = if g5 { 0.05 } else { 0.0 };
        self.abs_gain_controller = !g5;
        let g6 = generation >= 6;
        let g11 = generation >= 11;
        self.car_model = match generation {
            11.. => CarModel::Round,
            6.. => CarModel::Rigid,
            _ => CarModel::Gt2,
        };
        self.wall_model = if g11 { WallModel::Rigid } else { WallModel::Gt2 };
        // (the rigid wall's friction: 0.35 held cars on a dirt course's banks, gt4-r-grandcanyon)
        self.wall_friction = if g11 { 0.2 } else { 0.35 };
        self.yaw_inertia_physical = g6;
        self.ai_own_assists = g6;
        self.ai_reaction_time = if g6 { 0.2 } else { 0.0 };
        self.ai_recovery = generation >= 7;
        self.ai_reset_pit_face = generation < 8;
        self.launch_hold_rise = generation >= 9;
        let g10 = generation >= 10;
        self.grip_envelope = g10;
        self.brake_ebd = g10;
        let g12 = generation >= 12;
        self.yaw_inertia_gt3 = if g12 { 0.75 } else { 0.0 };
        self.transfer_gt3 = g12;
        self.aids = if generation == 12 { 0.25 } else { 0.0 };
        let g13 = generation >= 13;
        self.wear_races = g13;
        (self.wear_scale, self.wear_cold) = if g13 { (0.2, 0.2) } else { (1.0, 1.0) };
        self.shift_clutch_idle = generation >= 14;
        self.shift_press = generation >= 15;
    }
}
