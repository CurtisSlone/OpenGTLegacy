//! Shared by the tests: GT2's camera rows (`title_gt2::course::cameras`) written as the title-neutral rows. This is
//! the conversion GT2's installer does once the OVol record exists: positions and distances
//! 65,536 to the meter with the stored z negated, angles 4,096 to the turn, zoom H over 160. Also the made-up rows
//! the tests run on, and the reference files GT2's integer camera's answers are kept in.
#![allow(dead_code)]

use std::path::PathBuf;

use camera::{CameraRow, CourseCameras, Path, PathCubic, PathPoint, Shot};
use title_gt2::course::cameras::{CamPath, CubicSegment, LinearPoint, TvCamera, TvCameras, TvShot};

pub const UNIT: f64 = 65536.0;
pub const TURN: f64 = 4096.0;
/// GT2's picture is 320 wide: H 160 is a focal length of one half width.
pub const H_HALF: f64 = 160.0;

pub fn meters(v: [i32; 3]) -> [f64; 3] {
    v.map(|x| f64::from(x) / UNIT)
}

/// A stored camera position: z negated.
fn place(v: [i32; 3]) -> [f64; 3] {
    [f64::from(v[0]) / UNIT, f64::from(v[1]) / UNIT, -f64::from(v[2]) / UNIT]
}

pub fn radians(a: i32) -> f64 {
    f64::from(a) / TURN * core::f64::consts::TAU
}

pub fn path(p: &CamPath) -> Path {
    match p {
        CamPath::Linear(v) => Path::Linear(
            v.iter()
                .map(|q| PathPoint {
                    length: f64::from(q.length) / UNIT,
                    point: place(q.point),
                })
                .collect(),
        ),
        CamPath::Cubic(v) => Path::Cubic(
            v.iter()
                .map(|q| {
                    // GT2: point + scale x (c0 w^3 + c1 w^2 + c2 w) >> 24
                    let k = f64::from(q.scale) / f64::from(1u32 << 24) / UNIT;
                    let axis = |a: usize, sign: f64| q.coef[a].map(|c| f64::from(c) * k * sign);
                    PathCubic {
                        length: f64::from(q.length) / UNIT,
                        point: place(q.point),
                        coef: [axis(0, 1.0), axis(1, 1.0), axis(2, -1.0)],
                    }
                })
                .collect(),
        ),
    }
}

/// The tracking zoom's `fill` of a GT2 scale word: H = (D x 13,824 >> (shift - 16)) / size x scale >> 12 with D the
/// distance in 1/64 m and the car's radius `size << (shift - 16)` in 1/4096 m, so H / 160 = 1.35 x scale / 4096 x
/// distance / radius.
pub fn fill(scale: u16) -> f64 {
    1.35 * f64::from(scale) / 4096.0
}

/// The tracking zoom's model words of the made-up cars: (shift, size).
pub const MODEL: (i32, i32) = (17, 4979);

/// The bounding radius the tracking zoom's model words (shift, size) stand for, meters.
pub fn radius_m((shift, size): (i32, i32)) -> f64 {
    f64::from(size) * 2f64.powi(shift - 16) / 4096.0
}

pub fn shot(s: &TvShot) -> Shot {
    match s {
        TvShot::Follow { zoom, path: p, .. } => Shot::Follow {
            focal: zoom.map(|z| f64::from(z) / H_HALF),
            path: path(p),
        },
        TvShot::Fixed { zoom, eye, angles, .. } => Shot::Fixed {
            eye: place(*eye),
            yaw: radians(-i32::from(angles[1])),
            pitch: radians(-i32::from(angles[0])),
            roll: radians(i32::from(angles[2])),
            focal: f64::from(*zoom) / H_HALF,
        },
        TvShot::OnBoard { view, zoom } => Shot::OnBoard {
            mount: *view as u8,
            focal: f64::from(*zoom) / H_HALF,
        },
        TvShot::Tracking {
            zoom_high,
            zoom_low,
            scale,
            path: p,
            ..
        } => Shot::Tracking {
            focal_max: f64::from(*zoom_high) / H_HALF,
            focal_min: f64::from(*zoom_low) / H_HALF,
            fill: fill(*scale),
            path: path(p),
        },
        TvShot::Undecoded { .. } => Shot::Hold,
    }
}

pub fn rows(t: &TvCameras) -> CourseCameras {
    CourseCameras {
        lap_fold: t.lap_modulus,
        rows: t
            .records
            .iter()
            .map(|r| CameraRow {
                lap_first: r.lap_first,
                lap_last: r.lap_last,
                from_m: f64::from(r.start) / UNIT,
                to_m: f64::from(r.end) / UNIT,
                shot: shot(&r.shot),
            })
            .collect(),
    }
}

