//! YAWLOG: the player car's yaw on the modern physics, read only.
//!
//! In every race on the modern physics, a sharp change of the yaw rate (at least [`JUMP`] in 0.1 s) writes one
//! `yaw:` line to the log with what changed it (the tires' moment, the walls, the car contacts, the yaw rate limit,
//! the stop, anything else), the car's speed, body slip angle, steering and pedals, and the tires' slip and side
//! forces front and rear. A spin (the body slip angle past [`SPIN_DEG`]) writes a line too, and the race's end a
//! summary. `GTL_YAWLOG=FILE` writes every physics tick of a `--replay` as a row ([`YawTrace`]).

use physics::RaceParts;
use std::io::Write;

use modern_core::car::YawSums;

/// The yaw rate change over 0.1 s (3 GT2 ticks) that writes a line (rad/s: 45 deg/s).
pub const JUMP: f64 = 45.0 * std::f64::consts::PI / 180.0;
/// The body slip angle a spin starts at (deg), and the one it ends under.
pub const SPIN_DEG: f64 = 45.0;
const SPIN_END_DEG: f64 = 15.0;
/// Ticks after a line before the next jump's line (0.5 s).
const QUIET: u32 = 15;
/// Ticks in the jump's window (0.1 s).
const WINDOW: usize = 3;

/// The sources, in the order of [`Row::parts`].
const SOURCES: [&str; 6] = ["tires", "walls", "cars", "limit", "stopped", "other"];

/// One physics tick of the player's car.
#[derive(Clone, Copy, Debug, Default)]
pub struct Row {
    /// Yaw rate (rad/s, positive to the left).
    pub yaw: f64,
    /// The yaw rate's change this tick by source (rad/s, [`SOURCES`]).
    pub parts: [f64; 6],
    /// Speed (m/s) and the body's slip angle (deg: the velocity's angle off the heading).
    pub speed: f64,
    pub beta: f64,
    /// The front wheels' mean steer angle (deg), the throttle (0..1), the brake (0..1, the mean of the four) and
    /// the handbrake.
    pub steer: f64,
    pub throttle: f64,
    pub brake: f64,
    pub handbrake: f64,
    /// The tires' slip and side force (N), front and rear axle (the mean slip, the summed force), the grip limit (N,
    /// summed) and the load (N, summed).
    pub slip: [f64; 2],
    pub side: [f64; 2],
    pub grip: [f64; 2],
    pub load: [f64; 2],
    /// The surface classes under the four wheels, and this tick's contacts.
    pub surface: [u8; 4],
    pub wall: bool,
    pub car: bool,
}

/// The player's car's row and its ledger's sums (None: no modern physics, or no such car).
fn read(model: &physics::Physics, k: usize) -> Option<(f64, YawSums, Row, u64)> {
    let m = model.world().race.modern()?;
    let c = m.cars.get(k)?;
    let deg = 180.0 / std::f64::consts::PI;
    let (f, l) = (modern_core::car::forward(c.heading), modern_core::car::left(c.heading));
    let u = c.vel[0] * f[0] + c.vel[1] * f[1];
    let v = c.vel[0] * l[0] + c.vel[1] * l[1];
    let speed = (u * u + v * v).sqrt();
    let beta = if speed > 1.0 { v.atan2(u.abs()) * deg } else { 0.0 };
    let mut row = Row {
        yaw: c.yaw_rate,
        speed,
        beta,
        slip: [(c.slip[0] + c.slip[1]) / 2.0, (c.slip[2] + c.slip[3]) / 2.0],
        side: [c.f_lat[0] + c.f_lat[1], c.f_lat[2] + c.f_lat[3]],
        grip: [c.grip[0] + c.grip[1], c.grip[2] + c.grip[3]],
        load: [c.load[0] + c.load[1], c.load[2] + c.load[3]],
        surface: c.surface,
        wall: c.contacts.wall,
        car: c.contacts.car,
        ..Row::default()
    };
    if let Some(i) = m.last_inputs(k) {
        row.steer = (i.wheel_yaw[0] + i.wheel_yaw[1]) / 2.0 * deg;
        row.throttle = i.throttle;
        row.brake = i.brake.iter().sum::<f64>() / 4.0;
        row.handbrake = i.handbrake;
    }
    Some((c.yaw_rate, c.ledger.yaw, row, m.steps))
}

