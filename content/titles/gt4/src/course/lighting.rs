//! A course's lighting (`Course.lighting`) from its `Env0` section (slot 0x80 / 4) and the runway's
//! lamps (`RNW4` table 4). GT4 keeps GT3's Env0 form for these
//! blocks; values as stored, in the course file's frame.
//!
//! * Car lights: four 0x80-byte blocks at +0xD0 (toward +0x00, colors +0x10 / +0x20 / +0x30, renderer parameters
//!   0 / 1 / 4), all four kept in place (lamps index them by kind), `on` from flags bit k.
//! * Lamp kinds: the same blocks' falloff +0x4C, cone +0x50 (degrees, 180 all round), attenuation +0x54
//!   (0038E7C8).
//! * Scene lights: four 0x50-byte blocks at +0xAD0, all four in place, `on` from flags bit 11 + i (00397F18).
//! * Fog +0x60, reflection fog +0xC40 (the road reflection's mirrored scenery; 00397DA0's form: color +0,
//!   terms +0x10 / +0x14).
//! * The car shadow's color +0xA60..+0xA6C.
//! * Lamps: `RNW4` table 4 (+0x40 count, +0x68 offset from the tag), 32 bytes: kind, axis, position, and +0x1C
//!   (0: full strength; else the kind's attenuation).

use ovol::format::Error;
use ovol::models::records::course::{Fog, Lamp, LampKind, Light, Lighting, SkyLightRec, TimeOfDay};

use crate::draw::mdls::{f32at, u16at, u32at};

/// The environment's slot.
pub const SLOT_ENV: usize = 0x80 / 4;
/// The fewest Env0 bytes the reader needs (through the reflection fog).
const ENV_LEN: usize = 0xC58;

/// The lighting from the `Env0` section `env` and the runway section `rnw4` (both from their tags).
pub fn lighting(env: &[u8], rnw4: &[u8]) -> Result<Lighting, Error> {
    if env.get(..4) != Some(b"Env0".as_slice()) {
        return Err(Error("slot 0x80: no Env0 tag".into()));
    }
    if env.len() < ENV_LEN {
        return Err(Error(format!("Env0: {:#x} bytes, {ENV_LEN:#x} wanted", env.len())));
    }
    let f = |o: usize| f32at(env, o);
    let v3 = |o: usize| -> Result<[f32; 3], Error> { Ok([f(o)?, f(o + 4)?, f(o + 8)?]) };
    let v4 = |o: usize| -> Result<[f32; 4], Error> { Ok([f(o)?, f(o + 4)?, f(o + 8)?, f(o + 12)?]) };
    let flags = u32at(env, 0x10)?;
    let light = |b: usize, bit: usize| -> Result<Light, Error> {
        Ok(Light {
            toward: v3(b)?,
            colors: [v4(b + 0x10)?, v4(b + 0x20)?, v4(b + 0x30)?],
            on: flags >> bit & 1 != 0,
        })
    };
    let fog = |b: usize| -> Result<Fog, Error> {
        Ok(Fog {
            color: v3(b)?,
            terms: [f(b + 0x10)?, f(b + 0x14)?],
        })
    };
    let mut car_lights = Vec::with_capacity(4);
    let mut lamp_kinds = Vec::with_capacity(4);
    for k in 0..4 {
        let b = 0xD0 + 0x80 * k;
        car_lights.push(light(b, k)?);
        lamp_kinds.push(LampKind {
            cone_rad: f(b + 0x50)?.to_radians(),
            falloff: f(b + 0x4C)?,
            attenuation: v3(b + 0x54)?,
        });
    }
    let scene_lights = (0..4)
        .map(|i| light(0xAD0 + 0x50 * i, 11 + i))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Lighting {
        car_lights,
        scene_lights,
        fog: Some(fog(0x60)?),
        reflection_fog: Some(fog(0xC40)?),
        shadow_color: Some(v4(0xA60)?),
        lamp_kinds,
        lamps: lamps(rnw4)?,
    })
}

/// The frame scale (`Course.exposure`) from the `Env0` section `env`: +0x38 (1.999997 to 2.0 as stored, every
/// course).
/// `RacePS2Base::render_world` multiplies the drawn 3D frame by it (0033E828 -> 00342580, ALPHA `Cd x FIX`)
/// and 0038EFF8 divides the car lights and the car ambient (+0xEF0) by it when it loads them.
pub fn exposure(env: &[u8]) -> Result<f32, Error> {
    if env.get(..4) != Some(b"Env0".as_slice()) {
        return Err(Error("slot 0x80: no Env0 tag".into()));
    }
    let e = f32at(env, 0x38)?;
    if !(e.is_finite() && e > 0.0) {
        return Err(Error(format!("Env0 +0x38: frame scale {e}")));
    }
    Ok(e)
}

/// The course's time of day from the `Env0` section `env` ([`TimeOfDay::gt4`]: car light 0's direction +0xD0 and
/// the flags +0x10).
pub fn time(env: &[u8]) -> Result<TimeOfDay, Error> {
    if env.get(..4) != Some(b"Env0".as_slice()) {
        return Err(Error("slot 0x80: no Env0 tag".into()));
    }
    let sun = [f32at(env, 0xD0)?, f32at(env, 0xD4)?, f32at(env, 0xD8)?];
    Ok(TimeOfDay::gt4(sun, u32at(env, 0x10)?))
}

/// The course's shade levels (`Course.sky_light`, [`SkyLightRec`]) from the `Env0` section `env`: +0xAB0 / +0xAB8
/// the light shadow's F lit and shaded (003983E0); the car light terms' levels with no sun and no sky
/// (00398210 -> 00397FF8: ambient +0xAC8 / +0xACC, diffuse +0xAB4 / +0xABC, specular +0xAC0 / +0xAC4);
/// the car ambient +0xEF0 (0040A1D0), all as stored.
pub fn sky_light(env: &[u8]) -> Result<SkyLightRec, Error> {
    if env.get(..4) != Some(b"Env0".as_slice()) {
        return Err(Error("slot 0x80: no Env0 tag".into()));
    }
    let f = |o: usize| f32at(env, o);
    Ok(SkyLightRec {
        shadow: [f(0xAB0)?, f(0xAB8)?],
        no_sun: [f(0xAC8)?, f(0xAB4)?, f(0xAC0)?],
        no_sky: [f(0xACC)?, f(0xABC)?, f(0xAC4)?],
        ambient: Some([f(0xEF0)?, f(0xEF4)?, f(0xEF8)?, f(0xEFC)?]),
    })
}

/// `RNW4` table 4: the course lamps.
fn lamps(d: &[u8]) -> Result<Vec<Lamp>, Error> {
    let n = usize::from(u16at(d, 0x40)?);
    let o = u32at(d, 0x68)? as usize;
    if n > 0 && o.checked_add(32 * n).is_none_or(|end| end > d.len()) {
        return Err(Error(format!("RNW4 lamps: {n} at {o:#x} past the section")));
    }
    (0..n)
        .map(|i| {
            let b = o + 32 * i;
            let f = |x: usize| f32at(d, b + x);
            let kind = u32at(d, b)?;
            if kind > 3 {
                return Err(Error(format!("RNW4 lamp {i}: kind {kind}")));
            }
            Ok(Lamp {
                kind: kind as u8,
                axis: [f(4)?, f(8)?, f(12)?],
                position_m: [f(16)?, f(20)?, f(24)?],
                distance_law: f(28)? != 0.0,
            })
        })
        .collect()
}
