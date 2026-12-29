//! The course map: GT2's own map art for a GT2 course (the course's Ui2d record, drawn in GT2's fixed map frame),
//! or, for a course of any other title (and a GT2 course without a map), a map drawn from the course's route the
//! same way for every title, in GT2's map style.
//!
//! The drawn map is legacy's (its `gt2-ovol` `present_tro::minimap`, the map a presented course got as its
//! `crsmap` picture): a 96 x 96 4-bit picture of the route's line, the shipped maps' white line with GT2's gray ramp
//! on a clear ground, at GT2's own map scale (25 m a pixel) around the middle of the route's box, smaller only when
//! the route would not fit (a course over about 2.1 km across). The picture's frame goes with it ([`MapFrame`]) so
//! the cars' dots follow the picture; GT2's own maps use GT2's constant frame (FORMULAS: `48 + (163 x X >> 12)`).

use ovol::models::records::texture::{Pixels, Texture};
use ovol::models::records::ui2d::{Piece, Rect, Ui2d};

/// GT2's map pictures are 96 x 96 texels.
pub const MAP_SIZE: usize = 96;

/// GT2's own maps draw every course at one scale: 25 m a pixel (the disc's maps against the
/// courses' road boxes).
pub const MAP_M_PER_PIXEL: f64 = 25.0;

/// Where a drawn map's picture sits in the course: pixels a meter and the meter point at the picture's center.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapFrame {
    pub px_per_m: f64,
    pub center_m: [f64; 2],
}

/// A course's map art and its frame (None: GT2's own map in GT2's fixed frame, the layout's `scale`).
#[derive(Clone, Debug, PartialEq)]
pub struct CourseMap {
    pub art: Ui2d,
    pub frame: Option<MapFrame>,
}

/// The frame of a route (points in meters, the course's x and z): GT2's map scale around the middle of the route's
/// box, smaller when the route would not fit in the picture with a 6 texel margin.
pub fn route_frame(points: &[[f64; 2]]) -> MapFrame {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in points {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    if points.is_empty() {
        return MapFrame {
            px_per_m: 1.0 / MAP_M_PER_PIXEL,
            center_m: [0.0; 2],
        };
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.0);
    MapFrame {
        px_per_m: ((MAP_SIZE as f64 - 12.0) / span).min(1.0 / MAP_M_PER_PIXEL),
        center_m: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
    }
}

/// GT2's map ramp (the shipped maps' 16 colors, legacy's): white line, grays out to black; index 15 (color 0) clear.
const RAMP: [u16; 16] = [
    0x7FFF, 0x7FFF, 0x7BDE, 0x77BD, 0x739C, 0x6739, 0x56B5, 0x4A52, 0x35AD, 0x2529, 0x18C6, 0x1084, 0x0C63, 0x0842,
    0x0421, 0x0000,
];

fn rgba(c: u16) -> [u8; 4] {
    let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
    if c == 0 {
        [0, 0, 0, 0]
    } else {
        [e(c), e(c >> 5), e(c >> 10), 255]
    }
}

/// The map drawn from a route: `points` (meters, the course's x and z, in lap order), joined into a loop unless
/// `point_to_point`. Keyed `id` (the course's content ID), one image and a `minimap` piece, as GT2's map records.
pub fn route_map(id: &str, points: &[[f64; 2]], point_to_point: bool) -> CourseMap {
    let n = MAP_SIZE;
    let frame = route_frame(points);
    let half = n as f64 / 2.0;
    let px: Vec<[f64; 2]> = points
        .iter()
        .map(|p| {
            [
                half + (p[0] - frame.center_m[0]) * frame.px_per_m,
                half + (p[1] - frame.center_m[1]) * frame.px_per_m,
            ]
        })
        .collect();
    let segs = if point_to_point || px.len() < 3 {
        px.len().saturating_sub(1)
    } else {
        px.len()
    };
    let dist = |p: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        ((p[0] - a[0] - t * dx).powi(2) + (p[1] - a[1] - t * dy).powi(2)).sqrt()
    };
    let mut idx = vec![15u8; n * n];
    // only the segments whose box comes within 2 texels of a texel are measured (long routes)
    let boxes: Vec<[f64; 4]> = (0..segs)
        .map(|i| {
            let (a, b) = (px[i], px[(i + 1) % px.len()]);
            [
                a[0].min(b[0]) - 2.0,
                a[1].min(b[1]) - 2.0,
                a[0].max(b[0]) + 2.0,
                a[1].max(b[1]) + 2.0,
            ]
        })
        .collect();
    for y in 0..n {
        for x in 0..n {
            let p = [x as f64 + 0.5, y as f64 + 0.5];
            let mut d = f64::MAX;
            for (i, bx) in boxes.iter().enumerate() {
                if p[0] < bx[0] || p[0] > bx[2] || p[1] < bx[1] || p[1] > bx[3] {
                    continue;
                }
                d = d.min(dist(p, px[i], px[(i + 1) % px.len()]));
            }
            idx[y * n + x] = if d <= 0.55 {
                0
            } else if d < 1.6 {
                (((d - 0.55) / 1.05) * 14.0).round().clamp(1.0, 14.0) as u8
            } else {
                15
            };
        }
    }
    let mut packed = Vec::with_capacity(n * n / 2);
    for y in 0..n {
        for x in (0..n).step_by(2) {
            packed.push(idx[y * n + x] | idx[y * n + x + 1] << 4);
        }
    }
    let art = Ui2d {
        id: id.to_string(),
        images: vec![Texture {
            name: format!("{id} map (drawn from the route)"),
            width: n as u32,
            height: n as u32,
            mips: false,
            pixels: Pixels::Palette {
                bits: 4,
                indices: packed,
                palettes: vec![RAMP.iter().map(|c| rgba(*c)).collect()],
            },
        }],
        fonts: Vec::new(),
        pieces: vec![Piece {
            name: "minimap".into(),
            image: 0,
            palette: 0,
            rect: Rect {
                x: 0,
                y: 0,
                w: n as u16,
                h: n as u16,
            },
        }],
        dials: Vec::new(),
    };
    CourseMap {
        art,
        frame: Some(frame),
    }
}

#[cfg(test)]
mod tests;
