//! One sky and sun model for every course, whatever its title (SKYLIGHT): a [`SkyLight`] is
//! derived once per course at load from what the record and its painted sky hold, and every car on the course is lit
//! from it ([`crate::RaceCarLight`]).
//!
//! * **Time**: [`crate::course_time`] (the record's, else GT1 / GT2 by their reflection image, else night where a GS
//!   course has no car light on).
//! * **Sun**: on a GT3 / GT4 course its stored car light 0 ([`SunSource::Course`], the others as
//!   [`SkyLight::extra`]: shares of the sun); on a GT1 / GT2 course and own content the painted sky's brightest spot
//!   ([`crate::CourseLook::sun`], [`SunSource::PaintedSky`]), else the
//!   fallback at [`SUN_FALLBACK_AT`] ([`SunSource::Fallback`]), at the stand-in's strength ([`STAND_IN_SUN`] with
//!   [`STAND_IN_AMBIENT`]). Every sun is lifted to at least [`SUN_MIN_ELEVATION`] (its azimuth kept).
//! * **Open level**: what the light gives D4's reference normal (about a roof, [`open_level`]) on the open road:
//!   [`DAY_OPEN`] by day, [`DUSK_SHARE`] of it at dusk. Night is not normalized: the course's own night light
//!   (the night floor, the PS1 rows) and its lamps, as before.
//! * **Floor**: the least light (ambient and the car model's floor) as a share of the open level, [`FLOOR_SHARE`].
//! * **Shade levels**: the light's level per palette row (0 the open road; 1, 2 the tunnels' darkening), relative
//!   to row 0: a GT1 / GT2 course's own rows, D4's shares elsewhere.
//! * **Env**: where a car's reflection comes from ([`EnvSource`]); **lamps**: a night course's lamps are lit.
//!
//! Render only: nothing here is stored in OVol (S8 freezes it there).

use engine_render::{DirLight, Light};
use ovol::models::records::course::{Course, TimeOfDay};

use crate::carlight::{
    D4_NORMAL_ELEVATION, D4_ROW_SHARES, NIGHT_FLOOR, STAND_IN_AMBIENT, STAND_IN_SPECULAR, STAND_IN_SUN, course_time,
    row_level,
};
use crate::look::{Title, course_light, look_of};

/// The day's open level: what the car light gives D4's reference normal on the open road, in shown units (1.0 =
/// the texel as stored). SKYLIGHT has 0.85; COAT (white cars are white,
/// not dark gray and not blown out): 1.36 with the highlight limit [`engine_render::LIMIT`], so a
/// white reference car's lit deck reads 214-226 luma (car medians) by day, 195-238 per cell.
pub const DAY_OPEN: f32 = 1.36;
/// A dusk course's open level as a share of the day's (SKYLIGHT open choice 3: about 0.7).
pub const DUSK_SHARE: f32 = 0.7;
/// The least light a car takes (its ambient and the car model's floor) as a share of the open level (SKYLIGHT
/// open choice 2: 0.55).
pub const FLOOR_SHARE: f32 = 0.55;
/// Every sun's least elevation for the cars, degrees, stored or painted.
/// 45 by the S1 gate: at 34 a low sun lights a car's back and sides so much more on one heading
/// than the other that the white references' deck spread over two headings passes 10 % (GT2 Corvette 16 / 20
/// cells); at 45 every GT1 to GT3 cell is within it.
pub const SUN_MIN_ELEVATION: f32 = 45.0;
/// The sun where a course has neither a stored sun nor a painted sky: azimuth (from +x toward +z) and elevation,
/// degrees.
pub const SUN_FALLBACK_AT: (f32, f32) = (135.0, 50.0);

/// Where a course's sun comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SunSource {
    /// A GT3 / GT4 course's stored car light 0.
    Course,
    /// The painted sky's brightest spot (GT1, GT2, own content).
    PaintedSky,
    /// Neither: [`SUN_FALLBACK_AT`].
    Fallback,
    /// A GS course with no car light on (night): no sun.
    None,
}

