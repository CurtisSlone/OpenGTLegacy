//! The speed for each place of the line from the car's own grip, once for a race: what the bend allows,
//! then backward along the lap so that the brakes it has are enough for it.

use super::grip::{G, Grip};
use super::road::Road;

/// What of its best braking a plan counts on, unless the race asks for more ([`super::style::Push`]).
pub const BRAKES: f64 = 0.90;

/// The speeds of one car on a road, m/s, by station; with its tires as they were measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub speed: Vec<f64>,
    /// What of its speed it leaves in a bend.
    pub margin: f64,
}

/// The sideways grip at a station at speed `v`: the surface, the bank into the bend and a crest or hollow.
pub fn side(road: &Road, g: &Grip, on: &[f64; 8], k: usize, v: f64) -> f64 {
    let a = &road.at[k];
    // (a bank that falls to the inside helps)
    let bank = -a.rise[1] * a.bend.signum();
    let load = (1.0 + v * v * a.hollow / G).clamp(0.1, 1.15);
    (g.side_at(v) * on[usize::from(a.surface & 7)] * load + G * bank).max(0.8)
}

/// The grip of each surface against the one `g` was measured on.
pub fn surfaces(spec: &profile_classic::components::spec::CarSpec<classic_core::units::Classic>, g: &Grip) -> [f64; 8] {
    let at = |k: usize| f64::from(spec.surface_grip.grip[k] as i16).max(1.0);
    let own = at(usize::from(g.surface & 7));
    core::array::from_fn(|k| (at(k) / own).clamp(0.3, 1.5))
}

/// The distance from station `k` to the next.
fn step(road: &Road, k: usize) -> f64 {
    if k + 1 < road.at.len() { road.at[k + 1].s - road.at[k].s } else { (road.length - road.at[k].s).max(0.1) }
}

/// The speeds: what each bend allows, then backward what the brakes do.
fn speeds(road: &Road, g: &Grip, on: &[f64; 8], margin: f64, brakes: f64) -> Vec<f64> {
    let n = road.at.len();
    // (a weak car's is not found well in a short drive, and it needs no such bound: it cannot go faster than it can)
    let top = (g.top * 1.1).max(50.0);
    let mut v: Vec<f64> = (0..n)
        .map(|k| {
            let a = &road.at[k];
            let loose = if a.surface > 1 { 0.03 } else { 0.0 };
            // (a wall close outside the bend)
            let out = a.wall[usize::from(a.bend > 0.0)];
            let close = if a.bend.abs() > 1.0 / 400.0 && out < 3.0 { 0.02 } else { 0.0 };
            let bend = a.bend.abs().max(1e-5);
            let mut v = 40.0f64;
            for _ in 0..12 {
                v = 0.5 * v + 0.5 * (side(road, g, on, k, v) / bend).sqrt().min(top);
            }
            (v * (1.0 - margin - loose - close)).clamp(4.0, top)
        })
        .collect();
    let free = v.clone();
    for k in (0..if road.closed { 2 * n } else { n - 1 }).rev() {
        let (a, b) = (k % n, (k + 1) % n);
        let to = v[b];
        let used = (to * to * road.at[a].bend.abs() / side(road, g, on, a, to)).min(1.0);
        let left = (1.0 - used * used).max(0.0).sqrt().max(0.15);
        // (over a crest the car is light: little to brake with)
        let load = (1.0 + to * to * road.at[a].hollow / G).clamp(0.2, 1.1);
        let brake = (g.brake * brakes * on[usize::from(road.at[a].surface & 7)] * left * load
            + G * road.at[a].rise[0])
            .max(0.3);
        v[a] = free[a].min((to * to + 2.0 * step(road, a) * brake).sqrt());
    }
    v
}

impl Plan {
    pub fn of(road: &Road, g: &Grip, on: &[f64; 8], margin: f64) -> Plan {
        Plan::with(road, g, on, margin, BRAKES)
    }

    /// [`Plan::of`], counting on `brakes` of its best braking.
    pub fn with(road: &Road, g: &Grip, on: &[f64; 8], margin: f64, brakes: f64) -> Plan {
        Plan { speed: speeds(road, g, on, margin, brakes), margin }
    }

    /// The speed at `s`.
    pub fn at(&self, road: &Road, s: f64) -> f64 {
        let k = road.station(s);
        let j = road.next(k);
        let s = if road.closed { s - (s / road.length).floor() * road.length } else { s.clamp(0.0, road.length) };
        let ds = if j > k { road.at[j].s - road.at[k].s } else { (road.length - road.at[k].s).max(0.1) };
        let f = ((s - road.at[k].s) / ds).clamp(0.0, 1.0);
        self.speed[k] + (self.speed[j] - self.speed[k]) * f
    }

    /// The lap this plan comes to for a car with `g`'s pull, s.
    pub fn lap(&self, road: &Road, g: &Grip) -> f64 {
        let n = self.speed.len();
        let mut v = self.speed[0];
        let mut t = 0.0;
        for k in 0..2 * n {
            let (a, b) = (k % n, (k + 1) % n);
            let ds = if b > a { road.at[b].s - road.at[a].s } else { road.length - road.at[a].s };
            if k >= n {
                t += ds / v.max(1.0);
            }
            v = (v * v + 2.0 * ds * g.pull_at(v)).sqrt().min(self.speed[b]);
        }
        t
    }
}

#[cfg(test)]
mod tests;
