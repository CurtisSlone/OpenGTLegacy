//! The cars at race start (GT2's per-car race init, `8001523C`'s loop: `80012CD4` -> `80033330`; GAMELOOP):
//! each car's row of every column, then its place on the grid slot, on the road, at rest.
//!
//! Typed from GT2's program; checked against the 05357 race-init record by gt2-game's `start_05357` test
//! (every typed column of every car).

use super::{body, collisions, probe, render};
use crate::classic::ClassicTables;
use crate::components::car::{Entrant, RigidBody};
use crate::components::spec::CarSpec;
use crate::components::wheel::{Surface, Suspension};
use crate::course::{Course, CoursePoint};
use crate::world::{Cars, World};
use classic_core::units::{Ang4096, Classic, CourseDistanceQ, CourseLen, ForceQ4, PhysLen, Q12, Transform, Vec3};

/// A car's row in every column: its entrant and car constants, every dynamic column at its cleared value (GT2
/// zeroes the 0xB40 record first, `8008CD40`), the gearbox kind (`80030D1C`: the entry's transmission for a player's
/// car, automatic for the AI).
pub fn push_car(c: &mut Cars<Classic>, entrant: Entrant, spec: CarSpec<Classic>, transmission: u8) {
    let player_code = !entrant.ai_controlled();
    c.entrant.rows.push(entrant);
    c.spec.rows.push(spec);
    c.control.rows.push(Default::default());
    c.steering.rows.push(Default::default());
    c.wheel_steer.rows.push(Default::default());
    c.wheel_damage.rows.push(Default::default());
    c.effective.rows.push(Default::default());
    c.assist_measures.rows.push(Default::default());
    c.dt.rows.push(Default::default());
    // car+0x792 = 4096 (80032E18): the rubber band scales the dt from 1.0
    c.time_scale
        .rows
        .push(crate::components::car::TimeScale(classic_core::units::Q12(
            4096,
        )));
    let mut pt = crate::components::car::Powertrain::default();
    pt.manual = player_code && transmission != 0;
    c.powertrain.rows.push(pt);
    c.wheel_spin.rows.push(Default::default());
    c.tires.rows.push(Default::default());
    c.aero.rows.push(Default::default());
    c.body.rows.push(Default::default());
    c.suspension.rows.push(Default::default());
    c.move_vector.rows.push(Default::default());
    c.contacts.rows.push(Default::default());
    c.surroundings.rows.push(Default::default());
    c.ground.rows.push(Default::default());
    c.ground_plane.rows.push(Default::default());
    c.wheel_ground.rows.push(Default::default());
    c.progress.rows.push(Default::default());
    c.laps.rows.push(Default::default());
    c.licence.rows.push(Default::default());
    c.race_state.rows.push(Default::default());
    c.ai.rows.push(Default::default());
    c.render.rows.push(Default::default());
    c.dirt.rows.push(Default::default());
    c.audio_inputs.rows.push(Default::default());
    c.rumble.rows.push(Default::default());
    c.hud.rows.push(Default::default());
    c.hud_message.rows.push(Default::default());
}

/// What race init reads per car besides the world: the car model's box (`80017E00`: z low after the LOD's scale)
/// and the static wheel points (the model's wheel centers' z; `80017F2C`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CarModelFacts {
    /// LOD 0's z low (the box's front), after the LOD scale (1/4096 m units of the model).
    pub z_low: i32,
    /// The four wheel centers' z (front left, front right, rear left, rear right; 1/4096 m).
    pub wheel_z: [i16; 4],
}

/// 8007B05C on the identity: the rotation about the vertical axis by `heading` (cos, 0, sin / 0, 1, 0 / -sin, 0, cos).
fn rot_y(t: &ClassicTables, heading: i32) -> [[Q12; 3]; 3] {
    let (c, s) = (t.cos(heading), t.sin(heading));
    [
        [Q12(c), Q12(0), Q12(s)],
        [Q12(0), Q12(4096), Q12(0)],
        [Q12(-s), Q12(0), Q12(c)],
    ]
}

/// `8004327C`: the wheels' offsets (vertical from the pitch and roll terms, horizontal from the basis).
fn wheel_offsets(spec: &CarSpec<Classic>, body: &RigidBody<Classic>, susp: &mut Suspension<Classic>) {
    body::wheel_offsets_y(spec, body, susp);
    for (k, xz) in body::wheel_offsets_xz(spec, &body.basis).into_iter().enumerate() {
        susp.offset.0[k].x.0 = xz[0];
        susp.offset.0[k].y.0 = xz[1];
    }
}

