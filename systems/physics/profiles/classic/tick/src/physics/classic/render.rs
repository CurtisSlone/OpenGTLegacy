//! T14 on typed data: GT2's stage I, `800133F0` (car_render_transform_smoke_spawn),
//! per car after the clock: the render matrix and world position from the body (`8001336C`), the
//! ground plane's matrix at last tick's position, the render velocity, the center-of-gravity offset through the
//! matrix (the GTE's `MVMVA`, `800813C4`), the wheel contact points, a smoke puff per wheel whose emitter intensity
//! is >= 128 (`80016830`; the spawn point through the car matrix: `8007AF18` -> `8008211C`, the GTE's split 32-bit
//! vector product), and the players' rumble words.
//!
//! The GTE work is written out as integers (the operations' saturation and shifts kept), as the collisions' wall test
//! does. (exact against the 05357 slice capture, open loop on the stage-I windows and in the
//! closed loop every tick; the puff pool against the side capture.)

use crate::components::car::GroundPlane;
use crate::components::car::{ControlSource, RigidBody};
use crate::components::effects::SmokePool;
use crate::components::presentation::{AudioInputs, RenderPose, Rumble};
use race::components::LapProgress;
use crate::components::spec::CarSpec;
use crate::components::wheel::Suspension;
use crate::resources::PadRumble;
use classic_core::units::{Basis, Classic, CourseLen, Q12, Transform, Vec3};

use super::marks::render::{Branch, reach};

/// `8001336C`: a render matrix from a physics position and a basis (rows forward, lateral, up as stored at
/// car+0x694: x, z, y): translation (x, up, -y) x 16 in course units, the rotation's columns from the basis rows.
pub fn render_matrix(x: i32, y: i32, up: i32, b: &Basis<Q12>) -> Transform<Q12, CourseLen> {
    let s = |v: Q12| Q12(v.0 as i16 as i32);
    let n = |v: Q12| Q12((v.0 as i16 as i32).wrapping_neg() as i16 as i32);
    Transform {
        rotation: [
            [s(b.lateral.x), s(b.up.x), n(b.forward.x)],
            [s(b.lateral.z), s(b.up.z), n(b.forward.z)],
            [n(b.lateral.y), n(b.up.y), s(b.forward.y)],
        ],
        translation: Vec3 {
            x: CourseLen(x.wrapping_shl(4)),
            y: CourseLen(up.wrapping_shl(4)),
            z: CourseLen(y.wrapping_neg().wrapping_shl(4)),
        },
    }
}

fn rot(m: &Transform<Q12, CourseLen>) -> [[i64; 3]; 3] {
    core::array::from_fn(|i| core::array::from_fn(|j| m.rotation[i][j].0 as i16 as i64))
}

/// `800813C4` with v = (0, 0, z): the GTE's `MVMVA` without the shift (sf = 0), the MAC registers read: each row's
/// third element x z, low 32 bits.
pub fn apply_z(m: &Transform<Q12, CourseLen>, z: i16) -> [i32; 3] {
    let r = rot(m);
    core::array::from_fn(|i| (r[i][2] * z as i64) as i32)
}

/// `8008211C` (ApplyMatrixLV + translation): the 32-bit vector split into 12-bit low and middle parts and the top
/// byte; low through `MVMVA` with the shift (IR saturated), the top without the shift (IR saturated) x 4096, the
/// middle without the shift (MAC), plus the translation; 32-bit wrapping sums.
pub fn apply_lv(m: &Transform<Q12, CourseLen>, v: [i32; 3]) -> [i32; 3] {
    // BIG-COURSES: the one split product (crate::range); car-local vectors never reach the clamp, so wide
    // math and GT2's give the same product here
    crate::range::split_product_with(
        &rot(m),
        v,
        [m.translation.x.0, m.translation.y.0, m.translation.z.0],
        false,
    )
}

/// The render transform's inputs for one car.
pub struct RenderInputs<'a> {
    pub spec: &'a CarSpec<Classic>,
    pub body: &'a RigidBody<Classic>,
    pub plane: &'a GroundPlane<Classic>,
    pub susp: &'a Suspension<Classic>,
    /// The probe's section word (car+0x62C as s32: the hint and the half after it, 0 in every capture).
    pub section: i32,
}

