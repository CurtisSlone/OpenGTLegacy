//! Bitmap glyphs to smooth outlines and back to pixels.
//!
//! * [`trace`]: a glyph's ink (0..1 per texel) traced into closed outlines of lines and cubic Beziers, in texels.
//! * [`raster`]: outlines filled into a coverage grid (non-zero winding, antialiased), and cubic flattening.
//! * [`outline_polys`]: a traced outline as polygons at any scale and offset, ready for [`raster::coverage`].

pub mod raster;
pub mod trace;

use trace::{Contour, Seg};

/// The contours flattened into polygons in pixel space: texel point `p` goes to `p * scale + offset`.
pub fn outline_polys(contours: &[Contour], scale: f64, offset: (f64, f64)) -> Vec<raster::Poly> {
    let to = |p: trace::P| (p.x * scale + offset.0, p.y * scale + offset.1);
    contours
        .iter()
        .map(|c| {
            let mut poly = vec![to(c.start)];
            let mut at = to(c.start);
            for s in &c.segs {
                match *s {
                    Seg::Line(q) => {
                        at = to(q);
                        poly.push(at);
                    }
                    Seg::Cubic(a, b, q) => {
                        let q = to(q);
                        raster::cubic(&mut poly, at, to(a), to(b), q);
                        at = q;
                    }
                }
            }
            poly
        })
        .collect()
}

#[cfg(test)]
mod tests;
