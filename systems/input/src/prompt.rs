//! What a button is called: the one place for it. Everything the player reads names a button by a mark in its text
//! ([`CROSS`], [`L1`]: `[cross]`, `[l1]`), and [`say`] or [`pieces`] turns the marks into names, the four faces'
//! shapes, or (player 1 on the keyboard) the keys that do the same in the menus.
//!
//! The names are the PlayStation's, by place: an XInput controller's A is Cross, B Circle, X Square, Y Triangle,
//! LB / RB L1 / R1, LT / RT L2 / R2, Back Select. What each does is not changed by its name. The menus' text drawing
//! (`menu::draw`) reads the marks in every text it draws, so a page writes `(CROSS, "Buy")` in its hint bar or
//! `format!("{CROSS} on the COURSE card")` in a line and nothing else; text drawn elsewhere goes through [`say`].
//! `systems/menu/tests/prompts.rs` fails on a text that names a button in another way.

use std::borrow::Cow;

macro_rules! buttons {
    ($($(#[$doc:meta])* $id:ident $mark:literal $name:literal $key:literal,)*) => {
        $($(#[$doc])* pub const $id: &str = concat!("[", $mark, "]");)*
        /// (mark, the button's name, the key that does the same in the menus)
        const ALL: &[(&str, &str, &str)] = &[$(($id, $name, $key),)*];
    };
}

buttons! {
    CROSS "cross" "Cross" "Enter",
    CIRCLE "circle" "Circle" "Esc",
    SQUARE "square" "Square" "Tab",
    TRIANGLE "triangle" "Triangle" "F",
    L1 "l1" "L1" "Q",
    R1 "r1" "R1" "E",
    /// The L1 and R1 pair (pages, tabs).
    L1_R1 "l1r1" "L1 / R1" "Q / E",
    L2 "l2" "L2" "L2",
    R2 "r2" "R2" "R2",
    L3 "l3" "L3" "L3",
    R3 "r3" "R3" "R3",
    /// No key does what Start does in the menus.
    START "start" "Start" "Start",
    SELECT "select" "Select" "Select",
    /// The next song and the one before, in the menus and in a race.
    NEXT_SONG "next-song" "Select + R1" ".",
    PREVIOUS_SONG "previous-song" "Select + L1" ",",
    /// Pause in a race, and no to a control that waits for its button: Start, or Esc.
    PAUSE "pause" "Start" "Esc",
}

/// A button whose name is a shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    Cross,
    Circle,
    Square,
    Triangle,
}

/// A part of a text: words, or a face button to draw as its shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Words(Cow<'a, str>),
    Face(Face),
}

/// The next mark in `s`: where it starts, and its line.
fn mark(s: &str) -> Option<(usize, &'static (&'static str, &'static str, &'static str))> {
    s.match_indices('[').find_map(|(i, _)| Some((i, ALL.iter().find(|b| s[i..].starts_with(b.0))?)))
}

/// `text` with its buttons named: the controller's, or the keys'.
pub fn say(text: &str, keys: bool) -> Cow<'_, str> {
    let mut rest = text;
    let mut out = String::new();
    while let Some((i, b)) = mark(rest) {
        out.push_str(&rest[..i]);
        out.push_str(if keys { b.2 } else { b.1 });
        rest = &rest[i + b.0.len()..];
    }
    if out.is_empty() && rest.len() == text.len() {
        return Cow::Borrowed(text);
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// `text` for a state dump. The only buttons a dumped text named before the marks were A, so an old recording's
/// hashes need that letter for [`CROSS`]; the other marks stay as they are.
pub fn dumped(text: &str) -> Cow<'_, str> {
    if text.contains(CROSS) { Cow::Owned(text.replace(CROSS, "A")) } else { Cow::Borrowed(text) }
}

/// `text` for a place where room is short (a hint bar): the face buttons as their shapes, the others named.
pub fn pieces(text: &str, keys: bool) -> Vec<Piece<'_>> {
    let mut v = Vec::new();
    let mut rest = text;
    let mut from = 0;
    while let Some((i, b)) = mark(&rest[from..]) {
        let face = match b.0 {
            _ if keys => None,
            CROSS => Some(Face::Cross),
            CIRCLE => Some(Face::Circle),
            SQUARE => Some(Face::Square),
            TRIANGLE => Some(Face::Triangle),
            _ => None,
        };
        let end = from + i + b.0.len();
        match face {
            Some(f) => {
                if from + i > 0 {
                    v.push(Piece::Words(say(&rest[..from + i], keys)));
                }
                v.push(Piece::Face(f));
                rest = &rest[end..];
                from = 0;
            }
            None => from = end,
        }
    }
    if !rest.is_empty() {
        v.push(Piece::Words(say(rest, keys)));
    }
    v
}

#[cfg(test)]
mod tests;
