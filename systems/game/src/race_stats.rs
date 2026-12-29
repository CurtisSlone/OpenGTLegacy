//! HITCH: what the race's own draw did that can cost time, beside the renderer's counters
//! ([`engine_render::frame_stats`]). Counters only, always on (relaxed atomics): the race draw and the wheel effects
//! add to them, the long-frame lines ([`crate::hitch`]) read the change since the last present.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use engine_render::frame_stats::{self, Stat};

/// One counter of the race's draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaceStat {
    /// The course's view (sections, LOD, visibility lists), ns.
    CourseNs,
    /// Course items shown and hidden since the race's last picture (visibility lists, sections, LOD levels).
    ItemsShown,
    ItemsHidden,
    /// The cars' draws (shadows apart), ns.
    CarsNs,
    /// Sun-shadow masks drawn (each a mask render and a blur render), and their time, ns.
    SunShadow,
    SunShadowNs,
    /// Wheel effects (WHEELFX): puffs drawn, their draws' build time (ns), and the pool's steps on the tick (ns).
    WheelFx,
    WheelFxNs,
    WheelFxStepNs,
    /// The race picture's own render (`render_look`: meshes and picture passes), ns.
    LookNs,
    /// Items in the race frame (set each picture, not summed).
    RaceItems,
}

const N: usize = RaceStat::RaceItems as usize + 1;
static V: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];

/// Adds `v` to `s`.
pub fn add(s: RaceStat, v: u64) {
    V[s as usize].fetch_add(v, Relaxed);
}

/// Sets `s` to `v` (a level, not a sum).
pub fn set(s: RaceStat, v: u64) {
    V[s as usize].store(v, Relaxed);
}

/// Adds the time since `t0` to `s` (ns).
pub fn since(s: RaceStat, t0: Instant) {
    add(s, u64::try_from(t0.elapsed().as_nanos()).unwrap_or(u64::MAX));
}

/// Every counter now: the renderer's and the race's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    render: frame_stats::Counts,
    race: [u64; N],
}

impl Counts {
    pub fn now() -> Counts {
        Counts {
            render: frame_stats::Counts::now(),
            race: std::array::from_fn(|k| V[k].load(Relaxed)),
        }
    }

    /// What changed from `earlier` to `self` (levels as they are now).
    pub fn since(&self, earlier: &Counts) -> Counts {
        let mut race: [u64; N] = std::array::from_fn(|k| self.race[k].saturating_sub(earlier.race[k]));
        race[RaceStat::RaceItems as usize] = self.race[RaceStat::RaceItems as usize];
        Counts {
            render: self.render.since(&earlier.render),
            race,
        }
    }

    /// One of the renderer's counters.
    pub fn get(&self, s: Stat) -> u64 {
        self.render.get(s)
    }

    /// One of the race's counters.
    pub fn race(&self, s: RaceStat) -> u64 {
        self.race[s as usize]
    }

    /// Textures made (count, bytes, ns).
    pub fn textures(&self) -> (u64, u64, u64) {
        self.render.textures()
    }

    /// Meshes made (count, bytes, ns).
    pub fn meshes(&self) -> (u64, u64, u64) {
        self.render.meshes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_the_difference_and_levels_stay() {
        let a = Counts::now();
        add(RaceStat::SunShadow, 2);
        set(RaceStat::RaceItems, 7);
        let d = Counts::now().since(&a);
        assert!(d.race(RaceStat::SunShadow) >= 2);
        assert_eq!(d.race(RaceStat::RaceItems), 7);
    }
}
