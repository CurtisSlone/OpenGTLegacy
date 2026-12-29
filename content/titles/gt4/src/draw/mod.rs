//! GT4's drawing records built from the disc's own files: cars ([`car`]: the body, the lamps-lit night
//! set, the wheels and their textures). No glTF, no work folders: the converters read the car's files in memory and
//! return the v2 records.
//!
//! The results follow what legacy's GT4 install made (gt4-peek's car export at asset revision 4 through gt4-ovol's
//! car adapter 13 and gt2-ovol's view loader, converted to v2); the disc test (`tests/draw.rs`) compares them with
//! a converted OVol.

pub mod bc;
pub mod car;
pub mod cull;
pub mod gs;
pub mod mdls;
pub(crate) mod scene;
pub mod view;
pub mod walk;
pub mod wheels;
