//! A controller unplugged in a race: GT2 pauses when its first pad goes, and so does this
//! for every player the race has ([`crate::race::RaceSession::racing`]). The pause menu says whose it is; the race goes
//! on when somebody chooses to: with the controller back, or with the one that chose ([`crate::Game::drive_with`]).

use super::bind::Input;
use super::players::{DeviceSet, PLAYERS, Raw, player_name};
use crate::state::RaceStep;
use crate::{Game, pad::Controls};
use input::Source;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pad {
    #[default]
    Fine,
    Gone,
    /// Gone and back, the race still paused.
    Back,
}

/// The controllers of the players in the race.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    pads: [Pad; PLAYERS],
    /// Player 1 drives with the controller. On "any" the keyboard drives too, and a controller that lies there unused
    /// may switch itself off without stopping the race.
    used: bool,
    /// The pause is still to come.
    due: bool,
}

impl Watch {
    /// The slots before (`had`) and now (`there`), for the first `racing` players.
    pub fn look(&mut self, c: &Controls, racing: usize, had: [bool; 4], there: [bool; 4]) {
        for p in 0..racing.min(PLAYERS) {
            let d = c.players[p].devices;
            let gone = match d.slot() {
                Some(s) => !there[usize::from(s)],
                None if d.is_any() => self.used && c.slot_of(p, had).is_some_and(|s| !there[s]),
                None => false,
            };
            match self.pads[p] {
                Pad::Gone if c.slot_of(p, there).is_some() => self.pads[p] = Pad::Back,
                Pad::Fine | Pad::Back if gone => {
                    self.pads[p] = Pad::Gone;
                    self.due = true;
                }
                _ => {}
            }
        }
    }

    /// What player 1 held this tick.
    pub fn driven(&mut self, raw: &[Raw; PLAYERS]) {
        self.used |= raw[0].pad.is_some_and(|p| !Input::held(&p).is_empty() || p.lx.unsigned_abs() > 16_000);
    }

    /// Whether Start is to be pressed for the player in this tick (every other one, so each is a new press; a race that
    /// is over does not pause, as in GT2).
    pub fn pauses(&mut self, step: RaceStep, tick: u64) -> bool {
        if matches!(step, RaceStep::Paused | RaceStep::Finishing) {
            self.due = false;
        }
        self.due && tick.is_multiple_of(2)
    }

    /// The race goes on.
    pub fn resumed(&mut self) {
        self.pads = Default::default();
    }

    /// The first player whose controller is gone.
    pub fn gone(&self) -> Option<usize> {
        self.pads.iter().position(|p| *p == Pad::Gone)
    }

    /// What the pause menu says about it.
    pub fn text(&self) -> Option<[String; 2]> {
        if let Some(p) = self.gone() {
            return Some([
                format!("{}'s controller is not connected.", player_name(p)),
                "Plug it in, or choose Continue with the device to use instead.".into(),
            ]);
        }
        let p = self.pads.iter().position(|p| *p == Pad::Back)?;
        Some([format!("{}'s controller is back.", player_name(p)), "Continue when you are ready.".into()])
    }
}

impl Game {
    /// After the pads of a tick: a controller in a new slot to the player who waits for one, and a race's lost one seen.
    pub(crate) fn pads_changed(&mut self, had: [bool; 4], now: f64) {
        let c = &mut self.session.controls;
        if c.generation < 2 {
            return;
        }
        let there = self.input.pads.map(|p| p.is_some());
        let came: Vec<usize> = (0..4).filter(|&s| there[s] && !had[s]).collect();
        for (p, s) in self.input.desk.changed(c, &came, there, now) {
            self.events.push(crate::GameEvent::Setting(format!("p{}-device", p + 1), format!("pad{}", s + 1)));
        }
        if matches!(self.state, crate::GameState::Race(_))
            && let Some(r) = &self.race
        {
            self.input.lost.look(&self.session.controls, r.racing, had, there);
        }
    }

    /// Which of the first `racing` players drives with the device of `src`.
    pub(crate) fn drives_with(&self, src: Source, racing: usize) -> Option<usize> {
        let c = &self.session.controls;
        let there = self.input.pads.map(|p| p.is_some());
        (0..racing.min(PLAYERS)).find(|&p| match src {
            Source::Pad(s) => c.slot_of(p, there) == Some(usize::from(s)),
            Source::Keyboard => c.players[p].on_keyboard(),
            Source::Mouse => false,
        })
    }

    /// Player `p` goes on with the device that chose to: for this session, not in `game.cfg`.
    pub(crate) fn drive_with(&mut self, p: usize, src: Source) {
        let c = &mut self.session.controls;
        let there = self.input.pads.map(|p| p.is_some());
        let said = match src {
            Source::Pad(s) if c.slot_of(p, there) != Some(usize::from(s)) => c.claim(p, DeviceSet::pad(s), there),
            Source::Keyboard if !c.players[p].on_keyboard() => c.claim(p, DeviceSet::KEYBOARD, there),
            _ => return,
        };
        if let Ok(Some(said)) = said {
            self.events.push(crate::GameEvent::Said(said));
        }
        let with = c.players[p].devices.word();
        self.events.push(crate::GameEvent::Said(format!("player {} drives with {with}", p + 1)));
    }

    /// Whose controller is in slot `s`, for a note (": Player 2"; nothing when nobody chose it).
    pub(crate) fn whose(&self, s: u8) -> String {
        self.session.controls.owner(usize::from(s)).map_or(String::new(), |p| format!(": {}", player_name(p)))
    }
}

#[cfg(test)]
mod tests;