/// The pose part of `800133F0` for one car: everything but the smoke and the rumble.
pub fn render_pose(inp: &RenderInputs, pose: &mut RenderPose<Classic>) {
    if pose.head_0e != 0 {
        pose.head_0f = 0;
    }
    pose.section = inp.section;
    pose.previous_translation = pose.transform.translation;
    let b = inp.body;
    pose.transform = render_matrix(b.position.x.0, b.position.y.0, b.position.z.0, &b.basis);
    let p = inp.plane;
    pose.ground_transform = render_matrix(
        b.previous_position_xz[0].0,
        b.previous_position_xz[1].0,
        p.height.0,
        &p.basis,
    );
    let (t, q) = (pose.transform.translation, pose.previous_translation);
    pose.velocity = Vec3 {
        x: CourseLen(t.x.0.wrapping_sub(q.x.0)),
        y: CourseLen(t.y.0.wrapping_sub(q.y.0)),
        z: CourseLen(t.z.0.wrapping_sub(q.z.0)),
    };
    let off = apply_z(&pose.transform, inp.spec.geometry.cg_offset.0 as i16).map(|v| v >> 8);
    for tr in [&mut pose.transform.translation, &mut pose.ground_transform.translation] {
        tr.x.0 = tr.x.0.wrapping_add(off[0]);
        tr.y.0 = tr.y.0.wrapping_add(off[1]);
        tr.z.0 = tr.z.0.wrapping_add(off[2]);
    }
    for k in 0..4 {
        let c = &mut pose.wheel_contacts.0[k];
        let reference = inp.spec.suspension.0[k >> 1].stroke_ref.0 as i16;
        let stroke = inp.susp.stroke.0[k].0 as i16;
        let (s0, s1, s2, s3) = (c[4], c[5], c[6], c[7]);
        *c = [s0, s1, s2, s3, s0, s1, s2, s3];
        c[1] = reference.wrapping_sub(stroke);
    }
}

/// The smoke part of `800133F0` for one car: a puff per wheel whose intensity is >= 128, at the wheel's contact point
/// through the car's (offset) render matrix; scale 0, life = intensity x 16, angle from the position's bits.
pub fn spawn_smoke(
    pose: &RenderPose<Classic>,
    audio: &AudioInputs,
    fields_per_frame: u16,
    fade_cycle: &[i16; 16],
    pool: &mut SmokePool<Classic>,
) {
    for k in 0..4 {
        let intensity = audio.smoke.0[k][0];
        if (intensity as i8) >= 0 {
            continue;
        }
        let Some(i) = pool.allocate(0, fields_per_frame, fade_cycle) else {
            reach(if fields_per_frame < 2 {
                Branch::SmokeNoPuffs
            } else {
                Branch::SmokePoolFull
            });
            continue;
        };
        reach(Branch::SmokeSpawned);
        let c = &pose.wheel_contacts.0[k];
        let p = apply_lv(
            &pose.transform,
            [(c[0] as i32) << 4, (c[1] as i32) << 4, (c[2] as i32) << 4],
        );
        let e = &mut pool.puffs[i];
        e.position = Vec3 {
            x: CourseLen(p[0]),
            y: CourseLen(p[1]),
            z: CourseLen(p[2]),
        };
        e.angle = ((p[2] as u16) ^ ((p[0] as u16) ^ (p[1] as u16))) as i16;
        e.scale = 0;
        e.life = (intensity as u16) << 4;
    }
}

/// The rumble part of `800133F0` for one car (after its wheels): a live player car's levels into its pad's words.
pub fn rumble_words(
    source: ControlSource,
    replay: bool,
    vibration: &[bool; 2],
    laps: &LapProgress,
    rumble: &Rumble,
    pads: &mut [PadRumble; 2],
) {
    if replay {
        reach(Branch::RumbleReplay);
        return;
    }
    let ControlSource::Player(p) = source else { return };
    // (GT2 has two pads)
    let Some(pad) = pads.get_mut(p.0 as usize) else { return };
    pad.keep_alive = 2;
    let finished = laps.finish_time.is_some_and(|t| t.0 != 0);
    if !vibration[p.0 as usize] || finished {
        reach(Branch::RumbleOff);
        pad.jog = 0;
        pad.big = 0;
        pad.small = 0;
    } else {
        reach(Branch::RumbleWords);
        pad.jog = rumble.jog;
        pad.big = (rumble.big as u16) << 4;
        pad.small = (rumble.small as u16) << 4;
    }
}

#[cfg(test)]
mod tests;
