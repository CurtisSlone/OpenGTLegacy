//! Pause and the HUD toggle at the frame's head (`80015B64`), and the pause menu (`80029D18`).

use crate::marks::{Branch, reach};
use crate::resources::{FinishSequence, PauseState, ReplayMode};

/// The race's pad words (GT2's race pad record after the controller set-up: held / pressed bits). The bit layout is
/// GT2's; the full input mapping waits on the input inventory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Buttons(pub u32);

impl Buttons {
    pub const UP: Buttons = Buttons(0x0001);
    pub const DOWN: Buttons = Buttons(0x0002);
    /// The two buttons that skip the finish sequence ("X / Start").
    pub const FINISH_SKIP: Buttons = Buttons(0x0A00);
    /// Confirm in the pause menu (the skip buttons and Start).
    pub const CONFIRM: Buttons = Buttons(0x10A00);
    pub const START: Buttons = Buttons(0x10000);
    pub const SELECT: Buttons = Buttons(0x20000);

    pub const fn any(self, b: Buttons) -> bool {
        self.0 & b.0 != 0
    }
}

/// Player 1's pad this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RacePad {
    pub held: Buttons,
    pub pressed: Buttons,
    /// `false`: the pad is unplugged (pauses outside replays).
    pub connected: bool,
}

/// What the frame head decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameHead {
    /// Not paused; the frame runs.
    Run,
    /// Paused this frame (the frame still runs its tick and timers).
    PauseEntered,
    /// Start in a demo / Replay Theater session: the drive ends, no tick.
    DemoEnd,
    /// Already paused: the pause menu runs instead of the tick.
    Paused,
}

/// The pause menu's outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuOutcome {
    Stay,
    Continue,
    Exit,
}

impl PauseState {
    /// The frame head: Select toggles the HUD; Start (or a lost pad outside replays) pauses, before the player's
    /// finish only.
    pub fn frame_head(&mut self, pad: &RacePad, mode: ReplayMode, finish: &FinishSequence) -> FrameHead {
        if self.paused {
            return FrameHead::Paused;
        }
        let lost = mode == ReplayMode::Live && !pad.connected;
        if pad.pressed.any(Buttons::SELECT) {
            reach(Branch::HudToggle);
            self.hud_hidden = !self.hud_hidden;
        }
        if pad.pressed.any(Buttons::START) || lost {
            if mode == ReplayMode::Attract {
                reach(Branch::DemoEndsOnStart);
                return FrameHead::DemoEnd;
            }
            if finish.frames.is_some() {
                reach(Branch::PauseRefusedAfterFinish);
                return FrameHead::Run;
            }
            reach(if pad.pressed.any(Buttons::START) {
                Branch::PauseByStart
            } else {
                Branch::PauseByLostPad
            });
            self.paused = true;
            return FrameHead::PauseEntered;
        }
        FrameHead::Run
    }

    /// `80029D18`, each paused frame: blink, cursor, confirm.
    pub fn menu(&mut self, pad: &RacePad) -> MenuOutcome {
        // GT2's s8 (it wraps)
        self.blink = self.blink.wrapping_add(1);
        if self.blink >= 31 {
            self.blink = 0;
        }
        if pad.pressed.any(Buttons::UP) {
            reach(Branch::PauseMenuUp);
            self.cursor = self.cursor.saturating_sub(1);
            self.blink = 0;
        }
        if pad.pressed.any(Buttons::DOWN) {
            reach(Branch::PauseMenuDown);
            self.cursor = (self.cursor + 1).min(1);
            self.blink = 0;
        }
        if pad.pressed.any(Buttons::CONFIRM) {
            self.blink = -1;
            let c = self.cursor;
            self.cursor = 0;
            if c == 0 {
                reach(Branch::PauseContinue);
                self.paused = false;
                return MenuOutcome::Continue;
            }
            reach(Branch::PauseExit);
            return MenuOutcome::Exit;
        }
        MenuOutcome::Stay
    }
}

#[cfg(test)]
mod tests;
