//! The fonts this tool makes, assembled from the disc: VRAM filled as the game fills it for each font, the glyph
//! images placed against the pen, their ink as a bitmap, the code points and names.

use crate::Error;
use crate::disc::Sources;
use crate::fonts::{self, Glyph, Image, Placed, SourceFont};
use crate::vram::Vram;

/// A glyph's ink bitmap: `w` x `h` texels, 0..1, its top-left at (`x`, `y`) from the pen (y down).
#[derive(Clone, Debug)]
pub struct Ink {
    pub w: usize,
    pub h: usize,
    pub x: i32,
    pub y: i32,
    pub ink: Vec<f32>,
    /// The same texels as RGBA (the PS1 colors, transparent = 0), for the comparison sheets.
    pub rgba: Vec<[u8; 4]>,
}

/// A font ready to trace: the source font and its VRAM.
pub struct Made {
    pub font: SourceFont,
    pub vram: std::rc::Rc<Vram>,
}

/// Unicode for a Latin-1 / Windows-1252 byte of GT2's sprite fonts (None: no letter meaning, goes to the PUA).
pub fn latin(c: u32) -> Option<u32> {
    const CP1252: [u32; 32] = [
        0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D,
        0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0,
        0x017E, 0x0178,
    ];
    match c {
        0x20..=0x7E | 0xA0..=0xFF => Some(c),
        0x80..=0x9F => Some(CP1252[(c - 0x80) as usize]).filter(|&u| u != 0),
        _ => None,
    }
}

/// The Private Use Area slot of a code with no letter meaning.
pub const PUA: u32 = 0xE000;

/// Glyph names are `uniXXXX` for every glyph (none of CFF's standard strings, so the String INDEX holds them all).
fn glyph_name(u: u32) -> String {
    format!("uni{u:04X}")
}

fn label(u: u32) -> String {
    char::from_u32(u)
        .filter(|c| !c.is_control() && u < 0xE000)
        .map(String::from)
        .unwrap_or_default()
}

