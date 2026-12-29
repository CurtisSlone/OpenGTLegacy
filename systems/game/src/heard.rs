//! What a tick leaves for the sound of the other cars: each car's sound inputs with its place and
//! speed, and each view's camera as a listener (an "ear"), from the race world's sound inputs (whichever physics
//! runs writes them). Read only: not part of the state's hash or dump.

use race_state::RaceWorld;

use crate::snapshot::SoundShot;

/// Every car of the race as a listener hears it, and the listeners.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeardShot {
    pub cars: Vec<CarHeard>,
    /// One per player view.
    pub ears: Vec<Ear>,
}

/// One car's sound inputs, its place and its speed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarHeard {
    /// The car's inputs (its `squeal` is a player's car's, in the view that rides it).
    pub sound: SoundShot,
    /// A player drives it.
    pub player: bool,
    /// A ghost: never heard.
    pub ghost: bool,
    /// Where it is drawn, course space, m, and its speed, m/s.
    pub place: [f64; 3],
    pub velocity: [f64; 3],
}

/// A tire loop as GT2's sound step sums it (`800146D8`), before its scale for the car's kind (x 1, or x 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TireLoop {
    /// Of 16384, not capped yet.
    pub level: u32,
    /// The pitch scale, 4096 = 1 (the tarmac's is always 1).
    pub pitch: u16,
}

/// How a wheel slides and rolls (GT3 and GT4 set each wheel's sounds from it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slide {
    /// It is on the tarmac, or was [`HANG`] ticks ago or less: its squeal can be heard.
    pub on: bool,
    /// The ticks it has been off the road.
    pub air: u8,
    /// To the wheel's side, m/s, never negative.
    pub side: f32,
    /// The hub's speed over the tread's along the wheel, m/s: positive locked, negative spinning.
    pub along: f32,
    /// The same as GT3's slip ratio, -1..1 ([`slip_ratio`]).
    pub ratio: f32,
    /// What is under it, GT2's codes (0 tarmac, 1 curb, 2 grass, 3 gravel and sand, 4 off the road, 5 dirt), and whether
    /// it is down on it, or was [`HANG`] ticks ago or less.
    pub surface: u8,
    pub down: bool,
    /// Its rim's speed and its hub's, m/s, never negative, and its load, N.
    pub rim: f32,
    pub hub: f32,
    pub load: f32,
}

/// How long a wheel that left the road still squeals: the other titles' 6 steps of 1/60 s, in ticks.
pub const HANG: u8 = 3;

/// A view's camera as a listener.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ear {
    /// The eye, course space, m; the direction of the view's right; the eye's speed, m/s (zero across a cut).
    pub place: [f64; 3],
    pub right: [f64; 3],
    pub velocity: [f64; 3],
}

impl HeardShot {
    /// After a tick; `prev` is the last tick's (same race) for the blow-off counts. `players`: the first cars.
    pub fn of(camera: &crate::race_camera::RaceCamera, players: usize, prev: Option<&HeardShot>) -> HeardShot {
        let w = &camera.world;
        let cars = (0..w.car_count())
            .map(|k| {
                let before = prev.and_then(|s| s.cars.get(k)).map(|c| &c.sound);
                car(w, k, k < players, SoundShot::of_player(camera, k, before))
            })
            .collect();
        let ears = camera
            .listeners()
            .map(|l| Ear {
                place: l.place,
                right: l.right,
                velocity: l.velocity,
            })
            .collect();
        HeardShot { cars, ears }
    }
}

fn car(w: &RaceWorld, k: usize, player: bool, sound: SoundShot) -> CarHeard {
    let mut out = CarHeard { sound, player, ..CarHeard::default() };
    if let Some(s) = w.physics.sound.rows.get(k).copied().flatten() {
        out.ghost = s.ghost;
        out.place = s.place;
        out.velocity = s.velocity;
    }
    out
}

/// Car `k`'s tire loops.
pub(crate) fn loops_of(w: &RaceWorld, k: usize) -> [TireLoop; 3] {
    let Some(s) = w.physics.sound.rows.get(k).copied().flatten() else { return Default::default() };
    tire_loops(&s.wheels.map(|w| (w.surface, w.squeal)))
}

/// How car `k`'s wheels slide; `before`: the last tick's.
pub(crate) fn slides_of(w: &RaceWorld, k: usize, before: [Slide; 4]) -> [Slide; 4] {
    let Some(s) = w.physics.sound.rows.get(k).copied().flatten() else { return Default::default() };
    core::array::from_fn(|w| {
        let s = &s.wheels[w];
        let (long, lat) = (s.patch_along, s.patch_across);
        let air = if s.loaded { 0 } else { before[w].air.saturating_add(1) };
        let on = s.surface == 0 && (s.loaded || (before[w].on && air <= HANG));
        Slide {
            on,
            air,
            surface: s.surface,
            down: s.loaded || (before[w].down && air <= HANG),
            rim: s.rim.abs(),
            hub: long.hypot(lat),
            load: s.load,
            ..slide([long, lat, s.rim], s.steer)
        }
    })
}

/// A wheel's slide from its hub's speed ahead and to the side and its rim's, m/s, and its steer angle, radians.
pub(crate) fn slide([long, lat, rim]: [f32; 3], yaw: f32) -> Slide {
    let (sin, cos) = yaw.sin_cos();
    let hub = cos * long - sin * lat;
    let way = if hub < 0.0 { -1.0 } else { 1.0 };
    Slide {
        side: (cos * lat + sin * long).abs(),
        along: way * (hub - rim),
        ratio: way * slip_ratio(hub, rim, long),
        ..Slide::default()
    }
}

/// GT3's slip ratio: what the rim is off the hub's speed along the wheel, of the faster of the two, half of it at a
/// standstill up to all of it at 100 km/h (`ahead`: the hub's speed along the car), and less under 20 km/h.
fn slip_ratio(hub: f32, rim: f32, ahead: f32) -> f32 {
    const SLOW: f32 = 20.0 / 3.6;
    const FULL: f32 = 100.0 / 3.6;
    let fast = hub.abs().max(rim.abs());
    if fast < 1.0 / 57.6 {
        return 0.0;
    }
    let gain = 0.5 + 0.5 * (ahead.abs() / FULL).min(1.0);
    (gain * (hub - rim) / fast).clamp(-1.0, 1.0) * (fast / SLOW).min(1.0)
}

/// GT2's three loops from the wheels' surfaces and squeal bytes (volume, pitch).
pub(crate) fn tire_loops(wheels: &[(u8, [u8; 2]); 4]) -> [TireLoop; 3] {
    let on = |surface: u8| {
        let (mut n, mut volume, mut pitch) = (0u32, 0u32, 0u32);
        for (_, b) in wheels.iter().filter(|w| w.0 == surface) {
            n += 1;
            volume += u32::from(b[0]);
            pitch += u32::from(b[1]);
        }
        (volume, if n == 0 { 0 } else { (pitch << 7) / n })
    };
    let ((tarmac, _), (kerb, kp), (dirt, dp)) = (on(0), on(1), on(5));
    [
        TireLoop { level: tarmac << 4, pitch: 4096 },
        TireLoop { level: kerb << 6, pitch: kp.min(0x3FFF) as u16 },
        TireLoop { level: dirt << 4, pitch: ((dp * 614) >> 12).min(0x3FFF) as u16 },
    ]
}

#[cfg(test)]
mod tests;
