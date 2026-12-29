//! The keyboard's keys a player can drive with ([`Key`]), apart from any window library: a key is its place on the
//! keyboard (a US layout's letter), named in `game.cfg` and in recordings as winit's `KeyCode` names it.
//!
//! The keys the menus and the window need are not here (Esc, Enter, Backspace, F11, F12, Alt, the Windows key), so no
//! player can give them away.

macro_rules! keys {
    ($($id:ident $name:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Key {
            $($id),*
        }

        impl Key {
            pub const ALL: &'static [Key] = &[$(Key::$id),*];

            /// Its word in `game.cfg` and recordings.
            pub fn id(self) -> &'static str {
                match self {
                    $(Key::$id => stringify!($id)),*
                }
            }

            /// Its name for the player.
            pub fn name(self) -> &'static str {
                match self {
                    $(Key::$id => $name),*
                }
            }
        }
    };
}

keys! {
    ArrowUp "Up", ArrowDown "Down", ArrowLeft "Left", ArrowRight "Right",
    KeyA "A", KeyB "B", KeyC "C", KeyD "D", KeyE "E", KeyF "F", KeyG "G", KeyH "H", KeyI "I", KeyJ "J", KeyK "K",
    KeyL "L", KeyM "M", KeyN "N", KeyO "O", KeyP "P", KeyQ "Q", KeyR "R", KeyS "S", KeyT "T", KeyU "U", KeyV "V",
    KeyW "W", KeyX "X", KeyY "Y", KeyZ "Z",
    Digit0 "0", Digit1 "1", Digit2 "2", Digit3 "3", Digit4 "4", Digit5 "5", Digit6 "6", Digit7 "7", Digit8 "8",
    Digit9 "9",
    Space "Space", Tab "Tab", ShiftLeft "Left Shift", ShiftRight "Right Shift", ControlLeft "Left Ctrl",
    ControlRight "Right Ctrl",
    Minus "-", Equal "=", BracketLeft "[", BracketRight "]", Semicolon ";", Quote "'", Backquote "`", Backslash "\\",
    Comma ",", Period ".", Slash "/", IntlBackslash "Extra \\",
    Insert "Insert", Delete "Delete", Home "Home", End "End", PageUp "Page Up", PageDown "Page Down",
    Numpad0 "Num 0", Numpad1 "Num 1", Numpad2 "Num 2", Numpad3 "Num 3", Numpad4 "Num 4", Numpad5 "Num 5",
    Numpad6 "Num 6", Numpad7 "Num 7", Numpad8 "Num 8", Numpad9 "Num 9", NumpadAdd "Num +", NumpadSubtract "Num -",
    NumpadMultiply "Num *", NumpadDivide "Num /", NumpadDecimal "Num .",
    F1 "F1", F2 "F2", F3 "F3", F4 "F4", F5 "F5", F6 "F6", F7 "F7", F8 "F8", F9 "F9", F10 "F10",
}

impl Key {
    /// From its word (None: no such key, or one the menus keep).
    pub fn parse(id: &str) -> Option<Key> {
        Key::ALL.iter().copied().find(|k| k.id() == id)
    }
}

/// The keys that stay the menus' and the window's, by winit's names.
#[cfg(test)]
fn reserved(id: &str) -> bool {
    matches!(
        id,
        "Escape" | "Enter" | "NumpadEnter" | "Backspace" | "F11" | "F12" | "AltLeft" | "AltRight" | "SuperLeft" | "SuperRight"
    )
}

#[cfg(test)]
mod tests;
