//! What a tick's contacts leave for the crash sound: which hits of a car are worth one, and how hard
//! they were. Read only: not part of the state's hash or dump.

use race_state::RaceWorld;

/// A car's hits so far and the last one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitShot {
    /// The hits heard since the race's car came.
    pub count: u32,
    /// The last one was a car's (false: a wall's).
    pub car: bool,
    /// How hard: GT2's impact (car+0x76C, 4096 its most, 41 a m/s into a wall) and about the impulse, N s.
    pub impact: i16,
    pub push: f32,
    /// What the next one is measured against ([`HitShot::after`]).
    fresh: f32,
}

/// One tick's contact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Touch {
    pub(crate) car: bool,
    pub(crate) impact: i16,
    pub(crate) push: f32,
}

/// The softest hit heard: 1 m/s into a wall.
const LEAST: i16 = 41;
/// A hit is heard when it is this much harder than what is left of the hits before it, which fades by [`FADE`] a tick: one
/// as hard as the last is heard again after 0.7 s (GT2's own wait), a much harder one at once.
const HARDER: f32 = 1.5;
const FADE: f32 = 0.98;

impl HitShot {
    /// After another tick. A car that stays against a wall or another car never lets what it is measured against fade, so it
    /// is heard once.
    fn after(self, touch: Option<Touch>) -> HitShot {
        let left = self.fresh * FADE;
        let Some(t) = touch else { return HitShot { fresh: left, ..self } };
        let hard = f32::from(t.impact);
        let fresh = left.max(hard);
        if t.impact < LEAST || hard <= HARDER * left {
            return HitShot { fresh, ..self };
        }
        HitShot { count: self.count.wrapping_add(1), car: t.car, impact: t.impact, push: t.push, fresh }
    }

    /// Car `k`'s after a tick of the race world `w`; `before`: the last tick's.
    pub(crate) fn of(w: &RaceWorld, k: usize, before: HitShot) -> HitShot {
        before.after(touch(w, k))
    }
}

/// Car `k`'s contact in the race world `w` this tick, if it hit a wall or a car.
pub(crate) fn touch(w: &RaceWorld, k: usize) -> Option<Touch> {
    // (GT2's impact, of 4096)
    let gt2 = |c: &race_state::Contact| (c.impact * 4096.0) as i32;
    w.physics.contact.rows.get(k).filter(|c| (c.wall || c.car) && gt2(c) > 0).map(|c| {
        let mass = w.physics.sound.rows.get(k).copied().flatten().map_or(0.0, |s| s.mass_kg);
        // (a hit between cars counts twice the speed they meet at; each takes about half of it)
        let a_meter = if w.course.track.dirt { 27.0 } else { 41.0 } * if c.car { 4.0 } else { 1.0 };
        let impact = gt2(c).min(4096) as i16;
        Touch { car: c.car, impact, push: mass * f32::from(impact) / a_meter }
    })
}

#[cfg(test)]
mod tests;
