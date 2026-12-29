//! The camera that runs a course's line with no car on it: the CourseRunner's "run the line" view and its films.
//!
//! The craft of the film camera: the line is smoothed so it does not twitch at every point, the eye looks at a point
//! taken over a stretch of the road ahead (so it turns in before the bend, as a driver's eyes do), it leans a little
//! into bends, and the speed eases in and out at the start and end of a take.

use crate::orbit::LookAt;

/// A line the camera runs along, with its length so far at each point (meters).
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub points: Vec<[f32; 3]>,
    pub at: Vec<f32>,
}

impl Line {
    pub fn new(points: Vec<[f32; 3]>) -> Line {
        let mut at = Vec::with_capacity(points.len());
        let mut s = 0.0;
        for (k, p) in points.iter().enumerate() {
            if k > 0 {
                let d: [f32; 3] = std::array::from_fn(|i| p[i] - points[k - 1][i]);
                s += (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            }
            at.push(s);
        }
        Line { points, at }
    }

    pub fn length(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// The point at `s` meters along it (wrapping past the end).
    pub fn point(&self, s: f32) -> Option<[f32; 3]> {
        let n = self.points.len();
        if n == 0 {
            return None;
        }
        let len = self.length();
        if n == 1 || len <= 0.0 {
            return Some(self.points[0]);
        }
        let s = s.rem_euclid(len);
        let k = self.at.partition_point(|&a| a <= s).clamp(1, n - 1);
        let (a, b) = (self.at[k - 1], self.at[k]);
        let f = if b > a { (s - a) / (b - a) } else { 0.0 };
        let (p, q) = (self.points[k - 1], self.points[k]);
        Some(std::array::from_fn(|i| p[i] + (q[i] - p[i]) * f))
    }

    /// A plain camera at `s`, `height` meters up, looking `ahead` meters on (the CourseRunner's live view).
    pub fn look(&self, s: f32, height: f32, ahead: f32) -> Option<LookAt> {
        let p = self.point(s)?;
        let q = self.point(s + ahead)?;
        Some(LookAt {
            eye: [p[0], p[1] + height, p[2]],
            target: [q[0], q[1] + height * 0.4, q[2]],
            up: [0.0, 1.0, 0.0],
            fov_y: 0.95,
            near: 0.1,
        })
    }
}

/// One take of a film: how long, how fast, where on the line, and the camera's place and lens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Take {
    /// Seconds.
    pub secs: f32,
    /// Meters a second.
    pub speed: f32,
    /// Under 1: a share of the line's length; otherwise meters.
    pub start: f32,
    /// Meters over the line.
    pub height: f32,
    /// Meters to the right of the line (negative: left).
    pub side: f32,
    /// The vertical field of view, degrees.
    pub lens: f32,
    /// Meters ahead the eyes look.
    pub ahead: f32,
    /// Seconds the speed takes to come up at the start and down at the end; 0: full speed all through (a relay of
    /// cuts on one stretch).
    pub ease: f32,
}

impl Default for Take {
    fn default() -> Take {
        Take {
            secs: 10.0,
            speed: 35.0,
            start: 0.0,
            height: 1.3,
            side: 0.0,
            lens: 55.0,
            ahead: 40.0,
            ease: 1.0,
        }
    }
}

fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + b[i] * k)
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    a.map(|x| x / l)
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The mean of the line's points over `width` meters around `s`.
fn smooth(l: &Line, s: f32, width: f32) -> Option<[f32; 3]> {
    const N: usize = 9;
    let mut p = [0.0; 3];
    for k in 0..N {
        let q = l.point(s + width * (k as f32 / (N - 1) as f32 - 0.5))?;
        p = add(p, q, 1.0 / N as f32);
    }
    Some(p)
}

/// The line's heading (radians on the ground) at `s`.
fn heading(l: &Line, s: f32) -> Option<f32> {
    let (a, b) = (smooth(l, s - 4.0, 8.0)?, smooth(l, s + 4.0, 8.0)?);
    Some((b[0] - a[0]).atan2(b[2] - a[2]))
}

/// The film camera `s` meters along `l`.
pub fn camera(l: &Line, s: f32, t: &Take) -> Option<LookAt> {
    let p = smooth(l, s, 10.0)?;
    let f = norm({
        let q = smooth(l, s + 3.0, 10.0)?;
        [q[0] - p[0], 0.0, q[2] - p[2]]
    });
    let right = norm(cross(f, [0.0, 1.0, 0.0]));
    let eye = add(add(p, right, t.side), [0.0, 1.0, 0.0], t.height);
    // where the eyes go: the road from half to one and a half times `ahead` on
    let mut look = [0.0; 3];
    for k in 0..5 {
        let q = smooth(l, s + t.ahead * (0.5 + k as f32 * 0.25), 16.0)?;
        look = add(look, q, 0.2);
    }
    let target = add(add(look, right, t.side * 0.5), [0.0, 1.0, 0.0], t.height * 0.6);
    // lean into the bend: the heading's turn over the next 30 m, at most about 4 degrees
    let mut turn = heading(l, s + 30.0)? - heading(l, s)?;
    turn = (turn + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let roll = (turn * 0.25).clamp(-0.07, 0.07);
    let dir = norm([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
    let side = norm(cross(dir, [0.0, 1.0, 0.0]));
    let up = norm(add([0.0, roll.cos(), 0.0], side, roll.sin()));
    Some(LookAt {
        eye,
        target,
        up,
        fov_y: t.lens.to_radians(),
        near: 0.1,
    })
}

/// Meters along the line `at` seconds into a take: the speed eases in and out over the first and last `ease`
/// seconds (at most a third of the take each).
pub fn distance(t: &Take, length: f32, at: f32) -> f32 {
    let start = if t.start < 1.0 { t.start * length } else { t.start };
    if t.ease <= 0.0 {
        return start + t.speed * at;
    }
    let ease = t.ease.min(t.secs / 3.0);
    // the area under a speed that rises linearly over `ease` seconds, holds, and falls again (with a floor of a
    // third, so a cut never lands on a stopped camera)
    let v = |x: f32| {
        let up = (x / ease).clamp(0.0, 1.0);
        let down = ((t.secs - x) / ease).clamp(0.0, 1.0);
        (1.0 / 3.0) + (2.0 / 3.0) * up.min(down)
    };
    const N: usize = 64;
    let dt = at / N as f32;
    let run: f32 = (0..N).map(|k| v((k as f32 + 0.5) * dt) * dt).sum();
    start + t.speed * run
}

#[cfg(test)]
mod tests;