/// Where a car's reflection comes from on a course.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvSource {
    /// The course's own reflection map (GT2 courses: `crstim.arc` by its flags).
    CourseMap,
    /// GT2's map for the course's time of day (any other course).
    Gt2Map(TimeOfDay),
}

/// The sun (shown units: the texel as stored at 1.0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Toward the sun (unit, world, y up).
    pub toward: [f32; 3],
    pub color: [f32; 3],
    pub specular: [f32; 3],
    pub source: SunSource,
}

/// A light besides the sun (GT3 / GT4 car lights 1..3): its direction and its colors as shares of the sun's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtraLight {
    pub toward: [f32; 3],
    /// Diffuse and specular, each over the sun's (channel means; 0 when the sun has none).
    pub share: f32,
    pub specular_share: f32,
    /// The light as stored (shown units).
    pub light: DirLight,
}

/// One course's sky and sun for the cars on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyLight {
    pub time: TimeOfDay,
    pub sun: Sun,
    /// The sky's light from above and from below (shown units; the car model takes one ambient: `sky_up`).
    pub sky_up: [f32; 3],
    pub sky_down: [f32; 3],
    /// The course's own least light (shown units: GS night courses' floor; 0 none).
    pub own_floor: f32,
    /// Up to three more lights (GT3 / GT4 car lights 1..3).
    pub extra: [Option<ExtraLight>; 3],
    /// The open level (shown units; None at night: not normalized).
    pub open: Option<f32>,
    /// The floor's share of the open level.
    pub floor: f32,
    pub env: EnvSource,
    /// The light's level per palette row 0..3 as the course has it (GT1 / GT2: its rows; row 3 GT2's black ghost).
    pub rows: [f32; 4],
    /// The levels relative to row 0 (row 0 = 1): what a tunnel leaves of the open road's light.
    pub shade: [f32; 4],
    /// A night course: its lamps light the road and the cars.
    pub lamps: bool,
    /// The painted sky's brightest spot as read (unit, before the lift; None: no sky items), for the census.
    pub painted: Option<[f32; 3]>,
    /// The course's exposure (GT4: x 2; None: 1).
    pub exposure: Option<f32>,
    /// The course's title.
    pub title: Option<Title>,
}

/// The level a light gives D4's reference normal raised [`D4_NORMAL_ELEVATION`] toward the first light's azimuth:
/// the mean ambient plus every light's mean diffuse times its cosine there (D4's `d4_level` counting every light).
pub fn open_level(l: &Light) -> f32 {
    let mean = |c: [f32; 3]| (c[0] + c[1] + c[2]) / 3.0;
    let t = l.toward;
    let h = (t[0] * t[0] + t[2] * t[2]).sqrt();
    let e = D4_NORMAL_ELEVATION.to_radians();
    let n = if h > 1e-6 {
        [t[0] / h * e.cos(), e.sin(), t[2] / h * e.cos()]
    } else {
        [0.0, 1.0, 0.0]
    };
    let mut lvl = mean(l.ambient);
    for d in l.lights() {
        let u = d.toward;
        let r = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
        if r.is_normal() {
            let c = (n[0] * u[0] + n[1] * u[1] + n[2] * u[2]) / r;
            lvl += mean(d.color) * c.max(0.0);
        }
    }
    lvl
}

/// Toward azimuth `az` (from +x toward +z) and elevation `el`, degrees.
pub fn toward_at(az: f32, el: f32) -> [f32; 3] {
    let (a, e) = (az.to_radians(), el.to_radians());
    [a.cos() * e.cos(), e.sin(), a.sin() * e.cos()]
}

/// A direction's azimuth (from +x toward +z, 0..360) and elevation, degrees.
pub fn azimuth_elevation(t: [f32; 3]) -> (f32, f32) {
    let r = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt().max(1e-9);
    (
        t[2].atan2(t[0]).to_degrees().rem_euclid(360.0),
        (t[1] / r).clamp(-1.0, 1.0).asin().to_degrees(),
    )
}

