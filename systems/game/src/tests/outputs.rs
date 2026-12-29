//! The sound, the wheel smoke and the vibration read the race world's neutral outputs. Drives recorded on classic, on
//! modern and across the pause menu's physics switch, and a split screen race, played again: at every tick, what the
//! readers made from the race world is what the read of classic's world they had before made (kept here as it was).
//! Exact: the same values in the same order, compared as their Debug text, so that floats must have the same bits (and
//! NaN equals NaN).

use classic_core::units::{Classic, CourseLen, Quantity, Vec3};
use physics::{ModelKind, Physics, PhysicsModel};
use profile_classic::components::car::{ClutchPhase, ControlSource, Powertrain};
use profile_classic::components::spec::TurboSpec;
use profile_classic::components::wheel::WheelSpin;
use profile_classic::physics::classic::drivetrain::turbo_cap;
use race::resources::ReplayMode;
use profile_classic::world::{Cars, World};

use super::support::{FREE_DRIVE, LAYOUT, PAUSE_RESTART, installed_gt2, layout, quiet};
use crate::heard::{HANG, Slide, TireLoop, slide, tire_loops};
use crate::hit::{HitShot, Touch};
use crate::pad::players::PLAYERS;
use crate::race_camera::RaceCamera;
use crate::record::{Recorder, Recording, replay_each};
use crate::script::{Options, Run};
use crate::snapshot::{Snapshot, SoundShot, blow_off_step};
use crate::state::{GameState, RaceStep};
use crate::wheel_fx::{CarIn, WheelIn};
use crate::{Game, Session};
use engine_controller::rumble::Motors;

// The readers as they read classic's world before.

const UNITS: f64 = 65536.0;

fn meters(v: &Vec3<CourseLen>) -> [f64; 3] {
    [v.x, v.y, v.z].map(|c| f64::from(c.0) / UNITS)
}

fn a_second(v: &Vec3<CourseLen>) -> [f64; 3] {
    meters(v).map(|c| profile_classic::TICK_RATE.per_second_of(c))
}

fn old_sound(p: &Physics, camera: &RaceCamera, k: usize, prev: Option<&SoundShot>, hit: HitShot) -> SoundShot {
    let c = &p.world().cars;
    let (Some(pt), Some(au)) = (c.powertrain.rows.get(k), c.audio_inputs.rows.get(k)) else {
        return SoundShot::default();
    };
    let loops = old_loops(c, k);
    let squeal = (loops[0].level * 3).min(0x4000) as u16;
    let (mut blow_offs, mut blow_off) = prev.map_or((0, 0), |s| (s.blow_offs, s.blow_off));
    let mut blow_load = prev.map_or(0.0, |s| s.blow_load);
    let turbo = c
        .spec
        .rows
        .get(k)
        .is_some_and(|s| s.engine.turbo.gauge_max.0 as i16 != 0);
    let blow_state = match p.kind() {
        ModelKind::Classic => pt.blow_off,
        ModelKind::Modern if turbo => blow_off_step(
            prev.map_or(-1, |s| s.blow_state),
            i32::from(asked_throttle(
                pt,
                c.control.rows.get(k).map(|r| r.engine_throttle_request.0),
            )),
            prev.map_or(0, |s| s.delivered),
        ),
        ModelKind::Modern => -1,
    };
    if blow_state > 0 {
        blow_offs = blow_offs.wrapping_add(1);
        blow_off = blow_state;
        blow_load = prev.map_or(0.0, |s| s.delivered as f32 / 4096.0);
    }
    let (whine_level, boost) = match (p.kind(), c.spec.rows.get(k)) {
        (ModelKind::Modern, Some(s)) if turbo => {
            let lag = pt.boost[0].0.max(pt.boost[1].0);
            (
                physics::outputs::whine(i32::from(pt.throttle_effective.0), engine_output(&s.engine.turbo, pt)),
                lag,
            )
        }
        _ => (pt.turbo_sound[2], pt.turbo_gauge.0),
    };
    let inside = camera.inside(k) && camera.shot(k).is_some_and(|s| s.target as usize == k);
    SoundShot {
        car: true,
        inside,
        rpm: f64::from(pt.rpm.0),
        mix_load: au.mix_load,
        mix_throttle: au.mix_throttle,
        blow_offs,
        blow_off,
        blow_load,
        hit,
        blow_state,
        delivered: pt.throttle_effective.0 as i32,
        squeal,
        loops,
        speed: c.body.rows.get(k).map_or(0.0, |b| f32::from(b.speedometer.0) / 223.694),
        draft: c
            .surroundings
            .rows
            .get(k)
            .map_or(0.0, |s| (s.draft_factor.to_si() as f32).clamp(0.0, 1.0)),
        tire_width: c
            .spec
            .rows
            .get(k)
            .map_or([0.0; 2], |s| s.drivetrain.tire_width.0.map(|w| w.to_si() as f32)),
        slides: old_slides(c, k, prev.map(|s| s.slides).unwrap_or_default()),
        turbo: whine_level,
        boost: boost.clamp(0, i32::from(i16::MAX)) as i16,
    }
}

