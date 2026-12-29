//! Which of the controller's buttons does what in a race (the Options page's Controls).
//!
//! GT2 keeps a player's buttons as a set-up row ([`ControllerSetup`]: per driving control the button or the half of a
//! stick axis that works it). An assignment here is written into GT2's own rows, the digital one and the analog one, so
//! the race reads it the way it reads GT2's own settings screen, and a recording keeps it.
//!
//! A DualShock has no analog triggers, so GT2's rows cannot name one. A trigger that works a pedal is sent on a stick
//! axis nothing else uses ([`PadSetup::triggers`]), and the row names that axis. As any other control a trigger is the
//! button it always was (L2, R2).

use engine_controller::PadSnapshot;
use input::prompt::{CIRCLE, CROSS, L1, L2, L3, R1, R2, R3, SQUARE, TRIANGLE};
use profile_classic::pad::{ControllerSetup, PadReport, ReportKind, SetupRow, internal, wire};

use super::{PadKind, PadSetup};
use crate::race::DriveKey;

/// A button, a trigger or a half of a stick, by its name on an Xbox pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Up,
    Down,
    Lb,
    Lt,
    L3,
    Y,
    A,
    X,
    B,
    Rb,
    Rt,
    R3,
    RightUp,
    RightDown,
    LeftUp,
    LeftDown,
}

/// Each button's bit of GT2's internal word. The d-pad's left and right steer, Start pauses and Select is for the music (with R1 and L1); GT2's shows and hides
/// the HUD: those are not given away.
const BUTTONS: [(Input, u8); 12] = [
    (Input::A, 9),
    (Input::X, 10),
    (Input::B, 11),
    (Input::Y, 8),
    (Input::Rb, 12),
    (Input::Lb, 4),
    (Input::Rt, 13),
    (Input::Lt, 5),
    (Input::Up, 0),
    (Input::Down, 1),
    (Input::L3, 6),
    (Input::R3, 14),
];

/// The stick halves a pedal can be on: the axis and whether it is its low half (up).
const STICKS: [(Input, u8, bool); 4] = [
    (Input::RightUp, 1, true),
    (Input::RightDown, 1, false),
    (Input::LeftUp, 3, true),
    (Input::LeftDown, 3, false),
];

const AXIS_LOW: u8 = 0xA0;
const AXIS_HIGH: u8 = 0xC0;

impl Input {
    /// Its name, as a text names a button ([`input::prompt`]).
    pub fn name(self) -> &'static str {
        match self {
            Input::Up => "D-pad up",
            Input::Down => "D-pad down",
            Input::Lb => L1,
            Input::Lt => L2,
            Input::L3 => L3,
            Input::Y => TRIANGLE,
            Input::A => CROSS,
            Input::X => SQUARE,
            Input::B => CIRCLE,
            Input::Rb => R1,
            Input::Rt => R2,
            Input::R3 => R3,
            Input::RightUp => "Right stick up",
            Input::RightDown => "Right stick down",
            Input::LeftUp => "Left stick up",
            Input::LeftDown => "Left stick down",
        }
    }

    fn button(self) -> Option<u8> {
        BUTTONS.iter().find(|b| b.0 == self).map(|b| b.1)
    }

    /// 0 LT, 1 RT.
    fn trigger(self) -> Option<usize> {
        [Input::Lt, Input::Rt].iter().position(|t| *t == self)
    }

    /// What is held on a pad (a trigger from half way, a stick from 70%).
    pub fn held(p: &PadSnapshot) -> Vec<Input> {
        const STICK: i16 = 23_000;
        [
            (p.a, Input::A),
            (p.b, Input::B),
            (p.x, Input::X),
            (p.y, Input::Y),
            (p.lb, Input::Lb),
            (p.rb, Input::Rb),
            (p.lt > 127, Input::Lt),
            (p.rt > 127, Input::Rt),
            (p.up, Input::Up),
            (p.down, Input::Down),
            (p.l3, Input::L3),
            (p.r3, Input::R3),
            (p.ry > STICK, Input::RightUp),
            (p.ry < -STICK, Input::RightDown),
            (p.ly > STICK, Input::LeftUp),
            (p.ly < -STICK, Input::LeftDown),
        ]
        .into_iter()
        .filter_map(|(on, i)| on.then_some(i))
        .collect()
    }
}

