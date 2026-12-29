//! A car's body box from its record's model: the LOD 0 parts' positions
//! as stored (no part transform), the wheel parts left out; then the floor set to y = 0.

use ovol::models::records::car::Car;
use ovol::models::records::mesh::Positions;

fn each(p: &Positions, mut f: impl FnMut([f32; 3])) {
    match p {
        Positions::F32(v) => v.iter().for_each(|q| f(*q)),
        Positions::Q16 { offset, scale, data } => data
            .iter()
            .for_each(|q| f(std::array::from_fn(|k| offset[k] + scale[k] * f32::from(q[k])))),
    }
}

/// The LOD 0 body box (meters), lowest y moved to 0.
pub fn body_box(car: &Car) -> Result<([f32; 3], [f32; 3]), String> {
    let v = &car.visual;
    let wheel_parts: Vec<u32> = v.wheels.iter().flat_map(|w| w.parts.iter().copied()).collect();
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (pi, p) in v.body.parts.iter().enumerate() {
        if p.lod != Some(0) || wheel_parts.contains(&(pi as u32)) {
            continue;
        }
        let m = v
            .body
            .meshes
            .get(p.mesh as usize)
            .ok_or_else(|| format!("{}: part {pi} names mesh {} it does not have", car.id, p.mesh))?;
        each(&m.positions, |q| {
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        });
    }
    if lo[0] > hi[0] {
        return Err(format!("{}: no LOD 0 body", car.id));
    }
    hi[1] -= lo[1];
    lo[1] = 0.0;
    Ok((lo, hi))
}
