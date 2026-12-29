//! One car-light rule on every course (CARFIX, the car look).
//!
//! A race car takes the light of the course it is on, whatever its title:
//!
//! * **GT3 and GT4 courses**: their own stored car light (CARLIGHT2: every light that is on, up to four, with
//!   their speculars, the ambients summed and the roof floor; divided by the course's exposure as GT4 does,
//!   [`crate::course_light`]); a course with none on (night routes) takes the night floor, an ambient of
//!   [`NIGHT_FLOOR`] after the exposure. The course frame goes to the car's draw program too, so GT4's light-shadow
//!   hull draws on courses that store a shadow color.
//! * **GT1 and GT2 courses** store no car light (their cars are unlit): the lit cars (GT3, GT4) take a stand-in,
//!   [`STAND_IN_AMBIENT`] plus a [`STAND_IN_SUN`] sun at [`STAND_IN_SUN_AT`] with a specular of
//!   [`STAND_IN_SPECULAR`] of it, times the level of the GT2 palette row under the car, so tunnels and night
//!   courses darken them as they darken the PS1 cars.
//!
//! The lit cars draw with the renderer's car model (`engine_render::LightModel::Specular`, the looks set it): the
//! light's terms, specular, the clamp, the floor and the white-vertex rule; off the frame's exposure.
//!
//! The PS1 cars (GT1, GT2) take palette rows: the course's own rows on GT1 and GT2 courses, where they stay unlit as
//! GT1 and GT2 draw them. On GT3 and GT4 courses (RENDERFIX) they are lit by the course's own car light, ambient plus
//! one Lambert sun on the renderer's plain model ([`RaceCarLight::ps1_light`], levels [`PS1_LEVEL`]), so they sit in
//! the scene as the GT3 and GT4 cars do; their rows there keep only the tunnel shares ([`RaceCarLight::ps1_rows`]).
//! Their reflection map and night body set follow
//! the course's time of day ([`course_time`]).

use engine_render::{Light, LightRow};
use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::{Course, TimeOfDay};

use crate::convert::{read, title_of};
use crate::decorate::{Decorator, Scene};
use crate::look::{GT2_REFLECTION_MAPS, MapRef, Title, course_light, look_of};
use crate::program::CourseFrame;
use crate::roadshade::{CarShade, ShadeLaw, ShadeSource};
use crate::skylight::SkyLight;
use crate::{DrawError, Drawable, Report};

/// The stand-in's ambient on GT1 and GT2 courses (the median of the GT3 and GT4 day courses'
/// summed car ambient).
pub const STAND_IN_AMBIENT: f32 = 0.30;
/// The stand-in sun's strength (the median day courses' car light 0 diffuse).
pub const STAND_IN_SUN: f32 = 1.0;
/// Where the stand-in sun is, degrees: azimuth (from +x toward +z) and elevation (the sun
/// a course gets with no sky light read; at least [`STAND_IN_MIN_ELEVATION`] up). Legacy aims it at the sky
/// texture's brightest spot; GT_Legacy reads no sky light yet.
pub const STAND_IN_SUN_AT: (f32, f32) = (135.0, 50.0);
/// The stand-in sun's specular as a share of its diffuse (the median of GT3's course
/// files, specular 0.75 for diffuse 1.0).
pub const STAND_IN_SPECULAR: f32 = 0.75;
/// The stand-in sun's least elevation, degrees.
pub const STAND_IN_MIN_ELEVATION: f32 = 34.0;
/// The least car light on a GT3 or GT4 course that has none on (about the roof's own light
/// on GT3's night routes).
pub const NIGHT_FLOOR: f32 = 0.3;
/// D4: the elevation, degrees, of the reference normal raised toward a light's azimuth
/// (the median GT3 / GT4 day car light gives GT2's median open-road level, 1.0).
pub const D4_NORMAL_ELEVATION: f32 = 79.57;
/// D4: rows 0, 1, 2 as shares of the open road's level (`D4_GT2_RATIOS`: GT2's medians over
/// its 125 `.crsinfo` entries).
pub const D4_ROW_SHARES: [f32; 3] = [1.0, 1.0, 0.700];

