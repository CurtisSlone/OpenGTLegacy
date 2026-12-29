//! The settings as text: `name=value,name=value` over a generation's defaults, the form a recording and a start
//! file keep. This is the only reader of that text.

use super::generations::DEFAULTS_GENERATION;
use super::{BrakeSize, CarModel, DamperRange, ModernGlobals, StabModel, WallModel};

/// The settings of defaults generation `generation` (1 to [`DEFAULTS_GENERATION`]) with the knobs of `set`
/// (`name=value,name=value`; empty: none) on top. Err: a generation out of range, or the first knob that is unknown
/// or has a value out of its range.
pub fn resolve(generation: u8, set: &str) -> Result<ModernGlobals, String> {
    if !(1..=DEFAULTS_GENERATION).contains(&generation) {
        return Err(format!(
            "modern defaults generation {generation}: 1 to {DEFAULTS_GENERATION}"
        ));
    }
    let mut g = ModernGlobals::generation(generation);
    g.apply_overrides(set)?;
    Ok(g)
}

/// A settings set in the text form a recording keeps: a defaults generation and the knobs over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnobText {
    pub generation: u8,
    /// `name=value,name=value`; empty: none.
    pub set: &'static str,
}

impl KnobText {
    /// The settings the text stands for ([`resolve`]).
    pub fn resolve(&self) -> Result<ModernGlobals, String> {
        resolve(self.generation, self.set)
    }
}

/// The values a number knob may have (both ends included): what the step can divide by, clamp to and loop over. The
/// defaults of every generation are well inside.
fn knob_range(k: &str) -> (f64, f64) {
    match k {
        // speeds and rates the step divides by or clamps to
        "stick_speed" | "stick_saturation" | "slip_fade_speed" | "blend_speed" => (0.001, 1000.0),
        "damper_speed_limit" | "attitude_rate_limit" | "yaw_rate_limit" | "wall_turn_limit" => (0.001, 1000.0),
        "attitude_angle_limit" => (0.001, 1.5),
        // shares
        "yaw_inertia_gt3" => (0.0, 1.0),
        "blend_floor" | "slipstream_floor" | "aids" | "wear_scale" | "wear_cold" | "brake_pedal_limit" | "takeoff_share" | "control_ramp" => (0.0, 1.0),
        "driven_wheel_mass" | "braked_wheel_mass" | "transfer_cg_body" => (0.0, 1.0),
        "wall_restitution" | "car_restitution" | "wall_lever" | "wall_rub" => (0.0, 1.0),
        // factors that a car cannot do without
        "damper_wide_ratio" | "brake_size_margin" => (0.1, 10.0),
        "grip_scale" | "dynamic_index" => (0.05, 20.0),
        _ if k.ends_with("_scale") => (0.0, 10.0),
        // counts and choices
        "wall_reach" => (1.0, 64.0),
        "brake_axle" => (0.0, 4.0),
        "brake_ellipse_axles" => (0.0, 3.0),
        "launch_hold_rise_from" => (0.0, 1e15),
        // seconds, Hz, N and N.m
        "load_lag" | "shift_lock_time" | "limiter_min_cut" | "ai_reaction_time" => (0.0, 10.0),
        "damper_window" | "ground_filter_time" | "heading_tick" => (0.0, 10.0),
        "ai_reset_s" => (0.0, 3600.0),
        "heave_frequency" => (0.0, 20.0),
        "assist_rate" | "lateral_hold_rate" | "basis_hold_rate" | "world_rate" => (0.0, 3000.0),
        "stick_force" | "side_push_force" | "tire_load_ref" | "brake_fixed_f" | "brake_fixed_r" => (0.0, 1e6),
        _ => (0.0, 100.0),
    }
}

/// Number knob `k`'s value `v`, in its range.
fn num<T: std::str::FromStr>(k: &str, v: &str) -> Result<T, String> {
    let (lo, hi) = knob_range(k);
    let x: f64 = v.parse().map_err(|_| format!("modern knob {k:?}: {v:?} is not a number"))?;
    // (not a number is in no range)
    if !(lo..=hi).contains(&x) {
        return Err(format!("modern knob {k:?}: {v} is not in {lo} to {hi}"));
    }
    v.parse().map_err(|_| format!("modern knob {k:?}: {v:?} is not a whole number"))
}

