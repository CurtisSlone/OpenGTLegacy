//! Controllers on Linux and macOS through `gilrs`, four slots as XInput has.
//!
//! * `gilrs` reads the system's input devices (the kernel's on Linux, IOKit's HID devices on macOS) and
//!   lays each pad out with the community controller database
//!   (SDL_GameControllerDB, built into `gilrs`; a player's own lines in `SDL_GAMECONTROLLERCONFIG` are added), so
//!   pads that do not use the kernel's standard gamepad names still get the right buttons. Its own filters (deadzone,
//!   jitter) are off: the game has its own deadzone, as on XInput.
//! * A pad takes the first empty slot when it connects and leaves it when it goes away. Each read takes the events
//!   since the last one, then reads the slot's pad as it is now.
//! * Vibration is two endless effects for a pad that has motors, one for each, whose strength follows the game; made when
//!   the pad first shakes. `gilrs` has a thread of its own for them, which tells the pad every 50 ms, each time for 100 ms: a
//!   game that is gone leaves no motor on. On macOS `gilrs` has no vibration: no pad there has motors.
//! * A device the player may not read is passed over by `gilrs` (most systems let the seat's user read controllers;
//!   elsewhere the player needs the `input` group).

use gilrs::ff::{BaseEffect, BaseEffectType, Effect, EffectBuilder, Repeat, Replay, Ticks};
use gilrs::{Axis, Button, GamepadId, Gilrs, GilrsBuilder};

use crate::PadSnapshot;
use crate::rumble::Motors;

/// The four slots.
pub(crate) struct GilrsPads {
    gilrs: Option<Gilrs>,
    slots: [Option<GamepadId>; 4],
    /// The motors' effects (strong, weak) of the pad in each slot.
    effects: [Option<(GamepadId, [Effect; 2])>; 4],
}

impl GilrsPads {
    /// `gilrs` started, and the pads already there in the slots (the error: why no controller can be read).
    pub(crate) fn new() -> (GilrsPads, Option<String>) {
        let built = GilrsBuilder::new().with_default_filters(false).add_env_mappings(true).add_included_mappings(true).build();
        let (gilrs, error) = match built {
            Ok(g) => (Some(g), None),
            Err(gilrs::Error::NotImplemented(_)) => (None, Some("controllers cannot be read on this system".into())),
            Err(e) => (None, Some(format!("controllers could not be read ({e}): no controller"))),
        };
        let mut p = GilrsPads { gilrs, slots: [None; 4], effects: Default::default() };
        p.take_events();
        (p, error)
    }

    /// Slot `i`'s state now (None: nothing there).
    pub(crate) fn read(&mut self, i: usize) -> Option<PadSnapshot> {
        self.take_events();
        let id = (*self.slots.get(i)?)?;
        let pad = self.gilrs.as_ref()?.connected_gamepad(id)?;
        Some(snapshot(|b| (pad.is_pressed(b), pad.button_data(b).map(|d| d.value())), |a| pad.value(a)))
    }

    /// Whether slot `i`'s pad has motors (None: nothing there).
    pub(crate) fn shakes(&self, i: usize) -> Option<bool> {
        let id = (*self.slots.get(i)?)?;
        Some(self.gilrs.as_ref()?.connected_gamepad(id)?.is_ff_supported())
    }

    /// Slot `i`'s motors from now on; false: not taken.
    pub(crate) fn shake(&mut self, i: usize, m: Motors) -> bool {
        self.try_shake(i, m).is_some()
    }

    fn try_shake(&mut self, i: usize, m: Motors) -> Option<()> {
        let id = (*self.slots.get(i)?)?;
        if !self.shakes(i)? {
            return None;
        }
        let kept = &mut self.effects[i];
        if kept.as_ref().is_none_or(|e| e.0 != id) {
            let g = self.gilrs.as_mut()?;
            let mut made = |kind| {
                let scheduling = Replay { play_for: Ticks::from_ms(50), ..Default::default() };
                let e = EffectBuilder::new()
                    .add_effect(BaseEffect { kind, scheduling, ..Default::default() })
                    .gamepads(&[id])
                    .repeat(Repeat::Infinitely)
                    .gain(0.0)
                    .finish(g)
                    .ok()?;
                e.play().ok()?;
                Some(e)
            };
            let strong = made(BaseEffectType::Strong { magnitude: u16::MAX })?;
            *kept = Some((id, [strong, made(BaseEffectType::Weak { magnitude: u16::MAX })?]));
        }
        let [strong, weak] = &kept.as_ref()?.1;
        strong.set_gain(f32::from(m.strong) / 255.0).ok()?;
        weak.set_gain(f32::from(m.weak) / 255.0).ok()
    }

    /// The events since the last read: the state kept up to date, pads into and out of the slots.
    fn take_events(&mut self) {
        let Some(g) = self.gilrs.as_mut() else { return };
        while g.next_event().is_some() {}
        // a slot whose pad went away is empty; a pad not in a slot takes the first empty one
        for s in &mut self.slots {
            if s.is_some_and(|id| g.connected_gamepad(id).is_none()) {
                *s = None;
            }
        }
        let mut ids: Vec<GamepadId> = g.gamepads().map(|(id, _)| id).collect();
        ids.sort_by_key(|id| usize::from(*id));
        for id in ids {
            if self.slots.contains(&Some(id)) {
                continue;
            }
            match self.slots.iter_mut().find(|s| s.is_none()) {
                Some(free) => *free = Some(id),
                None => break,
            }
        }
    }
}

/// A pad's state from its buttons (`button`: pressed, and the value 0 to 1 when it has one) and axes (`axis`: -1 to
/// 1, y up), in XInput's names and ranges.
fn snapshot(button: impl Fn(Button) -> (bool, Option<f32>), axis: impl Fn(Axis) -> f32) -> PadSnapshot {
    let on = |b| button(b).0;
    // a trigger's value when it has one, else all the way when pressed
    let trigger = |b| {
        let (pressed, v) = button(b);
        let f = v.unwrap_or(if pressed { 1.0 } else { 0.0 });
        (f.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    let stick = |a| (axis(a).clamp(-1.0, 1.0) * 32767.0).round() as i16;
    // the d-pad: buttons, or a hat (an axis)
    let (dx, dy) = (axis(Axis::DPadX), axis(Axis::DPadY));
    PadSnapshot {
        up: on(Button::DPadUp) || dy > 0.5,
        down: on(Button::DPadDown) || dy < -0.5,
        left: on(Button::DPadLeft) || dx < -0.5,
        right: on(Button::DPadRight) || dx > 0.5,
        a: on(Button::South),
        b: on(Button::East),
        x: on(Button::West),
        y: on(Button::North),
        lb: on(Button::LeftTrigger),
        rb: on(Button::RightTrigger),
        start: on(Button::Start),
        back: on(Button::Select),
        l3: on(Button::LeftThumb),
        r3: on(Button::RightThumb),
        lx: stick(Axis::LeftStickX),
        ly: stick(Axis::LeftStickY),
        rx: stick(Axis::RightStickX),
        ry: stick(Axis::RightStickY),
        lt: trigger(Button::LeftTrigger2),
        rt: trigger(Button::RightTrigger2),
    }
}

#[cfg(test)]
mod tests;