/// `80032AB8`: the car at rest on the road at (x, z) (physics frame), facing `heading`: section and height from the
/// probe, the basis, the course distance, each wheel's probe, the static loads and strokes, the box corners, the
/// ground plane, then the pitch from the ride heights.
pub fn on_ground(
    c: &mut Cars<Classic>,
    i: usize,
    course: &Course,
    t: &ClassicTables,
    kind: u8,
    section: u16,
    x: i32,
    z: i32,
    sin: i32,
    cos: i32,
) {
    let spec = &c.spec.rows[i];
    let (hint, h) = road_at(course, section, x, z);
    c.ground.rows[i].section_hint = hint as i16;
    let b = &mut c.body.rows[i];
    b.position = Vec3 {
        x: PhysLen(x),
        y: PhysLen(z),
        z: PhysLen(h.wrapping_add(spec.geometry.mean_ride_height.0)),
    };
    b.pitch = Ang4096(0);
    b.roll = Ang4096(0);
    b.heading = Ang4096(t.atan2s(sin.wrapping_neg(), cos) as i16);
    // 80028BF8: the distance at (x, h, z) x 16 (z negated)
    let p = CoursePoint {
        x: x << 4,
        y: h << 4,
        z: (z << 4).wrapping_neg(),
    };
    c.progress.rows[i].distance = course.track_distance(hint, p);
    b.basis = body::euler_to_basis(t, 0, 0, b.heading.0 as i32);
    wheel_offsets(spec, b, &mut c.suspension.rows[i]);
    let mut pit = false;
    let g = &mut c.wheel_ground.rows[i];
    for k in 0..4 {
        let o = c.suspension.rows[i].offset.0[k];
        let q = Vec3 {
            x: PhysLen(x.wrapping_add(o.x.0)),
            y: PhysLen(z.wrapping_add(o.y.0)),
            z: PhysLen(b.position.z.0.wrapping_add(o.z.0)),
        };
        let hit = course.probe(hint, CoursePoint::from_physics(q));
        if hit.height != 0x7FFF_FFFF {
            g.ground_height.0[k] = PhysLen(hit.height >> 4);
            g.probe_height.0[k] = PhysLen(hit.height);
            g.surface.0[k] = Surface(hit.surface);
            g.surface_attr.0[k] = hit.shade;
            pit |= hit.zone & 2 != 0;
        } else {
            g.surface.0[k] = Surface(0);
            g.surface_attr.0[k] = 0;
            let gh = b.position.z.0.wrapping_add(o.z.0);
            g.ground_height.0[k] = PhysLen(gh);
            g.probe_height.0[k] = PhysLen(gh << 4);
        }
    }
    c.ground.rows[i].in_pit_lane = pit && probe::pit_lane_kind(kind);
    for k in 0..4 {
        let a = &spec.suspension.0[k >> 1];
        let load = body::half(spec.mass.sprung_weight.0[k >> 1].0).wrapping_add(a.unsprung_weight.0);
        c.suspension.rows[i].load.0[k] = ForceQ4(load);
        c.tires.rows[i].grip.0[k] = ForceQ4(load);
        c.suspension.rows[i].stroke.0[k] = PhysLen(a.static_deflection.0 as i16 as i32);
    }
    let k = &mut c.contacts.rows[i];
    k.corner_buffer = 1;
    collisions::box_corners(spec, t, b, k);
    k.box_corners[0] = k.box_corners[1];
    body::ground_plane(spec, &c.wheel_ground.rows[i], t, b, &mut c.ground_plane.rows[i]);
    let plane = &c.ground_plane.rows[i];
    b.pitch = plane.pitch;
    b.roll = plane.roll;
    let g = &spec.geometry;
    let tilt = t.atan2s(
        (g.ride_height.0[0].0 as i16 as i32).wrapping_sub(g.ride_height.0[1].0 as i16 as i32),
        g.wheelbase.0 as i16 as i32,
    );
    b.pitch = Ang4096((b.pitch.0 as i32).wrapping_add(tilt) as i16);
    b.basis = body::euler_to_basis(t, b.pitch.0 as i32, b.roll.0 as i32, b.heading.0 as i32);
    wheel_offsets(spec, b, &mut c.suspension.rows[i]);
}

