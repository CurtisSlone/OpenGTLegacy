//! Contact sheets for review: one tile per catalog entry (its first use's image, at most 64 px), labeled with the
//! entry's number. `sheets.json` lists which entry each tile is.

use std::path::Path;

use crate::pix::{Rgba, save_png};

const TILE: u32 = 64;
const PAD: u32 = 4;
const LABEL: u32 = 9;
const COLS: u32 = 16;
const ROWS: u32 = 12;

/// 3 x 5 digits, rows top to bottom, 3 bits each (bit 2 = left).
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

fn text(img: &mut Rgba, x: u32, y: u32, s: &str, c: [u8; 4]) {
    let mut cx = x;
    for ch in s.chars() {
        if let Some(d) = ch.to_digit(10) {
            for (row, bits) in DIGITS[d as usize].iter().enumerate() {
                for col in 0..3u32 {
                    if bits & (4 >> col) != 0 {
                        img.set(cx + col, y + row as u32, c);
                    }
                }
            }
        }
        cx += 4;
    }
}

/// Writes `<stem>_<k>.png` sheets of `tiles` (number, picture); returns the file names and the numbers each holds.
pub fn write(dir: &Path, stem: &str, tiles: &[(usize, &Rgba)]) -> Result<Vec<(String, Vec<usize>)>, String> {
    let per = (COLS * ROWS) as usize;
    let mut out = Vec::new();
    for (k, chunk) in tiles.chunks(per).enumerate() {
        let rows = (chunk.len() as u32).div_ceil(COLS);
        let (cw, ch) = (TILE + PAD, TILE + PAD + LABEL);
        let mut img = Rgba::new(COLS * cw + PAD, rows * ch + PAD, [24, 24, 24, 255]);
        for (i, (n, pic)) in chunk.iter().enumerate() {
            let (gx, gy) = (i as u32 % COLS, i as u32 / COLS);
            let (x0, y0) = (PAD + gx * cw, PAD + gy * ch);
            let t = pic.thumb(TILE);
            for y in 0..TILE {
                for x in 0..TILE {
                    // checker under see-through texels
                    let chk = if ((x / 8) + (y / 8)) % 2 == 0 { 90 } else { 60 };
                    let bg = [chk, chk, chk, 255];
                    let c = if x < t.w && y < t.h {
                        let p = t.at(x, y);
                        let a = u32::from(p[3]);
                        [0, 1, 2].map(|j| ((u32::from(p[j]) * a + u32::from(bg[j]) * (255 - a)) / 255) as u8)
                    } else {
                        [bg[0] / 2, bg[1] / 2, bg[2] / 2]
                    };
                    img.set(x0 + x, y0 + y, [c[0], c[1], c[2], 255]);
                }
            }
            text(&mut img, x0 + 1, y0 + TILE + 2, &n.to_string(), [230, 230, 230, 255]);
        }
        let name = format!("{stem}_{k:02}.png");
        save_png(&dir.join(&name), &img)?;
        out.push((name, chunk.iter().map(|(n, _)| *n).collect()));
    }
    Ok(out)
}