/// Switch knob `k`'s value `v`.
fn on_off(k: &str, v: &str) -> Result<bool, String> {
    match v {
        "1" | "true" | "on" => Ok(true),
        "0" | "false" | "off" | "gt2" => Ok(false),
        _ => Err(format!("modern knob {k:?}: {v:?} is not on or off")),
    }
}

impl ModernGlobals {
    /// Sets knobs by name: `name=value,name=value` over the values the settings have. Err: the first name that is
    /// unknown, or whose value does not read or is out of its range ([`knob_range`]).
    pub fn apply_overrides(&mut self, spec: &str) -> Result<(), String> {
        for kv in spec.split(',').map(str::trim).filter(|x| !x.is_empty()) {
            let (k, v) = kv
                .split_once('=')
                .ok_or_else(|| format!("modern knob {kv:?}: NAME=VALUE"))?;
            let (k, v) = (k.trim(), v.trim());
            match k {
                "slip_fade_speed" => self.slip_fade_speed = num(k, v)?,
                "lateral_fade_zero" => self.lateral_fade_zero = num(k, v)?,
                "lateral_fade_full" => self.lateral_fade_full = num(k, v)?,
                "blend_floor" => self.blend_floor = num(k, v)?,
                "blend_speed" => self.blend_speed = num(k, v)?,
                "stick_speed" => self.stick_speed = num(k, v)?,
                "stick_force" => self.stick_force = num(k, v)?,
                "stick_saturation" => self.stick_saturation = num(k, v)?,
                "rest_speed" => self.rest_speed = num(k, v)?,
                "yaw_rate_limit" => self.yaw_rate_limit = num(k, v)?,
                "slipstream_floor" => self.slipstream_floor = num(k, v)?,
                "shift_lock_time" => self.shift_lock_time = num(k, v)?,
                "load_lag" => self.load_lag = num(k, v)?,
                "cg_height_scale" => self.cg_height_scale = num(k, v)?,
                "max_vertical_g" => self.max_vertical_g = num(k, v)?,
                "heave_frequency" => self.heave_frequency = num(k, v)?,
                "heave_damping" => self.heave_damping = num(k, v)?,
                "bottom_out" => self.bottom_out = num(k, v)?,
                "momentum_consistent" => self.momentum_consistent = on_off(k, v)?,
                "wheel_mass_in_body" => self.wheel_mass_in_body = on_off(k, v)?,
                "engine_inertia_squared" => self.engine_inertia_squared = on_off(k, v)?,
                "wheel_inertia_scale" => self.wheel_inertia_scale = num(k, v)?,
                "drive_inertia_scale" => self.drive_inertia_scale = num(k, v)?,
                "assist_rate" => self.assist_rate = num(k, v)?,
                "abs_target_scale" => self.abs_target_scale = num(k, v)?,
                "asc" => self.asc = on_off(k, v)?,
                "wall_restitution" => self.wall_restitution = num(k, v)?,
                "wall_friction" => self.wall_friction = num(k, v)?,
                "wall_skin" => self.wall_skin = num(k, v)?,
                "ai_recovery" => self.ai_recovery = on_off(k, v)?,
                "ai_reset_s" => self.ai_reset_s = num(k, v)?,
                "ai_reset_pit_face" => self.ai_reset_pit_face = on_off(k, v)?,
                "wall_reach" => self.wall_reach = num(k, v)?,
                "car_restitution" => self.car_restitution = num(k, v)?,
                "car_friction" => self.car_friction = num(k, v)?,
                "attitude_dynamics" => self.attitude_dynamics = on_off(k, v)?,
                "roll_damper_pitch_terms" => self.roll_damper_pitch_terms = on_off(k, v)?,
                "attitude_rate_limit" => self.attitude_rate_limit = num(k, v)?,
                "attitude_angle_limit" => self.attitude_angle_limit = num(k, v)?,
                "damper_speed_limit" => self.damper_speed_limit = num(k, v)?,
                "damper_window" => self.damper_window = num(k, v)?,
                "damper_scale" => self.damper_scale = num(k, v)?,
                "damper_range" => {
                    self.damper_range = match v {
                        "gt2" | "0" => DamperRange::Gt2,
                        "wide" | "1" => DamperRange::Wide,
                        _ => return Err(format!("modern knob {k:?}: {v:?} is not one of its values")),
                    }
                }
                "damper_wide_ratio" => self.damper_wide_ratio = num(k, v)?,
                "damper_knee" => self.damper_knee = num(k, v)?,
                "braked_wheel_mass" => self.braked_wheel_mass = num(k, v)?,
                "stab_scale" => self.stab_scale = num(k, v)?,
                "stab_load_split" => self.stab_load_split = on_off(k, v)?,
                "center_lock" => self.center_lock = on_off(k, v)?,
                "limiter_min_cut" => self.limiter_min_cut = num(k, v)?,
                "control_blend" => self.control_blend = on_off(k, v)?,
                "tire_heat" => self.tire_heat = on_off(k, v)?,
                "wear_scale" => self.wear_scale = num(k, v)?,
                "wear_races" => self.wear_races = on_off(k, v)?,
                "wear_cold" => self.wear_cold = num(k, v)?,
                "aids" => self.aids = num(k, v)?,
                "assists_per_step" => self.assists_per_step = on_off(k, v)?,
                "lateral_hold_rate" => self.lateral_hold_rate = num(k, v)?,
                "basis_hold_rate" => self.basis_hold_rate = num(k, v)?,
                "relaxation_length" => self.relaxation_length = num(k, v)?,
                "heading_quantum" => self.heading_quantum = num(k, v)?,
                "heading_tick" => self.heading_tick = num(k, v)?,
                "ground_filter_time" => self.ground_filter_time = num(k, v)?,
                "bump_scale" => self.bump_scale = num(k, v)?,
                "chassis_pitch_scale" => self.chassis_pitch_scale = num(k, v)?,
                "air_pitch_scale" => self.air_pitch_scale = num(k, v)?,
                "wall_popup" => self.wall_popup = num(k, v)?,
                "wall_yaw_share" => self.wall_yaw_share = num(k, v)?,
                "wall_loss_scale" => self.wall_loss_scale = num(k, v)?,
                "scrape_decay" => self.scrape_decay = num(k, v)?,
                "car_yaw_share" => self.car_yaw_share = num(k, v)?,
                "side_push_force" => self.side_push_force = num(k, v)?,
                "car_separation" => self.car_separation = num(k, v)?,
                "takeoff_share" => self.takeoff_share = num(k, v)?,
                "control_ramp" => self.control_ramp = num(k, v)?,
                // the per-wheel suspension is the only one: "on" is accepted, "off" is refused
                "chassis" => {
                    if !on_off(k, v)? {
                        return Err(format!("modern knob {k:?}: {v:?} is not supported, the suspension is always on"));
                    }
                }
                "chassis_tilt_ratio" => self.chassis_tilt_ratio = on_off(k, v)?,
                "chassis_bar_in_loads" => self.chassis_bar_in_loads = on_off(k, v)?,
                "chassis_bottoming" => self.chassis_bottoming = on_off(k, v)?,
                "takeoff_rate" => self.takeoff_rate = on_off(k, v)?,
                "airborne_droop" => self.airborne_droop = on_off(k, v)?,
                "landing_tilt" => self.landing_tilt = on_off(k, v)?,
                "support_tilt_pitch" => self.support_tilt[0] = num(k, v)?,
                "support_tilt_roll" => self.support_tilt[1] = num(k, v)?,
                "end_of_step_force" => self.end_of_step_force = on_off(k, v)?,
                "world_rate" => self.world_rate = num(k, v)?,
                "digital_steer_at_tick" => self.digital_steer_at_tick = on_off(k, v)?,
                "transmission_kinds" => self.transmission_kinds = on_off(k, v)?,
                "center_ground_speed" => self.center_ground_speed = on_off(k, v)?,
                "center_lock_hold" => self.center_lock_hold = on_off(k, v)?,
                "driven_wheel_mass" => self.driven_wheel_mass = num(k, v)?,
                "tire_load_sens" => self.tire_load_sens = num(k, v)?,
                "tire_load_ref" => self.tire_load_ref = num(k, v)?,
                "tire_load_flat" => self.tire_load_flat = on_off(k, v)?,
                "transfer_physical" => self.transfer_physical = on_off(k, v)?,
                "transfer_long" => self.transfer_long = on_off(k, v)?,
                "transfer_cg_body" => self.transfer_cg_body = num(k, v)?,
                "transfer_rc_front" => self.transfer_rc_front = num(k, v)?,
                "transfer_rc_rear" => self.transfer_rc_rear = num(k, v)?,
                "transfer_cg" => self.transfer_cg = num(k, v)?,
                "lsd_preload_sum" => self.lsd_preload_sum = on_off(k, v)?,
                "viscous_linear" => self.viscous_linear = num(k, v)?,
                "active_yaw" => self.active_yaw = on_off(k, v)?,
                "launch_hold" => self.launch_hold = on_off(k, v)?,
                "shift_clutch_idle" => self.shift_clutch_idle = on_off(k, v)?,
                "shift_press" => self.shift_press = on_off(k, v)?,
                "launch_hold_rise" => self.launch_hold_rise = on_off(k, v)?,
                "launch_hold_rise_from" => self.launch_hold_rise_from = num(k, v)?,
                "brake_fixed_f" => self.brake_fixed[0] = num(k, v)?,
                "brake_fixed_r" => self.brake_fixed[1] = num(k, v)?,
                "brake_axle" => self.brake_axle = num(k, v)?,
                "brake_torque_scale" => self.brake_torque_scale = num(k, v)?,
                "brake_size" => {
                    self.brake_size = match v {
                        "gt2" | "0" => BrakeSize::Gt2,
                        "real" | "1" => BrakeSize::Real,
                        _ => return Err(format!("modern knob {k:?}: {v:?} is not one of its values")),
                    }
                }
                "brake_size_margin" => self.brake_size_margin = num(k, v)?,
                "brake_size_speed" => self.brake_size_speed = num(k, v)?,
                "brake_balance_step" => self.brake_balance_step = num(k, v)?,
                "abs_gain_controller" => self.abs_gain_controller = on_off(k, v)?,
                "brake_pedal_limit" => self.brake_pedal_limit = num(k, v)?,
                "grip_envelope" => self.grip_envelope = on_off(k, v)?,
                "grip_scale" => self.grip_scale = num(k, v)?,
                "brake_ellipse" => self.brake_ellipse = num(k, v)?,
                "brake_ebd" => self.brake_ebd = on_off(k, v)?,
                "brake_ellipse_axles" => self.brake_ellipse_axles = num(k, v)?,
                "rigid_friction" => self.rigid_friction = num(k, v)?,
                "wall_lever" => self.wall_lever = num(k, v)?,
                "wall_turn_limit" => self.wall_turn_limit = num(k, v)?,
                "wall_turn_per" => self.wall_turn_per = num(k, v)?,
                "wall_rub" => self.wall_rub = num(k, v)?,
                "car_corner" => self.car_corner = num(k, v)?,
                "dynamic_index" => self.dynamic_index = num(k, v)?,
                "yaw_inertia_gt3" => self.yaw_inertia_gt3 = num(k, v)?,
                "transfer_gt3" => self.transfer_gt3 = on_off(k, v)?,
                "yaw_inertia_physical" => self.yaw_inertia_physical = v == "physical" || on_off(k, v)?,
                "ai_own_assists" => self.ai_own_assists = v == "own" || on_off(k, v)?,
                "ai_reaction_time" => self.ai_reaction_time = num(k, v)?,
                "stab_model" => {
                    self.stab_model = match v {
                        "gt2" => StabModel::Gt2,
                        "linear" => StabModel::Linear,
                        _ => return Err(format!("modern knob {k:?}: {v:?} is not one of its values")),
                    }
                }
                "wall_model" => {
                    self.wall_model = match v {
                        "gt2" => WallModel::Gt2,
                        "impulse" => WallModel::Impulse,
                        "rigid" => WallModel::Rigid,
                        _ => return Err(format!("modern knob {k:?}: {v:?} is not one of its values")),
                    }
                }
                "car_model" => {
                    self.car_model = match v {
                        "gt2" => CarModel::Gt2,
                        "impulse" => CarModel::Impulse,
                        "rigid" => CarModel::Rigid,
                        "round" => CarModel::Round,
                        _ => return Err(format!("modern knob {k:?}: {v:?} is not one of its values")),
                    }
                }
                _ => return Err(format!("modern knob {k:?}: unknown")),
            }
        }
        Ok(())
    }
}