/// `t` raised to at least `min_el` degrees, its azimuth kept (straight up when it has none).
pub fn lifted(t: [f32; 3], min_el: f32) -> [f32; 3] {
    let h = (t[0] * t[0] + t[2] * t[2]).sqrt();
    if h < 1e-6 {
        return [0.0, 1.0, 0.0];
    }
    let (az, el) = azimuth_elevation(t);
    if h.is_normal() && el >= min_el {
        let r = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
        return t.map(|x| x / r);
    }
    toward_at(az, min_el)
}

/// The measuring aid `GTL_SKY_TURN` (degrees, default 0): the sun and the extra lights turned about the up axis,
/// which lights a car as a car turned the other way (the light matrix's second heading). Not a setting.
fn measure_turn() -> f32 {
    std::env::var("GTL_SKY_TURN")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
}

/// `t` turned `deg` degrees about the up axis.
fn turned_y(t: [f32; 3], deg: f32) -> [f32; 3] {
    if deg == 0.0 {
        return t;
    }
    let (s, c) = deg.to_radians().sin_cos();
    [c * t[0] - s * t[2], t[1], s * t[0] + c * t[2]]
}

/// `l` with every light's diffuse and specular times `f` (the ambient and the floor kept).
pub fn sun_terms_scaled(l: Light, f: f32) -> Light {
    if f == 1.0 {
        return l;
    }
    let m = |c: [f32; 3]| c.map(|x| x * f);
    let mut out = Light {
        color: m(l.color),
        specular: m(l.specular),
        ..l
    };
    for d in out.more.iter_mut().flatten() {
        d.color = m(d.color);
        d.specular = m(d.specular);
    }
    out
}

fn mean(c: [f32; 3]) -> f32 {
    (c[0] + c[1] + c[2]) / 3.0
}

impl SkyLight {
    /// The sky light of `course`, a course of `title`, whose painted sky is brightest toward `painted` (None: no sky
    /// items, [`crate::CourseLook::sun`]).
    pub fn of(course: &Course, title: Option<Title>, painted: Option<[f32; 3]>) -> SkyLight {
        let time = course_time(course);
        let look = look_of(title);
        let exposure = course.exposure.filter(|e| e.is_finite() && *e > 0.0);
        let stored = course.lighting.as_ref().map(|l| course_light(l, None));
        let env = if title == Some(Title::Gt2) {
            EnvSource::CourseMap
        } else {
            EnvSource::Gt2Map(time)
        };
        let mut rows = [1.0, 1.0, 1.0, 0.0];
        let shade: [f32; 4];
        let (sun, sky, own_floor, extra) = match stored {
            Some(Some(l)) => {
                let s0 = mean(l.color).max(1e-6);
                let sp0 = mean(l.specular);
                let extra = l.more.map(|m| {
                    m.map(|d| ExtraLight {
                        toward: d.toward,
                        share: mean(d.color) / s0,
                        specular_share: if sp0 > 0.0 { mean(d.specular) / sp0 } else { 0.0 },
                        light: d,
                    })
                });
                rows = [1.0, 1.0, D4_ROW_SHARES[2], 1.0];
                shade = rows;
                (
                    Sun {
                        toward: lifted(l.toward, SUN_MIN_ELEVATION),
                        color: l.color,
                        specular: l.specular,
                        source: SunSource::Course,
                    },
                    l.ambient,
                    l.floor,
                    extra,
                )
            }
            Some(None) => {
                rows = [1.0, 1.0, D4_ROW_SHARES[2], 1.0];
                shade = rows;
                (
                    Sun {
                        toward: [0.0, 1.0, 0.0],
                        color: [0.0; 3],
                        specular: [0.0; 3],
                        source: SunSource::None,
                    },
                    [NIGHT_FLOOR; 3],
                    NIGHT_FLOOR,
                    [None; 3],
                )
            }
            None => {
                // a PS1 course or own content: the painted sun, the stand-in's strength, the course's rows
                for (c, lv) in rows.iter_mut().take(3).enumerate() {
                    if let Some(r) = look.car_light_row(course, c) {
                        *lv = row_level(&r);
                    }
                }
                let r0 = rows[0];
                shade = rows.map(|r| if r0 > 1e-6 { r / r0 } else { r });
                // (a night sky's bright spot is a lamp or the moon, not a sun: night keeps the fallback, as before)
                let (toward, source) = match painted.filter(|_| time != TimeOfDay::Night) {
                    Some(p) => (lifted(p, SUN_MIN_ELEVATION), SunSource::PaintedSky),
                    None => (toward_at(SUN_FALLBACK_AT.0, SUN_FALLBACK_AT.1), SunSource::Fallback),
                };
                (
                    Sun {
                        toward,
                        color: [STAND_IN_SUN; 3],
                        specular: [STAND_IN_SUN * STAND_IN_SPECULAR; 3],
                        source,
                    },
                    [STAND_IN_AMBIENT; 3],
                    0.0,
                    [None; 3],
                )
            }
        };
        let open = match time {
            TimeOfDay::Day => Some(DAY_OPEN),
            TimeOfDay::Dusk => Some(DAY_OPEN * DUSK_SHARE),
            TimeOfDay::Night => None,
        };
        let lamps = time == TimeOfDay::Night;
        let turn = measure_turn();
        let sun = Sun {
            toward: turned_y(sun.toward, turn),
            ..sun
        };
        let extra = extra.map(|e| {
            e.map(|e| ExtraLight {
                toward: turned_y(e.toward, turn),
                light: DirLight {
                    toward: turned_y(e.light.toward, turn),
                    ..e.light
                },
                ..e
            })
        });
        SkyLight {
            time,
            sun,
            sky_up: sky,
            // no ground bounce is stored: the sky from below as from above (the car model takes one ambient)
            sky_down: sky,
            own_floor,
            extra,
            open: if sun.source == SunSource::None { None } else { open },
            floor: FLOOR_SHARE,
            env,
            rows,
            shade,
            lamps,
            painted,
            exposure,
            title,
        }
    }