/// The section and the height of the road at (x, z), looked for from `section`; [`NO_ROAD`] where there is none.
fn road_at(course: &Course, section: u16, x: i32, z: i32) -> (u16, i32) {
    let mut hint = section;
    let h = course.probe_height(&mut hint, x, z);
    if h == NO_ROAD && course.lookup == crate::course::Lookup::Whole {
        // G5: a presented course (another title's, whole-course lookup) can have a crack of a meter or two between
        // its road faces. A car whose start point falls in one takes the
        // height of the nearest road within 2 m instead of GT2's miss value (which wraps its height). GT2's own
        // courses (exact lookup) keep GT2's rule.
        if let Some(near) = near_road(course, section, x, z) {
            return near;
        }
    }
    (hint, h)
}

/// GT2's height where a probe finds no road.
const NO_ROAD: i32 = 0x7FFF_FFFF;

/// The course distance [`on_ground`] gives a car at (x, z) from `section`; None where it would stand on no road.
pub(crate) fn distance_at(course: &Course, section: u16, x: i32, z: i32) -> Option<CourseDistanceQ> {
    let (hint, h) = road_at(course, section, x, z);
    (h != NO_ROAD).then(|| course.track_distance(hint, CoursePoint { x: x << 4, y: h << 4, z: (z << 4).wrapping_neg() }))
}

/// The road's height and section nearest (x, z) on rings of 0.25 m steps out to 2 m (8 points a ring), or None.
fn near_road(course: &Course, section: u16, x: i32, z: i32) -> Option<(u16, i32)> {
    const DIRS: [(i32, i32); 8] = [
        (4096, 0),
        (2896, 2896),
        (0, 4096),
        (-2896, 2896),
        (-4096, 0),
        (-2896, -2896),
        (0, -4096),
        (2896, -2896),
    ];
    (1..=8).find_map(|ring| {
        let r = ring * 1024;
        DIRS.iter().find_map(|&(dx, dz)| {
            let mut hint = section;
            let h = course.probe_height(&mut hint, x.wrapping_add(dx * r / 4096), z.wrapping_add(dz * r / 4096));
            (h != 0x7FFF_FFFF).then_some((hint, h))
        })
    })
}

/// `80032DF0`, `80032E18`, `800329C8`, `800422D8`: the cleared dynamic state's non-zero values (gear 1, the latches,
/// the shift timer, the turbo bytes, ...), the tires' wear start, the dt.
fn at_rest(
    c: &mut Cars<Classic>,
    i: usize,
    rate: race::resources::TickRate,
    wear: Option<&crate::resources::TireWearRules>,
) {
    let spec = &c.spec.rows[i];
    for k in 0..4 {
        c.suspension.rows[i].load_speed_factor.0[k] = Q12(4096);
        c.audio_inputs.rows[i].smoke.0[k][1] = 255;
    }
    let pt = &mut c.powertrain.rows[i];
    for a in 0..2 {
        pt.lsd_latch[a] = matches!(spec.drivetrain.diff.0[a].code(), 3 | 4) as u8;
    }
    pt.center_latch = matches!(spec.drivetrain.drive.code(), 4 | 5) as u8;
    pt.gear = 1;
    pt.blow_off = -1;
    // car+0x783 / +0x784 = 128: the turbo bytes and the emitter's mix bytes share them (writer
    // conflict 2)
    pt.turbo_sound[0] = 128;
    pt.turbo_sound[1] = 128;
    c.audio_inputs.rows[i].mix_load = 128;
    c.audio_inputs.rows[i].mix_throttle = 128;
    // the shift timer starts at a fifth of a second unless the gearbox is manual (race state 0 at race start)
    if !pt.manual {
        pt.shift_timer = (rate.0 as i32 / 5) as u8;
    }
    let tr = &mut c.tires.rows[i];
    for k in 0..4 {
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
    }
    super::step::time_step(&c.time_scale.rows[i], rate, &mut c.dt.rows[i]);
}

