//! GT1's install code: reads the title's own data into the shared records. Its structure readers are generated
//! from its layout files ([`layouts`]; the decode campaign).
#![forbid(unsafe_code)]

pub mod career;
pub mod cars;
pub mod course;
pub mod disc;
pub mod draw;
pub mod edition;
pub mod install;
pub mod menuart;
pub mod parts;
pub mod records;
pub mod rows;
pub mod sound;

/// GT1's structures, generated from `layouts/*.json` by layout-check.
#[allow(clippy::all, clippy::pedantic, missing_docs, unused, non_snake_case)]
pub mod layouts {
    include!(concat!(env!("OUT_DIR"), "/layouts.rs"));
}
