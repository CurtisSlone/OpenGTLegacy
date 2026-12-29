//! The wheels GT2's shops sell (`/carwheel/<key>.tim`): 48 x 48 pictures of 16 colors, one a wheel. In a race GT2
//! lays the picture of a car's bought wheel over the hub in the car's own texture (resident `800614F8`,
//! `800677F8`), so each is kept as a texture of its own, its colors as a car's texture gives them
//! ([`crate::draw::cdp::rgba`]: halfword 0 transparent, every other color opaque).

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::texture::{TexSet, Texture};

use crate::draw::{car, cdp, tim};
use crate::gz;

/// The folder on the disc.
pub const FOLDER: &str = "carwheel/";
/// A picture's width and height, texels.
pub const SIZE: u32 = 48;

/// The wheel files on the disc, in order of their names.
pub fn files(disc: &dyn DiscFiles) -> Vec<String> {
    let mut v: Vec<String> = disc
        .paths()
        .into_iter()
        .filter(|p| p.starts_with(FOLDER) && key(p).is_some())
        .collect();
    v.sort();
    v
}

/// The key in a wheel file's path (`carwheel/en004-5s.tim`: `en004-5s`).
fn key(path: &str) -> Option<&str> {
    let name = path.strip_prefix(FOLDER)?;
    name.strip_suffix(".gz").unwrap_or(name).strip_suffix(".tim")
}

/// Every wheel's picture, a texture named by the wheel's key.
pub fn build(disc: &dyn DiscFiles) -> Result<TexSet, Error> {
    let textures = files(disc)
        .iter()
        .map(|p| picture(disc, p).map_err(|e| Error(format!("{p}: {}", e.0))))
        .collect::<Result<Vec<_>, _>>()?;
    if textures.is_empty() {
        return Err(Error(format!("{FOLDER}: no wheels on this disc")));
    }
    Ok(TexSet { textures })
}

fn picture(disc: &dyn DiscFiles, path: &str) -> Result<Texture, Error> {
    let bytes = gz::maybe_gunzip(disc.file(path).ok_or_else(|| Error("not in this image".into()))?)?;
    let t = tim::parse(&bytes, 0)?;
    let clut = t.clut.as_deref().unwrap_or_default();
    if (t.bpp, t.width, t.height) != (4, SIZE, SIZE) || clut.len() < 16 {
        return Err(Error(format!(
            "{} x {}, {} bits, {} colors: not a wheel's picture",
            t.width,
            t.height,
            t.bpp,
            clut.len()
        )));
    }
    let rgba: Vec<u8> = t.indices.iter().flat_map(|&i| cdp::rgba(clut[usize::from(i)])).collect();
    let name = key(path).unwrap_or(path);
    Ok(Texture {
        mips: false,
        ..car::single(name, SIZE, SIZE, &rgba)
    })
}
