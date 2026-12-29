//! GT2's drawing records built from the disc's own files: cars ([`car`]: the model, the night model and
//! their textures). No glTF, no work folders: the converters read the disc in place (a [`DiscFiles`] such as
//! [`crate::vol::Gt2Disc`]) and return the v2 records in memory.
//!
//! The results match what the earlier port's GT2 install made (gt2-car's view at revision 4 through gt2-ovol's adapter,
//! converted to v2) field for field; the disc test (`tests/draw.rs`) compares them with a converted OVol.
//!
//! [`DiscFiles`]: title_disc::disc::DiscFiles

pub mod car;
pub mod cdo;
pub mod cdp;
pub mod layers;
mod scene;
pub mod tim;
pub mod view;
pub mod wheel;