fn engine_output(t: &TurboSpec<Classic>, pt: &Powertrain<Classic>) -> i32 {
    let full = f64::from(turbo_cap(t, pt.rpm.0, pt.rpm.0).max(1));
    let share = if pt.rev_limiter_cut != 0 {
        0.0
    } else {
        (f64::from(pt.throttle_effective.0) / full).min(1.0)
    };
    let (torque, friction) = (f64::from(pt.engine_torque.0), f64::from(pt.engine_friction.0));
    (share * (torque + friction) - friction).round() as i32
}

fn asked_throttle(pt: &Powertrain<Classic>, pedal: Option<i16>) -> i16 {
    pedal
        .filter(|_| pt.clutch == ClutchPhase::Engaged)
        .unwrap_or(pt.engine_throttle.0)
}

fn old_loops(c: &Cars<Classic>, k: usize) -> [TireLoop; 3] {
    let (Some(au), Some(g)) = (c.audio_inputs.rows.get(k), c.wheel_ground.rows.get(k)) else {
        return Default::default();
    };
    tire_loops(&core::array::from_fn(|w| (g.surface.0[w].0, au.squeal.0[w])))
}

fn old_slides(c: &Cars<Classic>, k: usize, before: [Slide; 4]) -> [Slide; 4] {
    let (Some(g), Some(su), Some(st), Some(sp)) = (
        c.wheel_ground.rows.get(k),
        c.suspension.rows.get(k),
        c.wheel_steer.rows.get(k),
        c.wheel_spin.rows.get(k),
    ) else {
        return Default::default();
    };
    core::array::from_fn(|w| {
        let speed = |v: i32| v as f32 / 4096.0;
        let (long, lat) = (
            speed(su.patch_velocity_long.0[w].0),
            speed(su.patch_velocity_lat.0[w].0),
        );
        let yaw = f32::from(st.yaw.0[w].0) * core::f32::consts::TAU / 4096.0;
        let loaded = sp.flags.0[w] & WheelSpin::<Classic>::NO_LOAD == 0;
        let air = if loaded { 0 } else { before[w].air.saturating_add(1) };
        let surface = g.surface.0[w].0;
        let on = surface == 0 && (loaded || (before[w].on && air <= HANG));
        let rim = speed(sp.spin_speed.0[w].0);
        Slide {
            on,
            air,
            surface,
            down: loaded || (before[w].down && air <= HANG),
            rim: rim.abs(),
            hub: long.hypot(lat),
            load: su.load.0[w].to_si().max(0.0) as f32,
            ..slide([long, lat, rim], yaw)
        }
    })
}

/// A car's ghost flag, place and speed as the other cars' sound read them.
fn old_heard(c: &Cars<Classic>, k: usize) -> (bool, [f64; 3], [f64; 3]) {
    let ghost = c.entrant.rows.get(k).is_some_and(|e| e.ghost);
    let (place, velocity) = c.render.rows.get(k).map_or(([0.0; 3], [0.0; 3]), |r| {
        (meters(&r.transform.translation), a_second(&r.velocity))
    });
    (ghost, place, velocity)
}

fn old_touch(w: &World<Classic>, k: usize) -> Option<Touch> {
    w.cars
        .contacts
        .rows
        .get(k)
        .filter(|c| (c.wall || c.car) && c.impact.0 > 0)
        .map(|c| {
            let mass = w.cars.spec.rows.get(k).map_or(0.0, |s| s.mass.mass.to_si()) as f32;
            let dirt = w.race.course.as_ref().is_some_and(|c| c.dirt);
            let a_meter = if dirt { 27.0 } else { 41.0 } * if c.car { 4.0 } else { 1.0 };
            let impact = c.impact.0.min(4096) as i16;
            Touch {
                car: c.car,
                impact,
                push: mass * f32::from(impact) / a_meter,
            }
        })
}