/// The HUD sheet: TIM 0 of `arcade/game_status_files.gz` (VOL slot 31), 64 x 234 halfwords without a CLUT block
/// (its CLUTs are rows 228..233 of the image).
fn hud_tim(src: &Sources) -> Result<Vec<u8>, Error> {
    let d = src.file("arcade/game_status_files.gz")?;
    let r = |o: usize| {
        d.get(o..o + 4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .unwrap_or(0)
    };
    let h = |o: usize| d.get(o..o + 2).map(|c| u16::from_le_bytes([c[0], c[1]])).unwrap_or(0);
    (0..d.len().saturating_sub(20))
        .step_by(4)
        .find(|&o| r(o) == 0x10 && r(o + 4) == 0 && h(o + 16) == 64 && h(o + 18) == 234)
        .map(|o| d[o..].to_vec())
        .ok_or_else(|| Error("arcade/game_status_files.gz: no 64 x 234 HUD TIM".into()))
}

/// The VRAM of the race HUD and the race fonts: `font/racefont.dat` at (384, 0), the HUD sheet at (512, 0).
fn race_vram(src: &Sources) -> Result<Vram, Error> {
    let mut v = Vram::new();
    v.put(384, 0, 128, 256, src.vol("font/racefont.dat")?)?;
    v.put_tim_at(&hud_tim(src)?, 512, 0, None)?;
    Ok(v)
}

fn arc_vram(src: &Sources) -> Result<Vram, Error> {
    let mut v = Vram::new();
    v.put_tim_at(src.vol("arcade/arc_font.tim")?, 384, 0, Some((384, 0)))?;
    Ok(v)
}

fn menu_vram(src: &Sources) -> Result<Vram, Error> {
    let mut v = Vram::new();
    v.put_tim_at(src.vol("arcade/gtmode_font.tim")?, 640, 0, None)?;
    Ok(v)
}

fn spr_source(f: &fonts::SprFont, family: &str, stem: &str, origin: String) -> Result<SourceFont, Error> {
    let mut glyphs = Vec::new();
    let mut codes = Vec::new();
    for c in 0..=255u8 {
        let parts = match f.glyph(c)? {
            Some(p) => p,
            None if c == 0x20 => Vec::new(),
            None => continue,
        };
        // a few entries are broken in GT2's own tables (arc font 1's Š Ž š ž: a negative advance and the letter
        // far above its caron); they are left out
        if f.plain_advance(c)? < 0 {
            continue;
        }
        let code = u32::from(c);
        let unicode = latin(code).unwrap_or(PUA + code);
        glyphs.push(Glyph {
            code,
            unicode,
            name: glyph_name(unicode),
            label: label(unicode),
            parts,
            advance: f.plain_advance(c)?,
        });
        codes.push(c);
    }
    let mut pairs = Vec::new();
    for (i, &a) in codes.iter().enumerate() {
        let plain = glyphs[i].advance;
        for (j, &b) in codes.iter().enumerate() {
            let d = f.advance(a, b)? - plain;
            if d != 0 {
                pairs.push((i, j, d));
            }
        }
    }
    Ok(metrics(SourceFont {
        family: family.into(),
        stem: stem.into(),
        origin,
        glyphs,
        pairs,
        em: 0,
        ascent: 0,
        descent: 0,
    }))
}

/// Ascent, descent and em from the glyphs' extents.
/// (ASCII glyphs only when the font has them: a few accented capitals of the arcade fonts sit far above the line.)
fn metrics(mut f: SourceFont) -> SourceFont {
    let mut asc = 0;
    let mut desc = 0;
    let ascii = f.glyphs.iter().any(|g| (0x21..0x7F).contains(&g.unicode));
    for g in f.glyphs.iter().filter(|g| !ascii || (0x21..0x7F).contains(&g.unicode)) {
        for p in &g.parts {
            asc = asc.max(-p.y);
            desc = desc.max(p.y + i32::from(p.image.h));
        }
    }
    f.ascent = asc;
    f.descent = desc;
    f.em = asc + desc;
    f
}

fn menu_source(src: &Sources, which: usize, family: &str, stem: &str) -> Result<SourceFont, Error> {
    let (_, ma, ia, n) = fonts::MENU[which];
    let m = fonts::menu_font(src, ma, ia, n)?;
    // baseline: the digits' bottom edge (dy + h) is the baseline; dy is from the line's top
    let digit = m.metrics.iter().position(|x| x.0 == 0x30).unwrap_or(0);
    let base = i32::from(m.metrics[digit].2) + i32::from(m.images[digit].h);
    let base = if which == 0 {
        // the menu font: capital H sits on the baseline
        m.metrics
            .iter()
            .position(|x| x.0 == 0x48)
            .map(|k| i32::from(m.metrics[k].2) + i32::from(m.images[k].h))
            .unwrap_or(base)
    } else {
        base
    };
    let mut glyphs: Vec<Glyph> = Vec::new();
    for (k, (mm, im)) in m.metrics.iter().zip(&m.images).enumerate() {
        let code = u32::from(mm.0);
        let unicode = match code {
            0x100.. => code,
            c => latin(c).unwrap_or(PUA + c),
        };
        let parts = if code == 0x20 {
            Vec::new()
        } else {
            vec![Placed {
                image: *im,
                x: i32::from(mm.1),
                y: i32::from(mm.2) - base,
            }]
        };
        let g = Glyph {
            code,
            unicode,
            name: glyph_name(unicode),
            label: label(unicode),
            parts,
            advance: i32::from(mm.3),
        };
        // codes below 0x100: the last entry wins (ovl4 8001F210)
        if let Some(old) = glyphs.iter_mut().find(|x| x.code == code) {
            *old = g;
        } else {
            glyphs.push(g);
        }
        let _ = k;
    }
    Ok(metrics(SourceFont {
        family: family.into(),
        stem: stem.into(),
        origin: format!(
            "arcade/gtmode_font.tim (at (640, 0)); ovl4 metrics 0x{ma:08X}, images 0x{ia:08X}, {n} entries"
        ),
        glyphs,
        pairs: Vec::new(),
        em: 0,
        ascent: 0,
        descent: 0,
    }))
}

/// A HUD sprite as a glyph: centered on the pen's half step like ovl0 draws it (a sprite's point is its center),
/// its bottom row on the baseline.
fn hud_glyph(code: u32, unicode: u32, label: &str, im: Image, step: i32) -> Glyph {
    Glyph {
        code,
        unicode,
        name: glyph_name(unicode),
        label: label.into(),
        parts: vec![Placed {
            image: im,
            x: step / 2 - i32::from(im.w) / 2,
            y: -i32::from(im.h),
        }],
        advance: step,
    }
}

fn space(step: i32) -> Glyph {
    Glyph {
        code: 0x20,
        unicode: 0x20,
        name: glyph_name(0x20),
        label: String::new(),
        parts: Vec::new(),
        advance: step,
    }
}

fn hud_font(family: &str, stem: &str, origin: &str, glyphs: Vec<Glyph>) -> SourceFont {
    metrics(SourceFont {
        family: family.into(),
        stem: stem.into(),
        origin: origin.into(),
        glyphs,
        pairs: Vec::new(),
        em: 0,
        ascent: 0,
        descent: 0,
    })
}

/// The HUD numerals from ovl0's sprite tables on the HUD sheet: the speed digits (`hud_tacho_needle_gear_speed`
/// 8002C178: 0..9 step 12, then the speed units km/h and mph) with the position badges (1st..6th, `hud_lap_block`
/// 8002C718), and the lap / gear digits (0..9 step 8, 10 = R, 11 = '/').
fn hud_sources(src: &Sources) -> Result<[SourceFont; 2], Error> {
    let speed = fonts::hud_sprites(src, 0x8002_F624, 12)?;
    let lap = fonts::hud_sprites(src, 0x8002_F6B4, 12)?;
    let badge = fonts::hud_sprites(src, 0x8002_F744, 6)?;
    let sheet = "arcade/game_status_files.gz TIM 0 (the HUD sheet, at (512, 0))";
    let mut a: Vec<Glyph> = speed
        .iter()
        .take(10)
        .enumerate()
        .map(|(d, im)| hud_glyph(d as u32, 0x30 + d as u32, &d.to_string(), *im, 12))
        .collect();
    a.push(hud_glyph(
        10,
        PUA + 0x10,
        "km/h (speed unit art)",
        speed[10],
        i32::from(speed[10].w),
    ));
    a.push(hud_glyph(
        11,
        PUA + 0x11,
        "mph (speed unit art)",
        speed[11],
        i32::from(speed[11].w),
    ));
    for (k, im) in badge.iter().enumerate() {
        let name = ["1st", "2nd", "3rd", "4th", "5th", "6th"][k];
        let label = format!("{name} position badge");
        a.push(hud_glyph(
            0x40 + k as u32,
            PUA + 0x21 + k as u32,
            &label,
            *im,
            i32::from(im.w),
        ));
    }
    a.push(space(12));
    let mut b: Vec<Glyph> = lap
        .iter()
        .take(10)
        .enumerate()
        .map(|(d, im)| hud_glyph(d as u32, 0x30 + d as u32, &d.to_string(), *im, 8))
        .collect();
    b.push(hud_glyph(10, 0x52, "R", lap[10], 8));
    b.push(hud_glyph(11, 0x2F, "/", lap[11], 8));
    b.push(space(8));
    Ok([
        hud_font(
            "GT2 HUD Numerals",
            "GT2-HUD-Numerals",
            &format!("{sheet}; ovl0 sprite tables 0x8002F624 (speed digits, units), 0x8002F744 (position badges)"),
            a,
        ),
        hud_font(
            "GT2 HUD Lap",
            "GT2-HUD-Lap",
            &format!("{sheet}; ovl0 sprite table 0x8002F6B4 (lap and gear digits, R, /)"),
            b,
        ),
    ])
}

/// Every font this tool makes.
pub fn all(src: &Sources) -> Result<Vec<Made>, Error> {
    let race = std::rc::Rc::new(race_vram(src)?);
    let arc = std::rc::Rc::new(arc_vram(src)?);
    let menu = std::rc::Rc::new(menu_vram(src)?);
    let mut out = Vec::new();
    for (name, d, family, stem) in [
        ("large", 0x8009_2E34u32, "GT2 Race", "GT2-Race"),
        ("medium", 0x8009_2E28, "GT2 Race Medium", "GT2-Race-Medium"),
        ("small", 0x8009_2E1C, "GT2 Race Small", "GT2-Race-Small"),
    ] {
        let f = fonts::race_font(src, d)?;
        let origin = format!("font/racefont.dat (at (384, 0)); executable font record 0x{d:08X} ({name})");
        out.push(Made {
            font: spr_source(&f, family, stem, origin)?,
            vram: race.clone(),
        });
    }
    for (k, family, stem) in [
        (0, "GT2 Condensed", "GT2-Condensed"),
        (1, "GT2 Arcade Large", "GT2-Arcade-Large"),
        (2, "GT2 Arcade Medium", "GT2-Arcade-Medium"),
        (3, "GT2 Arcade Small", "GT2-Arcade-Small"),
    ] {
        let f = fonts::arc_font(src, k)?;
        let origin = format!("arcade/arc_font.tim (at (384, 0)); arcade/arc_fontinfo font {k}");
        out.push(Made {
            font: spr_source(&f, family, stem, origin)?,
            vram: arc.clone(),
        });
    }
    out.push(Made {
        font: menu_source(src, 0, "GT2 Menu", "GT2-Menu")?,
        vram: menu.clone(),
    });
    out.push(Made {
        font: menu_source(src, 1, "GT2 Menu Numerals", "GT2-Menu-Numerals")?,
        vram: menu.clone(),
    });
    for font in hud_sources(src)? {
        out.push(Made {
            font,
            vram: race.clone(),
        });
    }
    Ok(out)
}

/// A glyph's ink: its parts' texels drawn in order (later over earlier where opaque), each texel's luma scaled by
/// the brightest opaque texel of its CLUT across the font (`peak`).
pub fn ink(v: &Vram, g: &Glyph, peak: &dyn Fn(u16) -> f32) -> Ink {
    if g.parts.is_empty() {
        return Ink {
            w: 0,
            h: 0,
            x: 0,
            y: 0,
            ink: Vec::new(),
            rgba: Vec::new(),
        };
    }
    let x0 = g.parts.iter().map(|p| p.x).min().unwrap_or(0);
    let y0 = g.parts.iter().map(|p| p.y).min().unwrap_or(0);
    let x1 = g.parts.iter().map(|p| p.x + i32::from(p.image.w)).max().unwrap_or(0);
    let y1 = g.parts.iter().map(|p| p.y + i32::from(p.image.h)).max().unwrap_or(0);
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut ink = vec![0f32; w * h];
    let mut rgba = vec![[0u8; 4]; w * h];
    for p in &g.parts {
        let im = p.image;
        let pk = peak(im.clut).max(1e-3);
        for r in 0..usize::from(im.h) {
            for c in 0..usize::from(im.w) {
                let t = v.texel(im.tpage, im.clut, usize::from(im.u) + c, usize::from(im.v) + r);
                if t.transparent() {
                    continue;
                }
                let x = (p.x - x0) as usize + c;
                let y = (p.y - y0) as usize + r;
                ink[y * w + x] = (t.luma / pk).min(1.0);
                rgba[y * w + x] = crate::vram::rgba(t.colour);
            }
        }
    }
    // a glyph drawn only in darker tones than the rest of its font (the menu font's ':') keeps its shape: scale it
    // by its own brightest texel
    let top = ink.iter().copied().fold(0f32, f32::max);
    if top > 0.05 && top < 0.6 {
        ink.iter_mut().for_each(|v| *v /= top);
    }
    Ink {
        w,
        h,
        x: x0,
        y: y0,
        ink,
        rgba,
    }
}

/// The brightest opaque texel per CLUT over a font's images.
pub fn peaks(v: &Vram, f: &SourceFont) -> Vec<(u16, f32)> {
    let mut out: Vec<(u16, f32)> = Vec::new();
    for g in &f.glyphs {
        for p in &g.parts {
            let im = p.image;
            let mut m = 0f32;
            for r in 0..usize::from(im.h) {
                for c in 0..usize::from(im.w) {
                    let t = v.texel(im.tpage, im.clut, usize::from(im.u) + c, usize::from(im.v) + r);
                    if !t.transparent() {
                        m = m.max(t.luma);
                    }
                }
            }
            match out.iter_mut().find(|(c, _)| *c == im.clut) {
                Some(e) => e.1 = e.1.max(m),
                None => out.push((im.clut, m)),
            }
        }
    }
    out
}
