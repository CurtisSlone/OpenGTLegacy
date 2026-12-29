//! The shared car coat outside the race (COAT): the paint mask by part name, the coat put on a
//! car's items, and a neutral studio probe for the screens that have no course (the menu turntable, the Showroom).
//! Every car takes the one shader coat ([`engine_render::probe`]); no car keeps its title's gloss (GT2's sphere map,
//! GT3 / GT4's own specular).

use engine_render::probe::{COAT_STRENGTH, dir_of};
use engine_render::{ReflectionEnv, Renderer};

use crate::decorate::{Decorator, Scene};
use crate::drawable::{Drawable, DrawableCar};
use crate::skyprobe::{SkyDome, SkyProbe};

/// The studio probe's face size, texels.
pub const STUDIO_SIZE: u32 = 32;
/// The studio's light: straight up, at the horizon, the floor. A dark room with a bright ceiling (a photo studio's
/// soft box): under the coat's luma floor (0.3) the walls and floor reflect nothing, so dark paint and glass stay
/// dark and the top surfaces and grazing edges take the sheen.
pub const STUDIO_UP: f32 = 0.9;
pub const STUDIO_HORIZON: f32 = 0.2;
pub const STUDIO_FLOOR: f32 = 0.1;

/// Whether a car part is left out of the coat by its name: wheels (tires, treads, rims, hubs, brakes), the shadow,
/// the interior. By word (a "trim" is not a rim), plurals too.
pub fn coat_skipped(name: &str) -> bool {
    const WORDS: [&str; 9] = [
        "wheel", "tire", "tyre", "tread", "rim", "hub", "brake", "shadow", "interior",
    ];
    name.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| WORDS.iter().any(|k| w == *k || w.strip_suffix('s') == Some(k)))
}

/// Per item of `car.base`: left out of the coat (a part named by [`coat_skipped`]).
pub fn coat_mask(car: &DrawableCar) -> Vec<bool> {
    (0..car.base.items.len())
        .map(|k| car.parts.iter().any(|p| p.item == Some(k) && coat_skipped(&p.name)))
        .collect()
}

/// Puts the coat on every item of `base` the mask does not skip, at `strength` (the live cube not read).
pub fn put_coat(base: &mut Drawable, skip: &[bool], strength: f32) {
    for (k, it) in base.items.iter_mut().enumerate() {
        if !skip.get(k).copied().unwrap_or(false) {
            it.coat = strength;
            it.coat_cube = 0.0;
        }
    }
}

/// The neutral studio probe: a dark room lit from above, the same for every car and title.
pub fn studio_probe() -> SkyProbe {
    let n = STUDIO_SIZE as usize;
    let texels = (0..6 * n * n)
        .map(|o| {
            let f = o / (n * n);
            let (y, x) = ((o / n) % n, o % n);
            let d = dir_of(f, (x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
            let up = d[1] / l;
            let v = if up >= 0.0 {
                STUDIO_HORIZON + (STUDIO_UP - STUDIO_HORIZON) * up * up
            } else {
                STUDIO_FLOOR + (STUDIO_HORIZON - STUDIO_FLOOR) * (1.0 + up).powi(4)
            };
            [v; 3]
        })
        .collect();
    let dome = SkyDome::new(STUDIO_SIZE, texels, vec![1.0; 6 * n * n], None, 1.0, 0.0);
    SkyProbe::build(&dome, None)
}

/// The studio probe made on `r` (the screens' coat env: the sky probe only, no live cube).
pub fn studio_env(r: &mut dyn Renderer) -> Result<ReflectionEnv, String> {
    let p = studio_probe();
    let texture = r
        .create_texture(&p.image, false)
        .map_err(|e| format!("studio probe: {e}"))?;
    Ok(ReflectionEnv {
        sky: Some(engine_render::SkyProbe { texture, size: p.size }),
        cube: None,
    })
}

/// The coat for a screen's car: its env on the scene and every item through the one highlight limit.
pub struct CarCoat {
    pub env: ReflectionEnv,
}

impl CarCoat {
    /// Coats `car`'s items (the mask by name) at full strength and returns the decorator with `env`.
    pub fn on(car: &mut DrawableCar, env: ReflectionEnv) -> CarCoat {
        let skip = coat_mask(car);
        put_coat(&mut car.base, &skip, COAT_STRENGTH);
        CarCoat { env }
    }
}

impl Decorator for CarCoat {
    fn name(&self) -> &str {
        "coat"
    }

    fn decorate(&self, _base: &Drawable, scene: &mut Scene) {
        scene.env = Some(self.env);
        scene.limit_highlights();
    }
}

#[cfg(test)]
mod tests;
