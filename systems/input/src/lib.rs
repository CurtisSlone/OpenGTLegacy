//! input: menu input as one stream of [`MenuAction`]s, whatever the source. The devices are read by
//! `engine_controller`; this crate maps what it reports to the menus' actions.
//!
//! * **Controller**: an `engine_controller::PadSnapshot` goes through a [`PadMapper`]: the D-pad or the stick past
//!   its deadzone gives a direction, repeated while held (an initial delay, then a rate); A selects, B and Back go
//!   back, LB / RB change page, Start is Start. (In a race the game reads the pad's state instead: Back is the PS
//!   pad's Select, which is the music's with R1 and L1 and reaches neither; RB is R1, the view change.) [`pads::Slots`]
//!   turns each slot's states into connects, disconnects and actions. [`prompt`] names the buttons.
//! * **Keyboard**: [`key_action`] maps a [`MenuKey`] (the window code names the key) to an action. Held-key repeat
//!   comes from the system's own key repeat.
//! * **Mouse**: the window code sends [`MenuAction::PointerMove`], [`MenuAction::PointerPress`] and
//!   [`MenuAction::PointerWheel`] as they come; what is under the pointer is the menu's business.
//!
//! Title-neutral and window-library-free: no winit types here. Times are seconds as `f64` from any fixed start, so
//! the mapping is the same in a window and in a scripted (headless) run.

use engine_controller::PadSnapshot;

pub mod pads;
pub mod prompt;

/// A direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// A pointer button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerButton {
    /// Left: select.
    Primary,
    /// Right: back.
    Secondary,
}

/// One menu action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuAction {
    Move(Dir),
    Select,
    Back,
    PagePrev,
    PageNext,
    Start,
    /// The pad's X (west; ARCADE2): a page's second action (the Arcade's current car). The keyboard's Tab.
    ButtonX,
    /// The pad's Y (north; ARCADE2): a page's third action (the Arcade's last setup). The keyboard's F.
    ButtonY,
    /// The pointer moved to (x, y), window pixels.
    PointerMove {
        x: f32,
        y: f32,
    },
    /// A pointer button went down at the pointer's last position.
    PointerPress(PointerButton),
    /// The primary button went up again: GT Auto's sliders are let go (only that page gets it, and only it is recorded).
    PointerRelease,
    /// The wheel turned, lines (positive: away from the player, up).
    PointerWheel(f32),
    /// The pointer left the window.
    PointerLeft,
}

/// Where an action came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// A controller slot (0 to 3).
    Pad(u8),
    Keyboard,
    Mouse,
}

impl Source {
    /// The pointer's own source (the game shows its cursor only after one).
    pub fn is_pointer(self) -> bool {
        self == Source::Mouse
    }
}

/// The keys the menu reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Space,
    Escape,
    Backspace,
    Q,
    E,
    PageUp,
    PageDown,
    /// The pad's X and Y (ARCADE2).
    Tab,
    F,
}

/// A key's action: arrows move, Enter / Space select, Esc / Backspace go back, Q / PageUp and E / PageDown change
/// page, Tab and F are the pad's X and Y.
pub fn key_action(k: MenuKey) -> MenuAction {
    match k {
        MenuKey::Up => MenuAction::Move(Dir::Up),
        MenuKey::Down => MenuAction::Move(Dir::Down),
        MenuKey::Left => MenuAction::Move(Dir::Left),
        MenuKey::Right => MenuAction::Move(Dir::Right),
        MenuKey::Enter | MenuKey::Space => MenuAction::Select,
        MenuKey::Escape | MenuKey::Backspace => MenuAction::Back,
        MenuKey::Q | MenuKey::PageUp => MenuAction::PagePrev,
        MenuKey::E | MenuKey::PageDown => MenuAction::PageNext,
        MenuKey::Tab => MenuAction::ButtonX,
        MenuKey::F => MenuAction::ButtonY,
    }
}