/// One tick's row from the sums before (the parts' differences; "other" is what the parts do not explain).
fn row_of(before: Option<(f64, YawSums)>, now: (f64, YawSums, Row, u64)) -> Row {
    let (yaw, s, mut row, _) = now;
    if let Some((y0, s0)) = before {
        let p = [
            s.tires - s0.tires,
            s.walls - s0.walls,
            s.cars - s0.cars,
            s.limit - s0.limit,
            s.stopped - s0.stopped,
            0.0,
        ];
        let other = (yaw - y0) - p.iter().sum::<f64>();
        row.parts = p;
        row.parts[5] = if other.abs() < 1e-9 { 0.0 } else { other };
    }
    row
}

fn deg(r: f64) -> f64 {
    r * 180.0 / std::f64::consts::PI
}

/// The race's watch on the player's yaw (in [`crate::race::RaceSession`]; not in the dump).
#[derive(Clone, Debug, Default)]
pub struct YawWatch {
    last: Option<(f64, YawSums)>,
    window: std::collections::VecDeque<Row>,
    ticks: u64,
    /// Ticks until the next jump may write a line (the counts and the biggest jump do not wait).
    quiet: u32,
    /// The way the yaw rate is jumping (1 left, -1 right, 0 not): a jump the other way is a new one.
    jumping: i8,
    spinning: bool,
    jumps: u32,
    spins: u32,
    /// The biggest jump (deg/s over 0.1 s), its tick and source.
    biggest: Option<(f64, u64, &'static str)>,
    /// The jumps by their main source ([`SOURCES`]), and every source's summed size (deg/s).
    by_source: [u32; 6],
    total: [f64; 6],
    done: bool,
}

impl YawWatch {
    /// One physics tick (the race's tick ran): the lines to log.
    pub fn step(&mut self, model: &physics::Physics, k: usize) -> Vec<String> {
        let Some(now) = read(model, k) else { return Vec::new() };
        let row = row_of(self.last, now);
        self.last = Some((now.0, now.1));
        self.add(row)
    }

    /// The tick's row: the counts and the lines.
    fn add(&mut self, row: Row) -> Vec<String> {
        self.ticks += 1;
        for (t, p) in self.total.iter_mut().zip(row.parts) {
            *t += deg(p).abs();
        }
        self.window.push_back(row);
        if self.window.len() > WINDOW + 1 {
            self.window.pop_front();
        }
        self.quiet = self.quiet.saturating_sub(1);
        let mut out = Vec::new();
        if self.window.len() == WINDOW + 1 {
            let first = self.window[0].yaw;
            let jump = row.yaw - first;
            if jump.abs() < JUMP {
                self.jumping = 0;
            } else {
                let mut sum = [0.0; 6];
                for r in self.window.iter().skip(1) {
                    for (s, p) in sum.iter_mut().zip(r.parts) {
                        *s += p;
                    }
                }
                let main = (0..6).max_by(|&a, &b| sum[a].abs().total_cmp(&sum[b].abs())).unwrap_or(0);
                // one jump lasts as long as the yaw keeps changing this fast
                let way = if jump > 0.0 { 1 } else { -1 };
                if self.jumping != way {
                    self.jumping = way;
                    self.jumps += 1;
                    self.by_source[main] += 1;
                }
                let size = deg(jump).abs();
                if self.biggest.is_none_or(|(b, _, _)| size > b) {
                    self.biggest = Some((size, self.ticks, SOURCES[main]));
                }
                if self.quiet == 0 {
                    self.quiet = QUIET;
                    out.push(format!(
                        "yaw: jump {:+.0} deg/s in 0.1 s ({:+.0} to {:+.0}), mostly {}: {}; {}",
                        deg(jump),
                        deg(first),
                        deg(row.yaw),
                        SOURCES[main],
                        parts_words(&sum),
                        car_words(&row)
                    ));
                }
            }
        }
        if !self.spinning && row.beta.abs() >= SPIN_DEG && row.speed > 5.0 {
            self.spinning = true;
            self.spins += 1;
            out.push(format!("yaw: spin, slip angle {:+.0} deg; {}", row.beta, car_words(&row)));
        } else if self.spinning && (row.beta.abs() < SPIN_END_DEG || row.speed < 2.0) {
            self.spinning = false;
        }
        out
    }