/// The controls a button can be set for, in the page's order. The last, the look back, only with
/// [`PadSetup::look_back`] ([`PadSetup::drives`]).
pub const DRIVES: [DriveKey; 8] = [
    DriveKey::Throttle,
    DriveKey::Brake,
    DriveKey::ShiftUp,
    DriveKey::ShiftDown,
    DriveKey::Handbrake,
    DriveKey::Reverse,
    DriveKey::View,
    DriveKey::LookBack,
];

/// The code of a control with no button: a bit of the internal word no button has.
const NO_BUTTON: u8 = 15;

/// A control's place in GT2's row.
fn slot(d: DriveKey) -> Option<usize> {
    Some(match d {
        DriveKey::Left => 0,
        DriveKey::Right => 1,
        DriveKey::Throttle => 2,
        DriveKey::Brake => 3,
        DriveKey::Handbrake => 4,
        DriveKey::Reverse => 5,
        DriveKey::ShiftUp => 6,
        DriveKey::ShiftDown => 7,
        DriveKey::View => 8,
        DriveKey::LookBack => 9,
        DriveKey::Hud => return None,
    })
}

fn pedal(d: DriveKey) -> bool {
    matches!(d, DriveKey::Throttle | DriveKey::Brake)
}

/// What steers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    LeftStick,
    RightStick,
    Dpad,
}

impl Steer {
    pub const ALL: [Steer; 3] = [Steer::LeftStick, Steer::RightStick, Steer::Dpad];

    pub fn name(self) -> &'static str {
        match self {
            Steer::LeftStick => "Left stick",
            Steer::RightStick => "Right stick",
            Steer::Dpad => "D-pad",
        }
    }

    fn codes(self) -> [u8; 2] {
        match self {
            Steer::LeftStick => [0x82; 2],
            Steer::RightStick => [0x80; 2],
            Steer::Dpad => [0x02, 0x03],
        }
    }
}

/// The stick axis a row's code reads.
fn axis_of(code: u8) -> Option<usize> {
    (code >= 0x80).then_some(usize::from(code & 0x1F)).filter(|a| *a < 4)
}