/// A PS1 car's light on a GT3 or GT4 course (RENDERFIX): the course's stored car light (as stored, before the
/// exposure divides it) scaled so the level at D4's reference normal ([`d4_level`], about a car's roof) is this
/// share of D4's open level (that level clamped to 0..1, as [`RaceCarLight::d4_rows`]). Picked by measurement (docs):
/// the white GT2 Corvette then lands with the white GT3 and GT4 cars on Trial Mountain.
pub const PS1_LEVEL: f32 = 0.9;
/// A lit PS1 car's least ambient on a GT3 or GT4 course, times D4's open level (RENDERFIX): its faces turned from the
/// sun keep about the light GT3's and GT4's lit cars keep there (their roof floor and material ambient), where the
/// course's own ambient is less (Trial Mountain: 0.30). Picked by measurement with [`PS1_LEVEL`].
pub const PS1_AMBIENT_FLOOR: f32 = 0.40;

/// A course's time of day for the cars on it: the record's ([`Course::time`]; GT1 and GT2 by their reflection
/// image), else for a record written before that field (GT3, GT4) night where no car light is on, else day.
pub fn course_time(course: &Course) -> TimeOfDay {
    TimeOfDay::of_course(course).unwrap_or_else(|| match &course.lighting {
        Some(l) if !l.car_lights.iter().any(|c| c.on) => TimeOfDay::Night,
        _ => TimeOfDay::Day,
    })
}

/// GT2's car reflection map for a time of day (`crstim.arc` elements 3, 4, 5: textures 0, 1, 2 of
/// [`GT2_REFLECTION_MAPS`]).
pub fn gt2_reflection_map(t: TimeOfDay) -> MapRef {
    MapRef {
        id: GT2_REFLECTION_MAPS,
        texture: match t {
            TimeOfDay::Day => 0,
            TimeOfDay::Dusk => 1,
            TimeOfDay::Night => 2,
        },
    }
}

/// Whether a car of `car` title draws its night (or eve) body set on a course at time `t`: GT3 on dusk and night
/// courses (its `cars/eve` and `cars/night` sets, one stored set), GT1, GT2 and GT4 on night courses. GT2's night
/// set is its `.cno` (CARLIGHT2, legacy gt2-ovol `render.rs` 494-498 and 562: the night body when the course is
/// night, the day body at dusk).
pub fn night_set(car: Option<Title>, t: TimeOfDay) -> bool {
    match car {
        Some(Title::Gt3) => t != TimeOfDay::Day,
        Some(Title::Gt1 | Title::Gt2 | Title::Gt4) => t == TimeOfDay::Night,
        _ => false,
    }
}

/// The level a light gives D4's reference normal: the mean ambient plus the mean diffuse times
/// the cosine between the light and a normal raised [`D4_NORMAL_ELEVATION`] toward the light's azimuth.
pub fn d4_level(l: &Light) -> f32 {
    let mean = |c: [f32; 3]| (c[0] + c[1] + c[2]) / 3.0;
    let t = l.toward;
    let n = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
    let cos = if n.is_normal() {
        let (y, h) = (t[1] / n, (t[0] * t[0] + t[2] * t[2]).sqrt() / n);
        let e = D4_NORMAL_ELEVATION.to_radians();
        (e.sin() * y + e.cos() * h).max(0.0)
    } else {
        0.0
    };
    mean(l.ambient) + mean(l.color) * cos
}

/// The stand-in sun's direction (toward the sun, world, y up).
pub fn stand_in_toward() -> [f32; 3] {
    let (a, e) = (
        STAND_IN_SUN_AT.0.to_radians(),
        STAND_IN_SUN_AT.1.max(STAND_IN_MIN_ELEVATION).to_radians(),
    );
    [a.cos() * e.cos(), e.sin(), a.sin() * e.cos()]
}

/// The level a GT2 palette row leaves a texel at (its share of the texel kept plus the row color's mean share).
pub fn row_level(r: &LightRow) -> f32 {
    let f = r.factor.clamp(0.0, 1.0);
    1.0 - f + f * (r.color[0] + r.color[1] + r.color[2]) / 3.0
}

