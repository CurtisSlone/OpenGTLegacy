//! The 2D commands: `hud` (a still HUD frame of a sample state, drawn by the hud crate from an installed OVol's Ui2d
//! records through the 2D overlay) and `ui2d-sheets` (every Ui2d image through each palette, and a sheet per font,
//! as PNGs). Offscreen only.

use std::path::{Path, PathBuf};

use engine_render::{Frame, Overlay, Quad2d, Renderer, TargetId, WgpuRenderer};
use hud::{HudState, Layout, Textures};
use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::ui2d::Ui2d;

use crate::common::{self, NAME, Res, flag, open_root, read};
use crate::view::saved;

/// Where the PNGs go when no path is given: `~/.cache/gt-legacy/ui2d`.
fn default_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join(".cache/gt-legacy/ui2d")
}

fn ui2d(o: &Ovol, id: &str) -> Option<Res<Ui2d>> {
    read(o, id, Kind::Ui2d, 0).transpose()
}

fn renderer() -> Res<WgpuRenderer> {
    let r = WgpuRenderer::new(&draw::gpu::from_env().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let info = r.info();
    eprintln!("{NAME}: adapter {} (software {})", info.name, info.software);
    Ok(r)
}

/// A target of `w` x `h` cleared to `clear`.
fn cleared(r: &mut WgpuRenderer, (w, h): (u32, u32), clear: [f32; 4]) -> Res<TargetId> {
    let t = r.create_target(w, h).map_err(|e| e.to_string())?;
    let frame = Frame::empty(clear);
    r.render(t, &frame).map_err(|e| e.to_string())?;
    Ok(t)
}

/// `hud <root> <layout.json> <course id|-> [--out PNG] [--scale N] [--split WxH]`: the sample state's frame;
/// `--split`: two players' HUDs on a `W` x `H` window split top and bottom, each fitted to its half
/// ([`hud::fit_in`]).
pub fn hud(args: &[String]) -> Res<()> {
    let [root, layout, course, ..] = args else {
        return Err(
            "usage: render-check hud <root> <layout.json> <course id|-> [--out PNG] [--scale N] [--split WxH]".into(),
        );
    };
    let scale: u32 = flag(args, "--scale")?.unwrap_or(3).clamp(1, 8);
    let out: PathBuf = flag(args, "--out")?.unwrap_or_else(|| default_dir().join("hud-frame.png"));
    let text = std::fs::read_to_string(layout).map_err(|e| format!("{layout}: {e}"))?;
    let l = Layout::from_json(&text).map_err(|e| e.to_string())?;
    let o = open_root(Path::new(root))?;
    let ui = ui2d(&o, &l.ui2d).ok_or_else(|| format!("no Ui2d record {}", l.ui2d))??;
    let map = match course.as_str() {
        "-" => None,
        c => match ui2d(&o, c) {
            Some(m) => Some(hud::CourseMap { art: m?, frame: None }),
            None => {
                eprintln!("{NAME}: {c} has no map record");
                None
            }
        },
    };
    let mut r = renderer()?;
    let split: Option<String> = flag(args, "--split")?;
    let mut tex = Textures::default();
    let (w, h, scale, quads) = match split {
        None => {
            let quads =
                hud::draw(&mut r, &mut tex, &ui, map.as_ref(), &l, &HudState::sample()).map_err(|e| e.to_string())?;
            (l.units[0] * scale, l.units[1] * scale, scale, quads)
        }
        Some(size) => {
            let (w, h) = common::size(&size, "--split")?;
            let half = (h / 2) as f32;
            let mut quads = Vec::new();
            for (k, y) in [0.0, half].into_iter().enumerate() {
                let mut s = HudState::sample();
                if k == 1 {
                    // the second player: another car (a 9,000 rpm dial), braking in second
                    (s.rpm, s.rev_limit_rpm, s.redline_rpm) = (4100, 8600, 8000);
                    (s.throttle, s.brake, s.speed) = (0.0, 0.9, 64);
                    s.gear = hud::Gear::Forward(2);
                }
                let q = hud::draw_anchored(&mut r, &mut tex, &ui, map.as_ref(), &l, &s).map_err(|e| e.to_string())?;
                quads.extend(hud::fit_in(q, &l, [0.0, y, w as f32, half]));
            }
            // GT2's split bar: a gray line between the halves
            quads.push(Quad2d::shaded(
                [
                    [0.0, half - 1.0],
                    [w as f32, half - 1.0],
                    [0.0, half + 1.0],
                    [w as f32, half + 1.0],
                ],
                [[198, 198, 198]; 4],
            ));
            (w, h, 1, quads)
        }
    };
    let t = cleared(&mut r, (w, h), [0.22, 0.27, 0.33, 1.0])?;
    eprintln!("{NAME}: {} quads", quads.len());
    let ov = Overlay {
        scale,
        origin: [0, 0],
        quads: &quads,
    };
    r.render_overlay(t, &ov).map_err(|e| e.to_string())?;
    let px = r.read_rgba(t).map_err(|e| e.to_string())?;
    saved(&out, w, h, &px)
}

/// Each piece's texels as RGBA rows: (width, height, rows).
fn piece_rgba(ui: &Ui2d, p: &ovol::models::records::ui2d::Piece) -> Res<(u32, u32, Vec<u8>)> {
    let t = ui
        .images
        .get(p.image as usize)
        .ok_or_else(|| format!("piece {}: no image {}", p.name, p.image))?;
    let img = hud::art::rgba(t, p.palette).ok_or_else(|| format!("piece {}: image not drawable", p.name))?;
    let (w, h) = (usize::from(p.rect.w), usize::from(p.rect.h));
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let o = 4 * ((usize::from(p.rect.y) + y) * img.width as usize + usize::from(p.rect.x));
        out.extend_from_slice(
            img.rgba
                .get(o..o + 4 * w)
                .ok_or_else(|| format!("piece {}: rectangle past the image", p.name))?,
        );
    }
    Ok((w as u32, h as u32, out))
}

