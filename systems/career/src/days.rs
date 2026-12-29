//! Which starts cost a day (GT2: ovl4 `80013628`): one day at the GO! of an
//! event or a license test, counted before the race, so leaving from the pre-race page still costs it. A test
//! run, a retry, a series' later rounds and a machine test cost none. Arcade events are outside the career.

use ovol::models::records::event::EventKind;

/// How an event is being started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// From the event's page: a single event, a license test, or a series' first round.
    Entered,
    /// A series' round after the first.
    LaterRound,
    /// Again from the pre-race or result page.
    Retry,
    /// A test run before the race.
    TestRun,
}

/// The days a start of an event of `kind` costs.
pub fn days_for(kind: &EventKind, start: Start) -> u32 {
    let career = match kind {
        EventKind::Race
        | EventKind::Series
        | EventKind::Endurance
        | EventKind::Rally
        | EventKind::FreeRun
        | EventKind::Challenge
        | EventKind::CourseDay
        | EventKind::LicenseTest => true,
        EventKind::MachineTest
        | EventKind::ArcadeRace
        | EventKind::ArcadeTimeTrial
        | EventKind::ArcadeBattle
        | EventKind::Other(_) => false,
    };
    u32::from(career && start == Start::Entered)
}

#[cfg(test)]
mod tests;
