//! GT1's drawing records built from the disc's own files: cars ([`car`]: the day model, the lit-lamp
//! model as the night set, their textures). No glTF, no work folders: the builder reads CAR.DAT and CARCADE.DAT
//! pairs in memory ([`model`]) and returns the v2 records.
//!
//! The results match what the legacy GT1 install made (gt1-ovol's car adapter at version 5, converted to v2) field
//! for field; the disc test (`tests/draw.rs`) compares them with a converted OVol.

pub mod car;
pub mod model;
