//! Events (Observer): facts a system announces once, for any number of consumers, instead of consumers polling car
//! fields (ROADMAP "Patterns"). Events raised inside a tick are consumed later in the same tick (penalties at the lap
//! lines) or after it (sound, HUD, replay, career). Classic keeps GT2's timing: an event is only a name for a state
//! change GT2 makes at that point, so consuming it at the same stage gives the same result.

use crate::ids::{CarIndex, Place};
use crate::resources::DriveEnd;
use classic_core::units::{RaceTimeMs, UnitSystem};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<U: UnitSystem> {
    // --- progress and timing (RaceFlow, T12 / T13). (payloads made exact; the HUD and the
    // lap record consume them.)
    /// A lap line crossed forward (`8001555C`): `lap` = the lap just completed, `at` = the
    /// interpolated crossing time, `time` = the lap time. `counted` is false when the lap record ignored it (a lap
    /// above the race's laps, kinds 1 / 6 / 10 at 999): only the penalty flag reaches the HUD then.
    LapCrossed {
        car: CarIndex,
        lap: i16,
        at: RaceTimeMs,
        time: RaceTimeMs,
        penalized: bool,
        counted: bool,
    },
    /// A sector line (`80015510`): the split since the last lap line.
    SectorCrossed {
        car: CarIndex,
        sector: u8,
        time: RaceTimeMs,
        penalized: bool,
    },
    /// A sector board entry (`8003C4CC`).
    BoardInsert {
        car: CarIndex,
        lap: i16,
        sector: u8,
        at: RaceTimeMs,
    },
    /// A board's new entry after the first: the gap to the line's first car (`800155C4`).
    BoardGap {
        car: CarIndex,
        board: u8,
        gap: i32,
    },
    /// The HUD's reference time for a player's lap (replays: the session's best lap; time trial: also the lap
    /// shown). Rare paths (no capture yet).
    LapReference {
        car: CarIndex,
        reference: Option<RaceTimeMs>,
        shown: Option<RaceTimeMs>,
    },
    /// The car's last lap is complete (car+0x728 = 1).
    Finished {
        car: CarIndex,
        time: RaceTimeMs,
    },
    /// The player finished: the result is taken now (R1), the finish sequence starts.
    PlayerFinished {
        car: CarIndex,
        place: Place,
        total: RaceTimeMs,
    },
    /// License lap / split lines (kind 3; round 2).
    LicenceLine {
        car: CarIndex,
        lap: i16,
        sector: Option<u8>,
        time: RaceTimeMs,
    },
    WrongWay {
        car: CarIndex,
        on: bool,
    },
    /// License checks (kind 3; round 2).
    LicenceCheck {
        car: CarIndex,
        status: u8,
    },

    // --- physics (Dynamics, RoadProbe)
    WallHit {
        car: CarIndex,
        impact: U::Factor,
    },
    CarContact {
        a: CarIndex,
        b: CarIndex,
        impact: U::Factor,
    },
    /// Course cut (probe, car+0x782 = 4 in a license) or hard hit: flags the current lap in kinds 3 / 6. Folded by
    /// the race flow at T12's start (the lap's penalty, if it has none yet) and by the HUD at F8 (the penalty banner:
    /// GT2 `800156B8`). (folded.)
    PenaltyRaised {
        car: CarIndex,
        cause: crate::components::Penalty,
    },
    /// The course cut's counter after this tick's probe (car+0x727; only while the cut rule applies and the lap has no
    /// penalty). Folded with the penalties at T12.
    OffCourse {
        car: CarIndex,
        ticks: u8,
    },
    /// A sliding or off-road wheel spawns smoke (`80016830`).
    SmokeSpawn {
        car: CarIndex,
        wheel: crate::ids::WheelPos,
    },

    // --- race state (Ai, T12)
    RaceStateChanged {
        car: CarIndex,
        state: crate::components::RaceState,
    },
    /// Entering the pit lane resets the car's pair contact history.
    PitEntered {
        car: CarIndex,
    },
    /// The pit timer reached one second left: four new tires, the misalignment repaired (`800329C8`).
    PitServiced {
        car: CarIndex,
    },
    /// The car stopped in its box: its dynamic state cleared, the stop's timer set (`80032E18`).
    PitStopStarted {
        car: CarIndex,
    },
    /// A pit HUD message posted by the race-state step (`800302B4`): `None` clears (kind 0); `priority` = ticks held
    /// (0: until replaced). The car's [`crate::components::HudMessage`] slot already holds the result
    /// (the posting rule may keep a message with a priority); the HUD reads the slot, observers the events.
    PitMessage {
        car: CarIndex,
        message: Option<crate::components::HudMessageCode>,
        priority: u8,
    },
    /// The car left its pit box: the tires' low-grip flag is cleared (`80036C50`).
    PitBoxLeft {
        car: CarIndex,
    },
    /// A9's retire check found a worn-out tire or a damaged wheel on an AI car: the pit request (car+0x7B9 bit 3),
    /// folded by the `Ai` system at T12 before the pit step (the tires' low-grip flag is theirs).
    PitRequested {
        car: CarIndex,
    },

    // --- frame (RaceFlow, Camera, Sound)
    CountdownBeep,
    Go,
    FinishJingle,
    /// The time trial's best lap became the ghost (`8001286C`): besides the typed copies, car 1 takes car 0's
    /// entry, the entry's 448-byte block, its car constants and +0x878, and its voices are set up again
    /// (`80014674`, `800145F4`: sound stays GT2's).
    GhostCopied,
    /// The ghost restarted from its lap's start (`8003F6D0`).
    GhostRestarted,
    PauseEntered,
    PauseLeft,
    /// A one-shot sound (crash, blow-off).
    OneShot {
        car: CarIndex,
        kind: OneShotKind,
    },
    /// A camera cut: no interpolation across it.
    CameraCut {
        view: crate::ids::ViewId,
    },
    DriveEnded(DriveEnd),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OneShotKind {
    Crash,
    BlowOff,
    Shift,
}

/// The events of one tick or frame, in the order raised (the order is part of classic behavior where a consumer
/// folds them, e.g. board inserts and the HUD banners).
#[derive(Clone, Debug, PartialEq)]
pub struct EventQueue<U: UnitSystem> {
    pub events: Vec<Event<U>>,
    /// Where the current tick's events start (set by the tick runner; the folds inside a tick read only these).
    pub tick_start: usize,
}

impl<U: UnitSystem> Default for EventQueue<U> {
    fn default() -> Self {
        EventQueue {
            events: Vec::new(),
            tick_start: 0,
        }
    }
}

/// A consumer of events (Observer). Sound, the HUD drawing, the replay recorder, the career hand-over and the
/// fixture tests subscribe; the simulation never waits on them.
pub trait Observer<U: UnitSystem> {
    fn notify(&mut self, event: &Event<U>);
}

impl<U: UnitSystem> EventQueue<U> {
    pub fn push(&mut self, e: Event<U>) {
        self.events.push(e);
    }

    /// The events raised so far in the current tick.
    pub fn this_tick(&self) -> &[Event<U>] {
        &self.events[self.tick_start.min(self.events.len())..]
    }

    /// Hand every queued event to the observers, in order, and empty the queue.
    pub fn dispatch(&mut self, observers: &mut [&mut dyn Observer<U>]) {
        self.tick_start = 0;
        for e in self.events.drain(..) {
            for o in observers.iter_mut() {
                o.notify(&e);
            }
        }
    }
}