/// GT2's camera matrix (4.12, row-major) as floats.
pub fn axes(m: &[i32; 9]) -> [[f64; 3]; 3] {
    core::array::from_fn(|i| core::array::from_fn(|j| f64::from(m[3 * i + j]) / 4096.0))
}

/// The largest difference between two matrices' entries.
pub fn axes_gap(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> f64 {
    let mut g = 0f64;
    for i in 0..3 {
        for j in 0..3 {
            g = g.max((a[i][j] - b[i][j]).abs());
        }
    }
    g
}

/// The distance between two points.
pub fn gap(a: [f64; 3], b: [f64; 3]) -> f64 {
    camera::math::length(camera::math::sub(a, b))
}

/// A small deterministic generator for the made-up rows.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    /// A value in `lo..hi`.
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo) as u32) as i32
    }
}

/// The folder of the camera tapes and of the integer camera's reference files (`GTL_CAMERA_TAPES`, default
/// `~/.cache/gt-legacy/camera-tapes`).
pub fn tapes() -> PathBuf {
    std::env::var_os("GTL_CAMERA_TAPES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
            home.join(".cache/gt-legacy/camera-tapes")
        })
}

/// Numbers as a line, each written so it reads back exactly.
pub fn line(v: &[f64]) -> String {
    v.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(" ")
}

/// A reference file's lines of numbers, in order (a `#` line starts a part and is checked against `part`).
pub struct Reference {
    lines: std::vec::IntoIter<String>,
    pub name: String,
}

impl Reference {
    pub fn open(name: &str) -> Reference {
        let path = tapes().join(name);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        Reference {
            lines: text.lines().map(str::to_owned).collect::<Vec<_>>().into_iter(),
            name: name.to_owned(),
        }
    }

    /// The next line, which must be `# part`.
    pub fn part(&mut self, part: &str) {
        let l = self.lines.next().unwrap_or_default();
        assert_eq!(l, format!("# {part}"), "{}: the part", self.name);
    }

    /// The next line's numbers.
    pub fn numbers(&mut self) -> Vec<f64> {
        let l = self.lines.next().unwrap_or_else(|| panic!("{}: ends early", self.name));
        l.split_whitespace()
            .map(|x| x.parse().unwrap_or_else(|e| panic!("{}: {x}: {e}", self.name)))
            .collect()
    }

    /// The next line, if there is one.
    pub fn next_line(&mut self) -> Option<String> {
        self.lines.next()
    }

    /// The next line as text.
    pub fn text(&mut self) -> String {
        self.lines.next().unwrap_or_else(|| panic!("{}: ends early", self.name))
    }

    pub fn done(&mut self) {
        assert_eq!(self.lines.next(), None, "{}: more than was read", self.name);
    }
}

/// A 3 x 3 matrix from nine numbers, row by row.
pub fn matrix(v: &[f64]) -> [[f64; 3]; 3] {
    core::array::from_fn(|i| core::array::from_fn(|j| v[3 * i + j]))
}

/// The made-up rows' row tables: three lap folds, eight records each, and the (lap, distance) asked of each.
pub fn made_up_tables() -> Vec<(TvCameras, Vec<(i32, i32)>)> {
    let mut g = Lcg(7);
    [0u16, 1, 3]
        .into_iter()
        .map(|lap_modulus| {
            let records = (0..8)
                .map(|_| {
                    let lap_first = g.range(0, 4) as u16;
                    TvCamera {
                        type_word: 1,
                        lap_first,
                        lap_last: lap_first + g.range(0, 3) as u16 - u16::from(g.range(0, 10) == 0 && lap_first > 0),
                        section_hint: 0,
                        start: g.range(0, 3000) << 16,
                        end: g.range(0, 3000) << 16,
                        shot: TvShot::Undecoded { body: Vec::new() },
                    }
                })
                .collect();
            let asks = (0..20_000).map(|_| (g.range(0, 9), g.range(0, 3000 << 16))).collect();
            (TvCameras { lap_modulus, records }, asks)
        })
        .collect()
}

/// The made-up row tables' course length, course units.
pub const MADE_UP_LENGTH: i32 = 3000 << 16;

fn linear(g: &mut Lcg, n: usize) -> CamPath {
    CamPath::Linear(
        (0..n)
            .map(|i| LinearPoint {
                length: if i == 0 { 0 } else { g.range(1, 60) << 16 },
                point: [g.range(-900, 900) << 16, g.range(0, 30) << 16, g.range(-900, 900) << 16],
            })
            .collect(),
    )
}

