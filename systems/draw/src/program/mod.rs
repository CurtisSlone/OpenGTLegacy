//! Title draw programs: a title's own rules over a record's drawing facts
//! (`Car.draw`). First step: GT4 cars ([`gt4`]).
//!
//! A program has two halves:
//!
//! * **At load**, it decides from the facts what the shared fields only approximate: the alpha rule of each range
//!   (from the GS test and the draw's texels), which parts it draws (by role), and it prepares the resources of the
//!   passes the shared fields leave out (GT4's light-shadow hull).
//! * **Each frame**, it returns the whole draw list for the item ([`Program::frame`]): the items as the adapter and
//!   the decorators left them, with its own passes where they go. The base renderer only runs the list.
//!
//! A record with no facts (`Car.draw` None: an older install, or a title whose install writes none) never gets a
//! program: it draws through the plain path as before.

pub mod gt4;

use std::fmt;

use engine_render::{Camera, DrawItem, Light};

/// What a program may read each frame: the camera, the frame's light and exposure as the decorators set them, and
/// the course the item is drawn on (None: no course, such as a studio light in a menu).
#[derive(Clone, Copy, Debug)]
pub struct FrameState {
    pub camera: Camera,
    pub light: Light,
    pub exposure: f32,
    pub course: Option<CourseFrame>,
}

/// What a course gives the cars drawn on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CourseFrame {
    /// Its car light (divided by its exposure, as [`crate::course_light`] gives it).
    pub light: Light,
    /// Its frame scale (None: 1.0).
    pub exposure: Option<f32>,
    /// Its car shadow's color and alpha as stored (GT3 / GT4 `Env0` +0xA60..+0xA6C; None: the course has none).
    pub shadow: Option<[f32; 4]>,
}

/// A title's draw program for one loaded item.
pub trait Program: fmt::Debug + Send + Sync {
    /// The program's name (logs, reports).
    fn name(&self) -> &'static str;

    /// The whole draw list of the frame: `items` are the item's draws as the adapter and the decorators left them
    /// (the drawable's first); the program writes every draw of the frame into `out`, in order.
    fn frame(&self, state: &FrameState, items: &[DrawItem], out: &mut Vec<DrawItem>);

    /// The program for a posed copy of its drawable ([`crate::Drawable::posed`]): `map[k]` is item `k`'s index in
    /// the copy (None: left out). A pass that follows a left-out item is dropped for that copy.
    fn posed(&self, map: &[Option<usize>]) -> std::sync::Arc<dyn Program>;
}
