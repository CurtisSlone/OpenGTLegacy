//! The core's settings: every value the step reads that is not a car's or a course's, as named fields
//! ([`ModernGlobals`]). [`generations`] holds the numbered sets of defaults, [`knobs`] reads the text form
//! (`name=value,name=value`) a recording keeps.

pub mod generations;
pub mod knobs;

use crate::{math, params};

/// The core's settings: GT2's 30 Hz-tuned constants that the step reads, and the switch or scale of each place
/// where the core differs from GT2. Speeds in m/s, times in s.
#[derive(Clone, Debug, PartialEq)]
pub struct ModernGlobals {
    /// The slip ratio fades in below this reference speed (GT2: 20 km/h, `22760`).
    pub slip_fade_speed: f64,
    /// The lateral force fades in from `lateral_fade_zero` to `lateral_fade_full` of patch speed (GT2: 1 and
    /// 10 km/h, `1139` / `11380`).
    pub lateral_fade_zero: f64,
    pub lateral_fade_full: f64,
    /// The load-speed blend `k` (wheel+0x2A): `blend_floor` at rest, 1.0 from `blend_speed` (GT2: 0.5, 100 km/h).
    pub blend_floor: f64,
    pub blend_speed: f64,
    /// The low-speed sticking term: below `stick_speed` of wheel speed, up to `stick_force` N per wheel, saturating
    /// at `stick_saturation` m/s of lateral slip (GT2: 5 km/h, 2047 N, 2 km/h).
    pub stick_speed: f64,
    pub stick_force: f64,
    pub stick_saturation: f64,
    /// The rest clamp's speed (GT2: 1 km/h, `1137`).
    pub rest_speed: f64,
    /// The yaw-rate clamp (GT2: 0x80000 = 2 pi rad/s).
    pub yaw_rate_limit: f64,
    /// The slipstream's drag floor (GT2 `80046E14`: 0.25).
    pub slipstream_floor: f64,
    /// The clutch-engaged shift lock (GT2: tick rate / 5 ticks = 0.2 s).
    pub shift_lock_time: f64,
    /// New in modern: the wheel loads' lag toward the quasi-static transfer (s), the CG height scale (1.0 = GT2's
    /// H), the largest normal force (in g: compressions are felt up to `max_vertical_g`).
    pub load_lag: f64,
    pub cg_height_scale: f64,
    pub max_vertical_g: f64,
    /// The heave spring's natural frequency (Hz) and damping ratio, and how far the body may sink below its ride
    /// height before the bump stops hold it (m).
    pub heave_frequency: f64,
    pub heave_damping: f64,
    pub bottom_out: f64,
    /// M1: false = GT2's split, the body gets the tire's longitudinal force whole and the
    /// wheel's spin only `k x` it (k = the load-speed blend, 0.5 at rest; momentum is not conserved below 100 km/h);
    /// true = one force on both. Default **true**.
    pub momentum_consistent: bool,
    /// M3: true = GT2's longitudinal mass, the car's mass plus every loaded wheel's
    /// equivalent mass `I_w / r^2` (GT2 sums it before the drivetrain marks the driven wheels, so all four count, on
    /// top of each wheel's own spin inertia: about +30 % for a road car); false = the mass alone.
    pub wheel_mass_in_body: bool,
    /// The engine's inertia at the wheels: false = GT2's `I_e x ratio` (kept for feel), true = `I_e x ratio^2`.
    pub engine_inertia_squared: bool,
    /// Scales on GT2's wheel spin inertia (5x a real wheel) and on the axle's drive-line inertia
    /// (retuned with M1).
    pub wheel_inertia_scale: f64,
    pub drive_inertia_scale: f64,
    /// The assists' controller rate (ABS, ASC, TCS sample the car and hold their output in between; GT2: one sample
    /// a tick, 30 Hz). The physics integrates at the modern rate either way.
    pub assist_rate: f64,
    /// The ABS slip target as a multiple of the tire's brake-side peak slip (1.0 = the peak; GT2's 30 Hz ABS with
    /// the half-force wheel of M1 settles past it).
    pub abs_target_scale: f64,
    /// The stability assist (ASC: the car's own settings, the AI table's row for AI-driven cars).
    pub asc: bool,
    /// Walls and cars: restitution, friction, the push-out skin (m) and how many sections each way are searched.
    pub wall_restitution: f64,
    pub wall_friction: f64,
    pub wall_skin: f64,
    pub wall_reach: usize,
    /// `wall_model = Rigid`: the restitution by the speed into the wall, as
    /// [`ModernGlobals::rigid_restitution`] (a wall does not give: less rebound than between two cars).
    pub wall_rigid_restitution: [f64; 3],
    /// `wall_model = Rigid`: how far out of the CG toward the point of contact a wall's force acts (1 = at the point),
    /// and the most one hit turns the car (rad/s).
    pub wall_lever: f64,
    pub wall_turn_limit: f64,
    /// `wall_model = Rigid`: the most one hit turns the car for each m/s of speed into the wall
    /// (rad/s per m/s), up to `wall_turn_limit`. The speed into the wall is the speed times the sine of the hit's
    /// angle: a glancing scrape at speed barely turns the car, a steep fast hit can spin it.
    pub wall_turn_per: f64,
    /// `wall_model = Rigid`: the share of the friction left when the car only leans on the wall.
    pub wall_rub: f64,
    /// `car_model = Round`: how much of each body corner is cut off, along both sides (m).
    pub car_corner: f64,
    pub car_restitution: f64,
    pub car_friction: f64,
    /// With `car_model = Rigid`: body-to-body sliding friction
    /// (kinetic, painted steel / bumper plastic on painted steel: 0.4; one value for every car).
    pub rigid_friction: f64,
    /// The restitution's fall with closing speed `e(v) = e_crash + (e_low - e_crash) exp(-v / v_e)`: `[e_crash, e_low,
    /// v_e (m/s)]` = [0.1, 0.45, 3.0] (bumper tests near 0.4-0.5 at 1-2 m/s, crash tests near 0.1 at 15 m/s).
    pub rigid_restitution: [f64; 3],
    /// Sequential impulse iterations per step, the penetration left alone (m) and the share of the rest removed by
    /// position per step.
    pub rigid_iterations: u32,
    pub rigid_slop: f64,
    pub rigid_correction: f64,
    /// The body's yaw inertia from the car's mass and CG (`I_z = k m a b`, a and b the CG to the axles, k the
    /// dynamic index, 1.0) instead of GT2's car+0x94. Body and contacts.
    pub yaw_inertia_physical: bool,
    pub dynamic_index: f64,
    /// The yaw inertia between the one above (0: every generation before 12) and GT3's (1),
    /// [`params::GT3_YAW_PER_KG`] a kg.
    pub yaw_inertia_gt3: f64,
    /// `transfer_physical` from GT3's height ([`params::GT3_TRANSFER_M`] over the ride height) instead of the
    /// sprung CG's. All or nothing: half of it, or it one way only, slides more than either.
    pub transfer_gt3: bool,
    /// AI cars use their own car's ASC / TCS (as the player) instead of the AI table's
    ///.
    pub ai_own_assists: bool,
    /// The AI driver's reaction time to a hit (s): after a car or wall contact starts (closing faster than
    /// 0.25 m/s), the AI car keeps the controls it had for this long before its driver answers
    /// (0 = GT2's instant driver). Its planned driving is not delayed (a driver anticipates
    /// the line; a feedback delay on the whole controller made it weave).
    pub ai_reaction_time: f64,
    /// From generation 7: GT2's AI recovery
    /// made to work under modern (`ai_recovery=on|off`). The wall result the AI reads (car+0x7B1) gets
    /// a proximity answer under [`AI_PROXIMITY_SPEED`]: every box corner within [`AI_PROXIMITY_M`] of a wall, and
    /// both front bits (GT2's `== 3`, the reverse trigger) when a front corner touches a wall the nose points into
    /// by more than 30 degrees; the AI step still runs (controls held) inside the reaction time; state 4's rear-wall
    /// exit (a three-point turn), steering at crawl speed in the recovery states, and the stuck reset
    /// ([`ModernGlobals::ai_reset_s`]). Classic physics never reads it.
    pub ai_recovery: bool,
    /// An AI car with no progress along the course for this long (s) while racing is put back on its line
    /// behind, facing the route, at a free spot (`ai_reset_s`; 0 = never). Only with [`ModernGlobals::ai_recovery`].
    pub ai_reset_s: f64,
    /// From generation 8: the stuck reset skips a car only in a pit race state (pit entry,
    /// lane, exit: the `Racing` test already does) and no longer a racing car on a road face marked pit lane (GT4's
    /// Nurburgring: the pit exit joins turn 1, a car stuck there is never reset otherwise). true = generation 7's
    /// form: the face is skipped too (`ai_reset_pit_face=on|off`).
    pub ai_reset_pit_face: bool,
    /// True = the body's pitch and roll over the ground plane as GT2's two
    /// spring-damper-inertia modes per step;
    /// false = a static attitude from last step's acceleration.
    pub attitude_dynamics: bool,
    /// GT2's roll damper moment uses the pitch terms (car+0x98 / +0x9C, lever over the pitch inertia) where the roll
    /// terms belong (an original slip). **Fixed in modern** (false: the roll damper takes the
    /// roll terms car+0xA0 / +0xA4); classic keeps the slip. true = GT2's form.
    pub roll_damper_pitch_terms: bool,
    /// GT2's clamps on the attitude: the rate (16383 x 2 pi / 65536 = 1.57 rad/s, ~90 deg/s) and the angle (512 of
    /// 4096 a turn = 45 deg, the rate zeroed there), and the dampers' stroke speed clip (+-1 m/s).
    pub attitude_rate_limit: f64,
    pub attitude_angle_limit: f64,
    pub damper_speed_limit: f64,
    /// The dampers' stroke speed: 0 = the strokes' own rate (from the attitude rates); > 0 = the stroke change over
    /// this window (s) divided by it, GT2's reading in seconds (GT2: the mean of two one-tick differences = the stroke
    /// change over 2 / 30 s). At most 15 steps.
    pub damper_window: f64,
    /// A scale on the attitude dampers' forces (1.0 = GT2's curves as written). Default 0.6: GT2's 30 Hz step (the
    /// damper on a two-tick stroke difference, applied explicitly after the springs) damps the body less than its
    /// curves say in continuous time; 0.6 gives classic's measured roll lag. A feel
    /// option.
    pub damper_scale: f64,
    /// `Wide` (default)
    /// = the setting steps change the low-speed damping over `damper_wide_ratio` across the row on top of GT2's
    /// own 1.1-1.3x, the default setting unchanged; `Gt2` = GT2's curves (`damper_range=gt2`).
    pub damper_range: DamperRange,
    /// The low-speed factor's ratio from the row's first step to its last: `lambda = ratio ^ position` with position
    /// `(step - default) / (steps - 1)`, so every step multiplies it by the same `ratio ^ (1 / (steps - 1))` and the
    /// default stays 1 (2.0: with GT2's own 1.1-1.3x the low-speed slope then spans about 2.2-2.6x from the softest
    /// to the stiffest step; real adjustable dampers 2-3x).
    pub damper_wide_ratio: f64,
    /// The knee between the low-speed (bleed) and the high-speed (GT2's knots) part of the wide damper (m/s; 0.1:
    /// the factor is half way at 0.1 m/s, 90 % GT2's at 0.3 m/s, 98 % at 0.7 m/s).
    pub damper_knee: f64,
    /// The stabilizer (anti-roll bar) model
    /// on the attitude. `Linear` (default): `F = k_bar d`, `k_bar = stab_scale x k_ar` (N/m
    /// from GT2's quadratic rate N/m^2, the step order, range and each car's own value kept); `Gt2`: GT2's quadratic
    /// couple `k_ar d |d|` (weak at road angles: 1-4 % of the spring moment).
    pub stab_model: StabModel,
    /// The linear bar's scale (m: the stroke difference at which the linear bar's force equals GT2's quadratic one).
    /// Default 1.0: a road car's default step gives 25-40 % of the roll stiffness, the last step 45-60 %. A
    /// feel option.
    pub stab_scale: f64,
    /// The linear bars feed the lateral load split: each axle's share of the lateral transfer by its roll rate per
    /// wheel `k + 2 k_bar` (a stiffer front bar = more front transfer = more understeer) instead of the springs
    /// alone. Default **on** (the GT2 model's
    /// bar has no linear rate and leaves the split to the springs). The per-wheel suspension does not read this
    /// switch: there the split follows from the bar's reaction in the wheel loads (`chassis_bar_in_loads`).
    pub stab_load_split: bool,
    /// GT2's heave step
    /// pushes the whole body along its **own** up vector (`v += up x (sum F / m_s) dt`, then `v_z -= g dt`),
    /// so a body rolled or pitched over the road gets a horizontal push `-N/m sin(angle)` toward
    /// the low side: outward in a corner, forward under braking. Scales on that push over modern's attitude, (pitch,
    /// roll): 1.0 = GT2's form, 0.0 = modern's support normal to the road only.
    pub support_tilt: [f64; 2],
    /// Candidate checks (off by default): hold each wheel's lateral force for `1 / lateral_hold_rate`
    /// s (GT2's once-a-tick evaluation, 30 Hz; 0 = every step), and apply the body forces
    /// along the heading of the last sample at `basis_hold_rate` Hz (GT2's last-tick basis).
    pub lateral_hold_rate: f64,
    pub basis_hold_rate: f64,
    /// Candidate check: a tire relaxation length (m; 0 = none): each wheel's lateral slip speed
    /// follows the patch's with the time constant `sigma / |v_long|`.
    pub relaxation_length: f64,
    /// GT2's heading quantization: the heading
    /// moves by `trunc(r dt / q)` steps of `q = 2 pi / 4096` rad per tick of `heading_tick` s, so the heading's rate is
    /// the yaw rate quantized toward zero to `q / heading_tick` (0.046 rad/s = 2.64 deg/s at 30 Hz); the tires keep
    /// the unquantized yaw rate. `heading_quantum` in rad (GT2: 2 pi / 4096; 0 = off, the heading follows the yaw
    /// rate), `heading_tick` in s (GT2: 2184 / 65536).
    pub heading_quantum: f64,
    pub heading_tick: f64,
    /// GT2's tilt ratio on the stroke input (ground up.z / body up.z).
    pub chassis_tilt_ratio: bool,
    /// The wheel ground's low-pass time constant (s): GT2 averages this and last tick's probe (a 1/60 s delay at 30 Hz);
    /// 0 = the raw probe every step.
    pub ground_filter_time: f64,
    /// Scale on GT2's surface bumps (the shared probe's height, sampled once a tick; 1.0 = GT2's, 0 = none).
    pub bump_scale: f64,
    /// The linear stabilizer's force in the wheel loads (true: the bar's reaction presses the wheel it lifts the body
    /// from, as a real bar; false: GT2's loads = spring + damper + unsprung weight).
    pub chassis_bar_in_loads: bool,
    /// Scale on the pitch mode's corner moments (1.0 = GT2's terms): a feel knob for the
    /// nose in the air and under braking.
    pub chassis_pitch_scale: f64,
    /// Scale on the pitch moment while every wheel hangs (GT2's in-air terms: the hanging wheels' weight on the
    /// pitch levers, half the downforce, the transfer terms); 1.0 = GT2's, 0 = the body keeps its takeoff pitch rate
    ///. The nose in flight.
    pub air_pitch_scale: f64,
    /// GT2's bottoming correction and velocity floor.
    pub chassis_bottoming: bool,
    /// Walls: `Gt2` = GT2's response at the CG (the normal velocity removed, the
    /// scrape speed loss, no yaw), `Impulse` = the previous rigid impulse at the hit corner.
    pub wall_model: WallModel,
    /// GT2's upward speed kept at a wall hit (`v_z x s / |v|` above 1 m/s: the angled-wall pop-up) x this (1.0 = GT2's
    /// size, 0 removes it).
    pub wall_popup: f64,
    /// The share of the lever-arm yaw a wall hit gives (0 = GT2: none; 1 = the full normal impulse at the corner).
    pub wall_yaw_share: f64,
    /// Scale on GT2's scrape speed loss (1.0 = GT2's 40 % / 70 % at a full level).
    pub wall_loss_scale: f64,
    /// GT2's scrape level decay per second without a hit (GT2: `m589c(2184, 1365)` = 45 of 4096 per tick at 30 Hz,
    /// 1365 / 4096 = 0.333 per second: a full level in 3 s).
    pub scrape_decay: f64,
    /// Car contacts: `Gt2` = GT2's plastic impulse at the CG with the side push,
    /// `Impulse` = the previous rigid impulse.
    pub car_model: CarModel,
    /// The share of the lever-arm yaw a car contact gives (0 = GT2).
    pub car_yaw_share: f64,
    /// GT2's side push (N: 8000 kgf = `0x4C901` / 4 quarter newtons) and the time it acts per overlapping step (s;
    /// GT2 applies `F / m` over one 30 Hz tick per tick of overlap; per 120 Hz step the same per second: the step dt).
    pub side_push_force: f64,
    pub side_push_dt: f64,
    /// The share of a car pair's overlap removed by position each step (1.0 = all).
    pub car_separation: f64,
    /// Jumps: the ground plane's own rotation rate carried into the
    /// body's attitude rate at takeoff (GT2's body angles are world angles, so a car rotating with the road over a
    /// crest keeps rotating in the air; modern's attitude is over the plane and dropped the plane's rate).
    pub takeoff_rate: bool,
    /// The share of the plane's rate carried at takeoff (1.0 = all of it; GT2's body follows the road through its
    /// wheels' droop and lags the plane). Default 0.5: the nose drops a little faster than classic's in the air. A
    /// feel option: more = the nose drops faster in the air.
    pub takeoff_share: f64,
    /// Jumps: the airborne flag waits until the body is higher over its ground than the suspension's droop
    /// travel (`droop - static stroke`, the axles' mean) instead of the first step the heave's normal force reaches 0
    /// (GT2: airborne when all four loads are 0, i.e. every wheel past full droop).
    pub airborne_droop: bool,
    /// Jumps: GT2's bottoming correction on the attitude: a wheel whose
    /// attitude stroke passes the stroke minimum tilts the body by the penetration differences (per axis, atan of the
    /// difference over the wheelbase / track).
    pub landing_tilt: bool,
    /// GT2's center lock for AWD codes 4 and 5 (the R34's ATTESA: locked while launching, braking hard,
    /// reversing, declutched or with the rear overdriven at low lateral g; slipping at the 784 / 1,470 N.m limit).
    /// false = a soft coupling.
    pub center_lock: bool,
    /// The rev limiter's shortest fuel cut (s). GT2 sets its flag once a tick from last tick's rpm, so a
    /// cut lasts at least 1/30 s (the launch drops the engine 900-2,100 rpm into its torque peak); 0 = a limiter
    /// decided every step.
    pub limiter_min_cut: f64,
    /// The 30 Hz staircase: the tick's controls (wheel angles, pedals) ramped from
    /// last tick's across the steps instead of a step at the tick's first step. Off by default: the ramp delays the response by
    /// half a tick and GT2's own license-demo inputs then pass less often (5 -> 2 of 60).
    pub control_blend: bool,
    /// The ramp's length as a share of the tick (1.0 = all four steps, 0.5 = the first two; GT2's 30 Hz controls
    /// are a step: the longer the ramp, the more the response lags classic's).
    pub control_ramp: f64,
    /// The Master level's tire heat: sliding warms a tire, air cools it, and it grips best warm.
    pub tire_heat: bool,
    /// The Master level's wear speed: the share of GT2's wear a tire takes, 0 to 1. GT2's term
    /// already scales wear by the compound's grip, so a soft racing tire still wears faster than a road tire.
    pub wear_scale: f64,
    /// Professional's and Master's tires: a race wears them whether its event does or not
    /// ([`level_tires`]).
    pub wear_races: bool,
    /// The share of the rules' cold start a new tire has, 0 (warm at once) to 1 (GT2's own): the length of the cold
    /// phase, which `wear_scale` stretches.
    pub wear_cold: f64,
    /// The driving aids of the Amateur level, 0 (none) to 1: every car has at least this share of
    /// [`params::AID_TCS`]'s traction control and [`params::AID_ASC`]'s stability control. A car's own stronger ones
    /// stay.
    pub aids: f64,
    /// The assists (ABS, TCS, ASC) sampled every step instead of at `assist_rate`.
    /// false = GT2's one sample a tick.
    pub assists_per_step: bool,
    /// The body takes each wheel's longitudinal tire force at the wheel's
    /// end-of-step spin, the force the implicit spin step balanced, instead of the start-of-step force, which lags the
    /// wheel by `s alpha dt` and cost the launch 5-12 % of its force at 120 Hz (an integration fix, not a retune;
    /// `end_of_step_force=0` turns it off).
    pub end_of_step_force: bool,
    /// The rate of the race world around the modern physics, Hz: the pad,
    /// the controls, the AI, the race flow (clock, lap and sector lines, license checks), the running order
    /// and the rubber band run once per world tick, the physics `rate / world_rate` steps in each. 0 = the physics
    /// rate (default: one step per world tick); 30 = the world at GT2's 30 Hz, the physics 4 steps inside
    /// each tick. A multiple of 30 that divides the physics rate (`world_rate=30`).
    pub world_rate: f64,
    /// GT2's digital steering spring (the d-pad and keys: spring 100 /s^2, damping 5 /s, centering 50 /s^2,
    /// semi-implicit at 30 Hz) once per GT2 tick with GT2's dt, held over its world ticks (true, default), or every
    /// world tick with the world tick's dt (false: the same constants in seconds; a short tap then steers about 20 %
    /// less and later than GT2's, the license demos' yaw 0.83 of classic's). The analog slew and the pedals run
    /// every world tick either way. `digital_steer_at_tick=0|1`.
    pub digital_steer_at_tick: bool,
    /// GT2's 1-speed hybrid box (count 1) and 2-speed CVT box (count 2) in
    /// real form, with the forward / reverse selection of both; the automatic box never shifts past the gear count.
    /// `transmission_kinds=0` turns it off (every count drives `ratios[gear]` as fixed gears).
    pub transmission_kinds: bool,
    /// The center coupling, the code-5 share and the lock compare the axles
    /// at the ground (each axle's rad/s x its radius / the ratio axle's radius) and pass the torque through that
    /// ratio, so unequal front and rear tire radii no longer brake one axle. Equal radii: bit for bit as before.
    /// `center_ground_speed=0` turns it off (rad/s).
    pub center_ground_speed: bool,
    /// GT2's lock hold for codes 4 and 5 (`80045A08`): a set lock flag keeps
    /// the shaft locked while `|T_F - T_R - t| <= car+0x3A2` (the axles' tire torques against the drive torque, N.m,
    /// at the ground-speed reference of A2), whatever the lock rule says, instead of unlocking the moment the rule
    /// fails. `center_lock_hold=0` turns it off.
    pub center_lock_hold: bool,
    /// The share of a driven, unbraked wheel's equivalent mass `I_w / r^2`
    /// that M3 adds to the longitudinal mass (0..1, dimensionless). The wheel's inertia already resists through its
    /// own spin step, so GT2's M3 (1.0) counts the driven wheels twice while accelerating; 0.0 counts them once (the
    /// physical form). Undriven and braked wheels keep GT2's whole term (braking unchanged). Default **0.0**, the physical
    /// form, together with `momentum_consistent` (1.0 = GT2's M3).
    /// Range 0.0 .. 1.0, `driven_wheel_mass=1`.
    pub driven_wheel_mass: f64,
    /// The share of a **braked** wheel's `I_w / r^2` M3 adds (0..1). A braked wheel's
    /// spin is integrated on its own too (its inertia resists through its tire force), so GT2's M3 counts it twice
    /// while braking; 0.0 counts it once. Default **1.0** = GT2 (a finding, off). `braked_wheel_mass=0`.
    pub braked_wheel_mass: f64,
    /// Measurement only: a load
    /// sensitivity on top of GT2's load curve, the exponent `n` of `mu ∝ (N / N_0)^-n`: each wheel's grip is
    /// `M(N) x (N / N_0)^-n` (M GT2's load curve, N the wheel load in N), so the grip at the reference load `N_0` is
    /// GT2's and a loaded wheel gains less than in proportion. `n` is the Pacejka `-p_Dy2 / p_Dy1` at the
    /// reference load. Default **0** = GT2's curve, bit for bit (the term is not evaluated). `tire_load_sens=0.2`.
    pub tire_load_sens: f64,
    /// The reference load `N_0` (N) of `tire_load_sens` and `tire_load_flat`; 0 (default) = each wheel's
    /// static load (the axle's sprung weight / 2 + the unsprung weight), so a car at rest keeps GT2's grip.
    pub tire_load_ref: f64,
    /// Replace GT2's load curve by its grip per newton at the reference load, held at every load
    /// (`M(N) = N M(N_0) / N_0`), so only `tire_load_sens` shapes the load response. Default **off**.
    pub tire_load_flat: bool,
    /// The physical load
    /// transfer. Lateral: a geometric term through the roll centers `m_s,a a_y h_rc,a / t_a` plus the unsprung mass's
    /// `m_u,a a_y r_a / t_a` reach the wheels without rolling the body, and the elastic part (the body's roll over
    /// the springs and bars) carries the arm `h_s - h_ra` instead of GT2's H: the body rolls as GT2's (H stays its
    /// roll moment arm), the loads take `lambda = (h_s - h_ra) / H` times the roll's spring and bar load (a car whose
    /// roll stiffness is lambda times GT2's rolls GT2's angle under the physical moment). Longitudinal
    /// (`transfer_long`): the total `(m_s h_s + sum m_u r) a_x / L` with GT2's pitch kept, the rest through the links
    /// (anti-dive / anti-squat). `h_s`, `h_rc` per car (`ModernParams::physical_heights`). Default **off** = GT2's
    /// transfer, bit for bit (nothing evaluated). `transfer_physical=1`.
    pub transfer_physical: bool,
    /// The longitudinal half of `transfer_physical` (default on; read only with it).
    pub transfer_long: bool,
    /// The per-car mapping: `h_s = H_ride + k_body
    /// (body - H_ride)` with `k_body = transfer_cg_body` (0.30), `h_rc,a = rc_ratio_a x ride_a` with
    /// `transfer_rc_front` 0.55 and `transfer_rc_rear` 0.85; `transfer_cg` > 0 overrides `h_s` for every car (m).
    pub transfer_cg_body: f64,
    pub transfer_rc_front: f64,
    pub transfer_rc_rear: f64,
    pub transfer_cg: f64,
    /// The LSD: a clutch-pack LSD's locking torque as a real ramp LSD's, preload **plus** the ramp
    /// term `T_init + k |T|` (GT2: the larger of the two, `max(T_init, k |T|)`). Default **off** = GT2's.
    pub lsd_preload_sum: bool,
    /// The viscous LSD: 0 (default) = GT2's `c min(dv^2, cap^2)`; > 0 = a speed-sensing coupling
    /// linear in the speed difference, `c v_ref |dv|` up to GT2's cap torque `c cap^2` (the same torque at `dv =
    /// v_ref`, m/s). `viscous_linear=2`.
    pub viscous_linear: f64,
    /// GT2's active differentials (types 6 Yaw Control and 7, `800456D0`) as GT2 drives them: no
    /// clutch, a torque push `g = S90 x T_init` (S90 the understeer share `1 - r / (u sin(delta) / L)`, 0..1) that
    /// aims the outer wheel 1/8 above the axle's mean spin, 7/16 g onto one wheel and 9/16 g off the other, above 10
    /// km/h. Default **off** = modern's before: Yaw Control as a clutch LSD
    /// with GT2's initial torque as its preload, type 7 open.
    pub active_yaw: bool,
    /// A driver's launch. GT2's launch clutch passes `T_e x g`, `g` 1 .. 1.125
    /// (never below the engine's torque), so the engine only loses revs while it slips and settles 500 rpm above the
    /// wheel side; on the physical wheel (M1, M3 physical) a heavy, peaky car's engine is pulled to 1,300-1,700 rpm.
    /// On: `g = 1` while the engine is at or below the clutch rpm (the clutch slips at the launch revs, as a driver or
    /// a launch control holds them), GT2's `g` above it. Default **off** = GT2's.
    pub launch_hold: bool,
    /// From generation 9: with [`ModernGlobals::launch_hold`], an engine
    /// **below** the clutch rpm rises to it instead of staying where it is: the clutch passes `T_e x rpm / clutch rpm`
    /// there (`g = rpm / clutch rpm`, continuous with the hold's `g = 1` at the clutch rpm), so the engine's net torque
    /// `T_e (1 - g)` lifts it to the clutch rpm, where the hold keeps it. Without it a launch slip entered below the
    /// clutch rpm by a gear change (reverse <-> 1 while rolling) freezes the engine near idle at full throttle.
    /// `launch_hold_rise=off` restores generation 8's freeze.
    pub launch_hold_rise: bool,
    /// Classic's rule that a gear change lets the clutch go when it leaves the gearbox turning no faster than the engine's
    /// idle (`ShiftAboveLimit`, GT2's 80038EE0). Without it a car that stands in the middle of a change pulls its engine down
    /// to 0 rpm and cannot drive off in a forward gear.
    pub shift_clutch_idle: bool,
    /// One press of a shift button changes one gear on a manual gearbox, as in classic, which waits for the button to be let
    /// go (`ManualTimer`). Without it a button held past the shift timer (1/30 s) changes gear again. The button counts as
    /// let go after [`SHIFT_RELEASE`], at any step rate.
    pub shift_press: bool,
    /// Proof knob (`launch_hold_rise_from=N`, default 0 = off): turn [`ModernGlobals::launch_hold_rise`] on
    /// from modern step N of the race, so a replay of an older recording runs exactly as recorded up to a chosen
    /// moment and then with the rise (a measurement aid; never set by a generation).
    pub launch_hold_rise_from: u64,
    /// Measurement only: a fixed brake torque per wheel (N.m, front,
    /// rear) at full pedal, no ABS (`demand x T`, as a car without ABS on a fixed pedal and bias); 0 = GT2's brake
    /// law (the axle's torque under the ABS cap). Default **0, 0** = GT2's.
    pub brake_fixed: [f64; 2],
    /// Measurement only: the two wheels of an axle braked alike after the ABS: 0 = per wheel (GT2's),
    /// 1 = the axle's mean demand on both, 2 = the lower demand on both (select-low), 3 = select-low on the rear axle
    /// only (a 3-channel ABS), 4 = select-low on the front axle only. Default **0** = GT2's.
    pub brake_axle: u8,
    /// Measurement only: the axles' brake torque times this (the ABS law unchanged: it can only lower
    /// the torque below the pedal's). Default **1.0** = GT2's.
    pub brake_torque_scale: f64,
    /// Brake capacity at real size:
    /// `Real` = each axle's brake torque at full pedal sized per car to `brake_size_margin` times the peak brake
    /// torque of its wheel at the car's own straight-line limit (GT2's front / rear ratio kept, never above GT2's
    /// torque), and the ABS a ceiling on the pedal's line torque (`T = min(p T_cap, T_abs)`: it only releases);
    /// `Gt2` = GT2's torque and law (`T = p min(T_a, T_abs)`). Default **Real** from defaults generation 4;
    /// `brake_size=real|gt2`.
    pub brake_size: BrakeSize,
    /// The capacity over the loaded wheel's peak brake torque (1.2).
    pub brake_size_margin: f64,
    /// The speed of the sizing state (m/s; 200 km/h): the downforce at this speed is in the wheel loads.
    pub brake_size_speed: f64,
    /// The brake controller's steps as a line-pressure balance, each step from the default (12)
    /// scaling that axle's capacity by `1 + k (v_a - 120) / 10` (`v_a` spec+0x2E / +0x2F, 10..240). 0 = off (the
    /// controller is GT2's per-axle ABS gain only, as in classic). Default **0.05** (5 % a step) from defaults
    /// generation 5; before it 0.
    pub brake_balance_step: f64,
    /// The ABS gain from the brake controller (GT2's meaning, `true`) or GT2's default gain on both
    /// axles (`false`: 12, the controller's default step 120 / 10), so the controller acts as a balance only.
    /// Default **false** from defaults generation 5; before it true.
    pub abs_gain_controller: bool,
    /// Measurement knob, default 1.0 = off: the brake pedal held at most at this share (`p -> min(p,
    /// x)`), as an analog stick held part way, for the trail-braking rollouts.
    pub brake_pedal_limit: f64,
    /// Grip per newton never lower at a lighter load: with `tire_load_flat`, each wheel's grip per newton at its
    /// reference load
    /// is the largest of GT2's load curve at that load **or any heavier one** (`max(M(N_0) / N_0, max_{x_i > N_0} y_i
    /// / x_i)`, the curve's knots), instead of the curve at that load alone. GT2's stock and Sports compounds have a
    /// curve whose grip per newton rises with load up to its 100-byte knot, so the lighter axle got less grip per
    /// newton than the heavier one (a real tire is the other way round). Default **on** from defaults generation 10;
    /// off before. Without `tire_load_flat` it does nothing. `grip_envelope=0|1`.
    pub grip_envelope: bool,
    /// Every tire's grip times this (a tuning knob; 1.0 = none, exact). `grip_scale=<f>`.
    pub grip_scale: f64,
    /// Measurement knob, default 0 = off: a friction ellipse on the brake side of the axles in
    /// `brake_ellipse_axles` (bit 0 front, bit 1 rear): the lateral cap `min(B(s), sqrt(1 - e (A(s) / A(s_pk))^2))`.
    /// `brake_ellipse=1,brake_ellipse_axles=1`.
    pub brake_ellipse: f64,
    /// The axles of `brake_ellipse` (bit 0 front, bit 1 rear; 3).
    pub brake_ellipse_axles: u8,
    /// EBD: with `brake_size` Real, a partial pedal brakes each wheel at that share of its own ABS
    /// ceiling (`T = p min(T_cap, T_abs)`, GT2's law on the real-size capacity), as an electronic brake-force
    /// distribution does, instead of an equal line torque on every wheel of an axle (`min(p T_cap, T_abs)`). A full
    /// pedal is the same under both. Measured: with the equal line torque, braking into a 0.9 g
    /// corner at 0.5-0.9 g spun or slid the FR and MR road cars on stock tires (body slip 5-33 deg); with this, 2-3
    /// deg as classic. Default **on** from defaults generation 10; off before. `brake_ebd=0|1`.
    pub brake_ebd: bool,
}

