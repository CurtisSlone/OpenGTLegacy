//! One font end to end: ink bitmaps, traced outlines, the `.otf`, then the checks and pictures made from the
//! written file (read back with skrifa): the per-glyph match against GT2's pixels, the specimen and the side-by-side
//! comparison sheet.

use std::path::Path;

use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};

use crate::Error;
use crate::make::{self, Ink, Made};
use crate::otf::{self, IContour, ISeg, OFont, OGlyph};
use glyph_trace::raster::{self, Poly};
use glyph_trace::trace::{self, Seg};

/// The sample line of every specimen.
pub const SAMPLE: &str = "Lap 3/3  1st  Total Time 4:34.202  Best Lap 1:25.232  140.94 mph";

/// What one font came to.
pub struct Report {
    pub family: String,
    pub stem: String,
    pub origin: String,
    pub glyphs: usize,
    pub pairs: usize,
    pub kern_classes: (usize, usize),
    pub em_texels: i32,
    /// Mean and worst intersection-over-union of ink (>= 0.5) and outline coverage (>= 0.5) at GT2's pixel size.
    pub iou_mean: f64,
    pub iou_min: (f64, String),
    /// Mean absolute difference of ink and coverage over the pixels either touches.
    pub diff_mean: f64,
    /// Glyphs whose advance read back differs from the table's.
    pub advance_errors: usize,
    /// (code point, game code, label) of every glyph.
    pub map: Vec<(u32, u32, String)>,
}

fn round(v: f64) -> i32 {
    v.round() as i32
}

/// The traced contours of a glyph in font units.
fn outline(ink: &Ink, u: f64, pixel: bool) -> Vec<IContour> {
    let to = |p: trace::P| -> (i32, i32) {
        (
            round((f64::from(ink.x) + p.x) * u),
            round(-(f64::from(ink.y) + p.y) * u),
        )
    };
    let mut out = Vec::new();
    let traced = if pixel {
        trace::pixels(&ink.ink, ink.w, ink.h)
    } else {
        trace::trace(&ink.ink, ink.w, ink.h, &trace::DEFAULT)
    };
    for c in traced {
        let start = to(c.start);
        let mut segs = Vec::new();
        let mut cur = start;
        for s in &c.segs {
            match *s {
                Seg::Line(p) => {
                    let p = to(p);
                    if p != cur {
                        segs.push(ISeg::Line(p));
                        cur = p;
                    }
                }
                Seg::Cubic(a, b, p) => {
                    let (a, b, p) = (to(a), to(b), to(p));
                    if p == cur && a == cur && b == cur {
                        continue;
                    }
                    segs.push(ISeg::Cubic(a, b, p));
                    cur = p;
                }
            }
        }
        if segs.len() >= 2 {
            out.push(IContour { start, segs });
        }
    }
    out
}

/// A `.notdef` box.
fn notdef(em: i32, asc: i32) -> OGlyph {
    let w = em / 2;
    let t = (em / 20).max(20);
    let r = |x0: i32, y0: i32, x1: i32, y1: i32, ccw: bool| -> IContour {
        let pts = if ccw {
            [(x1, y0), (x1, y1), (x0, y1), (x0, y0)]
        } else {
            [(x0, y1), (x1, y1), (x1, y0), (x0, y0)]
        };
        IContour {
            start: (x0, y0),
            segs: pts.iter().map(|&p| ISeg::Line(p)).collect(),
        }
    };
    OGlyph {
        name: ".notdef".into(),
        unicode: None,
        advance: w + 2 * t,
        contours: vec![r(t, 0, t + w, asc, true), r(2 * t, t, w, asc - t, false)],
    }
}

