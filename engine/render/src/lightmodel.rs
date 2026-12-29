//! The light models' math on the CPU, the same steps `mesh.wgsl` takes: for tests, tools and callers that want a
//! material's light without drawing.

use crate::math::dot;
use crate::scene::{Knee, LIMIT, Light, SPECULAR_TOP, SPECULAR_TOP_PLAIN, Shading};

fn unit(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { a.map(|x| x / l) } else { a }
}

/// The specular model's light sum at unit normal `n` (world), `back` toward the infinite viewer (unit, world): in the
/// frame light's units (exposed: the frame's `exposure` divides the light, the clamp and the floor; the emission is
/// divided here), so `sum x exposure` is the light as the title shows it.
pub fn specular_sum(s: &Shading, l: &Light, n: [f32; 3], back: [f32; 3], exposure: f32) -> [f32; 3] {
    let e = if exposure.is_finite() && exposure > 0.0 {
        exposure
    } else {
        1.0
    };
    let mut sum: [f32; 3] = if s.terms {
        std::array::from_fn(|k| s.emission[k] / e + s.ambient[k] * l.ambient[k])
    } else {
        l.ambient
    };
    for d in l.lights() {
        let t = unit(d.toward);
        let nl = dot(n, t).max(0.0);
        let h = unit([t[0] + back[0], t[1] + back[1], t[2] + back[2]]);
        let nh = dot(n, h).max(0.0);
        for (k, x) in sum.iter_mut().enumerate() {
            let md = if s.terms { s.diffuse[k] } else { 1.0 };
            *x += md * d.color[k] * nl;
            if s.terms && s.power > 0.0 {
                *x += s.specular[k] * d.specular[k] * nh.powf(s.power);
            }
        }
    }
    let top = if s.terms { SPECULAR_TOP } else { SPECULAR_TOP_PLAIN } / e;
    sum.map(|x| {
        let x = x.clamp(0.0, top);
        if s.floor() { x.max(l.floor) } else { x }
    })
}

/// How white a vertex color is to the specular model: 1 at or over 0.98 in every channel, 0 at 0.96 and under.
pub fn whiteness(vertex: [f32; 3]) -> f32 {
    ((vertex[0].min(vertex[1]).min(vertex[2]) - 0.98) / 0.02).clamp(0.0, 1.0)
}

/// The specular model's factor on a color: `mix(1 / exposure, sum, whiteness)` (times the frame's exposure after: a
/// baked vertex color shows as it is, a white one by the light).
pub fn specular_factor(sum: [f32; 3], vertex: [f32; 3], exposure: f32) -> [f32; 3] {
    let e = if exposure.is_finite() && exposure > 0.0 {
        exposure
    } else {
        1.0
    };
    let w = whiteness(vertex);
    sum.map(|s| 1.0 / e + (s - 1.0 / e) * w)
}

/// The reflection's Schlick weight at `cos = N . V`: never under 1, at most 1.6.
pub fn reflection_weight(f0: f32, cos: f32) -> f32 {
    let f0 = f0.clamp(0.0, 1.0);
    let ct = cos.clamp(0.0, 1.0);
    let f = f0 + (1.0 - f0) * (1.0 - ct).powi(5);
    let fm = f0 + (1.0 - f0) * 0.03125;
    (f / fm.max(1e-4)).clamp(1.0, 1.6)
}

/// The highlight limit (`DrawItem::highlight`, [`LIMIT`]): a lit color as shown with nothing added.
pub fn highlight(c: [f32; 3]) -> [f32; 3] {
    limit(c, [0.0; 3])
}

/// The highlight limit of paint `c` (as shown) with the coat `add` over it: the coat cut by its cut over bright
/// paint, then each channel eased from [`LIMIT`]'s shoulder toward its ceiling. `mesh.wgsl` `limit`.
pub fn limit(c: [f32; 3], add: [f32; 3]) -> [f32; 3] {
    let l = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    let (a, b0) = LIMIT.ramp;
    let x = ((l - a) / (b0 - a)).clamp(0.0, 1.0);
    let b = x * x * (3.0 - 2.0 * x);
    let t = LIMIT.shoulder;
    let r = (LIMIT.ceiling - t).max(1e-3);
    std::array::from_fn(|k| {
        let s = c[k] + add[k] * (1.0 - LIMIT.cut * b);
        if s > t { t + r * (1.0 - (-(s - t) / r).exp()) } else { s }
    })
}

/// The highlight limit's cap on a specular sum `spec` over the rest of the light sum `rest`, per channel.
pub fn spec_capped(spec: [f32; 3], rest: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| spec[k].min(crate::SPEC_SHARE * rest[k].max(0.0)))
}

/// A paint knee with the values `kn` (`mesh.wgsl` `knee`): paint `c` with reflection `add` over it.
pub fn knee(kn: &Knee, c: [f32; 3], add: [f32; 3]) -> [f32; 3] {
    let l = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    let (a, b0) = kn.ramp;
    let x = ((l - a) / (b0 - a)).clamp(0.0, 1.0);
    let b = x * x * (3.0 - 2.0 * x);
    let t = kn.shoulder;
    let r = (kn.ceiling - t).max(1e-3);
    std::array::from_fn(|k| {
        let s = c[k] + add[k] * (1.0 - kn.cut * b);
        let kk = if s > t { t + r * (1.0 - (-(s - t) / r).exp()) } else { s };
        (c[k] + add[k]) + (kk - (c[k] + add[k])) * b
    })
}

#[cfg(test)]
mod tests;