/// Where a race car's light comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CarLightSource {
    /// The course's own stored car light (GT3, GT4), divided by its exposure.
    Course,
    /// A GT3 or GT4 course with no car light on: the night floor.
    NightFloor,
    /// A GT1 or GT2 course: the stand-in sun times the row levels.
    StandIn,
}

/// The car light of one course for the race's cars, and the decorator that applies it (set the palette row with
/// [`RaceCarLight::at_row`] each frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RaceCarLight {
    pub source: CarLightSource,
    /// The light at row level 1 (divided by the exposure where the course has one).
    pub light: Light,
    /// The course's frame scale (None: 1.0).
    pub exposure: Option<f32>,
    /// The course's car shadow color and alpha (GT4's light-shadow hull).
    pub shadow: Option<[f32; 4]>,
    /// The level of each palette row 0..3 on a GT1 or GT2 course (row 3: GT2's black ghost, 0); all 1 elsewhere.
    pub levels: [f32; 4],
    /// The course's title.
    pub course: Option<Title>,
    pub time: TimeOfDay,
    /// The palette row the car is on this frame.
    pub row: u8,
    /// The course's sky and sun (SKYLIGHT).
    pub sky: SkyLight,
    /// The sun shadow's strength under the car (S6: the road's shade, [`CarShade::shadow`]; 1 in the open).
    pub sun_shade: f32,
    /// The course's shade law ([`ShadeLaw`]; off at night).
    pub law: ShadeLaw,
    /// The shade the car is in this frame (S6: [`RaceCarLight::with_shade`]; open by default): each light term's
    /// scale, ambient and floor, diffuse, specular.
    pub shade: CarShade,
}

impl RaceCarLight {
    /// The car light of course `id` under its own look, its painted sky brightest toward `painted`
    /// ([`crate::CourseLook::sun`]).
    pub fn from_course(o: &Ovol, id: &str, painted: Option<[f32; 3]>) -> Result<RaceCarLight, DrawError> {
        let course: Course = read(o, id, Kind::Course, 0)?;
        let title = title_of(o, id, Kind::Course);
        Ok(RaceCarLight::of_course(&course, title, painted))
    }

    /// The car light of `course`, a course of `title` whose painted sky is brightest toward `painted`: by day and at
    /// dusk the course's [`SkyLight`] normalized ([`SkyLight::car_light`]) on every course; at night the course's own
    /// night light, as before (the night floor on a GS course with no light on, else its light as stored; on a PS1
    /// course the stand-in toward the painted sun times the rows).
    pub fn of_course(course: &Course, title: Option<Title>, painted: Option<[f32; 3]>) -> RaceCarLight {
        let sky = SkyLight::of(course, title, painted);
        let look = look_of(title);
        let frame = look.course_frame(course, &mut Report::default());
        let time = course_time(course);
        let shadow = course.lighting.as_ref().and_then(|l| l.shadow_color);
        let k = match course.exposure {
            Some(e) if e.is_finite() && e > 0.0 => 1.0 / e,
            _ => 1.0,
        };
        // by day and at dusk the shade levels (relative to the open road), at night the rows as the course has them
        let levels = if sky.open.is_some() { sky.shade } else { sky.rows };
        if let Some(l) = course.lighting.as_ref() {
            let (source, light) = match course_light(l, course.exposure) {
                Some(_) if sky.open.is_some() => (CarLightSource::Course, sky.car_light().scaled(k)),
                Some(light) => (CarLightSource::Course, light),
                None => (
                    CarLightSource::NightFloor,
                    Light {
                        floor: NIGHT_FLOOR * k,
                        ..Light::new([0.0, 1.0, 0.0], [0.0; 3], [NIGHT_FLOOR * k; 3])
                    },
                ),
            };
            return RaceCarLight {
                source,
                light,
                exposure: frame.exposure.or(course.exposure),
                shadow,
                levels,
                course: title,
                time,
                row: 0,
                sky,
                sun_shade: 1.0,
                law: ShadeLaw::of(course, &sky),
                shade: CarShade::OPEN,
            };
        }
        // a PS1 course or own content: the sky light toward the painted sun (at night as stored, times the rows)
        RaceCarLight {
            source: CarLightSource::StandIn,
            light: sky.car_light(),
            exposure: None,
            shadow,
            levels,
            course: title,
            time,
            row: 0,
            sky,
            sun_shade: 1.0,
            law: ShadeLaw::of(course, &sky),
            shade: CarShade::OPEN,
        }
    }