/// Car `i` just put somewhere on the road ([`on_ground`]) in the middle of a race: nothing of its motion is left, as at
/// the race's start, and no contact is read into the way it did not drive. Its tires keep their wear.
pub fn stand(w: &mut World<Classic>, i: usize) {
    let c = &mut w.cars;
    let at = c.body.rows[i];
    let b = &mut c.body.rows[i];
    *b = RigidBody {
        position: at.position,
        heading: at.heading,
        pitch: at.pitch,
        roll: at.roll,
        basis: at.basis,
        previous_position_xz: [at.position.x, at.position.y],
        ..Default::default()
    };
    let manual = c.powertrain.rows[i].manual;
    c.powertrain.rows[i] = crate::components::car::Powertrain { manual, ..Default::default() };
    c.steering.rows[i] = Default::default();
    c.control.rows[i] = Default::default();
    c.effective.rows[i] = Default::default();
    c.assist_measures.rows[i] = Default::default();
    c.wheel_spin.rows[i] = Default::default();
    c.wheel_steer.rows[i] = Default::default();
    c.move_vector.rows[i] = Default::default();
    c.aero.rows[i] = Default::default();
    c.surroundings.rows[i] = Default::default();
    c.suspension.rows[i].stroke_speed = Default::default();
    let k = &mut c.contacts.rows[i];
    *k = crate::components::car::Contacts {
        box_corners: k.box_corners,
        corner_buffer: k.corner_buffer,
        ..Default::default()
    };
    let worn = c.tires.rows[i];
    at_rest(c, i, w.race.tick_rate, None);
    c.tires.rows[i] = crate::components::wheel::TireState {
        grip: worn.grip,
        wear_grip: worn.wear_grip,
        wear_gauge: worn.wear_gauge,
        wear: worn.wear,
        low_grip: worn.low_grip,
        ..Default::default()
    };
    // the pair step looks for crossings between last tick's boxes and this tick's: last tick's are far (15) now
    let (ps, n) = (&mut w.race.pairs, w.cars.entrant.rows.len());
    if ps.cars == n {
        for o in (0..n).filter(|&o| o != i) {
            for x in [ps.at(i, o - usize::from(o > i)), ps.at(o, i - usize::from(i > o))] {
                ps.boxes[x].iter_mut().for_each(|b| b.flags = [15; 2]);
            }
        }
    }
}

/// The place of a car whose nose is at grid place `g` (course units): its front overhang `z_low` (under 0, 1/4096 m) back from it
/// against the way it faces, (sin, -cos) in x and z. GT2's own matrix has the other sign in x: the same on a grid along the x
/// axis, as nearly all of GT2's are; on one between the axes the car comes to stand up to its overhang beside its place
/// ([`Course::grid_back`]).
fn behind(g: [i32; 3], sin: i32, cos: i32, z_low: i32) -> [i32; 3] {
    let by = |c: i32| ((i64::from(c) * i64::from(z_low << 4)) >> 12) as i32;
    [g[0].wrapping_add(by(sin)), g[1], g[2].wrapping_sub(by(cos))]
}