/// Collects a skrifa outline as polygons in a target pixel space.
struct Pen<'a> {
    polys: Vec<Poly>,
    cur: Poly,
    at: (f64, f64),
    map: &'a dyn Fn(f32, f32) -> (f64, f64),
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.cur.len() > 2 {
            self.polys.push(std::mem::take(&mut self.cur));
        }
        self.cur.clear();
        self.at = (self.map)(x, y);
        self.cur.push(self.at);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.at = (self.map)(x, y);
        self.cur.push(self.at);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let c = (self.map)(cx, cy);
        let p = (self.map)(x, y);
        let a = (
            self.at.0 + 2.0 / 3.0 * (c.0 - self.at.0),
            self.at.1 + 2.0 / 3.0 * (c.1 - self.at.1),
        );
        let b = (p.0 + 2.0 / 3.0 * (c.0 - p.0), p.1 + 2.0 / 3.0 * (c.1 - p.1));
        raster::cubic(&mut self.cur, self.at, a, b, p);
        self.at = p;
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, p) = ((self.map)(ax, ay), (self.map)(bx, by), (self.map)(x, y));
        raster::cubic(&mut self.cur, self.at, a, b, p);
        self.at = p;
    }
    fn close(&mut self) {
        if self.cur.len() > 2 {
            self.polys.push(std::mem::take(&mut self.cur));
        }
        self.cur.clear();
    }
}

/// The written font, read back.
struct Read<'a> {
    font: skrifa::FontRef<'a>,
}

impl Read<'_> {
    fn gid(&self, ch: u32) -> Option<skrifa::GlyphId> {
        self.font.charmap().map(ch)
    }
    fn advance(&self, gid: skrifa::GlyphId) -> f64 {
        let m = self.font.glyph_metrics(Size::unscaled(), LocationRef::default());
        f64::from(m.advance_width(gid).unwrap_or(0.0))
    }
    fn polys(&self, gid: skrifa::GlyphId, map: &dyn Fn(f32, f32) -> (f64, f64)) -> Result<Vec<Poly>, Error> {
        let og = self.font.outline_glyphs();
        let g = og
            .get(gid)
            .ok_or_else(|| Error(format!("glyph {} has no outline", gid.to_u32())))?;
        let mut pen = Pen {
            polys: Vec::new(),
            cur: Vec::new(),
            at: (0.0, 0.0),
            map,
        };
        g.draw(
            DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
            &mut pen,
        )
        .map_err(|e| Error(format!("glyph {}: {e:?}", gid.to_u32())))?;
        pen.close();
        Ok(pen.polys)
    }
}