    /// The sun shining on the cars (by day and at dusk; None at night): the sky probe's sun spot (COAT).
    pub fn shining(&self) -> Option<&Sun> {
        (self.open.is_some() && self.sun.source != SunSource::None).then_some(&self.sun)
    }

    /// The light every car on the course takes on the open road (shown units, row 0, before the shade): the
    /// [`SkyLight::stored`] light scaled so D4's reference normal gets the open level ([`open_level`], every light
    /// counted), then the ambient and the floor raised to at least [`SkyLight::floor`] x the open level. At night
    /// (no open level) the light as stored.
    pub fn car_light(&self) -> Light {
        let base = self.stored();
        let Some(open) = self.open else { return base };
        let lvl = open_level(&base);
        let k = if lvl.is_normal() && lvl > 0.0 { open / lvl } else { 1.0 };
        let mut l = base.scaled(k);
        let f = self.floor * open;
        l.ambient = l.ambient.map(|a| a.max(f));
        l.floor = l.floor.max(f);
        // the raised ambient taken back off the lights, so the reference normal still gets the open level (the sun
        // side then stays under the roof whatever the heading)
        let amb = mean(l.ambient);
        let lights = open_level(&l) - amb;
        let s = if lights > 1e-6 {
            ((open - amb) / lights).clamp(0.0, 1.0)
        } else {
            1.0
        };
        sun_terms_scaled(l, s)
    }

    /// The light as the course gives it (shown units, row 0 of a PS1 course at its own level): the sun, the extra
    /// lights, the sky's ambient and the course's floor; nothing normalized.
    pub fn stored(&self) -> Light {
        let mut more = [None; 3];
        for (m, e) in more.iter_mut().zip(self.extra.iter()) {
            *m = e.map(|e| e.light);
        }
        Light {
            toward: self.sun.toward,
            color: self.sun.color,
            ambient: self.sky_up,
            specular: self.sun.specular,
            more,
            floor: self.own_floor,
        }
    }
}

#[cfg(test)]
mod tests;