/// Every piece as its own PNG and all of them on one sheet.
fn pieces(ui: &Ui2d, id: &str, dir: &Path) -> Res<()> {
    if ui.pieces.is_empty() {
        return Ok(());
    }
    let all = ui.pieces.iter().map(|p| piece_rgba(ui, p)).collect::<Res<Vec<_>>>()?;
    for (p, (w, h, px)) in ui.pieces.iter().zip(&all) {
        saved(&dir.join(format!("{id}-piece-{}.png", p.name)), *w, *h, px)?;
    }
    let cw = all.iter().map(|a| a.0).max().unwrap_or(1) + 8;
    let ch = all.iter().map(|a| a.1).max().unwrap_or(1) + 8;
    let cols = (all.len() as u32).min(5);
    let rows = (all.len() as u32).div_ceil(cols);
    let (sw, sh) = (cols * cw, rows * ch);
    let mut sheet = vec![0u8; (sw * sh * 4) as usize];
    for px in sheet.chunks_mut(4) {
        px.copy_from_slice(&[96, 96, 104, 255]);
    }
    for (k, (w, h, px)) in all.iter().enumerate() {
        let (cx, cy) = ((k as u32 % cols) * cw + 4, (k as u32 / cols) * ch + 4);
        for y in 0..*h {
            for x in 0..*w {
                let s = 4 * (y * w + x) as usize;
                let d = 4 * ((cy + y) * sw + cx + x) as usize;
                let a = u32::from(px[s + 3]);
                for c in 0..3 {
                    let v = (u32::from(px[s + c]) * a + u32::from(sheet[d + c]) * (255 - a)) / 255;
                    sheet[d + c] = v as u8;
                }
            }
        }
    }
    saved(&dir.join(format!("{id}-pieces.png")), sw, sh, &sheet)
}