/// The brake capacity model ([`ModernGlobals::brake_size`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrakeSize {
    /// GT2's per-wheel torque (98 N.m per byte) and law: the pedal scales the ABS-capped torque.
    Gt2,
    /// The per-car real-size capacity; the pedal sets the line torque and the ABS only lowers it.
    Real,
}

/// The wall response ([`ModernGlobals::wall_model`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallModel {
    Gt2,
    Impulse,
    /// A rigid hit where the body meets the wall, so a hit on a corner turns the
    /// car and a flat one does not; a wall's end stops the car's sides too.
    Rigid,
}

/// The car-to-car response ([`ModernGlobals::car_model`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarModel {
    Gt2,
    Impulse,
    /// Rigid boxes with real masses and inertias, clipped contact points, speed-dependent restitution and
    /// body friction by sequential impulses.
    Rigid,
    /// `Rigid`'s answer between bodies with cut corners.
    Round,
}

/// The stabilizer model on the modern attitude ([`ModernGlobals::stab_model`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StabModel {
    /// GT2's quadratic couple `k_ar d |d|`.
    Gt2,
    /// A linear bar `k_bar d`.
    Linear,
}

/// What the set-up's damper settings
/// change in modern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamperRange {
    /// GT2's curves as written: a setting moves both knots (0.3 and 0.7 m/s), the low-speed slope only 10-15 %.
    Gt2,
    /// GT2's curve times a low-speed factor `lambda + (1 - lambda) v^2 / (v^2 + v_k^2)`, `lambda =
    /// damper_wide_ratio ^ position` (the setting's position from the row's default as a share of the row's span):
    /// the default setting is GT2's curve exactly, the high-speed knots stay GT2's.
    Wide,
}

