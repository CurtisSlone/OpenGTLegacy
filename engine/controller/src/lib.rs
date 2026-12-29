//! engine-controller: every controller the game reads, in one neutral form, and the motors going out.
//! The only crate that names a device library: XInput, `hidapi` and `gilrs`.
//!
//! * [`PadSnapshot`]: a controller's state at one read, in plain terms. What its buttons and sticks do is the
//!   systems' business (the menus' actions in `input`, the driving controls in the game).
//! * [`feed::PadFeed`]: the four slots read on their own thread, for a game that takes them in its tick. On Windows
//!   the XInput slots (`rusty-xinput`, the DLL loaded at run time) and Sony's own controllers over HID; on Linux
//!   and macOS the controllers through `gilrs`. [`feed::PadSource`] is where the states come from (a test gives its own).
//! * [`rumble::Motors`]: what a slot's two motors do; the feed sends it.
//! * [`keys::Key`]: the keyboard's keys a player can drive with, by the names the window code gives them.
//! * [`DeviceId`] and [`Kind`]: which device, and what it is, for the systems that give devices to players.
//!
//! No window library here: the app hands key and pointer events over, already named. The modules that read the
//! devices (`pads`, `pads_gilrs`, `playstation`, `same`) are private.

pub mod feed;
pub mod keys;
mod pads;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod pads_gilrs;
#[cfg(any(windows, test))]
mod playstation;
pub mod rumble;
#[cfg(any(windows, test))]
mod same;

/// A device the contract reports, by the id it has while it is connected: a
/// gamepad by its slot (0 to 3), the keyboard as one. The systems name a player's devices by these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceId {
    Pad(u8),
    Keyboard,
}

impl DeviceId {
    pub fn kind(self) -> Kind {
        match self {
            DeviceId::Pad(_) => Kind::Gamepad,
            DeviceId::Keyboard => Kind::Keyboard,
        }
    }
}

/// What a device is. Only gamepads and the keyboard are read; the other kinds are here so the systems can name
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Gamepad,
    Wheel,
    Pedals,
    Shifter,
    Keyboard,
    Mouse,
}

/// A controller's state at one poll, in plain terms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadSnapshot {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    /// A (south).
    pub a: bool,
    /// B (east).
    pub b: bool,
    /// LB.
    pub lb: bool,
    /// RB.
    pub rb: bool,
    pub start: bool,
    /// The left stick, -32768 to 32767, y up.
    pub lx: i16,
    pub ly: i16,
    /// X (west) and Y (north).
    pub x: bool,
    pub y: bool,
    /// The triggers, 0 to 255.
    pub lt: u8,
    pub rt: u8,
    /// Back (a PlayStation controller's Select) and the stick clicks (L3, R3).
    pub back: bool,
    pub l3: bool,
    pub r3: bool,
    /// The right stick, -32768 to 32767, y up.
    pub rx: i16,
    pub ry: i16,
}