/// Every car on its grid slot (`80012CD4` for each car, in car order): the slot's position (a time trial's single
/// car takes slot 2 on a circuit), turned to the grid heading and moved back by the model's front overhang
/// (`80017E00`), on the road (`80032AB8`) and at rest, its AI on the first line of the fallback row 6 with the
/// next node by distance (`80036758`), its pit box, the static wheel points (`80017F2C`) and the render pose
/// (`800133F0`). A two-player battle's handicap start puts the cars on the course's line instead of the grid
/// ([`line_placement`], `80038FEC`); a rolling start gives every car the start speed ([`rolling_start`],
/// `800330C8`).
pub fn place_cars(w: &mut World<Classic>, models: &[CarModelFacts]) {
    let course = w.race.course.clone().expect("the course is loaded");
    let t = w.race.classic_tables.clone().expect("the classic tables");
    let kind = w.race.setup.kind.code();
    let rate = w.race.tick_rate;
    let wear = w.race.constants.tire_wear;
    let slot0 = course.grid_slots.first().copied().unwrap_or_default();
    let r0 = course.nearest_section(CoursePoint {
        x: slot0[0],
        y: slot0[1],
        z: slot0[2],
    });
    let heading = course.grid_heading;
    let rot = rot_y(&t, heading);
    for i in 0..w.car_count() {
        let mut slot = w.cars.entrant.rows[i].grid.0 as usize;
        if kind == 6 && !course.point_to_point {
            slot = 2;
        }
        let g = course.grid_slots.get(slot).copied().unwrap_or_default();
        let m = Transform {
            rotation: rot,
            translation: Vec3 {
                x: CourseLen(g[0]),
                y: CourseLen(g[1]),
                z: CourseLen(g[2]),
            },
        };
        let (sin, cos) = (t.sin(heading & 0xFFF), t.cos(heading & 0xFFF));
        let tr = if course.grid_back { behind(g, sin, cos, models[i].z_low) } else { render::apply_lv(&m, [0, 0, models[i].z_low << 4]) };
        let section = course.locate(
            r0,
            CoursePoint {
                x: tr[0],
                y: tr[1],
                z: tr[2],
            },
        );
        let mut at = (section, tr[0] >> 4, tr[2].wrapping_neg() >> 4, sin, cos);
        // 80033330: a two-player battle's handicap start places the car on the course's line instead (80038FEC)
        let offset = handicap_offset_m(
            kind,
            w.race.setup.handicap as i8,
            w.cars.entrant.rows[i].player().map(|p| p.0),
        );
        let mut on_line = false;
        if offset != 0
            && let Some(p) = line_placement(&w.race, &course, &t, offset)
        {
            at = p;
            on_line = offset < 0;
        }
        on_ground(&mut w.cars, i, &course, &t, kind, at.0, at.1, at.2, at.3, at.4);
        let wear = wear.map(|r| r.for_car(w.cars.spec.rows[i].tire_wear.cold_start));
        at_rest(&mut w.cars, i, rate, wear.as_ref());
        // the lap and next sector line from the start distance (a car past the start line drives lap 1); a car
        // placed behind the line by the handicap starts on lap 0
        let (lap, sector) = if on_line {
            (0, 0)
        } else {
            race::grid::start_lap(&w.race.timing, w.cars.progress.rows[i].distance.0)
        };
        w.cars.laps.rows[i].lap = lap;
        w.cars.laps.rows[i].sector = sector;
        // the AI: both speeds at the top speed estimate, then the line and its next node
        let top = w.cars.spec.rows[i].ai.top_speed_estimate;
        let ai = &mut w.cars.ai.rows[i];
        ai.speed_here = top;
        ai.speed_next = top;
        if let Some(cx) = crate::ai::systems::ai_context(&w.race) {
            if let Some(line) = crate::ai::lines::first_line(cx.lines, cx.fallback, 6) {
                let mut st = w.cars.ai.rows[i];
                {
                    let v = crate::ai::systems::car_view(&w.cars, i, true);
                    crate::ai::driver::switch_line(&v, &cx, &mut st, line);
                }
                w.cars.ai.rows[i] = st;
            }
            if cx.lines.has(crate::components::race::AiLine::PitLane) {
                w.cars.race_state.rows[i].pit_box_node = 8u8.wrapping_sub(i as u8);
            }
        }
        // 800330C8: a rolling start (set-up +0xD clear and the rules' start speed): every car at that speed
        if !w.race.setup.standing_start && w.race.rules.start_speed_kmh != 0 {
            rolling_start(&mut w.cars, i, w.race.rules.start_speed_kmh as i32);
        }
        // 80017F2C: the static wheel points [+-half track, 0, the model wheel's z, 0]
        let spec = &w.cars.spec.rows[i];
        for k in 0..4 {
            let ht = spec.geometry.half_track.0[k >> 1].0 as i16;
            let x = if k & 1 == 0 { ht.wrapping_neg() } else { ht };
            let p = &mut w.cars.render.rows[i].wheel_contacts.0[k];
            p[4] = x;
            p[5] = 0;
            p[6] = models[i].wheel_z[k];
            p[7] = 0;
        }
        w.cars.render.rows[i].head_0e = 1;
        // car+0x81C is the grid matrix until the render step (its translation becomes last tick's)
        w.cars.render.rows[i].transform = Transform {
            rotation: rot,
            translation: Vec3 {
                x: CourseLen(tr[0]),
                y: CourseLen(tr[1]),
                z: CourseLen(tr[2]),
            },
        };
    }
    // 800133F0 at the end of each car's init
    let n = w.car_count();
    (0..n).for_each(|i| pose(&mut w.cars, i));
    w.race.pairs = pair_state_reset(n);
}