fn cubic(g: &mut Lcg, n: usize) -> CamPath {
    CamPath::Cubic(
        (0..n)
            .map(|_| CubicSegment {
                length: g.range(1, 60) << 16,
                point: [g.range(-900, 900) << 16, g.range(0, 30) << 16, g.range(-900, 900) << 16],
                scale: g.range(1 << 20, 1 << 24) as u32,
                coef: core::array::from_fn(|_| core::array::from_fn(|_| g.range(-40 << 16, 40 << 16))),
            })
            .collect(),
    )
}

/// The made-up paths, and the progress (4,096ths) each is walked at.
pub fn made_up_paths() -> Vec<CamPath> {
    let mut g = Lcg(11);
    (0..200)
        .map(|k| {
            if k % 2 == 0 {
                linear(&mut g, 1 + k % 6)
            } else {
                cubic(&mut g, 1 + k % 6)
            }
        })
        .collect()
}

/// The progress (4,096ths) each made-up path is walked at.
pub fn path_steps() -> impl Iterator<Item = i32> {
    (0..=4096).step_by(37)
}

/// The longest part of a path, meters: the integer walk places the eye in 4,096 steps of it.
pub fn longest(p: &CamPath) -> f64 {
    match p {
        CamPath::Linear(v) => v
            .windows(2)
            .map(|w| gap(meters(w[0].point), meters(w[1].point)))
            .fold(0.0, f64::max),
        CamPath::Cubic(v) => v
            .iter()
            .map(|s| {
                let k = f64::from(s.scale) / f64::from(1u32 << 24) / UNIT;
                (0..3)
                    .map(|a| s.coef[a].iter().map(|c| f64::from(*c).abs() * k).sum::<f64>())
                    .fold(0.0, f64::max)
                    * 3.0
            })
            .fold(0.0, f64::max),
    }
}

/// A made-up follow and tracking camera: the path, the progress (4,096ths), the car (course units), the follow's
/// zoom, the tracking's bounds and scale.
pub struct Aim {
    pub path: CamPath,
    pub u: i32,
    pub target: [i32; 3],
    pub zoom: [u16; 2],
    pub bounds: (u16, u16),
    pub scale: u16,
}

pub fn made_up_aims() -> Vec<Aim> {
    let mut g = Lcg(13);
    (0..400)
        .map(|k| {
            let path = if k % 2 == 0 {
                linear(&mut g, 1 + k % 4)
            } else {
                cubic(&mut g, 1 + k % 4)
            };
            let u = g.range(0, 4096);
            let eye = stored(self::path(&path).point(f64::from(u) / 4096.0));
            let target = [
                eye[0].wrapping_add(g.range(-150, 150) << 16),
                eye[1].wrapping_add(g.range(-20, 5) << 16),
                eye[2].wrapping_add(g.range(-150, 150) << 16),
            ];
            let zoom = [g.range(100, 2000) as u16, g.range(100, 2000) as u16];
            // every other pair wide enough that the zoom runs free between them
            let bounds = if k % 4 < 2 {
                (g.range(20_000, 60_000) as u16, g.range(1, 40) as u16)
            } else {
                (g.range(200, 3000) as u16, g.range(200, 3000) as u16)
            };
            let scale = g.range(500, 6000) as u16;
            Aim {
                path,
                u,
                target,
                zoom,
                bounds,
                scale,
            }
        })
        .collect()
}

/// A place in meters as GT2's course units (as a car's position: z not negated).
fn stored(v: [f64; 3]) -> [i32; 3] {
    v.map(|x| (x * UNIT).round() as i32)
}

/// Made-up fixed cameras: zoom, eye (as stored) and angles.
pub fn made_up_fixed() -> Vec<(i32, [i32; 3], [i16; 3])> {
    let mut g = Lcg(17);
    (0..500)
        .map(|_| {
            let angles = [
                g.range(-2048, 2048) as i16,
                g.range(-2048, 2048) as i16,
                g.range(-300, 300) as i16,
            ];
            let eye = [g.range(-900, 900) << 16, g.range(0, 30) << 16, g.range(-900, 900) << 16];
            (g.range(100, 2000), eye, angles)
        })
        .collect()
}

/// One 30 Hz tick, 16.16 seconds.
pub const LAG_DT: i32 = 2184;

/// A made-up car for the lag spring, a tick at a time: heading and pitch, 4,096 to the turn (weaving, turning half a
/// turn, braking and climbing).
pub fn made_up_lag() -> Vec<(i32, i32)> {
    (0..900)
        .map(|tick| {
            let t = f64::from(tick) / 30.0;
            let heading = (600.0 * (t * 0.9).sin() + 2048.0 * (t / 30.0).min(1.0)) as i32;
            let pitch = (60.0 * (t * 1.7).sin()) as i32;
            (heading, pitch)
        })
        .collect()
}
