//! GT2's shop wheels: 48 x 48 pictures (`/carwheel/<key>.tim` on the disc; the `gt2-wheels` `TexSet` of a GT2
//! install) that GT2 lays over a car's own hub picture when the car's set-up names one (resident `800614F8`,
//! `800677F8`).

use std::sync::Arc;

use engine_render::Image;
use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::texture::{GT2_WHEELS_ID, TexSet};

use crate::convert::decode::decode_quiet;
use crate::convert::read;
use crate::DrawError;

/// A picture's width and height, texels.
pub const HUB_SIZE: u32 = 48;
/// The maker letters of a key, by their number in a wheel's code (ovl4 `80050898`).
const MAKERS: [&str; 9] = ["bb", "br", "du", "en", "fa", "oz", "ra", "sp", "yo"];
/// The bits of a set-up's wheel word that hold the variant; the others are the wheel's code.
const VARIANT: u32 = 0x1F << 8;

/// A wheel's picture, to be drawn on a car ([`crate::CarOptions::hub`]).
#[derive(Clone)]
pub struct Hub {
    /// The wheel's code (`DbWheel.id`).
    pub code: u32,
    /// 48 x 48 texels, RGBA.
    pub rgba: Arc<Vec<u8>>,
}

impl PartialEq for Hub {
    fn eq(&self, o: &Hub) -> bool {
        self.code == o.code
    }
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Hub({:#x})", self.code)
    }
}

/// The code of the wheel named `key` (boot `80011570`): the maker in the top 4 bits, the number from bit 16, the
/// bolts (4, 5, 6: 1 to 3) from bit 13, the finish's letter.
pub fn code_of(key: &str) -> Option<u32> {
    let b = key.as_bytes();
    if b.len() != 8 || !key.is_ascii() {
        return None;
    }
    let maker = MAKERS.iter().position(|m| *m == &key[..2])? as u32;
    let number: u32 = key[2..5].parse().ok()?;
    let bolts = match b[6] {
        b'4' => 1,
        b'5' => 2,
        b'6' => 3,
        _ => 0,
    };
    Some(maker << 28 | number << 16 | bolts << 13 | u32::from(b[7]))
}

/// The wheel code a set-up's wheel word names (None: the car's own wheel).
pub fn code_in(word: u32) -> Option<u32> {
    Some(word & !VARIANT).filter(|c| *c != 0)
}

/// Every wheel of the install `o` by its key, in the record's order.
pub fn gt2_wheels(o: &Ovol) -> Result<Vec<(String, Hub)>, DrawError> {
    let set: TexSet = read(o, GT2_WHEELS_ID, Kind::TexSet, 0)?;
    let bad = |n: &str| DrawError::Invalid(format!("{GT2_WHEELS_ID}: {n}: not a wheel's picture"));
    set.textures
        .iter()
        .map(|t| {
            let code = code_of(&t.name).ok_or_else(|| bad(&t.name))?;
            let img = decode_quiet(t, 0)
                .filter(|i| (i.width, i.height) == (HUB_SIZE, HUB_SIZE))
                .ok_or_else(|| bad(&t.name))?;
            let hub = Hub { code, rgba: Arc::new(img.rgba) };
            Ok((t.name.clone(), hub))
        })
        .collect()
}

/// The picture for a set-up's wheel word (None: the car's own wheel).
pub fn hub_of(o: &Ovol, word: u32) -> Result<Option<Hub>, DrawError> {
    let Some(code) = code_in(word) else { return Ok(None) };
    match gt2_wheels(o)?.into_iter().find(|(_, h)| h.code == code) {
        Some((_, h)) => Ok(Some(h)),
        None => Err(DrawError::Missing(format!("{GT2_WHEELS_ID}: wheel {code:#x}"))),
    }
}

/// `hub` over the top-left corner of a car's picture, where GT2 keeps the hub (its band of sub-palette 0 is the
/// first). False: the picture is too small to be one.
pub(crate) fn lay(img: &mut Image, hub: &Hub) -> bool {
    let (w, n) = (img.width as usize * 4, HUB_SIZE as usize * 4);
    if img.width < HUB_SIZE || img.height < HUB_SIZE || hub.rgba.len() != n * HUB_SIZE as usize {
        return false;
    }
    for (to, from) in img.rgba.chunks_exact_mut(w).zip(hub.rgba.chunks_exact(n)) {
        to[..n].copy_from_slice(from);
    }
    true
}

#[cfg(test)]
mod tests;