    /// This light with the sun's terms (every light's diffuse and specular, not the ambient or the floor) and the
    /// sun shadow times `f`.
    pub fn with_sun_shade(self, f: f32) -> RaceCarLight {
        let f = if f.is_finite() { f.clamp(0.0, 1.0) } else { 1.0 };
        self.with_shade(CarShade {
            terms: [1.0, f, f],
            shadow: f,
        })
    }

    /// This light in shade `s` (S6: the road's shade under the wheels through the course's [`ShadeLaw`]): every
    /// light term scaled by its share (the ambient with the floor), the sun shadow's strength set.
    pub fn with_shade(self, s: CarShade) -> RaceCarLight {
        let ok = |x: f32| if x.is_finite() { x.max(0.0) } else { 1.0 };
        RaceCarLight {
            sun_shade: ok(s.shadow).min(1.0),
            shade: CarShade {
                terms: s.terms.map(ok),
                shadow: ok(s.shadow).min(1.0),
            },
            ..self
        }
    }

    /// This light in the shade of the road at (a, b), each 0..1 (1 open), by the course's law.
    pub fn in_shade(self, a: f32, b: f32) -> RaceCarLight {
        let s = self.law.shade(a, b);
        self.with_shade(s)
    }

    /// The palette row the car takes for the physics' light row `row` (the shade classes under its wheels): by day
    /// and at dusk 0 (the road's shade data moves the light instead, S6); at night a GT1 / GT2 course's row (its
    /// darker lamp rows), 0 on any other course (GT3 and GT4 night courses mark all their road as no sky).
    pub fn row_for(&self, row: u8) -> u8 {
        if self.law.source != ShadeSource::Off || self.source != CarLightSource::StandIn {
            0
        } else {
            row
        }
    }

    /// `l` in this frame's shade: the ambient and the floor, every light's diffuse and every specular times their
    /// shares.
    fn shaded(&self, l: Light) -> Light {
        let [a, d, s] = self.shade.terms;
        if [a, d, s] == [1.0; 3] {
            return l;
        }
        let m = |c: [f32; 3], f: f32| c.map(|x| x * f);
        let mut out = Light {
            color: m(l.color, d),
            specular: m(l.specular, s),
            ambient: m(l.ambient, a),
            floor: l.floor * a,
            ..l
        };
        for x in out.more.iter_mut().flatten() {
            x.color = m(x.color, d);
            x.specular = m(x.specular, s);
        }
        out
    }

    /// This light with the car on palette row `row`.
    pub fn at_row(self, row: u8) -> RaceCarLight {
        RaceCarLight { row, ..self }
    }

    /// The light drawn: the light times the row's level (every term: legacy multiplies the car sum by the row's
    /// level).
    pub fn drawn(&self) -> Light {
        let s = self.levels.get(usize::from(self.row)).copied().unwrap_or(1.0);
        self.shaded(self.light).scaled(s)
    }

    /// D4: the palette rows a PS1 car (GT1, GT2) takes on a course that stores its own car light (GT3, GT4): row 0's
    /// level is [`d4_level`] of the course's light as stored (before the exposure divides it), clamped to 0..1;
    /// rows 1 and 2 that times [`D4_ROW_SHARES`]; each a move toward black. None on a GT1 or GT2 course (their own
    /// rows).
    pub fn d4_rows(&self) -> Option<[LightRow; 3]> {
        let e = self.exposure.filter(|e| e.is_finite() && *e > 0.0).unwrap_or(1.0);
        let open = match self.source {
            CarLightSource::StandIn => return None,
            CarLightSource::NightFloor => NIGHT_FLOOR,
            CarLightSource::Course => {
                let l = &self.light;
                d4_level(&l.scaled(e))
            }
        }
        .clamp(0.0, 1.0);
        Some(D4_ROW_SHARES.map(|s| LightRow {
            color: [0.0; 3],
            factor: 1.0 - (open * s).clamp(0.0, 1.0),
        }))
    }