/// The menus' key for a key of the keyboard by winit's name. Fixed: whatever the keys are set to drive with, these work
/// the menus.
pub fn menu_key(id: &str) -> Option<MenuKey> {
    Some(match id {
        "ArrowUp" => MenuKey::Up,
        "ArrowDown" => MenuKey::Down,
        "ArrowLeft" => MenuKey::Left,
        "ArrowRight" => MenuKey::Right,
        "Enter" | "NumpadEnter" => MenuKey::Enter,
        "Space" => MenuKey::Space,
        "Escape" => MenuKey::Escape,
        "Backspace" => MenuKey::Backspace,
        "KeyQ" => MenuKey::Q,
        "KeyE" => MenuKey::E,
        "PageUp" => MenuKey::PageUp,
        "PageDown" => MenuKey::PageDown,
        "Tab" => MenuKey::Tab,
        "KeyF" => MenuKey::F,
        _ => return None,
    })
}

/// The stick's direction: the larger axis when the stick is out of the round deadzone `deadzone` (raw units, out
/// of 32767); None inside it.
pub fn stick_dir(x: i16, y: i16, deadzone: i16) -> Option<Dir> {
    let (x, y) = (i64::from(x), i64::from(y));
    let d = i64::from(deadzone.max(0));
    if x * x + y * y <= d * d {
        return None;
    }
    Some(if x.abs() > y.abs() {
        if x > 0 { Dir::Right } else { Dir::Left }
    } else if y > 0 {
        Dir::Up
    } else {
        Dir::Down
    })
}

/// A held direction, repeated: the first step at the press, the next after `delay`, then one every `rate`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repeat {
    pub delay: f64,
    pub rate: f64,
    held: Option<(Dir, f64)>,
}

impl Repeat {
    pub fn new(delay: f64, rate: f64) -> Repeat {
        Repeat {
            delay,
            rate: rate.max(0.01),
            held: None,
        }
    }

    /// The steps owed at `now` with `dir` held (None: released). A new direction steps at once.
    pub fn update(&mut self, dir: Option<Dir>, now: f64) -> Vec<Dir> {
        let Some(d) = dir else {
            self.held = None;
            return Vec::new();
        };
        match self.held {
            Some((h, next)) if h == d => {
                let mut out = Vec::new();
                let mut next = next;
                // a long frame owes several steps, but never more than a few
                while now >= next && out.len() < 4 {
                    out.push(d);
                    next += self.rate;
                }
                if now >= next {
                    next = now + self.rate;
                }
                self.held = Some((d, next));
                out
            }
            _ => {
                self.held = Some((d, now + self.delay));
                vec![d]
            }
        }
    }
}

/// The menu's stick deadzone: half the stick's travel (a menu wants a deliberate push, not drift).
pub const MENU_DEADZONE: i16 = 16_000;
/// The repeat's first delay and rate, seconds.
pub const REPEAT_DELAY: f64 = 0.40;
pub const REPEAT_RATE: f64 = 0.11;

/// One controller's snapshots to actions: edges for buttons, a repeated direction from the D-pad (first) or the
/// stick.
#[derive(Clone, Debug)]
pub struct PadMapper {
    pub deadzone: i16,
    prev: PadSnapshot,
    repeat: Repeat,
}

impl Default for PadMapper {
    fn default() -> Self {
        PadMapper {
            deadzone: MENU_DEADZONE,
            prev: PadSnapshot::default(),
            repeat: Repeat::new(REPEAT_DELAY, REPEAT_RATE),
        }
    }
}

impl PadMapper {
    /// The actions of snapshot `s` read at `now`.
    pub fn update(&mut self, s: &PadSnapshot, now: f64) -> Vec<MenuAction> {
        let dpad = if s.up {
            Some(Dir::Up)
        } else if s.down {
            Some(Dir::Down)
        } else if s.left {
            Some(Dir::Left)
        } else if s.right {
            Some(Dir::Right)
        } else {
            None
        };
        let dir = dpad.or_else(|| stick_dir(s.lx, s.ly, self.deadzone));
        let mut out: Vec<MenuAction> = self.repeat.update(dir, now).into_iter().map(MenuAction::Move).collect();
        let p = self.prev;
        for (now_down, was, a) in [
            (s.a, p.a, MenuAction::Select),
            (s.b, p.b, MenuAction::Back),
            (s.back, p.back, MenuAction::Back),
            (s.lb, p.lb, MenuAction::PagePrev),
            (s.rb, p.rb, MenuAction::PageNext),
            (s.start, p.start, MenuAction::Start),
            (s.x, p.x, MenuAction::ButtonX),
            (s.y, p.y, MenuAction::ButtonY),
        ] {
            if now_down && !was {
                out.push(a);
            }
        }
        self.prev = *s;
        out
    }
}

#[cfg(test)]
mod tests;
