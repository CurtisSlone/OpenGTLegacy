//! The pit stop's two changes to a car: made by the
//! race-state step (T12, [`crate::ai::race_state::pit_step`]) through its outcome, at the point GT2 makes them.
//!
//! * [`stop_start`] (`80032E18` with `80032A58`): the car stops in its box: its dynamic state is cleared (speeds,
//!   forces, spins, controls, the drivetrain's engine side, the contacts' timers, the rumble and sound bytes), the
//!   latches and the gear take their at-rest values. The position, heading, pitch / roll, basis, the suspension's
//!   loads and strokes, the tires' grip and wear, the ground and the course progress stay.
//! * [`tire_service`] (`800329C8`): the timer reaches one second left: four new tires (the wear of a new tire, its
//!   gauge, its cold grip), the wheels' misalignment repaired.
//!
//! Both are the same writes GT2's race init makes for a car at rest ([`super::start`]), on a running car.

use crate::components::car::{ClutchPhase, ForceSums};
use race::resources::TickRate;
use crate::resources::TireWearRules;
use crate::world::Cars;
use classic_core::units::{Classic, Q12};

use crate::ai::marks::{Branch, reach};

/// `80032E18`: the car stops in its pit box (the race state is the pit lane's: the shift timer always restarts).
pub fn stop_start(c: &mut Cars<Classic>, i: usize, rate: TickRate) {
    reach(Branch::PitStopStart);
    let spec = &c.spec.rows[i];
    // wheels: the slip direction and slide fade, the tire forces, the patch velocities, the spin, the load-speed
    // factor back to 1.0, the spin flags; 80032A58: the spin angle, the bump terms, the slip ratio and force cap, the
    // stroke speed, the spring and damper forces, the wheel's yaw, the smoke and squeal bytes (the smoke's second
    // byte 255: "no puff yet")
    let ti = &mut c.tires.rows[i];
    let sp = &mut c.wheel_spin.rows[i];
    let su = &mut c.suspension.rows[i];
    let wg = &mut c.wheel_ground.rows[i];
    let au = &mut c.audio_inputs.rows[i];
    for k in 0..4 {
        ti.slip_direction.0[k] = Default::default();
        ti.slide_fade.0[k] = Default::default();
        ti.lateral_force.0[k] = Default::default();
        ti.long_force_drive.0[k] = Default::default();
        ti.long_force_brake.0[k] = Default::default();
        ti.slip_ratio.0[k] = Default::default();
        ti.lateral_force_cap.0[k] = Default::default();
        su.patch_velocity_long.0[k] = Default::default();
        su.patch_velocity_lat.0[k] = Default::default();
        su.load_speed_factor.0[k] = Q12(4096);
        su.stroke_speed.0[k] = Default::default();
        su.spring_force.0[k] = Default::default();
        su.damper_force.0[k] = Default::default();
        sp.spin_speed.0[k] = Default::default();
        sp.spin_step.0[k] = 0;
        sp.flags.0[k] = 0;
        sp.spin_angle.0[k] = Default::default();
        wg.bump_speed_factor.0[k] = 0;
        wg.bump_height.0[k] = 0;
        c.wheel_steer.rows[i].yaw.0[k] = Default::default();
        au.smoke.0[k] = [0, 255];
        au.squeal.0[k] = [0, 0];
        c.effective.rows[i].brake_demand.0[k] = Default::default();
        c.control.rows[i].brake_demand_request.0[k] = Default::default();
    }
    // the drivetrain: the latches from the car's differentials and drive (as at race start), gear 1, the clutch
    // declutched, the engine's speed, torque, friction and throttle, the boost, the axle spins, the blow-off
    // timer -1, the turbo bytes 128 / 128 / 0 (the emitter's mix bytes share car+0x783 / +0x784)
    let pt = &mut c.powertrain.rows[i];
    for a in 0..2 {
        pt.lsd_latch[a] = matches!(spec.drivetrain.diff.0[a].code(), 3 | 4) as u8;
        pt.axle_spin[a] = Default::default();
        pt.boost[a] = Default::default();
    }
    pt.center_latch = matches!(spec.drivetrain.drive.code(), 4 | 5) as u8;
    pt.gear = 1;
    pt.clutch = ClutchPhase::Declutched;
    pt.rev_limiter_cut = 0;
    pt.throttle_effective = Default::default();
    pt.engine_speed = Default::default();
    pt.rpm = Default::default();
    pt.engine_torque = Default::default();
    pt.engine_friction = Default::default();
    pt.turbo_gauge = Default::default();
    pt.turbo_pitch = 0;
    pt.blow_off = -1;
    pt.turbo_sound = [128, 128, 0];
    pt.engine_throttle = Default::default();
    pt.clutch_request = Default::default();
    // the shift timer: a fifth of a second (80032E18 skips it only for a manual box in race state 0, which a car in
    // its box never is)
    pt.shift_timer = (rate.0 as i32 / 5) as u8;
    au.mix_load = 128;
    au.mix_throttle = 128;
    c.time_scale.rows[i].0 = Q12(4096);
    // the controls' request side and the assists' engine throttle
    let ct = &mut c.control.rows[i];
    ct.steer = Default::default();
    ct.throttle = Default::default();
    ct.brake = Default::default();
    ct.clutch_request = Default::default();
    ct.engine_throttle_request = Default::default();
    c.effective.rows[i].engine_throttle = Default::default();
    // steering
    let st = &mut c.steering.rows[i];
    st.speed = Default::default();
    st.limit_right = Default::default();
    st.limit_left = Default::default();
    st.target = 0;
    st.lock_fraction = Default::default();
    st.full_throttle = false;
    // the body's motion (not its pose): velocity, speeds, rates, the g ratio, airborne, bottom-out, the force sums
    let b = &mut c.body.rows[i];
    b.velocity = Default::default();
    b.speed = Default::default();
    b.lateral_speed = Default::default();
    b.speedometer = Default::default();
    b.yaw_rate = Default::default();
    b.pitch_rate = Default::default();
    b.roll_rate = Default::default();
    b.lateral_g_ratio = Default::default();
    b.airborne = false;
    b.bottom_out = 0;
    b.force_sums = ForceSums::default();
    c.aero.rows[i].downforce = Default::default();
    // contacts: the wall / car bits, the slide, corner, scrape timer, wall direction, hit timer, impact, side push,
    // the wall result
    let k = &mut c.contacts.rows[i];
    k.wall = false;
    k.car = false;
    k.wall_slide = 0;
    k.wall_corner = 0;
    k.scrape_timer = 0;
    k.wall_direction = Default::default();
    k.hit_timer = 0;
    k.impact = Default::default();
    k.side_push = Default::default();
    k.wall_result = 0;
    // surroundings: the closing alert, the proximity zones, the slipstream
    let s = &mut c.surroundings.rows[i];
    s.closing_alert = 0;
    s.proximity = Default::default();
    s.draft_input = Default::default();
    s.draft_factor = Default::default();
    // the rumble, the AI's grid rev and pit-slow flags, the lap's top speed, penalty and course-cut counter
    c.rumble.rows[i] = crate::components::presentation::Rumble {
        big: 0,
        small: 0,
        hit_hold: 0,
        jog: 0,
    };
    c.ai.rows[i].grid_rev = false;
    c.ai.rows[i].pit_slow = false;
    let lp = &mut c.laps.rows[i];
    lp.lap_top_speed = Default::default();
    lp.penalty = Default::default();
    lp.off_course_ticks = 0;
}

