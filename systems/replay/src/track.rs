//! The pose track: one car, one sample per simulation step.
//!
//! A sample is 34 integers (the columns), each on a fixed step, so a track is the same after any number of writes
//! and reads and what a player sees is what the file holds:
//!
//! | Columns | What | Step |
//! |---|---|---|
//! | 0..3 | the body's place x, y, z | [`POSITION_STEP_M`] (1/1024 m: at most 0.49 mm off on an axis) |
//! | 3..7 | the body's rotation as a unit quaternion w, x, y, z | 1 / [`QUAT_SCALE`] |
//! | 7..31 | per wheel (front left, front right, rear left, rear right): steer, spin, place x, y, z, camber | angles 1/4096 turn (the spin wraps), places [`PLACE_STEP_M`] (1/4096 m) |
//! | 31 | the light row | whole |
//! | 32 | the brake lamps | 0 or 1 |
//! | 33 | 1 - shine | 1/1024 |
//!
//! The suspension stroke is not kept: the wheel's place carries it. The body's rotation is kept as a rotation: a
//! scale or a mirror in the matrix handed in is not.

use engine_storage::bytes::{self, Refusal};

use crate::codec::{self, Damaged, Error, MAGIC, MAX_SAMPLES, Reader, TURN, VERSION};

pub const COLUMNS: usize = 34;
pub const POSITION_STEP_M: f64 = 1.0 / 1024.0;
pub const PLACE_STEP_M: f64 = 1.0 / 4096.0;
pub const QUAT_SCALE: f64 = 16384.0;
const SHINE_STEPS: f64 = 1024.0;

const QUAT: usize = 3;
const WHEELS: usize = 7;
const WHEEL_COLUMNS: usize = 6;
const LIGHT_ROW: usize = 31;
const BRAKING: usize = 32;
const DULL: usize = 33;

type M3 = [[f64; 3]; 3];

/// One wheel of a sample: steer and camber (radians), the rolling angle (radians, 0 to one turn), where the wheel's
/// center is in the car's frame (meters).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelFrame {
    pub steer: f64,
    pub spin: f64,
    pub place: [f64; 3],
    pub camber: f64,
}

/// One sample in real units: the body's place (meters) and rotation, the wheels (front left, front right, rear
/// left, rear right), and the car draw's other inputs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarFrame {
    pub position: [f64; 3],
    pub rotation: M3,
    pub wheels: [WheelFrame; 4],
    pub light_row: u8,
    pub braking: bool,
    /// The reflection's strength, 0..1.
    pub shine: f64,
}

impl Default for CarFrame {
    fn default() -> CarFrame {
        CarFrame {
            position: [0.0; 3],
            rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            wheels: [WheelFrame::default(); 4],
            light_row: 0,
            braking: false,
            shine: 1.0,
        }
    }
}

/// Samples a second, as a fraction (30 / 1: one sample a 30 Hz tick).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub num: u32,
    pub den: u32,
}

impl Rate {
    pub fn hz(n: u32) -> Rate {
        Rate { num: n, den: 1 }
    }

    pub fn per_second(self) -> f64 {
        f64::from(self.num) / f64::from(self.den.max(1))
    }
}

/// The pose at a time: the frame, and which stretch of the track it is from (the count of cuts at or before it: a
/// change between two reads means a cut lay between them, so the picture must not blend the two).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct At {
    pub frame: CarFrame,
    pub segment: u32,
}

/// One car's recorded poses.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub rate: Rate,
    /// The tires, front and rear: radius, width, sidewall (meters).
    pub tires: [[f32; 3]; 2],
    /// Where time zero falls after sample 0, in 1/65536 of a sample.
    origin: u32,
    rows: Vec<[i32; COLUMNS]>,
    /// The samples that start a new stretch (rising, never 0).
    cuts: Vec<u32>,
    cut_next: bool,
}

fn quantize(v: f64, step: f64) -> i32 {
    // `as` saturates and takes NaN to 0
    (v / step).round() as i32
}

fn turns(rad: f64) -> f64 {
    rad / std::f64::consts::TAU * f64::from(TURN)
}

fn radians(units: f64) -> f64 {
    units / f64::from(TURN) * std::f64::consts::TAU
}

