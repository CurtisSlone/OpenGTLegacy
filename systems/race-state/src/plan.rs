//! The race's plan: which system writes each component and which read it, at the start and every tick
//! (engine-core's [`access`](engine_core::access) rules). [`RaceWorld::new`](crate::RaceWorld::new) refuses a world
//! whose plan does not hold.

use engine_core::access::{Plan, Step, When};

/// The shared data, one per component column or row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Datum {
    Clock,
    Track,
    Controls,
    Motion,
    Progress,
    Look,
    Standing,
    Body,
    Shot,
    Mirror,
    Sound,
    Contact,
    WheelEffects,
    Feel,
}

impl Datum {
    pub const ALL: [Datum; 14] = [
        Datum::Clock,
        Datum::Track,
        Datum::Controls,
        Datum::Motion,
        Datum::Progress,
        Datum::Look,
        Datum::Standing,
        Datum::Body,
        Datum::Shot,
        Datum::Mirror,
        Datum::Sound,
        Datum::Contact,
        Datum::WheelEffects,
        Datum::Feel,
    ];

    /// The system whose group in [`RaceWorld`](crate::RaceWorld) holds it: its one writer.
    pub const fn owner(self) -> System {
        match self {
            Datum::Clock => System::Game,
            Datum::Track => System::Course,
            Datum::Controls => System::Input,
            Datum::Motion
            | Datum::Progress
            | Datum::Look
            | Datum::Sound
            | Datum::Contact
            | Datum::WheelEffects
            | Datum::Feel => System::Physics,
            Datum::Standing => System::Race,
            Datum::Body => System::Vehicle,
            Datum::Shot | Datum::Mirror => System::Camera,
        }
    }
}

/// The systems that take part in the race.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum System {
    /// The clock and the race's phase.
    Game,
    /// The controllers (their buttons, replays' buttons, their motors).
    Input,
    Course,
    Vehicle,
    /// Whichever physics model runs, or a replay playing back.
    Physics,
    /// The running order.
    Race,
    Camera,
    Hud,
    Audio,
    /// The draw snapshot.
    Draw,
}

use Datum as D;
use System as S;
use When as W;

const fn step(
    name: &'static str,
    system: System,
    writes: &'static [Datum],
    reads: &'static [(Datum, When)],
) -> Step<Datum, System> {
    Step {
        name,
        system,
        writes,
        reads,
    }
}

/// Once per race, before the first tick.
static START: &[Step<Datum, System>] = &[
    step("clock", S::Game, &[D::Clock], &[]),
    step("course", S::Course, &[D::Track], &[]),
    step("bodies", S::Vehicle, &[D::Body], &[]),
    step(
        "grid",
        S::Physics,
        &[
            D::Motion,
            D::Progress,
            D::Look,
            D::Sound,
            D::Contact,
            D::WheelEffects,
            D::Feel,
        ],
        &[(D::Track, W::Start), (D::Body, W::Start)],
    ),
    step("order", S::Race, &[D::Standing], &[(D::Progress, W::Start)]),
    step("controls", S::Input, &[D::Controls], &[]),
    step(
        "first shots",
        S::Camera,
        &[D::Shot, D::Mirror],
        &[
            (D::Clock, W::Start),
            (D::Track, W::Start),
            (D::Body, W::Start),
            (D::Motion, W::Start),
            (D::Progress, W::Start),
            (D::Standing, W::Start),
            (D::Controls, W::Start),
        ],
    ),
];

/// One tick, in order.
static TICK: &[Step<Datum, System>] = &[
    step("clock", S::Game, &[D::Clock], &[(D::Clock, W::PrevTick)]),
    step("controls", S::Input, &[D::Controls], &[(D::Clock, W::ThisTick)]),
    step(
        "physics",
        S::Physics,
        &[
            D::Motion,
            D::Progress,
            D::Look,
            D::Sound,
            D::Contact,
            D::WheelEffects,
            D::Feel,
        ],
        &[
            (D::Clock, W::ThisTick),
            (D::Track, W::Start),
            (D::Body, W::Start),
            (D::Motion, W::PrevTick),
        ],
    ),
    step("order", S::Race, &[D::Standing], &[(D::Progress, W::ThisTick)]),
    step(
        "cameras",
        S::Camera,
        &[D::Shot, D::Mirror],
        &[
            (D::Clock, W::ThisTick),
            (D::Controls, W::ThisTick),
            (D::Motion, W::ThisTick),
            (D::Progress, W::ThisTick),
            (D::Standing, W::ThisTick),
            (D::Track, W::Start),
            (D::Body, W::Start),
        ],
    ),
    step(
        "hud",
        S::Hud,
        &[],
        &[
            (D::Clock, W::ThisTick),
            (D::Progress, W::ThisTick),
            (D::Standing, W::ThisTick),
            (D::Shot, W::ThisTick),
            (D::Track, W::Start),
        ],
    ),
    step(
        "audio",
        S::Audio,
        &[],
        &[
            (D::Clock, W::ThisTick),
            (D::Motion, W::ThisTick),
            (D::Shot, W::ThisTick),
            (D::Sound, W::ThisTick),
            (D::Contact, W::ThisTick),
            (D::Track, W::Start),
        ],
    ),
    step(
        "snapshot",
        S::Draw,
        &[],
        &[
            (D::Motion, W::ThisTick),
            (D::Look, W::ThisTick),
            (D::Shot, W::ThisTick),
            (D::Mirror, W::ThisTick),
            (D::Body, W::Start),
            (D::WheelEffects, W::ThisTick),
        ],
    ),
    step("motors", S::Input, &[], &[(D::Feel, W::ThisTick)]),
];

/// The race's plan.
pub static RACE: Plan<Datum, System> = Plan {
    start: START,
    tick: TICK,
};

#[cfg(test)]
mod tests;
