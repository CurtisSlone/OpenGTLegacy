//! The race frame's timers (`80015B64` race hold and jingle timer, `8002A080` countdown, `8002A6AC` finish
//! sequence). All count video fields (1/60 s) by
//! the set-up's fields per frame, except the finish sequence, which counts frames.

use crate::kind::FinishRule;
use crate::marks::{Branch, reach};
use crate::resources::{Countdown, FinishSequence, RaceHold, RaceKind};
use classic_core::units::Fields;

/// The countdown runs this many fields past the race hold (GO at 240 left).
pub const COUNTDOWN_PAST_HOLD: Fields = Fields(240);
/// Fields left at the 3, 2, 1 beeps.
pub const COUNTDOWN_BEEPS: [i32; 3] = [420, 360, 300];

impl RaceHold {
    /// Each unpaused frame, before the tick: the hold counts down to 0; the finish-jingle timer counts up once
    /// started.
    pub fn frame(&mut self, fields_per_frame: Fields) {
        if self.fields_left.0 > 0 {
            reach(Branch::HoldCounts);
        }
        self.fields_left = Fields((self.fields_left.0 - fields_per_frame.0).max(0));
        if self.jingle_timer.0 != 0 {
            reach(Branch::JingleTimerCounts);
            self.jingle_timer = Fields((self.jingle_timer.0 + fields_per_frame.0) & 0xFFFF);
        }
    }
}

/// A countdown sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountdownCue {
    /// 3, 2, 1 (`80018950(0)`).
    Beep,
    /// GO (`80018950(1)`), and the race music starts.
    Go,
}

impl Countdown {
    /// At race init: hold + 240 fields.
    pub fn start(hold: Fields) -> Countdown {
        Countdown {
            fields: Fields(hold.0 + COUNTDOWN_PAST_HOLD.0),
        }
    }

    /// `8002A080`, each unpaused frame after the tick.
    pub fn frame(&mut self, fields_per_frame: Fields) -> Option<CountdownCue> {
        let old = self.fields.0;
        if old <= 0 {
            return None;
        }
        let new = (old - fields_per_frame.0).max(0);
        self.fields = Fields(new);
        let passed = |x: i32| new < x && old >= x;
        if passed(COUNTDOWN_PAST_HOLD.0) {
            reach(Branch::CountdownGo);
            return Some(CountdownCue::Go);
        }
        if COUNTDOWN_BEEPS.iter().rev().any(|&x| passed(x)) {
            reach(Branch::CountdownBeep);
            return Some(CountdownCue::Beep);
        }
        None
    }
}

/// The finish sequence's pad: a skip button held, a skip button pressed this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkipPad {
    pub held: bool,
    pub pressed: bool,
}

/// Whether the drive goes on after a finish-sequence frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequenceStep {
    Continue,
    End,
}

impl FinishSequence {
    /// `8002A080`'s neighbor `8002A6A4`: the player's finish starts the sequence.
    pub fn start(&mut self) {
        self.frames = Some(0);
    }

    /// `8002A6AC`, each unpaused frame: one step, up to three while a skip button is held; a stop frame waits for a
    /// fresh press. `licence_result`: the license result kind (kind 3 only). Kind 2 ends at 315: GT2's longer
    /// championship sequence (two more stops, the end at 568) is not built; the game runs each round as a single race.
    pub fn frame(&mut self, kind: RaceKind, pad: SkipPad, licence_result: u8) -> SequenceStep {
        self.frame_traced(kind, pad, licence_result, &mut |_| {})
    }

