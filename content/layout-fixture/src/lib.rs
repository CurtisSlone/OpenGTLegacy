//! A made-up title for layout-check's tests: its layouts (`layouts/`) and samples (`samples/`) are invented
//! bytes, not game data.
#![forbid(unsafe_code)]

/// The fixture's structures, generated from `layouts/*.json`.
#[allow(clippy::all, clippy::pedantic, missing_docs, unused)]
pub mod layouts {
    include!(concat!(env!("OUT_DIR"), "/layouts.rs"));
}