fn old_cars_in(model: &Physics) -> Vec<CarIn> {
    let c = &model.world().cars;
    model
        .cars()
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let m = &s.draw_rotation;
            let col = |j: usize| -> [f32; 3] { [m[0][j] as f32, m[1][j] as f32, m[2][j] as f32] };
            let up = normalized(col(1)).unwrap_or([0.0, 1.0, 0.0]);
            let place = |i: usize| -> [f32; 3] {
                let p = s.wheels[i].place;
                let r = s.look.tires[(i / 2).min(1)].radius;
                let r = if r.is_finite() && r > 0.05 { r } else { 0.3 };
                let local = [p[0], p[1] - r, p[2]];
                core::array::from_fn(|a| (s.draw_position[a] + (0..3).map(|j| m[a][j] * local[j]).sum::<f64>()) as f32)
            };
            let contacts: [[f32; 3]; 4] = core::array::from_fn(place);
            let front = mid(contacts[0], contacts[1]);
            let rear = mid(contacts[2], contacts[3]);
            let forward = normalized(sub(front, rear))
                .or_else(|| normalized(col(2)))
                .unwrap_or([0.0, 0.0, 1.0]);
            let right = normalized(cross(forward, up)).unwrap_or([1.0, 0.0, 0.0]);
            let ground = c.wheel_ground.rows.get(k);
            let audio = c.audio_inputs.rows.get(k);
            let tires = c.tires.rows.get(k);
            CarIn {
                right,
                up,
                forward,
                wheels: core::array::from_fn(|i| WheelIn {
                    contact: contacts[i],
                    surface: ground.map_or(0, |g| g.surface.0[i].0.min(7)),
                    intensity: audio.map_or(0, |a| a.smoke.0[i][0]),
                    slip: tires.map_or(0.0, |t| t.slip_ratio.0[i].to_si() as f32),
                }),
            }
        })
        .collect()
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mid(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalized(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    (l.is_finite() && l > 1e-6).then(|| a.map(|v| v / l))
}

fn old_rumble(r: &crate::race::RaceSession, p: usize) -> Option<(u8, bool)> {
    let w = r.model.world();
    let driven = matches!(w.cars.entrant.rows.get(p)?.source, ControlSource::Player(q) if usize::from(q.0) == p);
    let finished = w.cars.laps.rows.get(p)?.finish_time.is_some_and(|t| t.0 != 0);
    let r = w.cars.rumble.rows.get(p)?;
    (driven && !finished && w.race.replay == ReplayMode::Live).then_some((r.big, r.small != 0))
}

fn old_motors(g: &Game) -> [Motors; 4] {
    let c = &g.session.controls;
    let there = g.input.pads.map(|p| p.is_some());
    let mut out = [Motors::OFF; 4];
    let race = g
        .race
        .as_ref()
        .filter(|_| matches!(g.state, GameState::Race(RaceStep::Holding | RaceStep::Racing)));
    for p in 0..PLAYERS {
        let Some(slot) = c.slot_of(p, there) else { continue };
        let buzzes = race.is_none() && g.buzz.is_some_and(|(q, until)| q == p && g.clock.tick() <= until);
        let (big, small) = match race {
            Some(r) if p < r.racing => old_rumble(r, p).unwrap_or_default(),
            _ if buzzes => (200, false),
            _ => continue,
        };
        out[slot] = c.players[p].vibration.motors(big, small);
    }
    out
}

// The comparison, tick by tick.

/// What the comparison saw.
#[derive(Default)]
struct Seen {
    before: Option<Snapshot>,
    race_ticks: usize,
    cars: usize,
    hits: usize,
    blow_offs: usize,
    felt: usize,
    smoke: usize,
}

fn same<T: std::fmt::Debug>(old: T, new: T, what: &str, tick: u64) {
    assert_eq!(format!("{old:?}"), format!("{new:?}"), "{what} at tick {tick}");
}

impl Seen {
    fn check(&mut self, g: &Game) {
        let snap = g.snapshot();
        let t = snap.tick;
        if let (Some(r), Some(shot)) = (g.race.as_ref(), snap.race.as_ref()) {
            let prev = self
                .before
                .as_ref()
                .and_then(|b| b.race.as_ref())
                .filter(|b| b.key == shot.key);
            let (p, cam) = (&r.model, &r.camera);
            let w = p.world();
            assert_eq!(shot.heard.cars.len(), w.car_count(), "the cars heard at tick {t}");
            for (k, new) in shot.heard.cars.iter().enumerate() {
                let was = prev.and_then(|b| b.heard.cars.get(k)).map(|c| &c.sound);
                same(
                    old_sound(p, cam, k, was, new.sound.hit),
                    new.sound,
                    &format!("car {k}'s sound"),
                    t,
                );
                same(
                    old_heard(&w.cars, k),
                    (new.ghost, new.place, new.velocity),
                    &format!("car {k} heard"),
                    t,
                );
                let touch = old_touch(w, k);
                same(touch, crate::hit::touch(&cam.world, k), &format!("car {k}'s hit"), t);
                self.hits += usize::from(touch.is_some());
                self.blow_offs += usize::from(new.sound.blow_state > 0);
            }
            self.cars += shot.heard.cars.len();
            let was = prev.map(|b| &b.sound);
            same(
                old_sound(p, cam, 0, was, shot.sound.hit),
                shot.sound,
                "player 1's sound",
                t,
            );
            for (i, o) in shot.others.iter().enumerate() {
                let was = prev.and_then(|b| b.others.get(i)).map(|o| &o.sound);
                same(
                    old_sound(p, cam, i + 1, was, o.sound.hit),
                    o.sound,
                    &format!("player {}'s sound", i + 2),
                    t,
                );
            }
            let cars = old_cars_in(p);
            self.smoke += cars.iter().flat_map(|c| c.wheels).filter(|w| w.intensity > 0).count();
            same(cars, crate::wheel_fx::cars_in(&cam.world), "the wheel effects", t);
            self.race_ticks += 1;
        }
        let motors = old_motors(g);
        self.felt += motors.iter().filter(|m| **m != Motors::OFF).count();
        same(motors, g.motors(), "the motors", t);
        self.before = Some(snap.clone());
    }
}

/// `script` run on a new game with `controls`, recorded, and the recording played again with every tick compared.
fn compared(name: &str, controls: crate::pad::Controls, script: &str) -> Seen {
    let session = Session {
        roots: vec![installed_gt2()],
        titles: Vec::new(),
        skip_title: true,
        controls,
        ..Default::default()
    };
    let o = Options {
        display_hz: 60,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let dir = std::env::temp_dir().join(format!("gtl-outputs-{name}-{}", std::process::id()));
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
    r.script(script).unwrap();
    let path = r.recorder.as_ref().unwrap().path().to_path_buf();
    r.recorder.take().unwrap().end().unwrap();
    let rec = Recording::read(&path).unwrap();
    let text = std::fs::read_to_string(&rec.layout).unwrap();
    let game = Game::new(rec.session(None), menu::Layout::from_json(&text).unwrap());
    let mut seen = Seen::default();
    let rep = replay_each(&rec, game, &mut [], &mut |g| seen.check(g));
    assert!(rep.exact(), "{name}: {:?}", rep.diverged);
    println!(
        "{name}: {} ticks, {} race ticks, {} cars, {} hits, {} blow-offs, {} smoking wheels, {} motors felt: equal",
        rec.ticks(),
        seen.race_ticks,
        seen.cars,
        seen.hits,
        seen.blow_offs,
        seen.smoke,
        seen.felt
    );
    let _ = std::fs::remove_dir_all(&dir);
    seen
}

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn the_readers_hear_see_and_feel_the_same_from_the_race_world() {
    let modern = crate::pad::Controls {
        physics: physics::PhysicsChoice::modern(),
        ..Default::default()
    };
    for (name, controls) in [("classic", Default::default()), ("modern", modern)] {
        let seen = compared(&format!("free-{name}"), controls, FREE_DRIVE);
        assert!(seen.race_ticks > 300, "{name}");
    }
    let seen = compared("pause-switch", Default::default(), PAUSE_RESTART);
    assert!(seen.race_ticks > 300);
    // a split screen race: the other car, player 2's sound and motors, hits
    let drive = "connect 0\nconnect 1\nwait 3\ndrive tahiti_t car gt2-q2sgr split 1 0 easy 0 1 with - car gt2-q2sgr\n\
                 wait 6\npadset rt=255,a\n";
    let script = format!("{drive}{}", "wait 0.0334\n".repeat(400));
    for physics in ["classic", "professional"] {
        let mut controls = crate::pad::Controls::default();
        controls.set("physics", physics).unwrap();
        controls.set("p1-device", "pad1").unwrap();
        controls.set("p2-device", "pad2").unwrap();
        let seen = compared(&format!("split-{physics}"), controls, &script);
        assert!(
            seen.race_ticks > 300 && seen.felt > 100,
            "{physics}: {} {}",
            seen.race_ticks,
            seen.felt
        );
    }
}
