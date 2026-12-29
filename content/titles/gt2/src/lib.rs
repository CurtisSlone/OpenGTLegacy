//! GT2's install code: reads the title's own data into the shared records. Its structure readers are generated
//! from its layout files ([`layouts`]; the decode campaign).
#![forbid(unsafe_code)]

pub mod arcadeart;
pub mod career;
pub mod classic;
pub mod classic_rows;
pub mod colors;
pub mod course;
pub mod draw;
pub mod edition;
pub mod eventnames;
pub mod gz;
pub mod install;
pub mod menuart;
pub mod names;
pub mod parts;
pub mod pictures;
pub mod program;
pub mod rows;
pub mod shop;
pub mod sound;
pub mod ui2d;
pub mod usedcar;
pub mod vol;
pub mod wheels;

/// GT2's structures, generated from `layouts/*.json` by layout-check.
#[allow(clippy::all, clippy::pedantic, missing_docs, unused, non_snake_case)]
pub mod layouts {
    include!(concat!(env!("OUT_DIR"), "/layouts.rs"));
}