impl Track {
    /// An empty track sampled at `rate`, time zero at its first sample.
    pub fn new(rate: Rate, tires: [[f32; 3]; 2]) -> Track {
        Track {
            rate,
            tires,
            origin: 0,
            rows: Vec::new(),
            cuts: Vec::new(),
            cut_next: false,
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The sample index time zero falls at (a fraction: between two samples).
    pub fn origin(&self) -> f64 {
        f64::from(self.origin) / 65536.0
    }

    /// Time zero put `samples` after sample 0 (0 to 65535; kept to 1/65536 of a sample).
    pub fn set_origin(&mut self, samples: f64) {
        self.origin = (samples.clamp(0.0, 65535.0) * 65536.0).round().min(f64::from(u32::MAX)) as u32;
    }

    /// Sample `i`'s time, seconds.
    pub fn time_of(&self, i: usize) -> f64 {
        (i as f64 - self.origin()) / self.rate.per_second()
    }

    /// The last sample's time, seconds (None: no samples).
    pub fn end(&self) -> Option<f64> {
        self.rows.len().checked_sub(1).map(|i| self.time_of(i))
    }

    /// The next sample pushed starts a new stretch: the car was put somewhere else (a reset, a seek), and no pose
    /// is made up between the sample before it and it.
    pub fn cut(&mut self) {
        self.cut_next = true;
    }

    /// The samples that start a new stretch.
    pub fn cuts(&self) -> &[u32] {
        &self.cuts
    }

    /// One more sample (false: the track is full, [`MAX_SAMPLES`]).
    pub fn push(&mut self, f: &CarFrame) -> bool {
        if self.rows.len() >= MAX_SAMPLES {
            return false;
        }
        let mut r = [0i32; COLUMNS];
        r[..3].copy_from_slice(&f.position.map(|p| quantize(p, POSITION_STEP_M)));
        let mut q = quat_of(&f.rotation);
        // the same half of the quaternion sphere as the sample before, so the steps stay small
        if let Some(p) = self.rows.last() {
            let dot: f64 = (0..4).map(|k| q[k] * f64::from(p[QUAT + k])).sum();
            if dot < 0.0 {
                q = q.map(|v| -v);
            }
        }
        for k in 0..4 {
            r[QUAT + k] = quantize(q[k], 1.0 / QUAT_SCALE);
        }
        for (w, wf) in f.wheels.iter().enumerate() {
            let c = WHEELS + WHEEL_COLUMNS * w;
            r[c] = quantize(turns(wf.steer), 1.0);
            r[c + 1] = (turns(wf.spin).round() as i64).rem_euclid(i64::from(TURN)) as i32;
            for a in 0..3 {
                r[c + 2 + a] = quantize(wf.place[a], PLACE_STEP_M);
            }
            r[c + 5] = quantize(turns(wf.camber), 1.0);
        }
        r[LIGHT_ROW] = i32::from(f.light_row);
        r[BRAKING] = i32::from(f.braking);
        r[DULL] = quantize(1.0 - f.shine.clamp(0.0, 1.0), 1.0 / SHINE_STEPS);
        if std::mem::take(&mut self.cut_next) && !self.rows.is_empty() {
            self.cuts.push(self.rows.len() as u32);
        }
        self.rows.push(r);
        true
    }

    /// Sample `i` in real units.
    pub fn frame(&self, i: usize) -> Option<CarFrame> {
        self.rows.get(i).map(frame_of)
    }

    /// Which stretch sample `i` is in.
    fn segment(&self, i: usize) -> u32 {
        self.cuts.partition_point(|&c| c as usize <= i) as u32
    }

    /// The pose at `t` seconds: between two samples the place and the angles go evenly from one to the other (the
    /// rotation and the wheels' spin the short way round), the light row and the lamps are the later sample's. Across
    /// a cut nothing is blended: the earlier sample holds until the later one's time. None before the first sample
    /// or after the last.
    pub fn at(&self, t: f64) -> Option<At> {
        let x = t * self.rate.per_second() + self.origin();
        let last = self.rows.len().checked_sub(1)?;
        // a hair of slack at both ends: a time worked out in floats still finds its sample
        const SLACK: f64 = 1e-6;
        if !(x >= -SLACK && x <= last as f64 + SLACK) {
            return None;
        }
        let x = x.clamp(0.0, last as f64);
        let i = (x.floor() as usize).min(last);
        let f = x - i as f64;
        if f <= 0.0 || i == last {
            return Some(At {
                frame: frame_of(&self.rows[i]),
                segment: self.segment(i),
            });
        }
        let (sa, sb) = (self.segment(i), self.segment(i + 1));
        if sa != sb {
            return Some(At {
                frame: frame_of(&self.rows[i]),
                segment: sa,
            });
        }
        Some(At {
            frame: blend(&self.rows[i], &self.rows[i + 1], f),
            segment: sa,
        })
    }

    /// The track without the wheels' steer and spin (for a car drawn without wheels: a ghost kept on disk). The
    /// wheels' places stay: the shadow stands on them.
    pub fn without_wheel_turn(&self) -> Track {
        let mut t = self.clone();
        for r in &mut t.rows {
            for w in 0..4 {
                let c = WHEELS + WHEEL_COLUMNS * w;
                r[c] = 0;
                r[c + 1] = 0;
            }
        }
        t
    }

    /// The track's bytes ([`crate::codec`]); the same track always gives the same bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&self.rate.num.to_le_bytes());
        body.extend_from_slice(&self.rate.den.to_le_bytes());
        body.extend_from_slice(&self.origin.to_le_bytes());
        for t in self.tires.iter().flatten() {
            body.extend_from_slice(&t.to_bits().to_le_bytes());
        }
        body.extend_from_slice(&(self.rows.len() as u32).to_le_bytes());
        body.extend_from_slice(&(self.cuts.len() as u32).to_le_bytes());
        let mut prev = 0;
        for &c in &self.cuts {
            codec::put_varint(&mut body, c - prev);
            prev = c;
        }
        let mut col = Vec::with_capacity(self.rows.len());
        for c in 0..COLUMNS {
            col.clear();
            col.extend(self.rows.iter().map(|r| r[c]));
            let (mode, bytes) = codec::encode_column(&col, is_turn(c));
            body.push(mode);
            codec::put_varint(&mut body, bytes.len() as u32);
            body.extend_from_slice(&bytes);
        }
        bytes::seal(MAGIC, VERSION, COLUMNS as u16, &body)
    }

    /// The track in `b`, or why the bytes are not one.
    pub fn decode(b: &[u8]) -> Result<Track, Error> {
        let refused = |e| match e {
            Refusal::Magic => Error::Magic,
            Refusal::Newer { found, reads } => Error::Newer { found, reads },
            Refusal::Short => Error::Damaged("the bytes end early"),
            Refusal::Zero => Error::Damaged("version 0"),
            Refusal::Check => Error::Damaged("the check does not match"),
        };
        let file = bytes::open(b, MAGIC, VERSION).map_err(refused)?;
        let mut r = Reader::new(file.body().map_err(refused)?, Damaged);
        let columns = usize::from(file.word);
        if columns != COLUMNS {
            return Err(Error::Damaged("the column count"));
        }
        let rate = Rate {
            num: r.u32()?,
            den: r.u32()?,
        };
        if rate.num == 0 || rate.den == 0 {
            return Err(Error::Damaged("a rate of zero"));
        }
        let origin = r.u32()?;
        let mut tires = [[0f32; 3]; 2];
        for t in tires.iter_mut().flatten() {
            *t = f32::from_bits(r.u32()?);
            if !t.is_finite() {
                return Err(Error::Damaged("a tire size that is not a number"));
            }
        }
        let n = r.u32()? as usize;
        if n > MAX_SAMPLES {
            return Err(Error::Damaged("more samples than a track holds"));
        }
        let ncuts = r.u32()? as usize;
        if ncuts > n {
            return Err(Error::Damaged("more cuts than samples"));
        }
        let mut cuts = Vec::with_capacity(ncuts.min(b.len()));
        let mut prev = 0u32;
        for _ in 0..ncuts {
            let d = codec::varint(&mut r)?;
            let c = prev.checked_add(d).ok_or(Error::Damaged("a cut past the samples"))?;
            if d == 0 || c as usize >= n {
                return Err(Error::Damaged("a cut out of order or past the samples"));
            }
            cuts.push(c);
            prev = c;
        }
        // the columns' bytes first: nothing is reserved for samples the bytes do not hold
        let mut cols = Vec::with_capacity(COLUMNS);
        for c in 0..COLUMNS {
            let mode = r.take(1)?[0];
            let len = codec::varint(&mut r)? as usize;
            let bytes = r.take(len)?;
            let v = codec::decode_column(mode, bytes, n, is_turn(c))?;
            if is_turn(c) && v.iter().any(|x| !(0..TURN).contains(x)) {
                return Err(Error::Damaged("a turn out of range"));
            }
            cols.push(v);
        }
        if !r.done() {
            return Err(Error::Damaged("bytes past the last column"));
        }
        let rows = (0..n).map(|i| core::array::from_fn(|c| cols[c][i])).collect();
        Ok(Track {
            rate,
            tires,
            origin,
            rows,
            cuts,
            cut_next: false,
        })
    }
}

/// The columns that are turns (0 to one turn, wrapping): each wheel's spin.
fn is_turn(c: usize) -> bool {
    (WHEELS..LIGHT_ROW).contains(&c) && (c - WHEELS) % WHEEL_COLUMNS == 1
}

fn quat_row(r: &[i32; COLUMNS]) -> [f64; 4] {
    let q: [f64; 4] = core::array::from_fn(|k| f64::from(r[QUAT + k]));
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if n > 0.0 {
        q.map(|v| v / n)
    } else {
        [1.0, 0.0, 0.0, 0.0]
    }
}

fn frame_of(r: &[i32; COLUMNS]) -> CarFrame {
    CarFrame {
        position: core::array::from_fn(|a| f64::from(r[a]) * POSITION_STEP_M),
        rotation: mat_of(quat_row(r)),
        wheels: core::array::from_fn(|w| {
            let c = WHEELS + WHEEL_COLUMNS * w;
            WheelFrame {
                steer: radians(f64::from(r[c])),
                spin: radians(f64::from(r[c + 1])),
                place: core::array::from_fn(|a| f64::from(r[c + 2 + a]) * PLACE_STEP_M),
                camber: radians(f64::from(r[c + 5])),
            }
        }),
        light_row: r[LIGHT_ROW].clamp(0, 255) as u8,
        braking: r[BRAKING] != 0,
        shine: (1.0 - f64::from(r[DULL]) / SHINE_STEPS).clamp(0.0, 1.0),
    }
}

/// The pose `f` of the way from sample `a` to sample `b` (0 < f < 1).
fn blend(a: &[i32; COLUMNS], b: &[i32; COLUMNS], f: f64) -> CarFrame {
    let lerp = |c: usize| f64::from(a[c]) + (f64::from(b[c]) - f64::from(a[c])) * f;
    let (qa, mut qb) = (quat_row(a), quat_row(b));
    if qa.iter().zip(&qb).map(|(x, y)| x * y).sum::<f64>() < 0.0 {
        qb = qb.map(|v| -v);
    }
    CarFrame {
        position: core::array::from_fn(|k| lerp(k) * POSITION_STEP_M),
        rotation: mat_of(slerp(qa, qb, f)),
        wheels: core::array::from_fn(|w| {
            let c = WHEELS + WHEEL_COLUMNS * w;
            // the spin the short way round
            let d = (b[c + 1] - a[c + 1] + TURN / 2).rem_euclid(TURN) - TURN / 2;
            let spin = (f64::from(a[c + 1]) + f64::from(d) * f).rem_euclid(f64::from(TURN));
            WheelFrame {
                steer: radians(lerp(c)),
                spin: radians(spin),
                place: core::array::from_fn(|k| lerp(c + 2 + k) * PLACE_STEP_M),
                camber: radians(lerp(c + 5)),
            }
        }),
        light_row: b[LIGHT_ROW].clamp(0, 255) as u8,
        braking: b[BRAKING] != 0,
        shine: (1.0 - lerp(DULL) / SHINE_STEPS).clamp(0.0, 1.0),
    }
}

/// The unit quaternion (w, x, y, z) of a rotation matrix (Shepperd's method); the identity for a matrix that gives
/// none (zeros, not a number).
fn quat_of(m: &M3) -> [f64; 4] {
    let tr = m[0][0] + m[1][1] + m[2][2];
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [
            0.25 * s,
            (m[2][1] - m[1][2]) / s,
            (m[0][2] - m[2][0]) / s,
            (m[1][0] - m[0][1]) / s,
        ]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [
            (m[2][1] - m[1][2]) / s,
            0.25 * s,
            (m[0][1] + m[1][0]) / s,
            (m[0][2] + m[2][0]) / s,
        ]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [
            (m[0][2] - m[2][0]) / s,
            (m[0][1] + m[1][0]) / s,
            0.25 * s,
            (m[1][2] + m[2][1]) / s,
        ]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [
            (m[1][0] - m[0][1]) / s,
            (m[0][2] + m[2][0]) / s,
            (m[1][2] + m[2][1]) / s,
            0.25 * s,
        ]
    };
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if n.is_finite() && n > 0.0 {
        q.map(|v| v / n)
    } else {
        [1.0, 0.0, 0.0, 0.0]
    }
}

fn mat_of(q: [f64; 4]) -> M3 {
    let [w, x, y, z] = q;
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

fn slerp(a: [f64; 4], b: [f64; 4], t: f64) -> [f64; 4] {
    let dot: f64 = a.iter().zip(&b).map(|(x, y)| x * y).sum::<f64>().clamp(-1.0, 1.0);
    let q: [f64; 4] = if dot > 0.9995 {
        core::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    } else {
        let th = dot.acos();
        let (s0, s1) = (((1.0 - t) * th).sin() / th.sin(), (t * th).sin() / th.sin());
        core::array::from_fn(|i| a[i] * s0 + b[i] * s1)
    };
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if n > 0.0 { q.map(|v| v / n) } else { a }
}

#[cfg(test)]
mod tests;