/// Builds one font into `out`: `<stem>.otf`, `<stem>-specimen.png`, `<stem>-compare.png`; with `pixel` the pixel
/// variant (`<family> Pixel`, `<stem>-Pixel`): each ink texel a square, the same metrics and kerning.
pub fn build(m: &Made, out: &Path, pixel: bool) -> Result<Report, Error> {
    let f = &m.font;
    let (family, stem) = if pixel {
        (format!("{} Pixel", f.family), format!("{}-Pixel", f.stem))
    } else {
        (f.family.clone(), f.stem.clone())
    };
    let pk = make::peaks(&m.vram, f);
    let peak = |c: u16| pk.iter().find(|x| x.0 == c).map(|x| x.1).unwrap_or(1.0);
    let inks: Vec<Ink> = f.glyphs.iter().map(|g| make::ink(&m.vram, g, &peak)).collect();
    let em = f.em.max(1);
    let u = f64::from(otf::UPM) / f64::from(em);
    let ascent = round(f64::from(f.ascent) * u);
    let descent = otf::UPM - ascent;
    let mut glyphs = vec![notdef(otf::UPM, ascent)];
    let mut names = std::collections::HashSet::new();
    for (g, ink) in f.glyphs.iter().zip(&inks) {
        let mut name = g.name.clone();
        while !names.insert(name.clone()) {
            name.push_str(".alt");
        }
        glyphs.push(OGlyph {
            name,
            unicode: Some(g.unicode),
            advance: round(f64::from(g.advance) * u),
            contours: if ink.w == 0 { Vec::new() } else { outline(ink, u, pixel) },
        });
    }
    let height_of = |ch: u32| -> i32 {
        f.glyphs
            .iter()
            .position(|g| g.unicode == ch)
            .and_then(|i| otf::glyph_bbox(&glyphs[i + 1]))
            .map(|b| b.3)
            .unwrap_or(0)
    };
    let cap = [0x48, 0x30]
        .iter()
        .map(|&c| height_of(c))
        .find(|&h| h > 0)
        .unwrap_or(ascent);
    let xh = height_of(0x78);
    let pairs: Vec<(u16, u16, i32)> = f
        .pairs
        .iter()
        .map(|&(a, b, d)| ((a + 1) as u16, (b + 1) as u16, round(f64::from(d) * u)))
        .collect();
    let of = OFont {
        family: family.clone(),
        ps_name: stem.clone(),
        copyright: "Glyph shapes traced from Gran Turismo 2 (PlayStation) data read from the player's own disc. \
                    For private use."
            .into(),
        description: format!("GT_Legacy gt2-fonts: {}", f.origin),
        ascent,
        descent,
        cap_height: cap,
        x_height: xh,
        glyphs,
        pairs,
    };
    let bytes = otf::write(&of)?;
    let path = out.join(format!("{stem}.otf"));
    std::fs::write(&path, &bytes).map_err(|e| Error(format!("{}: {e}", path.display())))?;

    // read the file back and check every glyph against GT2's pixels
    let font = skrifa::FontRef::new(&bytes).map_err(|e| Error(format!("{}: does not parse: {e:?}", path.display())))?;
    let rd = Read { font };
    let mut ious = Vec::new();
    let mut worst = (2.0, String::new());
    let mut diffs = Vec::new();
    let mut adv_err = 0;
    let mut traced: Vec<Vec<f32>> = Vec::new();
    const K: usize = 6;
    for (g, ink) in f.glyphs.iter().zip(&inks) {
        let gid = rd
            .gid(g.unicode)
            .ok_or_else(|| Error(format!("{}: U+{:04X} not in cmap", f.stem, g.unicode)))?;
        let want = round(f64::from(g.advance) * u);
        if (rd.advance(gid) - f64::from(want)).abs() > 0.5 {
            adv_err += 1;
            eprintln!(
                "{}: U+{:04X} advance {} reads back as {}",
                f.stem,
                g.unicode,
                g.advance,
                rd.advance(gid)
            );
        }
        if ink.w == 0 {
            traced.push(Vec::new());
            continue;
        }
        let (ox, oy) = (f64::from(ink.x), f64::from(ink.y));
        let map1 = move |x: f32, y: f32| (f64::from(x) / u - ox, -f64::from(y) / u - oy);
        let polys = rd.polys(gid, &map1)?;
        let cov = raster::coverage(&polys, ink.w, ink.h);
        let (mut inter, mut uni, mut d, mut nd) = (0usize, 0usize, 0f64, 0usize);
        for (a, b) in ink.ink.iter().zip(&cov) {
            let (ia, ib) = (*a >= 0.5, *b >= 0.5);
            inter += usize::from(ia && ib);
            uni += usize::from(ia || ib);
            if *a > 0.02 || *b > 0.02 {
                d += f64::from((a - b).abs());
                nd += 1;
            }
        }
        if uni > 0 {
            let iou = inter as f64 / uni as f64;
            ious.push(iou);
            if iou < worst.0 {
                worst = (iou, format!("U+{:04X} {}", g.unicode, g.label));
            }
        }
        if nd > 0 {
            diffs.push(d / nd as f64);
        }
        let mapk = move |x: f32, y: f32| ((f64::from(x) / u - ox) * K as f64, (-f64::from(y) / u - oy) * K as f64);
        let polys = rd.polys(gid, &mapk)?;
        traced.push(raster::coverage(&polys, ink.w * K, ink.h * K));
    }
    compare_sheet(&inks, &traced, K, &out.join(format!("{stem}-compare.png")))?;
    specimen(&rd, f, &family, u, &out.join(format!("{stem}-specimen.png")))?;
    let mean = |v: &[f64]| {
        if v.is_empty() {
            0.0
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    let classes = kern_classes(&of);
    Ok(Report {
        family,
        stem,
        origin: f.origin.clone(),
        glyphs: f.glyphs.len(),
        pairs: f.pairs.len(),
        kern_classes: classes,
        em_texels: em,
        iou_mean: mean(&ious),
        iou_min: worst,
        diff_mean: mean(&diffs),
        advance_errors: adv_err,
        map: f.glyphs.iter().map(|g| (g.unicode, g.code, g.label.clone())).collect(),
    })
}

fn kern_classes(f: &OFont) -> (usize, usize) {
    if f.pairs.is_empty() {
        return (0, 0);
    }
    let n = f.glyphs.len();
    let mut m = vec![0i32; n * n];
    for &(a, b, d) in &f.pairs {
        m[usize::from(a) * n + usize::from(b)] = d;
    }
    let rows: std::collections::HashSet<Vec<i32>> = (0..n).map(|a| m[a * n..a * n + n].to_vec()).collect();
    let cols: std::collections::HashSet<Vec<i32>> = (0..n).map(|b| (0..n).map(|a| m[a * n + b]).collect()).collect();
    (rows.len(), cols.len())
}

/// GT2's texels (left) and the outline drawn from the font file (right) per glyph, `k` times enlarged.
fn compare_sheet(inks: &[Ink], traced: &[Vec<f32>], k: usize, path: &Path) -> Result<(), Error> {
    let cw = inks.iter().map(|i| i.w).max().unwrap_or(1) * k;
    let ch = inks.iter().map(|i| i.h).max().unwrap_or(1) * k;
    let cell_w = 2 * cw + 3 * k;
    let cell_h = ch + 2 * k;
    let cols = (2400 / cell_w).clamp(1, 16);
    let n = inks.len();
    let rows = n.div_ceil(cols);
    let (w, h) = (cols * cell_w, rows * cell_h);
    let mut px = vec![48u8; w * h * 3];
    for (i, (ink, tr)) in inks.iter().zip(traced).enumerate() {
        let (x0, y0) = ((i % cols) * cell_w + k, (i / cols) * cell_h + k);
        for y in 0..ink.h * k {
            for x in 0..ink.w * k {
                let c = ink.rgba[(y / k) * ink.w + x / k];
                let o = ((y0 + y) * w + x0 + x) * 3;
                if c[3] != 0 {
                    px[o..o + 3].copy_from_slice(&c[..3]);
                } else {
                    px[o..o + 3].copy_from_slice(&[24, 24, 24]);
                }
                let v = tr[y * ink.w * k + x];
                let o = ((y0 + y) * w + x0 + cw + k + x) * 3;
                let g = (24.0 + v * 231.0) as u8;
                px[o..o + 3].copy_from_slice(&[g, g, g]);
            }
        }
    }
    crate::write_png(path, w as u32, h as u32, png::ColorType::Rgb, &px)
}

/// Draws `text` from the font file at `size` pixels per em with its pair adjustments, into an RGB buffer.
#[allow(clippy::too_many_arguments)]
fn draw_text(
    rd: &Read,
    f: &crate::fonts::SourceFont,
    u: f64,
    text: &str,
    size: f64,
    at: (f64, f64),
    colour: [u8; 3],
    px: &mut [u8],
    w: usize,
    h: usize,
) -> Result<f64, Error> {
    let s = size / f64::from(otf::UPM);
    let mut x = at.0;
    let chars: Vec<char> = text.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        let Some(gid) = rd.gid(*ch as u32) else {
            x += size * 0.3;
            continue;
        };
        let (gx, gy) = (x, at.1);
        let map = move |fx: f32, fy: f32| (gx + f64::from(fx) * s, gy - f64::from(fy) * s);
        let polys = rd.polys(gid, &map)?;
        // rasterize only the glyph's box
        let (mut bx0, mut by0, mut bx1, mut by1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in polys.iter().flatten() {
            bx0 = bx0.min(p.0);
            by0 = by0.min(p.1);
            bx1 = bx1.max(p.0);
            by1 = by1.max(p.1);
        }
        if bx0 < bx1 {
            let (ix, iy) = (bx0.floor().max(0.0) as usize, by0.floor().max(0.0) as usize);
            let (iw, ih) = (
                (bx1.ceil() as usize).min(w).saturating_sub(ix),
                (by1.ceil() as usize).min(h).saturating_sub(iy),
            );
            let local: Vec<Poly> = polys
                .iter()
                .map(|p| p.iter().map(|&(a, b)| (a - ix as f64, b - iy as f64)).collect())
                .collect();
            let cov = raster::coverage(&local, iw, ih);
            for yy in 0..ih {
                for xx in 0..iw {
                    let a = f64::from(cov[yy * iw + xx]);
                    if a <= 0.0 {
                        continue;
                    }
                    let o = ((iy + yy) * w + ix + xx) * 3;
                    for c in 0..3 {
                        let v = f64::from(px[o + c]) * (1.0 - a) + f64::from(colour[c]) * a;
                        px[o + c] = v.round() as u8;
                    }
                }
            }
        }
        let mut adv = rd.advance(gid);
        if let Some(next) = chars.get(i + 1)
            && let (Some(a), Some(b)) = (
                f.glyphs.iter().position(|g| g.unicode == *ch as u32),
                f.glyphs.iter().position(|g| g.unicode == *next as u32),
            )
            && let Some(p) = f.pairs.iter().find(|p| p.0 == a && p.1 == b)
        {
            adv += (f64::from(p.2) * u).round();
        }
        x += adv * s;
    }
    Ok(x)
}

/// The specimen: the sample line large (GT2 orange), then every glyph in code order.
fn specimen(rd: &Read, f: &crate::fonts::SourceFont, family: &str, u: f64, path: &Path) -> Result<(), Error> {
    let w = 2000usize;
    let big = 96.0;
    let cell = 64.0;
    let s = cell / f64::from(otf::UPM);
    let widest = f
        .glyphs
        .iter()
        .map(|g| f64::from(g.advance) * u * s)
        .fold(cell, f64::max)
        + 24.0;
    let cols = (((w - 80) as f64 / widest).floor() as usize).clamp(1, 24);
    let rows = f.glyphs.len().div_ceil(cols);
    let lines: Vec<String> = if f.glyphs.iter().any(|g| g.unicode == 0x61) {
        SAMPLE
            .split("  Best")
            .enumerate()
            .map(|(i, l)| if i == 0 { l.to_string() } else { format!("Best{l}") })
            .collect()
    } else if f.stem == "GT2-HUD-Numerals" {
        // the speed digits, the mph art, the position badges
        vec!["140 \u{E011}".into(), "\u{E021} \u{E022} \u{E023}".into()]
    } else if f.stem == "GT2-HUD-Lap" {
        vec!["3/3  12/12".into(), "R 1 2 3 4 5 6".into()]
    } else {
        SAMPLE
            .to_uppercase()
            .split("  BEST")
            .enumerate()
            .map(|(i, l)| if i == 0 { l.to_string() } else { format!("BEST{l}") })
            .collect()
    };
    let top = 40.0 + big * 0.8;
    let h = (top + big * 1.3 * lines.len() as f64 + big * 0.6 + rows as f64 * cell * 1.3 + 40.0) as usize;
    let mut px = vec![32u8; w * h * 3];
    // the family name in the font itself when it has the letters
    if family.chars().all(|c| rd.gid(c as u32).is_some()) {
        draw_text(
            rd,
            f,
            u,
            family,
            big * 0.5,
            (40.0, 40.0 + big * 0.5),
            [255, 255, 255],
            &mut px,
            w,
            h,
        )?;
    }
    for (i, l) in lines.iter().enumerate() {
        let y = top + big * 1.3 * (i as f64 + 1.0) - big * 0.3;
        draw_text(rd, f, u, l, big, (40.0, y), [255, 140, 40], &mut px, w, h)?;
    }
    let y0 = top + big * 1.3 * lines.len() as f64 + big * 0.6;
    for (i, g) in f.glyphs.iter().enumerate() {
        let x = 40.0 + (i % cols) as f64 * widest;
        let y = y0 + (i / cols) as f64 * cell * 1.3 + cell;
        let t = char::from_u32(g.unicode).map(String::from).unwrap_or_default();
        draw_text(rd, f, u, &t, cell, (x, y), [235, 235, 235], &mut px, w, h)?;
    }
    crate::write_png(path, w as u32, h as u32, png::ColorType::Rgb, &px)
}
