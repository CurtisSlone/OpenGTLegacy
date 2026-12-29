//! The menus' sounds: which of GT2's nine menu effects (legacy `80060750(k)`, FORMULAS-SOUND "Menu sounds") a menu
//! action plays. The rule compares where the menu was before and after the action ([`cue`]), so every page has it
//! without a call of its own, and a page drawn anew later keeps it.

use input::{Dir, MenuAction};

/// GT2's menu effects, by its own index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Cue {
    /// Nothing that way, or not allowed.
    Refuse = 0,
    /// An item chosen.
    Confirm = 1,
    /// Back to the page before.
    Back = 2,
    /// The title's start.
    Start = 3,
    /// The cursor moved.
    Cursor = 5,
    /// A list scrolled, a page turned, a value changed.
    Scroll = 6,
}

/// What the sound is for an action that `moved` the menu (its place is another than before) or did not; `value`:
/// Left and Right change a value there (or the mouse holds a slider).
pub fn cue(a: MenuAction, moved: bool, value: bool) -> Option<Cue> {
    match a {
        MenuAction::Move(Dir::Left | Dir::Right) if value && moved => Some(Cue::Scroll),
        MenuAction::Move(_) => Some(if moved { Cue::Cursor } else { Cue::Refuse }),
        MenuAction::Select => Some(if moved { Cue::Confirm } else { Cue::Refuse }),
        _ if !moved => None,
        // (a mouse that only moves is silent, whatever it lights up on its way)
        MenuAction::PointerMove { .. } => value.then_some(Cue::Scroll),
        MenuAction::Back => Some(Cue::Back),
        MenuAction::PagePrev | MenuAction::PageNext | MenuAction::PointerWheel(_) => Some(Cue::Scroll),
        MenuAction::PointerLeft | MenuAction::PointerRelease => None,
        _ => Some(Cue::Confirm),
    }
}

#[cfg(test)]
mod tests;
