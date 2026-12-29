//! A course's lighting (`Course.lighting`) from its `Env0` section (slot 0x80) and the road's lamps
//! (`GTRW` +0x58 count, +0x5C table). Values as stored, in the course file's frame.
//!
//! * Car lights: four 0x80-byte blocks at +0xD0 (toward +0x00, colors +0x10 / +0x20 / +0x30 as handed to the
//!   renderer as parameters 0 / 1 / 4), all four kept in place (lamps index them by kind), `on` from flags bit k.
//! * Lamp kinds: the same blocks' spot exponent +0x4C, cutoff +0x50 (degrees, 180 no cone), attenuation +0x54.
//! * Scene lights: four 0x50-byte blocks at +0xAD0, all four in place, `on` from flags bit 11 + i
//!   (`course_env_set_course_lights`): what lights the course's lit packets; the car lights light only the cars.
//! * Fog +0x60, reflection fog +0xC40 (one 0x18-byte form: color, a word, then the two terms +0x10 / +0x14 the game
//!   hands to `gfx_set_fog_params` as start and amount).
//! * The car shadow's color +0xA60 (r, g, b) and alpha +0xA6C.
//! * Lamps: `GTRW` table +0x5C, 32 bytes (kind, axis, position, radius); radius 0 is a light at full strength whose
//!   position is a direction (gt3-decomp `CarRenderCtx::setup`), so `distance_law = radius != 0`.

use ovol::format::Error;
use ovol::models::records::course::{Fog, Lamp, LampKind, Light, Lighting, SkyLightRec, TimeOfDay};

use super::file::{CourseFile, SLOT_ROAD};
use crate::draw::files::Rd;

/// The environment's slot.
pub const SLOT_ENV: usize = 0x80;
/// The fewest Env0 bytes the reader needs (through the reflection fog).
const ENV_LEN: usize = 0xC58;

/// The lighting of course file `c` (None: no `Env0` section).
pub fn lighting(c: &CourseFile) -> Result<Option<Lighting>, Error> {
    let Some(s) = c.section(SLOT_ENV) else {
        return Ok(None);
    };
    if s.tag != "Env0" {
        return Err(Error(format!("slot 0x80: tag {:?}, not Env0", s.tag)));
    }
    if s.len < ENV_LEN {
        return Err(Error(format!("Env0: {:#x} bytes, {ENV_LEN:#x} wanted", s.len)));
    }
    let d = Rd(&c.data);
    let e = s.at;
    let f = |o: usize| d.u32(e + o).map(f32::from_bits);
    let v3 = |o: usize| -> Result<[f32; 3], Error> { Ok([f(o)?, f(o + 4)?, f(o + 8)?]) };
    let v4 = |o: usize| -> Result<[f32; 4], Error> { Ok([f(o)?, f(o + 4)?, f(o + 8)?, f(o + 12)?]) };
    let flags = d.u32(e + 0x10)?;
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
    let shadow = v3(0xA60)?;
    Ok(Some(Lighting {
        car_lights,
        scene_lights,
        fog: Some(fog(0x60)?),
        reflection_fog: Some(fog(0xC40)?),
        shadow_color: Some([shadow[0], shadow[1], shadow[2], f(0xA6C)?]),
        lamp_kinds,
        lamps: lamps(c)?,
    }))
}

/// The course's time of day from its `Env0` flags (+0x10; [`TimeOfDay::gt3`], as GT3 picks the cars' model set;
/// None: no `Env0` section).
pub fn time(c: &CourseFile) -> Result<Option<TimeOfDay>, Error> {
    let Some(s) = c.section(SLOT_ENV) else {
        return Ok(None);
    };
    if s.tag != "Env0" {
        return Err(Error(format!("slot 0x80: tag {:?}, not Env0", s.tag)));
    }
    Ok(Some(TimeOfDay::gt3(Rd(&c.data).u32(s.at + 0x10)?)))
}

/// The course's shade levels (`Course.sky_light`, [`SkyLightRec`]) from `Env0` +0xAB0..+0xACC (the light shadow's
/// F lit +0xAB0 and shaded +0xAB8; the term levels at GT4's
/// offsets, GT4 keeping GT3's Env0 form). No car ambient block is read (`ambient` None). None: no `Env0` section.
pub fn sky_light(c: &CourseFile) -> Result<Option<SkyLightRec>, Error> {
    let Some(s) = c.section(SLOT_ENV) else {
        return Ok(None);
    };
    if s.tag != "Env0" {
        return Err(Error(format!("slot 0x80: tag {:?}, not Env0", s.tag)));
    }
    if s.len < ENV_LEN {
        return Err(Error(format!("Env0: {:#x} bytes, {ENV_LEN:#x} wanted", s.len)));
    }
    let d = Rd(&c.data);
    let f = |o: usize| d.u32(s.at + o).map(f32::from_bits);
    Ok(Some(SkyLightRec {
        shadow: [f(0xAB0)?, f(0xAB8)?],
        no_sun: [f(0xAC8)?, f(0xAB4)?, f(0xAC0)?],
        no_sky: [f(0xACC)?, f(0xABC)?, f(0xAC4)?],
        ambient: None,
    }))
}

/// The road's lamps (`GTRW` +0x58 count, +0x5C offset from the tag; none without a `GTRW`).
fn lamps(c: &CourseFile) -> Result<Vec<Lamp>, Error> {
    let Some(s) = c.section(SLOT_ROAD).filter(|s| s.tag == "GTRW") else {
        return Ok(Vec::new());
    };
    let d = Rd(&c.data);
    let (n, o) = (d.us(s.at + 0x58)?, d.us(s.at + 0x5C)?);
    if n > 0 && o.checked_add(32 * n).is_none_or(|end| end > s.len) {
        return Err(Error(format!("GTRW lamps: {n} at {o:#x} past the section")));
    }
    (0..n)
        .map(|i| {
            let b = s.at + o + 32 * i;
            let f = |x: usize| d.u32(b + x).map(f32::from_bits);
            let kind = d.u32(b)?;
            if kind > 3 {
                return Err(Error(format!("GTRW lamp {i}: kind {kind}")));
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