    /// Whether a PS1 car (GT1, GT2) is lit on this course: on GT3 and GT4 courses (their own car light or the night
    /// floor); GT1 and GT2 courses keep their cars unlit.
    pub fn lights_ps1(&self) -> bool {
        self.sky.open.is_some() || self.source != CarLightSource::StandIn
    }

    /// The frame light a PS1 car takes on a GT3 or GT4 course (None on GT1 and GT2 courses): the course's car light
    /// as stored (the exposure undone), its first light and summed ambient (the plain model reads no more, no
    /// specular), scaled to [`PS1_LEVEL`] of D4's open level at D4's reference normal. In shown units: the car's
    /// items keep [`RaceCarLight::ps1_tint`], so the plain model's `texel x (La + Ld max(N . L, 0))` comes out
    /// unexposed. The night floor (no light on) gives an ambient alone.
    pub fn ps1_light(&self) -> Option<Light> {
        if !self.lights_ps1() {
            return None;
        }
        if self.sky.open.is_some() {
            // the sky light in shown units, light 0 and the ambient (the plain model reads no more): the ambient is
            // at least the floor already
            let l = self.shaded(self.sky.car_light());
            return Some(Light::new(l.toward, l.color, l.ambient.map(|a| a.max(l.floor))));
        }
        let e = self.exposure.filter(|e| e.is_finite() && *e > 0.0).unwrap_or(1.0);
        let stored = self.light.scaled(e);
        let level = d4_level(&stored);
        let k = if level.is_normal() && level > 0.0 {
            PS1_LEVEL * level.clamp(0.0, 1.0) / level
        } else {
            PS1_LEVEL
        };
        let mut l = Light::new(stored.toward, stored.color, stored.ambient.map(|a| a.max(0.0))).scaled(k);
        // the shaded side's least light: the ambient floor times the open level, or the course's own floor as the
        // level scales it (a night course: PS1_LEVEL of D4's level)
        let floor = (PS1_AMBIENT_FLOOR * level.clamp(0.0, 1.0)).max(stored.floor * k);
        l.ambient = l.ambient.map(|a| a.max(floor));
        Some(l)
    }

    /// The palette rows a lit PS1 car takes on a GT3 or GT4 course (None on GT1 and GT2 courses): D4's row shares
    /// alone ([`D4_ROW_SHARES`]: row 0 open, rows 1 and 2 the tunnels' darkening), as the course's level is in
    /// [`RaceCarLight::ps1_light`].
    pub fn ps1_rows(&self) -> Option<[LightRow; 3]> {
        self.lights_ps1().then(|| {
            std::array::from_fn(|r| LightRow {
                color: [0.0; 3],
                factor: 1.0 - self.levels[r].clamp(0.0, 1.0),
            })
        })
    }

    /// The factor that undoes the course's exposure on a PS1 car's items (their texels as GT1 and GT2 store them,
    /// not scaled by a GT4 course's x 2: legacy applies the exposure to course faces only). 1 for the lit cars,
    /// whose light the exposure already divides.
    pub fn ps1_tint(&self) -> f32 {
        match self.exposure {
            Some(e) if e.is_finite() && e > 0.0 => 1.0 / e,
            _ => 1.0,
        }
    }
}

impl Decorator for RaceCarLight {
    fn name(&self) -> &str {
        "race-car-light"
    }

    fn decorate(&self, _base: &Drawable, scene: &mut Scene) {
        let light = self.drawn();
        scene.light = light;
        scene.exposure = self.exposure.unwrap_or(1.0);
        scene.course = Some(CourseFrame {
            light,
            exposure: self.exposure,
            shadow: self.shadow,
        });
    }
}

#[cfg(test)]
mod tests;