    /// [`FinishSequence::frame`], reporting what GT2's function does besides its own counting, in its order
    /// ([`SequenceCue`]: the sounds and the badge helpers it calls, every store of the frame count). The port's
    /// swap makes them (psx-host `race_flow`).
    pub fn frame_traced(
        &mut self,
        kind: RaceKind,
        pad: SkipPad,
        licence_result: u8,
        cue: &mut dyn FnMut(SequenceCue),
    ) -> SequenceStep {
        let Some(mut f) = self.frames else {
            return SequenceStep::Continue;
        };
        if pad.held {
            reach(Branch::FinishSeqSkip);
        }
        // steps with stops: a stop frame advances only on a press and ends the loop; kinds 2 and 0 / 4 / 5 / 12 also
        // run the badges' timer (`8002A350` at frame 158, `8002A358` after every step, stops included)
        let badges = matches!(kind.finish_rule(), FinishRule::Race | FinishRule::Other);
        let licence_pass = matches!(kind.finish_rule(), FinishRule::Licence) && licence_result == 1;
        let mut badge = self.badge;
        let mut run = |mut f: i16, stops: &[i16], cue: &mut dyn FnMut(SequenceCue)| -> i16 {
            let mut s = 3;
            loop {
                if badges && f == 158 {
                    cue(SequenceCue::BadgeStart);
                    badge = Some(0);
                }
                if licence_pass && f == 120 {
                    cue(SequenceCue::Sound(3));
                }
                if stops.contains(&f) {
                    s = 0;
                    if pad.pressed {
                        reach(Branch::FinishSeqStopPress);
                        cue(SequenceCue::Sound(1));
                        f += 1;
                        cue(SequenceCue::Frames(f));
                    } else {
                        reach(Branch::FinishSeqStopWait);
                    }
                } else {
                    f += 1;
                    cue(SequenceCue::Frames(f));
                    s = if pad.held { s - 1 } else { 0 };
                }
                if badges {
                    if let Some(b) = badge {
                        badge = Some((b + 1).min(0x100));
                    }
                    cue(SequenceCue::BadgeStep(badge));
                }
                if s <= 0 {
                    return f;
                }
            }
        };
        let (f2, last) = match kind.finish_rule() {
            FinishRule::Plain => {
                reach(Branch::FinishSeqNoStops);
                (run(f, &[], cue), 198)
            }
            FinishRule::Race => {
                reach(Branch::FinishSeqRace);
                let f2 = run(f, &[315], cue);
                self.badge = badge;
                // kind 2 ends when the count passes its stop
                if f2 <= 315 {
                    self.frames = Some(f2);
                    return SequenceStep::Continue;
                }
                self.frames = Some(315);
                cue(SequenceCue::Frames(315));
                reach(Branch::FinishSeqEnds);
                return SequenceStep::End;
            }
            FinishRule::Rally => {
                reach(Branch::FinishSeqRally);
                (run(f, &[229], cue), 230)
            }
            FinishRule::Licence => {
                reach(Branch::FinishSeqLicence);
                if licence_result == 1 {
                    (run(f, &[146], cue), 147)
                } else {
                    // one step a frame, a stop at 29 (no skip steps)
                    if f != 29 {
                        f += 1;
                        cue(SequenceCue::Frames(f));
                    } else if pad.pressed {
                        cue(SequenceCue::Sound(1));
                        f += 1;
                        cue(SequenceCue::Frames(f));
                    }
                    (f, 30)
                }
            }
            FinishRule::Other => {
                reach(Branch::FinishSeqOther);
                (run(f, &[315], cue), 316)
            }
        };
        self.badge = badge;
        if f2 <= last {
            self.frames = Some(f2);
            SequenceStep::Continue
        } else {
            reach(Branch::FinishSeqEnds);
            self.frames = Some(last);
            cue(SequenceCue::Frames(last));
            SequenceStep::End
        }
    }
}

/// What GT2's finish-sequence step does besides counting, in its order ([`FinishSequence::frame_traced`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequenceCue {
    /// The frame count stored (each step, a press at a stop, the end clamp).
    Frames(i16),
    /// `80060750(n)`: the menu sound (1 at a press on a stop frame; 3 at frame 120 of a passed license test).
    Sound(i32),
    /// `8002A350`: the badges' timer starts (0), at frame 158.
    BadgeStart,
    /// `8002A358`: the badges' timer counts (when started), after every step: its value after the step.
    BadgeStep(Option<i16>),
}

#[cfg(test)]
mod tests;