/// `ui2d-sheets <root> <ui2d id> [--out DIR]`: each image through each palette (`<id>-image-I-pP.png`, texel 0
/// transparent) and each font's glyphs in code order on a grid, drawn through the overlay at scale 2
/// (`<id>-font-NAME.png`), each named piece as its own PNG (`<id>-piece-NAME.png`, its rectangle through its
/// palette), and all pieces on one sheet in record order (`<id>-pieces.png`, a cell per piece as big as the largest,
/// over gray). With no fonts no GPU is opened.
pub fn sheets(args: &[String]) -> Res<()> {
    let [root, id, ..] = args else {
        return Err("usage: render-check ui2d-sheets <root> <ui2d id> [--out DIR]".into());
    };
    let dir: PathBuf = flag(args, "--out")?.unwrap_or_else(default_dir);
    let o = open_root(Path::new(root))?;
    let ui = ui2d(&o, id).ok_or_else(|| format!("no Ui2d record {id}"))??;
    for (i, t) in ui.images.iter().enumerate() {
        let n = match &t.pixels {
            ovol::models::records::texture::Pixels::Palette { palettes, .. } => palettes.len(),
            _ => 1,
        };
        for p in 0..n {
            let img = hud::art::rgba(t, p as u16).ok_or_else(|| format!("image {i}: no palette {p}"))?;
            saved(
                &dir.join(format!("{id}-image-{i}-p{p}.png")),
                img.width,
                img.height,
                &img.rgba,
            )?;
        }
    }
    pieces(&ui, id, &dir)?;
    if ui.fonts.is_empty() {
        return Ok(());
    }
    let mut r = renderer()?;
    for f in &ui.fonts {
        let mut tex = Textures::default();
        // a cell as big as the font's glyph images reach from the pen and the baseline
        let (mut x0, mut y0, mut x1, mut y1) = (0i32, 0i32, 8i32, 8i32);
        for g in &f.glyphs {
            for im in &g.images {
                x0 = x0.min(im.x);
                y0 = y0.min(im.y);
                x1 = x1.max(im.x + i32::from(im.rect.w));
                y1 = y1.max(im.y + i32::from(im.rect.h));
            }
        }
        let (cw, ch) = (x1 - x0 + 2, y1 - y0 + 2);
        let cols = 16i32;
        let rows = ((f.glyphs.len() as i32 + cols - 1) / cols).max(1);
        let mut quads = Vec::new();
        for (k, g) in f.glyphs.iter().enumerate() {
            let (cx, cy) = ((k as i32 % cols) * cw + 1, (k as i32 / cols) * ch + 1);
            for im in &g.images {
                let tid = tex
                    .get(&mut r, 0, &ui.images, im.image, im.palette)
                    .map_err(|e| e.to_string())?;
                let rc = im.rect;
                quads.push(Quad2d::sprite(
                    tid,
                    ((cx - x0 + im.x) as f32, (cy - y0 + im.y) as f32),
                    (f32::from(rc.x), f32::from(rc.y), f32::from(rc.w), f32::from(rc.h)),
                    [128; 3],
                ));
            }
        }
        let scale = 2;
        let (w, h) = ((cols * cw) as u32 * scale, (rows * ch) as u32 * scale);
        let t = cleared(&mut r, (w, h), [0.1, 0.1, 0.12, 1.0])?;
        let ov = Overlay {
            scale,
            origin: [0, 0],
            quads: &quads,
        };
        r.render_overlay(t, &ov).map_err(|e| e.to_string())?;
        let px = r.read_rgba(t).map_err(|e| e.to_string())?;
        saved(&dir.join(format!("{id}-font-{}.png", f.name)), w, h, &px)?;
        eprintln!(
            "{NAME}: font {}: {} glyphs, {} kern pairs",
            f.name,
            f.glyphs.len(),
            f.kerning.len()
        );
    }
    Ok(())
}
