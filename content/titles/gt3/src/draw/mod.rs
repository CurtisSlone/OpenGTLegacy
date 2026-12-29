//! GT3's drawing records built from the disc files: the car files' models, textures and wheels as
//! the Car record's visual and its texture set. A port of the legacy chain (car file to scene to records), with no
//! glTF in between: [`files`] reads the car file, [`gs`] holds the texture uploads as the GS memory does,
//! [`scene`] walks the node programs into triangles, [`view`] makes one view (day or dusk) and [`car`] the records;
//! [`tags`] reads the GS state tagged into material names.

pub mod car;
pub mod files;
pub mod gs;
pub mod scene;
pub mod tags;
pub mod view;
