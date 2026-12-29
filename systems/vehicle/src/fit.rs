//! The stand-in hull fitted to a car's body box and axles, as the model box race start reads:
//! every hull vertex maps linearly from the hull's LOD 0 box
//! to the car's, so the fitted LOD 0 box is the car's box in the level's units; the level's scale rises until every
//! coordinate fits in 32,000 units; the wheel centers come from the axles (1/4096 m).

use ovol::models::records::gt2_classic::CarModelBox;

/// `lo + (hi - lo) x (setting - 1) / (steps - 1)` truncating, `lo` for fewer than two steps, stored as a byte
/// (GT2's `800778D4`; setting 0 wraps). The builder's fit and the presenter's stock settings both use it.
#[inline]
pub fn interp(lo: u8, hi: u8, steps: u8, setting: u8) -> u8 {
    let (lo, hi, steps, setting) = (i32::from(lo), i32::from(hi), i32::from(steps), i32::from(setting));
    if steps < 2 {
        return lo as u8;
    }
    lo.wrapping_add(
        hi.wrapping_sub(lo)
            .wrapping_mul(setting.wrapping_sub(1))
            .wrapping_div(steps - 1),
    ) as u8
}

/// One axle of the fitted model: meters, GT2's frame (-z front).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxleFit {
    pub menu_x: f32,
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub z: f32,
}

/// The axles from the spec's wheelbase, tracks, tire radii and widths and ride heights.
/// `width_code` is the GT2 tire width code of each axle (the presented rows').
pub fn axles(
    wheelbase_m: f64,
    track_m: [f64; 2],
    radius_m: [f64; 2],
    ride_m: [f64; 2],
    width_code: [u8; 2],
) -> [AxleFit; 2] {
    std::array::from_fn(|k| {
        let z = if k == 0 {
            -wheelbase_m as f32 / 2.0
        } else {
            wheelbase_m as f32 / 2.0
        };
        let x = track_m[k] as f32 / 2.0;
        let radius = radius_m[k] as f32;
        let half_tire = ((i32::from(width_code[k]) * 40960 + 20480) / 1000) >> 1;
        let model_x = (x * 4096.0).round() as i32 + half_tire;
        let track_mm = (((model_x - half_tire) * 1000) >> 11) & -2;
        let menu_x = ((track_mm << 12) / 2000) as f32 / 4096.0;
        AxleFit {
            menu_x,
            x: model_x as f32 / 4096.0,
            y: radius - ride_m[k] as f32,
            radius,
            z,
        }
    })
}

fn unit(s: u16) -> f32 {
    2f32.powi(i32::from(s) - 16) / 4096.0
}

/// The fitted hull's model box: `hull` the stand-in's box (its LOD 0 scale), `lo..hi` the car's body box (meters,
/// floor at y = 0), `car` the presented code.
pub fn model_box(car: u32, hull: &CarModelBox, lo: [f32; 3], hi: [f32; 3], axles: &[AxleFit; 2]) -> CarModelBox {
    let big = lo.iter().chain(hi.iter()).fold(0f32, |a, &x| a.max(x.abs()));
    let mut scale = hull.scale;
    while big / unit(scale) > 32000.0 {
        scale += 1;
    }
    let u = unit(scale);
    let q = |x: f32| (x * 4096.0).round() as i16;
    CarModelBox {
        car,
        x: [(lo[0] / u).round() as i16, (hi[0] / u).round() as i16],
        z: [(lo[2] / u).round() as i16, (hi[2] / u).round() as i16],
        scale,
        wheel_x: [q(-axles[0].x), q(-axles[1].x)],
        wheel_z: [q(axles[0].z), q(axles[0].z), q(axles[1].z), q(axles[1].z)],
    }
}
