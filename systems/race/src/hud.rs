//! The classic HUD state the race flow feeds (writer: the `Hud` system, frame step F8 `8002E4FC`; the banner
//! writes of `80013824`, `8001374C` and `800155C4` arrive as events). HUD drawing is free to redesign (CHARTER 8);
//! these values exist for the classic fixture and for a HUD that wants GT2's timings.

use crate::components::HudCar;
use crate::events::Event;
use crate::ids::CarIndex;
use crate::marks::{Branch, reach};
use crate::resources::{HudFrameCounter, RaceKind};
use classic_core::units::{ClockUnits, UnitSystem};

/// Banner time: 4 s (120 frames).
pub const BANNER_FRAMES: u16 = 120;

/// Fold one race-flow event into the per-car HUD state (GT2 writes these at the event; folding them in order at
/// F8 gives the same values at the frame's end).
pub fn fold<U: UnitSystem>(hud: &mut [HudCar], kind: RaceKind, e: &Event<U>) {
    match *e {
        Event::LapCrossed {
            car,
            time,
            penalized,
            counted,
            ..
        } => {
            let b = &mut hud[car.0 as usize].lap_banner;
            b.penalty = penalized;
            if counted {
                b.timer = BANNER_FRAMES;
                b.time = time.0 as i32;
            }
        }
        Event::SectorCrossed {
            car, time, penalized, ..
        } => {
            let b = &mut hud[car.0 as usize].lap_banner;
            b.penalty = penalized;
            b.timer = BANNER_FRAMES;
            b.time = time.0 as i32;
        }
        Event::BoardGap { car, gap, .. } => {
            if kind.shows_leader_gap() && car == CarIndex(0) {
                reach(Branch::GapCar0);
                let g = &mut hud[0].gap_banner;
                g.reference = 0;
                g.timer = BANNER_FRAMES;
                g.gap = gap;
            } else if kind == RaceKind::TwoPlayer && car.0 < 2 {
                reach(Branch::GapTwoPlayer);
                let other = &mut hud[1 - car.0 as usize].gap_banner;
                other.reference = gap;
                other.timer = BANNER_FRAMES;
                other.gap = 0;
                let own = &mut hud[car.0 as usize].gap_banner;
                own.reference = 0;
                own.timer = BANNER_FRAMES;
                own.gap = gap;
            } else {
                reach(Branch::GapNoBanner);
            }
        }
        Event::LapReference { car, reference, shown } => {
            let g = &mut hud[car.0 as usize].gap_banner;
            g.reference = reference.map_or(-1, |r| r.0 as i32);
            if let Some(s) = shown {
                g.timer = BANNER_FRAMES;
                g.gap = s.0 as i32;
            }
        }
        // the penalty banner (800156B8 on the car's HUD slot car+0x488: the player's own index, the only cars that
        // can take a penalty)
        Event::PenaltyRaised { car, cause } => {
            reach(Branch::HudPenalty);
            let h = &mut hud[car.0 as usize];
            h.penalty_timer = BANNER_FRAMES;
            h.penalty_kind = match cause {
                crate::components::Penalty::None => 0,
                crate::components::Penalty::HardHit => 1,
                crate::components::Penalty::CourseCut => 2,
            };
        }
        _ => {}
    }
}

/// F8 head: the three banner timers of every car count down (while 1..0x7FFF), and the HUD frame counter steps once
/// the clock runs (the running time's dither).
pub fn frame(hud: &mut [HudCar], counter: &mut HudFrameCounter, clock: ClockUnits) {
    let down = |t: &mut u16| {
        if (*t as i16) > 0 {
            *t -= 1;
        }
    };
    for h in hud.iter_mut() {
        down(&mut h.lap_banner.timer);
        down(&mut h.gap_banner.timer);
        down(&mut h.penalty_timer);
    }
    if clock.0 != 0 {
        counter.0 = counter.0.wrapping_add(1);
    }
}
