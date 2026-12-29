//! Positions (stage J: `80042514` sort, `8004243C` compare, `80042348` lap key).
//!
//! A stable insertion sort of the running order by (lap, distance), laps counted one less while a car is over the
//! line backward. A finished car that has been ranked once is a fixed wall: nobody passes it, it passes nobody.

use core::cmp::Ordering;
use core::num::NonZeroU8;

use crate::components::{CourseProgress, FinishState, LapProgress};
use crate::ids::{CarIndex, Place};
use crate::marks::{Branch, reach};
use crate::resources::RunningOrder;
use classic_core::units::Classic;

/// `80042348`: the lap that counts for the order.
pub fn rank_lap(p: &LapProgress) -> i16 {
    p.lap - p.backward_over_line as i16
}

/// `8004243C(a, b)`: `Less` when `b` (the car being placed) goes ahead of `a` (the car before it), `Equal` keeps.
fn compare(a: (&LapProgress, &CourseProgress<Classic>), b: (&LapProgress, &CourseProgress<Classic>)) -> Ordering {
    if a.0.finish == FinishState::Ranked || b.0.finish == FinishState::Ranked {
        reach(Branch::RankFrozen);
        return Ordering::Equal;
    }
    let (ka, kb) = (rank_lap(a.0), rank_lap(b.0));
    if kb != ka {
        return if kb < ka { Ordering::Greater } else { Ordering::Less };
    }
    let (da, db) = (a.1.distance.0, b.1.distance.0);
    if db < da {
        Ordering::Greater
    } else if da < db {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}

impl RunningOrder {
    /// The start order: cars 0..n, place = index + 1 (`8004262C`), before the first sort.
    pub fn start(n: usize) -> Self {
        RunningOrder {
            order: (0..n).map(|i| CarIndex(i as u16)).collect(),
            place: (0..n).map(place_of).collect(),
            unranked: Vec::new(),
        }
    }

    /// Stage J: sort, then every car's place; a just-finished car becomes ranked (frozen).
    pub fn sort(&mut self, laps: &mut [LapProgress], progress: &[CourseProgress<Classic>]) {
        let n = self.order.len();
        for i in 1..n {
            let b = self.order[i];
            let mut j = i;
            while j > 0 {
                let a = self.order[j - 1];
                let ord = compare(
                    (&laps[a.0 as usize], &progress[a.0 as usize]),
                    (&laps[b.0 as usize], &progress[b.0 as usize]),
                );
                if ord != Ordering::Less {
                    break;
                }
                reach(Branch::RankPass);
                self.order[j] = a;
                j -= 1;
            }
            self.order[j] = b;
        }
        self.place.resize(n, place_of(0));
        for (i, c) in self.order.iter().enumerate() {
            self.place[c.0 as usize] = place_of(i);
            if let Some(u) = self.unranked.get_mut(c.0 as usize) {
                *u = false;
            }
            let p = &mut laps[c.0 as usize];
            if p.finish == FinishState::JustFinished {
                reach(Branch::RankRanked);
                p.finish = FinishState::Ranked;
            }
        }
    }

    /// A car's place (1-based).
    pub fn place(&self, car: CarIndex) -> Place {
        self.place[car.0 as usize]
    }

    /// Car `i`'s place byte as GT2 holds it (car+0x77C): its place, 0 while it is unranked or has none.
    pub fn place_byte(&self, i: usize) -> u8 {
        if self.unranked.get(i).copied().unwrap_or(false) {
            0
        } else {
            self.place.get(i).map_or(0, |p| p.0.get())
        }
    }
}

fn place_of(index: usize) -> Place {
    Place(NonZeroU8::new(index as u8 + 1).expect("at most 255 cars"))
}

#[cfg(test)]
mod tests;