/// `800329C8`: four new tires (the tire wear's new-tire wear, its gauge, the cold grip; without tire wear: unworn,
/// full grip), the load-table and slip-force words cleared, the wear rate 0, the misalignment repaired.
pub fn tire_service(c: &mut Cars<Classic>, i: usize, wear: Option<&TireWearRules>) {
    reach(Branch::PitTireService);
    // (the car's own new-tire start)
    let wear = wear.map(|r| r.for_car(c.spec.rows[i].tire_wear.cold_start));
    let tr = &mut c.tires.rows[i];
    for k in 0..4 {
        tr.load_table_value.0[k] = 0;
        tr.lateral_slip_force_abs.0[k] = 0;
        match wear {
            Some(w) => {
                tr.wear.0[k] = w.new_tire_start;
                tr.wear_gauge.0[k] = if w.new_tire_start < 0 { -63 } else { 0 };
                tr.wear_grip.0[k] = Q12(4096 - (w.cold_loss as u16 as i32));
            }
            None => {
                tr.wear.0[k] = 0;
                tr.wear_gauge.0[k] = 0;
                tr.wear_grip.0[k] = Q12(4096);
            }
        }
        tr.wear_rate.0[k] = 0;
        c.wheel_damage.rows[i].misalignment.0[k] = 0;
    }
}
