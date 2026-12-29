//! Shots: RGBA pixels to PNG files and back, numbered names that never overwrite, and contact sheets (shots in rows
//! with a plain label under each, in a 3 x 5 pixel font: capitals, digits and a few marks).

use std::path::{Path, PathBuf};

use crate::Res;

/// Writes RGBA8 pixels (rows top to bottom) as an RGB PNG (the alpha dropped).
pub fn save_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Res<()> {
    check_size(path, w, h, rgba)?;
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    encode(path, w, h, png::ColorType::Rgb, &rgb)
}

/// Writes RGBA8 pixels (rows top to bottom) as an RGBA PNG.
pub fn save_png_rgba(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Res<()> {
    check_size(path, w, h, rgba)?;
    encode(path, w, h, png::ColorType::Rgba, rgba)
}

fn check_size(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Res<()> {
    if rgba.len() != (w as usize) * (h as usize) * 4 {
        return Err(format!("{}: {} bytes for {w}x{h}", path.display(), rgba.len()));
    }
    Ok(())
}

/// One 8-bit PNG of `color` from `data`; the file's folder is made when missing.
fn encode(path: &Path, w: u32, h: u32, color: png::ColorType, data: &[u8]) -> Res<()> {
    if let Some(d) = path.parent()
        && !d.as_os_str().is_empty()
    {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(color);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| format!("{}: {e}", path.display()))?;
    wr.write_image_data(data)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    wr.finish().map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads an RGBA8 or RGB8 PNG as RGBA8: (width, height, pixels).
pub fn load_png(path: &Path) -> Res<(u32, u32, Vec<u8>)> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut dec = ::png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(::png::Transformations::EXPAND | ::png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("png: size")?];
    let info = r.next_frame(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
    let px = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        ::png::ColorType::Rgba => px.to_vec(),
        ::png::ColorType::Rgb => px.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        ::png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        ::png::ColorType::GrayscaleAlpha => px.chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        ::png::ColorType::Indexed => return Err(format!("{}: indexed after expansion", path.display())),
    };
    Ok((info.width, info.height, rgba))
}

/// An RGBA8 picture being drawn.
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Canvas {
    pub fn new(width: u32, height: u32, fill: [u8; 3]) -> Canvas {
        Canvas {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|_| [fill[0], fill[1], fill[2], 255])
                .collect(),
        }
    }

    fn put(&mut self, x: i64, y: i64, c: [u8; 3]) {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return;
        }
        let k = ((y as u32 * self.width + x as u32) * 4) as usize;
        self.rgba[k..k + 3].copy_from_slice(&c);
    }

    /// `src` (w x h RGBA) scaled to `dw` x `dh` (nearest) with its top left at (x, y).
    #[allow(clippy::too_many_arguments)]
    pub fn blit(&mut self, src: &[u8], w: u32, h: u32, x: u32, y: u32, dw: u32, dh: u32) {
        if w == 0 || h == 0 {
            return;
        }
        for j in 0..dh {
            for i in 0..dw {
                let (sx, sy) = (i * w / dw.max(1), j * h / dh.max(1));
                let k = ((sy * w + sx) * 4) as usize;
                if let Some(p) = src.get(k..k + 3) {
                    self.put((x + i) as i64, (y + j) as i64, [p[0], p[1], p[2]]);
                }
            }
        }
    }

    /// Text in the 3 x 5 font at `scale`; lowercase drawn as capitals, unknown characters as blanks.
    pub fn text(&mut self, s: &str, x: u32, y: u32, scale: u32, c: [u8; 3]) {
        let mut pen = x as i64;
        for ch in s.chars() {
            let g = glyph(ch.to_ascii_uppercase());
            for (row, bits) in g.iter().enumerate() {
                for col in 0..3 {
                    if bits & (4 >> col) != 0 {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                self.put(pen + (col * scale + dx) as i64, (y + row as u32 * scale + dy) as i64, c);
                            }
                        }
                    }
                }
            }
            pen += 4 * scale as i64;
        }
    }
}

/// A character's five rows, three bits each (bit 2 the left column).
fn glyph(c: char) -> [u8; 5] {
    match c {
        'A' => [2, 5, 7, 5, 5],
        'B' => [6, 5, 6, 5, 6],
        'C' => [3, 4, 4, 4, 3],
        'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7],
        'F' => [7, 4, 6, 4, 4],
        'G' => [3, 4, 5, 5, 3],
        'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'J' => [1, 1, 1, 5, 2],
        'K' => [5, 5, 6, 5, 5],
        'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5],
        'N' => [6, 5, 5, 5, 5],
        'O' => [2, 5, 5, 5, 2],
        'P' => [6, 5, 6, 4, 4],
        'Q' => [2, 5, 5, 6, 3],
        'R' => [6, 5, 6, 5, 5],
        'S' => [3, 4, 2, 1, 6],
        'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7],
        'V' => [5, 5, 5, 5, 2],
        'W' => [5, 5, 7, 7, 5],
        'X' => [5, 5, 2, 5, 5],
        'Y' => [5, 5, 2, 2, 2],
        'Z' => [7, 1, 2, 4, 7],
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [6, 1, 2, 4, 7],
        '3' => [6, 1, 2, 1, 6],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 6, 1, 6],
        '6' => [3, 4, 7, 5, 7],
        '7' => [7, 1, 1, 2, 2],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 6],
        '-' => [0, 0, 7, 0, 0],
        '_' => [0, 0, 0, 0, 7],
        '.' => [0, 0, 0, 0, 2],
        ':' => [0, 2, 0, 2, 0],
        '/' => [1, 1, 2, 4, 4],
        '(' => [1, 2, 2, 2, 1],
        ')' => [4, 2, 2, 2, 4],
        _ => [0; 5],
    }
}

/// A contact sheet: `cells` (label, width, height, RGBA) in rows of `cols`, each shown at `cw` x `ch` with its
/// label under it.
pub fn sheet(cells: &[(String, u32, u32, Vec<u8>)], cols: u32, cw: u32, ch: u32) -> Canvas {
    let label_h = 16;
    let pad = 6;
    let cols = cols.max(1);
    let rows = (cells.len() as u32).div_ceil(cols).max(1);
    let mut c = Canvas::new(cols * (cw + pad) + pad, rows * (ch + label_h + pad) + pad, [24, 24, 28]);
    for (k, (label, w, h, px)) in cells.iter().enumerate() {
        let (i, j) = (k as u32 % cols, k as u32 / cols);
        let (x, y) = (pad + i * (cw + pad), pad + j * (ch + label_h + pad));
        c.blit(px, *w, *h, x, y, cw, ch);
        let max_chars = (cw / 8) as usize;
        let shown: String = label.chars().take(max_chars).collect();
        c.text(&shown, x, y + ch + 3, 2, [230, 230, 230]);
    }
    c
}

/// A file name for a shot from text (letters, digits, `-`, `_`, `.` kept; anything else `_`).
pub fn safe_name(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// `dir/<stem>-<n>.png` with the lowest `n` from 1 not taken.
pub fn next_path(dir: &Path, stem: &str) -> PathBuf {
    let stem = safe_name(stem);
    (1u32..)
        .map(|n| dir.join(format!("{stem}-{n:03}.png")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{stem}.png")))
}

#[cfg(test)]
mod tests;
