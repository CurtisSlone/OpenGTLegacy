//! The course as the race reads it.
//!
//! * [`course`]: GT2's typed course ([`Course`]) and its queries, integer for integer (GT2's lookup and the
//!   whole-course lookup of [`whole`]);
//! * [`gt2`]: a GT2 course's classic block (OVol `Gt2Classic`) as a [`Course`];
//! * [`present`]: an imported course's OVol `Physics` record presented as a GT2 course (the frame, the road and
//!   walls of [`native`], the made stage routes of [`stage_route`], the AI line check of [`line_check`]), with the
//!   transform between the physics frame and the record's frame in meters;
//! * [`center`]: the middle of the road, for drawing the course from above;
//! * [`fixtures`]: small made courses (a flat plane, a chain of sections) for tests and measurements;
//! * [`pits`]: an imported course's pit lane, made ready for GT2's pit rules;
//! * [`track`]: one `Track` interface over a loaded course, for everything outside the classic tick.
//!
//! The classic tick calls [`Course`] directly. No environment reads and no process statics: the presenter's options
//! are [`present::PresentOptions`].

// GT2's code is kept as transliterated (index loops, GT2's argument lists).
#![allow(clippy::needless_range_loop, clippy::too_many_arguments)]

pub mod center;
pub mod course;
pub mod fixtures;
pub mod gt2;
pub mod line_check;
pub mod native;
pub mod pits;
pub mod present;
pub mod race_lines;
pub mod stage_route;
pub mod surface;
pub mod track;
pub mod whole;

pub use course::{
    AiNodeDef, Course, CourseMeter, CoursePoint, CourseSection, CourseVertex, FaceGrid, Lookup, LookupCache, ProbeHit,
    RoadFace, Wall, WallGte,
};
