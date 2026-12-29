//! The 2D overlay: screen-space quads drawn over a target with the PS1's 2D rules, for HUDs and menus.
//!
//! * A quad's corners are in the overlay's own units (a PS1 layout: 320 x 240), in the PS1's order (triangles
//!   0-1-2 and 1-3-2). The overlay puts unit (x, y) at pixel `origin + (x, y) x scale`.
//! * **Textured** quads read their texture by exact texel fetch: texture coordinates are in texels, and a pixel
//!   takes the texel under its center (no filtering), so at an integer `scale` each texel is a `scale` x `scale`
//!   block and nothing bleeds between neighboring images.
//! * **Texel 0 is transparent**: a texel of alpha 0 (the PS1's color 0x0000) is not drawn.
//! * **Color x texel / 128**: the corner colors modulate the texel, 128 neutral, saturated at 255 (a corner color of
//!   (128, 128, 128) draws the texel as it is).
//! * **Semi-transparency**: a quad with `semi` set blends with one of the PS1's four modes (Average, Add, Subtract,
//!   AddQuarter; the other [`BlendMode`]s work too). A textured one blends only its STP texels (stored as half
//!   alpha, 128) and draws its other texels opaque; an untextured one blends all of it.
//! * **Smooth** quads: a textured quad with `semi` = [`BlendMode::Alpha`] reads its texture with bilinear filtering
//!   (not exact fetch) and blends by the texel's alpha, `src * a + dst * (1 - a)`, color x texel / 128 as above:
//!   for antialiased text from a glyph atlas and for photographs. Not a PS1 rule; see [`Quad2d::smooth`].
//! * **Crisp** quads: a textured quad with `semi` = [`BlendMode::Premultiplied`] reads by exact texel fetch and
//!   blends by the texel's (straight) alpha: pixel art with see-through texels ([`Quad2d::crisp`]).
//! * **Flat and Gouraud** quads: untextured, the corner colors interpolated (all four equal: flat).
//! * Quads draw in list order, each over the ones before (no depth).

use crate::scene::{BlendMode, TextureId};

/// One screen-space quad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad2d {
    /// Corners, overlay units, in the PS1's order (0 top left, 1 top right, 2 bottom left, 3 bottom right for a
    /// rectangle).
    pub pts: [[f32; 2]; 4],
    /// Texture coordinates of the corners, texels (ignored when untextured).
    pub uvs: [[f32; 2]; 4],
    /// Corner colors (RGB, 128 neutral for a textured quad; the color itself for an untextured one).
    pub colors: [[u8; 3]; 4],
    /// The texture (None: untextured).
    pub texture: Option<TextureId>,
    /// Semi-transparent with this blend (None: opaque).
    pub semi: Option<BlendMode>,
}

impl Quad2d {
    /// A sprite: `w` x `h` texels from (`u`, `v`) drawn at (`x`, `y`), one color.
    pub fn sprite(
        texture: TextureId,
        (x, y): (f32, f32),
        (u, v, w, h): (f32, f32, f32, f32),
        color: [u8; 3],
    ) -> Quad2d {
        Quad2d {
            pts: [[x, y], [x + w, y], [x, y + h], [x + w, y + h]],
            uvs: [[u, v], [u + w, v], [u, v + h], [u + w, v + h]],
            colors: [color; 4],
            texture: Some(texture),
            semi: None,
        }
    }

    /// An untextured quad with per-corner colors (all equal: flat).
    pub fn shaded(pts: [[f32; 2]; 4], colors: [[u8; 3]; 4]) -> Quad2d {
        Quad2d {
            pts,
            uvs: [[0.0; 2]; 4],
            colors,
            texture: None,
            semi: None,
        }
    }

    /// The same quad drawn smooth (textured: bilinear read, blended by the texel's alpha).
    pub fn smooth(self) -> Quad2d {
        self.blended(BlendMode::Alpha)
    }

    /// The same quad drawn crisp (textured: exact texel fetch, blended by the texel's alpha).
    pub fn crisp(self) -> Quad2d {
        self.blended(BlendMode::Premultiplied)
    }

    /// The same quad, semi-transparent with `mode`.
    pub fn blended(self, mode: BlendMode) -> Quad2d {
        Quad2d {
            semi: Some(mode),
            ..self
        }
    }
}

/// A list of quads and where the overlay's units land on the target.
#[derive(Clone, Copy, Debug)]
pub struct Overlay<'a> {
    /// Pixels per unit (an integer scale gives exact texel blocks).
    pub scale: u32,
    /// Where unit (0, 0) lands, pixels.
    pub origin: [i32; 2],
    /// The quads, drawn in order.
    pub quads: &'a [Quad2d],
}