impl ModernGlobals {
    /// The damper's force magnitude for the stroke speed magnitude `v` (m/s, >= 0) of `curve` (bound
    /// or rebound) at the setting `position` (-1..1 from the default), before `damper_scale`.
    pub fn damper_at(&self, curve: &params::DamperCurve, position: f64, v: f64) -> f64 {
        let f = curve.at(v);
        if self.damper_range == DamperRange::Gt2 || position == 0.0 {
            return f;
        }
        let lambda = math::powf(self.damper_wide_ratio, position);
        let k2 = self.damper_knee * self.damper_knee;
        let s = if k2 > 0.0 { v * v / (v * v + k2) } else { 1.0 };
        f * (lambda + (1.0 - lambda) * s)
    }

    /// The heading's rate for yaw rate `r` (rad/s) and the rubber band's time scale `ts`: GT2's per-tick heading
    /// step `trunc(r dt / q) q` over the tick (`heading_quantum`), or `r` when off.
    pub fn heading_rate(&self, r: f64, ts: f64) -> f64 {
        if self.heading_quantum <= 0.0 || self.heading_tick <= 0.0 {
            return r;
        }
        let dt = self.heading_tick * ts.max(1e-6);
        let q = self.heading_quantum / dt;
        (r / q).trunc() * q
    }

    /// The linear bar rate of an axle (N/m on the left-right stroke difference; 0 for the GT2 model).
    pub fn bar_rate(&self, t: &params::TireParams) -> f64 {
        match self.stab_model {
            StabModel::Linear => self.stab_scale * t.anti_roll,
            StabModel::Gt2 => 0.0,
        }
    }

    /// The axle's stabilizer force on the left wheel (N, down on the extended side; the right wheel takes the
    /// opposite) for the left-right stroke difference `d` (m).
    pub fn bar_force(&self, t: &params::TireParams, d: f64) -> f64 {
        match self.stab_model {
            StabModel::Linear => self.stab_scale * t.anti_roll * d,
            StabModel::Gt2 => t.anti_roll * d * d.abs(),
        }
    }
}
