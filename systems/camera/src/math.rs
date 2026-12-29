//! Small vector and matrix helpers. A camera or car orientation is a 3 x 3 matrix `m[row][column]` whose columns
//! are the right, up and back axes in course space (the camera looks along minus its back axis; a car's front is
//! minus its back axis): GT2's view matrix read as floats, and the frame OVol's records are in (right-handed, +y
//! up, meters).

pub type V3 = [f64; 3];
pub type M3 = [[f64; 3]; 3];

pub const IDENTITY: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn length(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// `m . v`.
pub fn apply(m: &M3, v: V3) -> V3 {
    core::array::from_fn(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

/// `a . b`.
pub fn mul(a: &M3, b: &M3) -> M3 {
    core::array::from_fn(|i| core::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j]))
}

/// The matrix of yaw (about y), pitch and roll, radians (GT2's `80081284`): with no roll the back axis is
/// `(sin yaw cos pitch, sin pitch, cos yaw cos pitch)` and the right axis `(cos yaw, 0, -sin yaw)`.
pub fn euler(yaw: f64, pitch: f64, roll: f64) -> M3 {
    let (sx, cx) = yaw.sin_cos();
    let (sy, cy) = pitch.sin_cos();
    let (sz, cz) = roll.sin_cos();
    [
        [cx * cz - sx * sy * sz, -cx * sz - sx * sy * cz, sx * cy],
        [cy * sz, cy * cz, sy],
        [-sx * cz - cx * sy * sz, sx * sz - cx * sy * cz, cx * cy],
    ]
}

/// The yaw and pitch of a matrix's back axis (GT2's `800810C0` without its tables): `euler(yaw, pitch, 0)` has
/// the same back axis.
pub fn yaw_pitch(m: &M3) -> (f64, f64) {
    let pitch = m[1][2].clamp(-1.0, 1.0).asin();
    (m[0][2].atan2(m[2][2]), pitch)
}

/// The camera matrix that looks along `d` with no roll (GT2's `80010E20`). Straight up or down, or a zero `d`,
/// keeps GT2's choices: the right axis is -x.
pub fn look_along(d: V3) -> M3 {
    let r = length(d);
    let h = d[0].hypot(d[2]);
    // back = -d / r; with no horizontal part the heading is GT2's default (sine 0, cosine 1, negated)
    let (s3, s0) = if h > 0.0 { (-d[0] / h, -d[2] / h) } else { (0.0, -1.0) };
    let (s5, s7) = if r > 0.0 { (-d[1] / r, h / r) } else { (0.0, 1.0) };
    [[s0, -s3 * s5, s3 * s7], [0.0, s7, s5], [-s3, -s0 * s5, s0 * s7]]
}

/// The difference `a - b` of two angles, radians, the short way round (-pi..pi).
pub fn angle_diff(a: f64, b: f64) -> f64 {
    let t = core::f64::consts::TAU;
    let d = (a - b) % t;
    if d > t / 2.0 {
        d - t
    } else if d < -t / 2.0 {
        d + t
    } else {
        d
    }
}

/// `a` to `b` by `t` (the ends taken as they are outside 0..1).
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if t <= 0.0 {
        a
    } else if t >= 1.0 {
        b
    } else {
        a + (b - a) * t
    }
}

/// Two points by `t`, as [`lerp`].
pub fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    core::array::from_fn(|i| lerp(a[i], b[i], t))
}

/// An angle from `a` toward `b` the short way round (radians).
pub fn lerp_angle(a: f64, b: f64, t: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let d = (b - a + PI).rem_euclid(TAU) - PI;
    (a + d * t).rem_euclid(TAU)
}

/// Rows as columns.
pub fn transpose(m: &M3) -> M3 {
    core::array::from_fn(|i| core::array::from_fn(|j| m[j][i]))
}

/// The determinant (minus: a mirrored frame).
pub fn det(m: &M3) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

/// Column `j`'s length.
fn col_len(m: &M3, j: usize) -> f64 {
    (m[0][j] * m[0][j] + m[1][j] * m[1][j] + m[2][j] * m[2][j]).sqrt()
}

/// A matrix whose columns are a rotated frame with a length per column (a mirrored frame keeps its mirror): the
/// rotation slerped, the lengths lerped. A frame that cannot be read as a rotation, or two frames of opposite
/// handedness, are not blended (the nearer one is taken).
pub fn slerp_columns(a: &M3, b: &M3, t: f64) -> M3 {
    if t <= 0.0 {
        return *a;
    }
    if t >= 1.0 {
        return *b;
    }
    let pick = || if t < 0.5 { *a } else { *b };
    let (la, lb): ([f64; 3], [f64; 3]) = (
        core::array::from_fn(|j| col_len(a, j)),
        core::array::from_fn(|j| col_len(b, j)),
    );
    if la.iter().chain(&lb).any(|l| !l.is_finite() || *l <= 1e-9) {
        return pick();
    }
    let unit = |m: &M3, l: &[f64; 3]| -> M3 { core::array::from_fn(|i| core::array::from_fn(|j| m[i][j] / l[j])) };
    let (mut ua, mut ub) = (unit(a, &la), unit(b, &lb));
    let (sa, sb) = (det(&ua).signum(), det(&ub).signum());
    if sa != sb {
        return pick();
    }
    // a mirrored frame: its last column flipped, blended as a rotation, flipped back
    if sa < 0.0 {
        for r in 0..3 {
            ua[r][2] = -ua[r][2];
            ub[r][2] = -ub[r][2];
        }
    }
    let (qa, mut qb) = (quat_of(&ua), quat_of(&ub));
    let dot: f64 = qa.iter().zip(&qb).map(|(x, y)| x * y).sum();
    if dot < 0.0 {
        qb = qb.map(|v| -v);
    }
    let q = slerp(qa, qb, t);
    let mut m = mat_of(q);
    if sa < 0.0 {
        for row in &mut m {
            row[2] = -row[2];
        }
    }
    let l: [f64; 3] = core::array::from_fn(|j| lerp(la[j], lb[j], t));
    core::array::from_fn(|i| core::array::from_fn(|j| m[i][j] * l[j]))
}

/// The unit quaternion (w, x, y, z) of a rotation matrix (columns: the rotated axes), Shepperd's method.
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
    q.map(|v| v / n)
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
    if dot > 0.9995 {
        let q: [f64; 4] = core::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
        let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
        return q.map(|v| v / n);
    }
    let th = dot.acos();
    let (s0, s1) = (((1.0 - t) * th).sin() / th.sin(), (t * th).sin() / th.sin());
    core::array::from_fn(|i| a[i] * s0 + b[i] * s1)
}

#[cfg(test)]
mod tests;