/// Whether a car at (`x`, `z`), facing the way (`dx`, `dz`) (of any length), has road under it and all four wheels, looked for from
/// `section`.
pub fn has_road(course: &Course, section: u16, x: i32, z: i32, dx: i32, dz: i32) -> bool {
    const HALF_M: f64 = 0.9;
    const ENDS_M: f64 = 1.6;
    let (dx, dz) = (f64::from(dx), f64::from(dz));
    let by = 4096.0 / libm::hypot(dx, dz).max(1.0);
    let (dx, dz) = (dx * by, dz * by);
    // (under a wheel the road itself, not some within 2 m of it as under the middle)
    let wheel = |on: f64, side: f64| {
        let mut hint = section;
        course.probe_height(&mut hint, x + (dx * on - dz * side) as i32, z + (dz * on + dx * side) as i32) != NO_ROAD
    };
    distance_at(course, section, x, z).is_some()
        && [(ENDS_M, HALF_M), (ENDS_M, -HALF_M), (-ENDS_M, HALF_M), (-ENDS_M, -HALF_M)].iter().all(|w| wheel(w.0, w.1))
}

/// Car `i`'s drawn pose from where it stands.
pub fn pose(c: &mut Cars<Classic>, i: usize) {
    let inp = render::RenderInputs {
        spec: &c.spec.rows[i],
        body: &c.body.rows[i],
        plane: &c.ground_plane.rows[i],
        susp: &c.suspension.rows[i],
        section: c.ground.rows[i].section_hint as u16 as i32,
    };
    render::render_pose(&inp, &mut c.render.rows[i]);
}

/// `80012CD4`: the line placement distance of a car, in meters from the start line (negative = behind it), or 0
/// for the grid. Only a two-player battle (race kind 0) with a handicap start (set-up +6, in units of 10 m: the
/// options' -100..100 m): the handicapped player starts `10 x handicap` m behind the line (player 1 for a positive
/// handicap, player 2 for a negative one), the other player 1 m behind it (GT2 leaves the offset at 1 for the
/// player the handicap does not concern); AI cars stay on the grid.
pub fn handicap_offset_m(kind: u8, handicap: i8, player: Option<u8>) -> i32 {
    let sh = handicap as i32;
    if kind != 0 || sh == 0 {
        return 0;
    }
    let sc = match player {
        Some(0) if sh > 0 => (sh * 5) << 1,
        Some(1) if sh < 0 => (-sh * 5) << 1,
        Some(0) | Some(1) => 1,
        _ => 0,
    };
    -sc
}

/// `80038FEC`: the place `m` meters along the course from the start line on the first line of fallback row 6: the
/// distance kept inside the course (a circuit: within the lap length less 20 m either way; a point-to-point
/// course: from the last node's distance less the length up to the last sector line less 20 m), wrapped into one
/// lap; the segment's first node at or past it gives the section; the point there and the point 10 m on give the
/// position and the direction. `None` (the grid is kept) when the course has no line of that row.
pub fn line_placement(
    race: &crate::world::Race<Classic>,
    course: &Course,
    t: &ClassicTables,
    m: i32,
) -> Option<(u16, i32, i32, i32, i32)> {
    let cx = crate::ai::systems::ai_context(race)?;
    let line = crate::ai::lines::first_line(cx.lines, cx.fallback, 6)?;
    let l = cx.lines.get(line)?;
    let last_node = l.count.checked_sub(1)?;
    let len = race.timing.length.0;
    let mut a = m.wrapping_shl(16);
    if course.point_to_point {
        let first = l.nodes[last_node].distance.0.wrapping_sub(len);
        if a < first {
            a = first;
        }
        let last = race
            .timing
            .sector_lines
            .last()
            .map_or(0, |d| d.0)
            .wrapping_sub(20 << 16);
        if last < a {
            a = last;
        }
    } else {
        let c = len.wrapping_sub(20 << 16);
        if a < c.wrapping_neg() {
            a = c.wrapping_neg();
        } else if c < a {
            a = c;
        }
    }
    if len > 0 {
        while a < 0 {
            a = a.wrapping_add(len);
        }
        while a >= len {
            a = a.wrapping_sub(len);
        }
    }
    let k = l.node_at(a)?;
    let section = l.nodes[k].section as u16;
    let (x0, z0) = cx.lines.point(t, line, k, a)?;
    let (x1, z1) = cx.lines.point(t, line, k, a.wrapping_add(10 << 16))?;
    Some((section, x0, z0, x1.wrapping_sub(x0), z1.wrapping_sub(z0)))
}