    /// The race's summary (once; None when the race had no modern physics).
    pub fn summary(&mut self) -> Option<String> {
        if self.done || self.ticks == 0 {
            return None;
        }
        self.done = true;
        let mut s = format!(
            "yaw: race summary: {} ticks, {} jumps of {:.0}+ deg/s in 0.1 s, {} spins",
            self.ticks,
            self.jumps,
            deg(JUMP),
            self.spins
        );
        if let Some((b, t, src)) = self.biggest {
            s.push_str(&format!("; biggest {b:.0} deg/s at physics tick {t} (mostly {src})"));
        }
        let by: Vec<String> = (0..6).filter(|&i| self.by_source[i] > 0).map(|i| format!("{} {}", SOURCES[i], self.by_source[i])).collect();
        if !by.is_empty() {
            s.push_str(&format!("; jumps by source: {}", by.join(", ")));
        }
        let tot: Vec<String> = (0..6).map(|i| format!("{} {:.0}", SOURCES[i], self.total[i])).collect();
        s.push_str(&format!("; all yaw changes summed (deg/s): {}", tot.join(", ")));
        Some(s)
    }
}

fn parts_words(p: &[f64; 6]) -> String {
    (0..6)
        .filter(|&i| deg(p[i]).abs() >= 0.5)
        .map(|i| format!("{} {:+.0}", SOURCES[i], deg(p[i])))
        .collect::<Vec<_>>()
        .join(", ")
}

fn car_words(r: &Row) -> String {
    let mut s = format!(
        "{:.0} km/h, slip angle {:+.0} deg, steer {:+.1} deg, throttle {:.2}, brake {:.2}",
        r.speed * 3.6,
        r.beta,
        r.steer,
        r.throttle,
        r.brake
    );
    if r.handbrake > 0.0 {
        s.push_str(&format!(", handbrake {:.2}", r.handbrake));
    }
    s.push_str(&format!(
        ", tire slip front {:.2} rear {:.2}, side force front {:.0} N rear {:.0} N, grip limit front {:.0} N rear {:.0} N, load front {:.0} N rear {:.0} N, surfaces {:?}",
        r.slip[0], r.slip[1], r.side[0], r.side[1], r.grip[0], r.grip[1], r.load[0], r.load[1], r.surface
    ));
    if r.wall {
        s.push_str(", on a wall");
    }
    if r.car {
        s.push_str(", touching a car");
    }
    s
}

/// `GTL_YAWLOG=FILE`: every physics tick of a `--replay` race as a row (measurement only).
pub struct YawTrace {
    out: std::io::BufWriter<std::fs::File>,
    last: Option<(f64, YawSums)>,
    steps: u64,
    race: u32,
    had_race: bool,
}

impl YawTrace {
    /// From `GTL_YAWLOG` (None: not asked for).
    pub fn from_env() -> Option<YawTrace> {
        let p = std::env::var_os("GTL_YAWLOG")?;
        let f = std::fs::File::create(&p).ok()?;
        let mut out = std::io::BufWriter::new(f);
        let _ = writeln!(
            out,
            "race,game_tick,yaw_dps,tires,walls,cars,limit,stopped,other,kmh,beta_deg,steer_deg,throttle,brake,handbrake,slip_f,slip_r,side_f,side_r,grip_f,grip_r,load_f,load_r,surfaces,wall,car"
        );
        Some(YawTrace {
            out,
            last: None,
            steps: 0,
            race: 0,
            had_race: false,
        })
    }

    /// The game after one tick: a row when the race's physics ticked.
    pub fn tick(&mut self, g: &crate::Game) {
        let Some(s) = g.race.as_ref() else {
            self.had_race = false;
            return;
        };
        if !self.had_race {
            self.had_race = true;
            self.race += 1;
            self.last = None;
        }
        let Some(now) = read(&s.model, 0) else { return };
        // only ticks where the physics stepped
        if self.last.is_some() && now.3 == self.steps {
            return;
        }
        self.steps = now.3;
        let r = row_of(self.last, now);
        self.last = Some((now.0, now.1));
        let p = r.parts.map(deg);
        let _ = writeln!(
            self.out,
            "{},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.2},{:.2},{:.3},{:.3},{:.3},{:.3},{:.4},{:.4},{:.0},{:.0},{:.3},{:.3},{:.0},{:.0},{}{}{}{},{},{}",
            self.race,
            g.clock.tick(),
            deg(r.yaw),
            p[0],
            p[1],
            p[2],
            p[3],
            p[4],
            p[5],
            r.speed * 3.6,
            r.beta,
            r.steer,
            r.throttle,
            r.brake,
            r.handbrake,
            r.slip[0],
            r.slip[1],
            r.side[0],
            r.side[1],
            r.grip[0],
            r.grip[1],
            r.load[0],
            r.load[1],
            r.surface[0],
            r.surface[1],
            r.surface[2],
            r.surface[3],
            u8::from(r.wall),
            u8::from(r.car)
        );
    }
}

#[cfg(test)]
mod tests;