impl PadSetup {
    /// The controls that have a button of their own here.
    pub fn drives(&self) -> &'static [DriveKey] {
        &DRIVES[..if self.look_back { DRIVES.len() } else { DRIVES.len() - 1 }]
    }

    /// Buttons set before there was a look back may have given away the one GT2 has for it (LB): the other control
    /// keeps it, and the look back has none.
    pub fn tidy(&mut self) {
        for r in &mut self.setup.rows[..2] {
            if self.look_back && (2..9).any(|s| r[s] < 0x80 && r[s] & 31 == r[9] & 31) {
                r[9] = NO_BUTTON;
            }
        }
    }

    /// What steers (None: a save's own choice this page does not have).
    pub fn steer(&self) -> Option<Steer> {
        let r = &self.setup.rows[1];
        Steer::ALL.into_iter().find(|s| s.codes() == [r[0], r[1]])
    }

    pub fn set_steer(&mut self, s: Steer) {
        let was = DRIVES.map(|d| self.bound(d));
        self.setup.rows[1][..2].copy_from_slice(&s.codes());
        self.write(was);
    }

    /// What works `d` (None: a save's own choice this page does not have).
    pub fn bound(&self, d: DriveKey) -> Option<Input> {
        if !self.drives().contains(&d) {
            return None;
        }
        let code = self.setup.rows[1][slot(d)?];
        let Some(a) = axis_of(code) else {
            return BUTTONS.iter().find(|b| code < 0x80 && b.1 == code & 31).map(|b| b.0);
        };
        if code & 0xE0 == AXIS_HIGH
            && let Some(k) = self.triggers.iter().position(|t| *t == Some(a))
        {
            return Some([Input::Lt, Input::Rt][k]);
        }
        let low = match code & 0xE0 {
            AXIS_LOW => true,
            AXIS_HIGH => false,
            _ => return None,
        };
        STICKS.iter().find(|s| usize::from(s.1) == a && s.2 == low).map(|s| s.0)
    }

    /// Sets `i` for `d`. The control that had `i` gets what `d` had, so each control always has one of its own.
    pub fn bind(&mut self, d: DriveKey, i: Input) -> Result<(), String> {
        if i.button().is_none() && !pedal(d) {
            return Err("a stick can only be the throttle or the brake".into());
        }
        let k = self.drives().iter().position(|x| *x == d).ok_or("this control has no button of its own")?;
        let mut map = DRIVES.map(|x| self.bound(x));
        let had = map[k];
        map[k] = Some(i);
        if let Some(other) = (0..DRIVES.len()).find(|&o| o != k && map[o] == Some(i)) {
            let fits = |x: &Input| x.button().is_some() || pedal(DRIVES[other]);
            let free = || BUTTONS.iter().map(|b| b.0).find(|b| !map.contains(&Some(*b)));
            map[other] = had.filter(fits).or_else(free);
        }
        self.write(map);
        Ok(())
    }

    /// The assignments `map` ([`DRIVES`]' order) into GT2's digital and analog rows; None leaves a control as it is.
    fn write(&mut self, map: [Option<Input>; DRIVES.len()]) {
        // the axes taken: the steering's, the pedals' on a stick, and a save's own choices
        let mut taken = [false; 4];
        let row = self.setup.rows[1];
        let mut take = |code: u8| {
            if let Some(a) = axis_of(code) {
                taken[a] = true;
            }
        };
        take(row[0]);
        take(row[1]);
        for (d, i) in self.drives().iter().zip(&map) {
            match i {
                None => slot(*d).map(|s| take(row[s])).unwrap_or_default(),
                Some(i) => {
                    if let Some(s) = STICKS.iter().find(|s| s.0 == *i) {
                        take(AXIS_LOW | s.1);
                    }
                }
            }
        }
        self.triggers = [None; 2];
        for (d, i) in DRIVES.iter().zip(&map) {
            let (Some(i), Some(s)) = (i, slot(*d)) else { continue };
            if let Some(b) = i.button() {
                self.setup.rows[0][s] = b;
                self.setup.rows[1][s] = b;
            } else if let Some(x) = STICKS.iter().find(|x| x.0 == *i) {
                // (in the digital row the pedal keeps its button: a digital pad has no stick)
                self.setup.rows[1][s] = if x.2 { AXIS_LOW } else { AXIS_HIGH } | x.1;
            }
            // a trigger as a pedal: on an axis of its own, all of its travel
            if pedal(*d)
                && let Some(t) = i.trigger()
                && let Some(a) = [1, 3, 0, 2].into_iter().find(|a| !taken[*a])
            {
                taken[a] = true;
                self.triggers[t] = Some(a);
                self.setup.rows[1][s] = AXIS_HIGH | a as u8;
            }
        }
    }

    /// The keyboard's drive keys stand for GT2's default buttons ([`super::key_wire`]); with other buttons set they
    /// must go on doing what they are for, so each key presses what its control is set to. Returns the buttons left
    /// to press as they are.
    pub(crate) fn own_buttons(&self) -> bool {
        self.kind != PadKind::Negcon && {
            let d = ControllerSetup::default();
            let n = if self.look_back { 10 } else { 9 };
            (0..2).any(|r| self.setup.rows[r][..n] != d.rows[r][..n])
        }
    }

    /// The drive keys held (`keys`: [`DriveKey::bit`]) added to a report through its own row.
    pub(super) fn add_keys(&self, r: &mut PadReport, keys: u16) {
        let row: &SetupRow = self.setup.row(r.kind);
        for d in DriveKey::ALL {
            if keys & d.bit() == 0 {
                continue;
            }
            let Some(s) = slot(d) else {
                r.wire |= wire::SELECT;
                continue;
            };
            let code = row[s];
            match axis_of(code) {
                Some(a) if r.kind == ReportKind::Sticks => {
                    let low = code & 0xE0 == AXIS_LOW || (code < AXIS_LOW && d == DriveKey::Left);
                    r.bytes[a] = if low { 0 } else { 0xFF };
                }
                Some(_) => {}
                None => r.wire |= (0..16).map(|b| 1 << b).find(|w| internal(*w) == 1 << (code & 31)).unwrap_or(0),
            }
        }
    }
}

#[cfg(test)]
mod tests;