/// `800330C8`: a rolling start at `kmh` (the event rules' start speed byte, rules[0]): v = kmh x 1,138 (m/s x 4096)
/// along the car's heading (the basis' forward row), the forward speed, every wheel's spin and patch speed, the
/// speedometer and the lap's top speed (kmh x 1,000,000 / 16,093: mph x 100), no yaw rate, the gear for that speed
/// (`800447E8`), the engine speed through it (the gear's revs per meter x v) held between idle and the rev limit,
/// the tachometer, the clutch engaged and released, the axles' spin (each axle's inverse radius x v); with a turbo
/// the boost and gauge words take the rpm value and the sound term the stages' cap at that rpm (as the code
/// writes them).
pub fn rolling_start(c: &mut Cars<Classic>, i: usize, kmh: i32) {
    use classic_core::math::q12_mul;
    use classic_core::units::{AxleSpinQ12, BoostQ12, EngineSpeedQ12, Mph100, PedalQ12, Rpm, SpeedQ12, YawRate128};
    let spec = &c.spec.rows[i];
    let v = kmh.wrapping_mul(1138);
    let b = &mut c.body.rows[i];
    b.yaw_rate = YawRate128(0);
    let f = b.basis.forward;
    b.velocity = Vec3 {
        x: SpeedQ12(q12_mul(f.x.0, v)),
        y: SpeedQ12(q12_mul(f.y.0, v)),
        z: SpeedQ12(q12_mul(f.z.0, v)),
    };
    let mph = Mph100((kmh.wrapping_mul(1_000_000) / 16_093) as u16);
    b.speedometer = mph;
    c.laps.rows[i].lap_top_speed = mph;
    let pt = &mut c.powertrain.rows[i];
    let gear = super::motion::gear_for_speed(spec, v);
    pt.gear = gear as u8;
    let mut es = q12_mul(spec.drivetrain.revs_per_metre[gear as u8 as usize & 7], v);
    let idle = super::motion::rpm_speed(spec.engine.idle.0 as u16 as i32);
    let limit = super::motion::rpm_speed(spec.engine.rev_limit.0 as u16 as i32);
    if es < idle {
        es = idle;
    } else if limit < es {
        es = limit;
    }
    pt.engine_speed = EngineSpeedQ12(es);
    let r = es.wrapping_mul(60);
    let rpm = (if r < 0 { r.wrapping_add(4095) } else { r }) >> 12;
    pt.rpm = Rpm(rpm as i16 as i32);
    let turbo = &spec.engine.turbo;
    if turbo.gauge_max.0 as i16 != 0 {
        pt.boost[0] = BoostQ12(rpm as i16 as i32);
        if turbo.stages[1].boost.0 as i16 != 0 {
            pt.boost[1] = BoostQ12(rpm as i16 as i32);
        }
        pt.turbo_pitch = super::drivetrain::turbo_cap(turbo, rpm, rpm) as i16;
        pt.throttle_effective = PedalQ12(4096);
        pt.blow_off = 0;
        pt.turbo_gauge = BoostQ12(rpm as i16 as i32);
    }
    pt.clutch = crate::components::car::ClutchPhase::Engaged;
    b.speed = SpeedQ12(v);
    b.lateral_speed = SpeedQ12(0);
    pt.clutch_request = PedalQ12(4096);
    for k in 0..4 {
        c.wheel_spin.rows[i].spin_speed.0[k] = SpeedQ12(v);
        c.suspension.rows[i].patch_velocity_long.0[k] = SpeedQ12(v);
    }
    for a in 0..2 {
        pt.axle_spin[a] = AxleSpinQ12(q12_mul(spec.drivetrain.inv_wheel_radius.0[a] as i32, v));
    }
}

/// `8003FE38`: the car-to-car state at race start: every box far (region flags 15) at 0, each pair's fraction 1.0,
/// corner and side -1, buffer 1.
pub fn pair_state_reset(n: usize) -> collisions::PairState {
    let mut p = collisions::PairState::new(n);
    for b in p.boxes.iter_mut() {
        for k in b.iter_mut() {
            *k = collisions::PairBox {
                flags: [15, 15],
                along: [0, 0],
                across: [0, 0],
            };
        }
    }
    p.corner.iter_mut().for_each(|x| *x = -1);
    p.side.iter_mut().for_each(|x| *x = -1);
    p.buffer = 1;
    p
}

#[cfg(test)]
mod tests;
