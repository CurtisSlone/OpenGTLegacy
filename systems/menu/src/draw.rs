//! The menu's frame as 2D overlay quads: built in design units (1920 x 1080), then placed on the target by a
//! [`View`] (one scale, letterboxed and centered). Order, back to front: background map (x0.2), ghost words (x0.6),
//! pages (x1.0), the fixed top bar and left column, hints and dots, notes, the panel, letterbox bars, the cursor.
//!
//! The chrome is pixel art: every box, frame, ring, bar and slash snaps to the layout's
//! `pixel_grid` (one art pixel = that many design units), and gradients and see-through fills are textures of one
//! texel per art pixel, stepped and dithered (4 x 4 Bayer), read by exact texel fetch.
//!
//! Text, two ways:
//! * **Pixel** (the default): GT2's glyphs' texels as they are, each a block of the style's whole-number pixel
//!   scale, read by exact texel fetch.
//! * **Smooth** (`--smooth-text`, cfg `text = smooth`): GT2's glyphs traced from the Ui2d record at startup
//!   (`hud::smooth`) and rasterized with antialiasing into an atlas at the size each style draws on this target.
//!
//! Both set text with GT2's own advances and kerning (scaled) and nothing added between letters; a font's word space
//! comes from the layout's `word_space` where it names the font. With no Ui2d record installed, every font is the
//! stand-in (`standin`).

use std::collections::HashMap;

use engine_render::{BlendMode, Image, Quad2d, Renderer, TextureId};
use hud::smooth::{self, Atlas, TracedFont};
use input::prompt::{self, Face, Piece};
use hud::text;
use ovol::models::records::ui2d::{Font, Ui2d};

use crate::cursor::{self, Sprite};
use crate::layout::{Align, Blend, Element, Layout, Rgb, Style};
use crate::pictures;
use crate::state::{Hit, Menu};
use crate::turntable::{self, Turntable};

pub mod page;

/// How text is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMode {
    Smooth,
    Pixel,
}

/// Design units to target pixels: `pixel = origin + unit x scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub scale: f32,
    pub origin: [f32; 2],
    /// The target's size, pixels.
    pub size: [f32; 2],
}

impl View {
    /// The design space fitted into `w` x `h` pixels, centered (bars on the long side).
    pub fn fit(design: [f32; 2], w: u32, h: u32) -> View {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let scale = (w / design[0]).min(h / design[1]);
        View {
            scale,
            origin: [(w - design[0] * scale) * 0.5, (h - design[1] * scale) * 0.5],
            size: [w, h],
        }
    }

    /// A pixel position to design units.
    pub fn to_design(self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.origin[0]) / self.scale, (y - self.origin[1]) / self.scale)
    }

    /// A design position to the nearest whole pixel.
    fn pixel(self, x: f32, y: f32) -> (f32, f32) {
        (
            (self.origin[0] + x * self.scale).round(),
            (self.origin[1] + y * self.scale).round(),
        )
    }

    fn place(&self, q: &mut Quad2d) {
        for p in &mut q.pts {
            p[0] = (self.origin[0] + p[0] * self.scale).round();
            p[1] = (self.origin[1] + p[1] * self.scale).round();
        }
    }
}

fn mode(b: Blend) -> Option<BlendMode> {
    match b {
        Blend::Opaque => None,
        Blend::Average => Some(BlendMode::Average),
        Blend::Add => Some(BlendMode::Add),
        Blend::Subtract => Some(BlendMode::Subtract),
        Blend::AddQuarter => Some(BlendMode::AddQuarter),
    }
}

/// The background image's pieces (a texture holds at most `MAX_PIECE` texels across).
struct Background {
    pieces: Vec<(TextureId, u32, u32)>,
    height: u32,
}

const MAX_PIECE: u32 = 2048;

/// A picture's texture and size, texels.
#[derive(Clone, Copy)]
struct Picture {
    texture: TextureId,
    w: u32,
    h: u32,
}

/// What the frame is drawn from: the Ui2d record, its textures, the traced fonts and their atlases, the
/// background, the pictures and the cursor.
pub struct Assets {
    pub ui: Ui2d,
    pub text: TextMode,
    /// No Ui2d record installed: `ui` is the stand-in font under every name.
    pub standin: bool,
    /// Player 1 is on the keyboard: the buttons a text names ([`input::prompt`]) are the keys.
    pub keys: bool,
    /// The picture goes through the screen CRT: its glow closes thin dark letters on amber, so what is lit that way
    /// is drawn darker with light letters ([`Out::rect`], [`Dim`]).
    pub tube: bool,
    /// The lines of text that did not fit their page ([`Page::text`]), each once, and how many were told
    /// ([`Assets::newly_cut`]).
    cut: Vec<String>,
    cut_told: usize,
    /// Pixel-art shapes (gradients, see-through fills, rings, slashes) by their description.
    shapes: HashMap<String, (TextureId, u32, u32)>,
    /// Tile pictures by tile id.
    tile_pictures: HashMap<String, Picture>,
    /// Live turntables by tile id (drawn every frame while their tile shows).
    turntables: HashMap<String, Turntable>,
    /// Pixel text: Ui2d images as textures by (image, palette, form).
    glyphs: HashMap<(u32, u16, Texels), TextureId>,
    /// Smooth text: every font the styles name, traced at load.
    traced: HashMap<String, TracedFont>,
    /// Smooth text: atlases by (font, pixels per texel x 64, opacity x 255).
    atlases: HashMap<(String, u32, u8), (TextureId, Atlas)>,
    /// Pictures by file name (None: the file is missing; `alt` is drawn).
    pictures: HashMap<String, Option<Picture>>,
    /// Disc menu art by [`art_key`] (None: no installed title has the role; `alt` is drawn).
    art: HashMap<String, Option<Picture>>,
    /// The installed titles' menu art records, for pieces a page asks for by role while it draws.
    pub menu_art: crate::art::MenuArt,
    /// Pieces asked for while drawing, by role and titles, as textures (None: no installed title has the role).
    runtime_art: HashMap<String, Option<Picture>>,
    /// The game's own pictures, and the title's logo once it was asked for (None inside: there is none).
    own: crate::own::OwnArt,
    logo: Option<Option<std::sync::Arc<Image>>>,
    bg: Background,
    cursor: TextureId,
    arrow: Sprite,
    hover: Sprite,
}

/// The W3C "Color" blend: `tint`'s hue and saturation at the lightness of `base` (all 0..1).
fn color_blend(base: [f32; 3], tint: [f32; 3]) -> [f32; 3] {
    let lum = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let d = lum(base) - lum(tint);
    let c = tint.map(|v| v + d);
    // clip into 0..1 keeping the lightness
    let l = lum(c);
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    let mut c = c;
    if n < 0.0 {
        c = c.map(|v| l + (v - l) * l / (l - n).max(1e-6));
    }
    if x > 1.0 {
        c = c.map(|v| l + (v - l) * (1.0 - l) / (x - l).max(1e-6));
    }
    c.map(|v| v.clamp(0.0, 1.0))
}

/// The background's look: the image over black (its alpha), then a "Color" blend of `tint` over it by `amount`,
/// then black over it by `darken` (0 none, 1 black). Alpha set opaque.
pub fn tint(img: &mut Image, tint: Rgb, amount: f32, darken: f32) {
    let t = tint.map(|v| f32::from(v) / 255.0);
    let keep = 1.0 - darken.clamp(0.0, 1.0);
    let a = amount.clamp(0.0, 1.0);
    for p in img.rgba.chunks_exact_mut(4) {
        let al = f32::from(p[3]) / 255.0;
        let b = [p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0 * al);
        let c = color_blend(b, t);
        for k in 0..3 {
            let v = (b[k] * (1.0 - a) + c[k] * a) * keep;
            p[k] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    }
}

/// `img` made at most `max_w` x `max_h` by averaging boxes of texels (alpha weighted), so a picture drawn smaller
/// than its file does not shimmer. Unchanged when it is already that small.
pub fn shrink(img: &Image, max_w: u32, max_h: u32) -> Image {
    let k = (img.width as f32 / max_w.max(1) as f32).max(img.height as f32 / max_h.max(1) as f32);
    if k <= 1.0 {
        return img.clone();
    }
    let (w, h) = (
        ((img.width as f32 / k).round() as u32).max(1),
        ((img.height as f32 / k).round() as u32).max(1),
    );
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let (y0, y1) = (
            y * img.height / h,
            ((y + 1) * img.height / h).max(y * img.height / h + 1),
        );
        for x in 0..w {
            let (x0, x1) = (x * img.width / w, ((x + 1) * img.width / w).max(x * img.width / w + 1));
            let mut s = [0f32; 4];
            for sy in y0..y1.min(img.height) {
                for sx in x0..x1.min(img.width) {
                    let p = &img.rgba[((sy * img.width + sx) * 4) as usize..][..4];
                    let a = f32::from(p[3]);
                    for c in 0..3 {
                        s[c] += f32::from(p[c]) * a;
                    }
                    s[3] += a;
                }
            }
            let n = ((y1.min(img.height) - y0) * (x1.min(img.width) - x0)).max(1) as f32;
            let a = s[3].max(1e-6);
            rgba.extend_from_slice(&[
                (s[0] / a).round() as u8,
                (s[1] / a).round() as u8,
                (s[2] / a).round() as u8,
                (s[3] / n).round() as u8,
            ]);
        }
    }
    Image {
        width: w,
        height: h,
        rgba,
    }
}

/// The key an art element's texture is kept by (the same role, titles and size share one).
fn art_key(role: &str, titles: &[String], rect: [f32; 4]) -> String {
    format!("{role}|{}|{}x{}", titles.join(","), rect[2].round(), rect[3].round())
}

/// Every art element the layout draws (bars, hints, tile extras), with its fit.
fn art_elements(l: &Layout) -> Vec<(String, Vec<String>, [f32; 4], crate::art::Fit)> {
    fn walk(v: &[Element], out: &mut Vec<(String, Vec<String>, [f32; 4], crate::art::Fit)>) {
        for e in v {
            match e {
                Element::Art {
                    role,
                    titles,
                    rect,
                    fit,
                    with,
                    alt,
                } => {
                    out.push((role.clone(), titles.clone(), *rect, *fit));
                    walk(with, out);
                    walk(alt, out);
                }
                Element::Image { alt, .. } => walk(alt, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for v in [&l.top_bar, &l.left_column, &l.hints] {
        walk(v, &mut out);
    }
    for t in l.pages.iter().flat_map(|p| &p.tiles) {
        walk(&t.extras, &mut out);
    }
    out
}

/// Every picture the layout names.
fn pictures(l: &Layout) -> Vec<(String, [f32; 4])> {
    let mut out = Vec::new();
    for e in l.top_bar.iter().chain(&l.left_column).chain(&l.hints) {
        if let Element::Image { image, rect, .. } = e {
            out.push((image.clone(), *rect));
        }
    }
    out
}

impl Assets {
    /// Textures for the background (tinted as the layout says), the pictures (from `own`) and the cursor; with
    /// smooth text, every font the styles name traced from the Ui2d record.
    pub fn load(
        r: &mut dyn Renderer,
        ui: Option<Ui2d>,
        l: &Layout,
        mut own: crate::own::OwnArt,
        text: TextMode,
        roots: &[(std::path::PathBuf, std::sync::Arc<ovol::io::Ovol>)],
    ) -> Result<Assets, String> {
        // tile pictures first: drawing them clears the renderer's resources; then the turntables' cars (kept)
        let menu_art = crate::art::MenuArt::load(roots);
        let pics = pictures::draw_all(r, roots, &menu_art, l);
        let turntables = pictures::turntables(r, roots, l);
        let standin = ui.is_none();
        let ui = match ui {
            Some(u) => u,
            None => {
                let mut names: Vec<String> = l.styles.values().flat_map(|s| s.fonts().cloned()).collect();
                names.sort();
                names.dedup();
                crate::log("no Ui2d record installed: text in the stand-in font");
                crate::standin::record(&l.ui2d, &names)
            }
        };
        let mut tile_pictures = HashMap::new();
        for (id, img) in pics {
            let texture = r.create_texture(&img, false).map_err(|e| e.to_string())?;
            tile_pictures.insert(
                id,
                Picture {
                    texture,
                    w: img.width,
                    h: img.height,
                },
            );
        }
        let mut img = own
            .take_background(&l.background.image)
            .map_err(|e| format!("the menu background {}: {e}", l.background.image))?;
        let b = &l.background;
        tint(&mut img, b.tint, b.tint_amount, b.darken);
        let mut pieces = Vec::new();
        let mut x = 0;
        while x < img.width {
            let w = (img.width - x).min(MAX_PIECE);
            let mut rgba = Vec::with_capacity((w * img.height * 4) as usize);
            for y in 0..img.height {
                let i = ((y * img.width + x) * 4) as usize;
                rgba.extend_from_slice(&img.rgba[i..i + (w * 4) as usize]);
            }
            let t = r
                .create_texture(
                    &Image {
                        width: w,
                        height: img.height,
                        rgba,
                    },
                    false,
                )
                .map_err(|e| e.to_string())?;
            pieces.push((t, x, w));
            x += w;
        }
        let (cw, ch, cpx, arrow, hover) = cursor::sheet();
        let cursor = r
            .create_texture(
                &Image {
                    width: cw,
                    height: ch,
                    rgba: cpx,
                },
                false,
            )
            .map_err(|e| e.to_string())?;
        let mut traced = HashMap::new();
        for s in l.styles.values() {
            for name in s.fonts() {
                let f = ui
                    .font(name)
                    .ok_or_else(|| format!("the Ui2d record {} has no font {name:?}", ui.id))?;
                if text == TextMode::Smooth && !traced.contains_key(name) {
                    let t0 = std::time::Instant::now();
                    let t = smooth::trace_font(&ui, f).map_err(|e| e.to_string())?;
                    crate::log(&format!(
                        "traced {name}: {} glyphs, cap {:.1} texels, {:.0} ms",
                        t.glyphs.len(),
                        t.cap,
                        t0.elapsed().as_secs_f64() * 1000.0
                    ));
                    traced.insert(name.clone(), t);
                }
            }
        }
        // pictures: at most twice the size they are drawn at 1080p
        let mut pics = HashMap::new();
        for (name, rect) in pictures(l) {
            let p = match own.picture(&name) {
                Ok(img) => {
                    let img = shrink(&img, (rect[2] * 2.0).ceil() as u32, (rect[3] * 2.0).ceil() as u32);
                    let texture = r.create_texture(&img, false).map_err(|e| e.to_string())?;
                    Some(Picture {
                        texture,
                        w: img.width,
                        h: img.height,
                    })
                }
                Err(e) => {
                    crate::log(&format!("picture {name}: {e}; drawing its stand-in"));
                    None
                }
            };
            pics.insert(name, p);
        }
        // disc menu art the bars and tiles draw: one design pixel per texel, None when no installed title has it
        let mut art = HashMap::new();
        for (role, titles, rect, fit) in art_elements(l) {
            let k = art_key(&role, &titles, rect);
            if art.contains_key(&k) {
                continue;
            }
            let size = ((rect[2].round() as u32).max(1), (rect[3].round() as u32).max(1));
            let p = match menu_art.picture(&role, &titles) {
                Some((title, img)) => {
                    // bigger than its box and not cut to cover it: averaged down first, so it does not shimmer
                    let fit = fit.resolve((img.width, img.height), size);
                    let img = if fit != crate::art::Fit::Cover && (img.width > size.0 || img.height > size.1) {
                        crate::art::fit_into(&shrink(&img, size.0, size.1), size, crate::art::Fit::Center)
                    } else {
                        crate::art::fit_into(&img, size, fit)
                    };
                    crate::log(&format!("art {role}: {title}, drawn {} x {}", size.0, size.1));
                    let texture = r.create_texture(&img, false).map_err(|e| e.to_string())?;
                    Some(Picture {
                        texture,
                        w: img.width,
                        h: img.height,
                    })
                }
                None => None,
            };
            art.insert(k, p);
        }
        Ok(Assets {
            art,
            menu_art,
            runtime_art: HashMap::new(),
            ui,
            text,
            standin,
            keys: false,
            tube: false,
            cut: Vec::new(),
            cut_told: 0,
            shapes: HashMap::new(),
            tile_pictures,
            turntables,
            glyphs: HashMap::new(),
            traced,
            atlases: HashMap::new(),
            pictures: pics,
            own,
            logo: None,
            bg: Background {
                pieces,
                height: img.height,
            },
            cursor,
            arrow,
            hover,
        })
    }

    /// The texture of Ui2d image `image` through `palette`, made on first use, in one of three forms:
    /// [`Texels::Plain`] as the record has it; [`Texels::Stp`] with every drawn texel's STP bit set (alpha 128), so a
    /// semi-transparent sprite blends all of it, as a PS1 game sets the bit in the palette it draws with;
    /// [`Texels::FillOnly`] with the dark edge texels dropped (lightness under half), for dark text on a light
    /// ground, where the glyphs' own dark outline would fill the gaps between letters.
    fn glyph_texture(
        &mut self,
        r: &mut dyn Renderer,
        image: u32,
        palette: u16,
        form: Texels,
    ) -> Result<TextureId, String> {
        if let Some(t) = self.glyphs.get(&(image, palette, form)) {
            return Ok(*t);
        }
        let t = self
            .ui
            .images
            .get(image as usize)
            .ok_or_else(|| format!("no Ui2d image {image}"))?;
        let mut img = hud::art::rgba(t, palette).ok_or_else(|| format!("Ui2d image {image}: no palette {palette}"))?;
        let colons = self.ui.fonts.iter().filter_map(|f| f.glyph(u32::from(':'))).flat_map(|g| &g.images);
        for im in colons.filter(|im| im.image == image && im.palette == palette) {
            let rc = im.rect;
            brighten(&mut img, [rc.x, rc.y, rc.w, rc.h].map(usize::from));
        }
        for p in img.rgba.chunks_exact_mut(4) {
            match form {
                Texels::Plain => {}
                Texels::Stp => {
                    if p[3] != 0 {
                        p[3] = 128;
                    }
                }
                Texels::FillOnly => {
                    let l = (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
                    if l < 128 {
                        p.copy_from_slice(&[0; 4]);
                    }
                }
            }
        }
        let id = r.create_texture(&img, false).map_err(|e| e.to_string())?;
        self.glyphs.insert((image, palette, form), id);
        Ok(id)
    }

    /// The atlas of traced font `font` at `px` pixels per texel and `opacity`, made on first use.
    fn atlas(
        &mut self,
        r: &mut dyn Renderer,
        font: &str,
        px: f64,
        opacity: f32,
    ) -> Result<&(TextureId, Atlas), String> {
        let key = (
            font.to_string(),
            (px * 64.0).round() as u32,
            (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
        );
        if !self.atlases.contains_key(&key) {
            let t = self.traced.get(font).ok_or_else(|| format!("font {font} not traced"))?;
            let a = smooth::atlas(t, f64::from(key.1) / 64.0, f32::from(key.2) / 255.0);
            let id = r.create_texture(&a.image, false).map_err(|e| e.to_string())?;
            self.atlases.insert(key.clone(), (id, a));
        }
        self.atlases.get(&key).ok_or_else(|| "atlas".to_string())
    }

    /// A pixel-art shape's texture, made on first use by `make` (RGBA, `w` x `h` texels).
    fn shape(
        &mut self,
        r: &mut dyn Renderer,
        key: String,
        make: impl FnOnce() -> (u32, u32, Vec<u8>),
    ) -> Result<(TextureId, u32, u32), String> {
        if let Some(s) = self.shapes.get(&key) {
            return Ok(*s);
        }
        let (width, height, rgba) = make();
        let id = r
            .create_texture(&Image { width, height, rgba }, false)
            .map_err(|e| e.to_string())?;
        self.shapes.insert(key.clone(), (id, width, height));
        Ok((id, width, height))
    }

    /// The title screen's logo, read when first asked for (None: none, or it cannot be read; logged once).
    pub(crate) fn title_logo(&mut self) -> Option<std::sync::Arc<Image>> {
        let own = &self.own;
        let read = || match own.picture(crate::title::LOGO) {
            Ok(i) => Some(std::sync::Arc::new(i)),
            Err(e) => {
                crate::log(&format!("title logo {e}; its name is written instead"));
                None
            }
        };
        self.logo.get_or_insert_with(read).clone()
    }

    /// Forgets the textures made on first use (Ui2d glyphs, smooth-text atlases, shapes): a tool screen's clear
    /// may have dropped them; they are made again when next drawn.
    pub fn forget_caches(&mut self) {
        self.glyphs.clear();
        self.atlases.clear();
        self.shapes.clear();
        self.runtime_art.clear();
    }

    /// The menu art piece `role` from the first installed title of `titles` (empty: GT4, GT3, GT2, GT1) as a
    /// texture, made on first use: (texture, width, height texels); None when no installed title has it.
    pub fn art_piece(&mut self, r: &mut dyn Renderer, role: &str, titles: &[String]) -> Option<(TextureId, u32, u32)> {
        self.worked_piece(r, role, titles, "", |img| img)
    }

    /// [`Assets::art_piece`] after `work` on the picture (once; kept under the name `how`).
    pub fn worked_piece(
        &mut self,
        r: &mut dyn Renderer,
        role: &str,
        titles: &[String],
        how: &str,
        work: impl FnOnce(Image) -> Image,
    ) -> Option<(TextureId, u32, u32)> {
        let key = format!("{role}|{}{how}", titles.join(","));
        if let Some(p) = self.runtime_art.get(&key) {
            return p.map(|p| (p.texture, p.w, p.h));
        }
        let p = self.menu_art.picture(role, titles).and_then(|(_, img)| {
            let img = work(img);
            r.create_texture(&img, false).ok().map(|texture| Picture {
                texture,
                w: img.width,
                h: img.height,
            })
        });
        self.runtime_art.insert(key, p);
        p.map(|p| (p.texture, p.w, p.h))
    }

    fn font_cap(&self, f: &Font) -> f32 {
        match (self.text, self.traced.get(&f.name)) {
            (TextMode::Smooth, Some(t)) => t.cap as f32,
            _ => smooth::cap_height(f) as f32,
        }
    }
}

/// How a Ui2d image's texels are made into a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Texels {
    Plain,
    Stp,
    FillOnly,
}

/// The texels of `[x, y, w, h]` scaled to full white when their brightest is under 0.6 of it: GT2's menu font has a
/// dim colon, hard to see in a time (the traced fonts do the same).
fn brighten(img: &mut Image, [x, y, w, h]: [usize; 4]) {
    let width = img.width as usize;
    let texels = (y..y + h).flat_map(|r| (x..x + w).map(move |c| (r * width + c) * 4));
    let at: Vec<usize> = texels.filter(|i| img.rgba.get(i + 3).is_some_and(|a| *a != 0)).collect();
    let peak = at.iter().flat_map(|i| &img.rgba[*i..i + 3]).copied().max().unwrap_or(0);
    if peak == 0 || u32::from(peak) * 10 >= 255 * 6 {
        return;
    }
    for i in at {
        for v in &mut img.rgba[i..i + 3] {
            *v = (u32::from(*v) * 255 / u32::from(peak)) as u8;
        }
    }
}

/// A color as the overlay's corner color (color x texel / 128 draws a white texel as `c`).
fn ink(c: Rgb) -> [u8; 3] {
    c.map(|v| ((u32::from(v) * 128 + 127) / 255) as u8)
}

/// One character placed: which font (0 the style's, 1 its fallback), its code, its pen x in design units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    pub fallback: bool,
    pub code: u32,
    pub x: f32,
}

/// Does `f` have its own glyph for `c` (not the missing-glyph box)?
fn has(f: &Font, c: u32) -> bool {
    f.glyph(c).is_some_and(|g| g.code == c)
}

/// A font as a style sets it: design units per texel, and the word space's advance (texels; None: the font's own).
#[derive(Clone, Copy)]
pub struct Setting<'a> {
    pub font: &'a Font,
    pub k: f32,
    pub space: Option<i32>,
}

/// The pens of `s`: runs of characters in `main`, and the characters `main` lacks but `fallback` has in
/// `fallback`. Within a run the font's own advances and kerning, scaled; nothing added. Returns the pens and the
/// width, design units.
pub fn pens(main: Setting<'_>, fallback: Option<Setting<'_>>, s: &str) -> (Vec<Pen>, f32) {
    let known = |c: char| has(main.font, c as u32) || fallback.is_some_and(|f| has(f.font, c as u32));
    // (GT3's and GT4's names part words with Japanese middle dots, wide and narrow, which no title's Latin font has)
    let dot = |c: char| matches!(c, '\u{30fb}' | '\u{ff65}') && !known(c);
    let chars: Vec<char> = s.chars().map(|c| if dot(c) { '\u{b7}' } else { c }).collect();
    let alt = |c: char| !has(main.font, c as u32) && fallback.is_some_and(|f| has(f.font, c as u32));
    let mut out = Vec::with_capacity(chars.len());
    let mut x = 0.0;
    let mut i = 0;
    while i < chars.len() {
        let fb = alt(chars[i]);
        let mut j = i + 1;
        while j < chars.len() && alt(chars[j]) == fb {
            j += 1;
        }
        let run: String = chars[i..j].iter().collect();
        let f = match (fb, fallback) {
            (true, Some(f)) => f,
            _ => main,
        };
        let (p, end) = text::pens(f.font, &run, f.space);
        out.extend(p.into_iter().map(|(code, px)| Pen {
            fallback: fb,
            code,
            x: x + px as f32 * f.k,
        }));
        x += end as f32 * f.k;
        i = j;
    }
    (out, x)
}

/// A font as drawn: its name and its design units per texel.
type Drawn = (String, f32);

struct Out<'a> {
    r: &'a mut dyn Renderer,
    a: &'a mut Assets,
    l: &'a Layout,
    view: View,
    /// Quads, and whether each is in pixels already (else design units).
    q: Vec<(Quad2d, bool)>,
    /// The color of the text being drawn, in place of its style's.
    ink: Option<Rgb>,
    /// Through the tube ([`Assets::tube`]): the amber boxes drawn darker so far.
    dim: Dim,
}

/// The amber boxes drawn darker for the tube, in this picture so far.
#[derive(Debug, Default)]
struct Dim(Vec<[f32; 4]>);

impl Dim {
    /// Is `p` in one (so what is dark there is drawn light)?
    fn has(&self, [x, y]: [f32; 2]) -> bool {
        self.0.iter().any(|d| x >= d[0] && x <= d[0] + d[2] && y >= d[1] && y <= d[1] + d[3])
    }

    /// A box drawn over a whole one takes its place.
    fn cover(&mut self, [x, y, w, h]: [f32; 4]) {
        self.0.retain(|d| d[0] < x || d[1] < y || d[0] + d[2] > x + w || d[1] + d[3] > y + h);
    }
}

/// What is dark in a lit box, through the tube.
const LIGHT: Rgb = [255, 255, 255];

/// GT2's amber, what is lit (the layout's `gt2-amber`).
const AMBER: Rgb = [247, 148, 0];

/// Is a box `r` of these colors one that holds dark letters (amber, and too big for a line or a bar)?
fn lit_box([_, _, w, h]: [f32; 4], colors: &[Rgb; 4], opacity: Option<f32>) -> bool {
    colors[0] == AMBER && opacity.is_none() && w >= 24.0 && h >= 24.0
}

impl Out<'_> {
    fn push(&mut self, q: Quad2d) {
        self.q.push((q, false));
    }

    /// A design length snapped to the art-pixel grid.
    fn snap(&self, v: f32) -> f32 {
        let g = self.l.pixel_grid;
        (v / g).round() * g
    }

    /// A rectangle snapped to the grid: (x, y, w, h) and its size in art pixels.
    fn snapped(&self, [x, y, w, h]: [f32; 4]) -> ([f32; 4], u32, u32) {
        let (x0, y0, x1, y1) = (self.snap(x), self.snap(y), self.snap(x + w), self.snap(y + h));
        let g = self.l.pixel_grid;
        let (aw, ah) = (
            ((x1 - x0) / g).round().max(1.0) as u32,
            ((y1 - y0) / g).round().max(1.0) as u32,
        );
        ([x0, y0, (x1 - x0).max(g), (y1 - y0).max(g)], aw, ah)
    }

    /// A texture of one texel per art pixel drawn crisp over `r` (snapped).
    fn art(&mut self, r: [f32; 4], tex: TextureId, tw: u32, th: u32, color: [u8; 3]) {
        let [x, y, w, h] = r;
        let (tw, th) = (tw as f32, th as f32);
        self.push(
            Quad2d {
                pts: [[x, y], [x + w, y], [x, y + h], [x + w, y + h]],
                uvs: [[0.0, 0.0], [tw, 0.0], [0.0, th], [tw, th]],
                colors: [color; 4],
                texture: Some(tex),
                semi: None,
            }
            .crisp(),
        );
    }

    /// A rectangle snapped to the grid: flat, or a gradient stepped and dithered per art pixel; opaque,
    /// PS1-blended (flat only) or see-through by `opacity`. Through the tube a lit box is darker, with an amber edge.
    fn rect(&mut self, r: [f32; 4], colors: [Rgb; 4], blend: Blend, opacity: Option<f32>) -> Result<(), String> {
        if !self.a.tube {
            return self.fill(r, colors, blend, opacity);
        }
        if lit_box(r, &colors, opacity) {
            self.fill(r, colors.map(|c| c.map(|v| (f32::from(v) * 0.42) as u8)), blend, None)?;
            self.frame(r, AMBER, 3.0);
            self.dim.0.push(r);
            return Ok(());
        }
        let colors = match colors {
            [[0, 0, 0], ..] if self.dim.has([r[0] + r[2] * 0.5, r[1] + r[3] * 0.5]) => [LIGHT; 4],
            c => {
                self.dim.cover(r);
                c
            }
        };
        self.fill(r, colors, blend, opacity)
    }

    fn fill(&mut self, r: [f32; 4], colors: [Rgb; 4], blend: Blend, opacity: Option<f32>) -> Result<(), String> {
        let (r, aw, ah) = self.snapped(r);
        let flat = colors.iter().all(|c| *c == colors[0]);
        if flat && opacity.is_none() {
            let [x, y, w, h] = r;
            let q = Quad2d::shaded([[x, y], [x + w, y], [x, y + h], [x + w, y + h]], [colors[0]; 4]);
            self.push(match mode(blend) {
                Some(m) => q.blended(m),
                None => q,
            });
            return Ok(());
        }
        let alpha = (opacity.unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
        let (aw, ah) = if flat { (1, 1) } else { (aw, ah) };
        let key = format!("rect {aw}x{ah} {colors:?} {alpha}");
        let (t, tw, th) = self
            .a
            .shape(self.r, key, || (aw, ah, dithered(colors, aw, ah, alpha)))?;
        self.art(r, t, tw, th, [128; 3]);
        Ok(())
    }

    fn flat(&mut self, r: [f32; 4], c: Rgb) {
        let ([x, y, w, h], _, _) = self.snapped(r);
        self.push(Quad2d::shaded([[x, y], [x + w, y], [x, y + h], [x + w, y + h]], [c; 4]));
    }

    /// A frame inside `r`, `t` thick, snapped to whole art pixels (at least one).
    fn frame(&mut self, r: [f32; 4], c: Rgb, t: f32) {
        let g = self.l.pixel_grid;
        let t = ((t / g).round().max(1.0)) * g;
        let ([x, y, w, h], _, _) = self.snapped(r);
        let q =
            |x: f32, y: f32, w: f32, h: f32| Quad2d::shaded([[x, y], [x + w, y], [x, y + h], [x + w, y + h]], [c; 4]);
        self.push(q(x, y, w, t));
        self.push(q(x, y + h - t, w, t));
        self.push(q(x, y + t, t, h - 2.0 * t));
        self.push(q(x + w - t, y + t, t, h - 2.0 * t));
    }

    /// A ring (and its fill) drawn as a pixel-art circle.
    fn ring(&mut self, c: [f32; 2], radius: f32, width: f32, color: Rgb, fill: Option<Rgb>) -> Result<(), String> {
        let g = self.l.pixel_grid;
        let n = ((2.0 * radius / g).round() as u32).max(1);
        let wa = if width > 0.0 { (width / g).round().max(1.0) } else { 0.0 };
        let key = format!("ring {n} {wa} {color:?} {fill:?}");
        let (t, tw, th) = self.a.shape(self.r, key, || (n, n, circle(n, wa, color, fill)))?;
        let s = n as f32 * g;
        let (x, y) = (self.snap(c[0] - s * 0.5), self.snap(c[1] - s * 0.5));
        self.art([x, y, s, s], t, tw, th, [128; 3]);
        Ok(())
    }

    /// A four-cornered shape (corners in order around it) filled per art pixel.
    fn poly(&mut self, pts: [[f32; 2]; 4], color: Rgb) -> Result<(), String> {
        let mid = [0, 1].map(|i| pts.iter().map(|p| p[i]).sum::<f32>() * 0.25);
        let color = if color == [0, 0, 0] && self.dim.has(mid) { LIGHT } else { color };
        let g = self.l.pixel_grid;
        let x0 = self.snap(pts.iter().map(|p| p[0]).fold(f32::MAX, f32::min) - g * 0.5);
        let y0 = self.snap(pts.iter().map(|p| p[1]).fold(f32::MAX, f32::min) - g * 0.5);
        let x1 = self.snap(pts.iter().map(|p| p[0]).fold(f32::MIN, f32::max) + g * 0.5);
        let y1 = self.snap(pts.iter().map(|p| p[1]).fold(f32::MIN, f32::max) + g * 0.5);
        let (aw, ah) = (
            ((x1 - x0) / g).round().max(1.0) as u32,
            ((y1 - y0) / g).round().max(1.0) as u32,
        );
        let local = pts.map(|[x, y]| [(x - x0) / g, (y - y0) / g]);
        let key = format!("poly {local:?} {color:?}");
        let (t, tw, th) = self
            .a
            .shape(self.r, key, || (aw, ah, quad_fill(local, aw, ah, color)))?;
        self.art([x0, y0, aw as f32 * g, ah as f32 * g], t, tw, th, [128; 3]);
        Ok(())
    }

    fn style(&self, name: &str) -> Result<Style, String> {
        let mut st = self.l.styles.get(name).cloned().ok_or_else(|| format!("no style {name:?}"))?;
        st.color = self.ink.unwrap_or(st.color);
        Ok(st)
    }

    fn font(&self, name: &str) -> Result<&Font, String> {
        self.a.ui.font(name).ok_or_else(|| format!("no font {name}"))
    }

    /// The style's fonts as drawn in this text mode, with their design units per texel: (main, fallback).
    fn fonts(&self, st: &Style) -> Result<(Drawn, Option<Drawn>), String> {
        let scale = |name: &str, own: Option<u32>| -> Result<f32, String> {
            let cap = self.a.font_cap(self.font(name)?).max(1.0);
            let whole = (st.cap / cap).round().max(1.0);
            Ok(match (self.a.text, self.a.standin) {
                (TextMode::Smooth, _) => st.cap / cap,
                (TextMode::Pixel, true) => whole,
                (TextMode::Pixel, false) => own.map_or(whole, |k| k as f32),
            })
        };
        let main = match self.a.text {
            TextMode::Smooth => st.font.clone(),
            TextMode::Pixel => st.pixel_font.clone().unwrap_or_else(|| st.font.clone()),
        };
        let k = scale(&main, st.pixel_scale)?;
        let fb = match &st.fallback {
            Some(f) => Some((f.clone(), scale(f, None)?)),
            None => None,
        };
        Ok(((main, k), fb))
    }

    /// The pens of `s` in style `st`, design units from the string's left end.
    fn pens(&self, st: &Style, s: &str) -> Result<(Vec<Pen>, f32, Drawn, Option<Drawn>), String> {
        let (main, fb) = self.fonts(st)?;
        let set = |name: &str, k: f32| -> Result<Setting<'_>, String> {
            Ok(Setting {
                font: self.font(name)?,
                k,
                // the word space: the layout's for the font where it names it, else the font's own
                space: if self.a.standin {
                    None
                } else {
                    self.l.word_space.get(name).copied()
                },
            })
        };
        let m = set(&main.0, main.1)?;
        let f = match &fb {
            Some((n, k)) => Some(set(n, *k)?),
            None => None,
        };
        let (p, w) = pens(m, f, s);
        Ok((p, w, main, fb))
    }

    /// The cap height of style `style`, design units.
    fn cap(&self, style: &str) -> Result<f32, String> {
        let st = self.style(style)?;
        Ok(match self.a.text {
            TextMode::Smooth => st.cap,
            TextMode::Pixel => {
                let ((f, k), _) = self.fonts(&st)?;
                self.a.font_cap(self.font(&f)?) * k
            }
        })
    }

    /// `s` in the style's places: its words, and the face buttons' shapes where the style draws them ([`FACES_IN`]).
    fn cut<'s>(&self, style: &str, s: &'s str) -> Vec<Piece<'s>> {
        match style {
            FACES_IN => prompt::pieces(s, self.a.keys),
            _ => vec![Piece::Words(prompt::say(s, self.a.keys))],
        }
    }

    /// A face's shape beside words of style `style`: its size in art pixels and design units.
    fn face_size(&self, style: &str) -> Result<(u32, f32), String> {
        let g = self.l.pixel_grid;
        let n = (self.cap(style)? * FACE_OF_CAP / g).round().max(5.0);
        Ok((n as u32, n * g))
    }

    /// The width of `s` in style `style`, design units.
    fn width(&self, style: &str, s: &str) -> Result<f32, String> {
        let st = self.style(style)?;
        self.cut(style, s).iter().try_fold(0.0, |w, p| {
            Ok(w + match p {
                Piece::Words(t) => self.pens(&st, t)?.1,
                Piece::Face(_) => self.face_size(style)?.1,
            })
        })
    }

    /// Text; the buttons it names ([`input::prompt`]) as the player's device has them.
    fn text(&mut self, style: &str, s: &str, [x, y]: [f32; 2], align: Align) -> Result<(), String> {
        let cut = self.cut(style, s);
        if let [Piece::Words(t)] = &cut[..] {
            return self.words(style, t, [x, y], align);
        }
        let mut x = match align {
            Align::Left => x,
            Align::Center => x - self.width(style, s)? * 0.5,
            Align::Right => x - self.width(style, s)?,
        };
        let (color, cap) = (self.style(style)?.color, self.cap(style)?);
        for p in cut {
            match p {
                Piece::Words(t) => {
                    self.words(style, &t, [x, y], Align::Left)?;
                    x += self.width(style, &t)?;
                }
                Piece::Face(f) => {
                    let color = if color == [0, 0, 0] && self.dim.has([x, y - cap * 0.5]) { LIGHT } else { color };
                    let (n, w) = self.face_size(style)?;
                    let (t, tw, th) =
                        self.a.shape(self.r, format!("face {f:?} {n} {color:?}"), || (n, n, face(f, n, color)))?;
                    let at = [self.snap(x), self.snap(y - (cap + w) * 0.5), w, w];
                    self.art(at, t, tw, th, [128; 3]);
                    x += w;
                }
            }
        }
        Ok(())
    }

    fn words(&mut self, style: &str, s: &str, [x, y]: [f32; 2], align: Align) -> Result<(), String> {
        let mut st = self.style(style)?;
        let (pens, width, main, fb) = self.pens(&st, s)?;
        let x = match align {
            Align::Left => x,
            Align::Center => x - width * 0.5,
            Align::Right => x - width,
        };
        if st.color == [0, 0, 0] && self.dim.has([x + width * 0.5, y - st.cap * 0.5]) {
            st.color = LIGHT;
        }
        match self.a.text {
            TextMode::Smooth => self.smooth_text(&st, &pens, (x, y), &main, fb.as_ref()),
            TextMode::Pixel => self.pixel_text(&st, &pens, (x, y), &main, fb.as_ref()),
        }
    }

    fn smooth_text(
        &mut self,
        st: &Style,
        pens: &[Pen],
        (x, y): (f32, f32),
        main: &(String, f32),
        fb: Option<&(String, f32)>,
    ) -> Result<(), String> {
        let v = self.view;
        let opacity = st.opacity.unwrap_or(1.0);
        let color = ink(st.color);
        let (_, by) = v.pixel(0.0, y);
        for p in pens {
            let (font, k) = match (p.fallback, fb) {
                (true, Some(f)) => f,
                _ => main,
            };
            let px = f64::from(*k) * f64::from(v.scale);
            let (tex, a) = self.a.atlas(self.r, font, px, opacity)?;
            let Some(g) = a.glyphs.get(&p.code).copied() else {
                continue;
            };
            let tex = *tex;
            let (bx, _) = v.pixel(x + p.x, 0.0);
            let (gx, gy) = (bx + g.offset.0 as f32, by + g.offset.1 as f32);
            let [u, w0, w, h] = g.rect.map(|n| n as f32);
            self.q.push((
                Quad2d {
                    pts: [[gx, gy], [gx + w, gy], [gx, gy + h], [gx + w, gy + h]],
                    uvs: [[u, w0], [u + w, w0], [u, w0 + h], [u + w, w0 + h]],
                    colors: [color; 4],
                    texture: Some(tex),
                    semi: None,
                }
                .smooth(),
                true,
            ));
        }
        Ok(())
    }

    fn pixel_text(
        &mut self,
        st: &Style,
        pens: &[Pen],
        (x, y): (f32, f32),
        main: &(String, f32),
        fb: Option<&(String, f32)>,
    ) -> Result<(), String> {
        // see-through text the PS1 way: the color times the opacity, added
        let (color, blend) = match st.opacity {
            Some(o) => (ink(st.color.map(|c| (f32::from(c) * o).round() as u8)), Blend::Add),
            None => (ink(st.color), st.blend),
        };
        let form = if st.fill_only {
            Texels::FillOnly
        } else if blend != Blend::Opaque {
            Texels::Stp
        } else {
            Texels::Plain
        };
        // a fallback glyph keeps its own whole-number size, but its height within the cap is the main font's:
        // its middle moves by the ratio of the two drawn cap heights (a middle dot sits mid cap, not high)
        let main_cap = self.a.font_cap(self.font(&main.0)?) * main.1;
        let lift = match fb {
            Some((f, k)) => main_cap / (self.a.font_cap(self.font(f)?) * k).max(1.0),
            None => 1.0,
        };
        // GT2 links each glyph before the last one, so the first letter is drawn over the next: where kerning tucks a
        // letter in (the a of Pa under the P's bowl), its dark outline must not cover the letter before it
        for p in pens.iter().rev() {
            let (font, k) = match (p.fallback, fb) {
                (true, Some(f)) => f,
                _ => main,
            };
            let images = match self.font(font)?.glyph(p.code) {
                Some(g) => g.images.clone(),
                None => continue,
            };
            for im in images.into_iter().rev() {
                let tid = self.a.glyph_texture(self.r, im.image, im.palette, form)?;
                let rc = im.rect;
                let (w, h) = (f32::from(rc.w), f32::from(rc.h));
                let top = im.y as f32 * k;
                let top = if p.fallback && fb.is_some() {
                    self.snap((top + h * k * 0.5) * lift - h * k * 0.5)
                } else {
                    top
                };
                let (gx, gy) = (x + p.x + im.x as f32 * k, y + top);
                let (u, v) = (f32::from(rc.x), f32::from(rc.y));
                self.push(Quad2d {
                    pts: [[gx, gy], [gx + w * k, gy], [gx, gy + h * k], [gx + w * k, gy + h * k]],
                    uvs: [[u, v], [u + w, v], [u, v + h], [u + w, v + h]],
                    colors: [color; 4],
                    texture: Some(tid),
                    semi: mode(blend),
                });
            }
        }
        Ok(())
    }

    fn element(&mut self, e: &Element, [dx, dy]: [f32; 2]) -> Result<(), String> {
        match e {
            Element::Rect {
                rect,
                color,
                to,
                vertical,
                blend,
                opacity,
            } => {
                let d = to.unwrap_or(*color);
                let colors = if *vertical {
                    [*color, *color, d, d]
                } else {
                    [*color, d, *color, d]
                };
                self.rect([rect[0] + dx, rect[1] + dy, rect[2], rect[3]], colors, *blend, *opacity)?
            }
            Element::Frame { rect, color, width } => {
                self.frame([rect[0] + dx, rect[1] + dy, rect[2], rect[3]], *color, *width)
            }
            Element::Text { at, text, style, align, .. } => self.text(style, text, [at[0] + dx, at[1] + dy], *align)?,
            Element::Ring {
                center,
                radius,
                width,
                color,
                fill,
            } => self.ring([center[0] + dx, center[1] + dy], *radius, *width, *color, *fill)?,
            Element::Poly { pts, color } => self.poly(pts.map(|[x, y]| [x + dx, y + dy]), *color)?,
            Element::Image { image, rect, alt } => match self.a.pictures.get(image).copied().flatten() {
                Some(p) => {
                    let [x, y, w, h] = [rect[0] + dx, rect[1] + dy, rect[2], rect[3]];
                    let (tw, th) = (p.w as f32, p.h as f32);
                    self.push(
                        Quad2d {
                            pts: [[x, y], [x + w, y], [x, y + h], [x + w, y + h]],
                            uvs: [[0.0, 0.0], [tw, 0.0], [0.0, th], [tw, th]],
                            colors: [[128; 3]; 4],
                            texture: Some(p.texture),
                            semi: None,
                        }
                        .smooth(),
                    );
                }
                None => self.elements(alt, [dx, dy])?,
            },
            Element::Art {
                role,
                titles,
                rect,
                with,
                alt,
                ..
            } => match self.a.art.get(&art_key(role, titles, *rect)).copied().flatten() {
                Some(p) => {
                    let [x, y, w, h] = [rect[0] + dx, rect[1] + dy, rect[2], rect[3]];
                    let (tw, th) = (p.w as f32, p.h as f32);
                    self.push(
                        Quad2d {
                            pts: [[x, y], [x + w, y], [x, y + h], [x + w, y + h]],
                            uvs: [[0.0, 0.0], [tw, 0.0], [0.0, th], [tw, th]],
                            colors: [[128; 3]; 4],
                            texture: Some(p.texture),
                            semi: None,
                        }
                        .crisp(),
                    );
                    self.elements(with, [dx, dy])?
                }
                None => self.elements(alt, [dx, dy])?,
            },
        }
        Ok(())
    }

    fn elements(&mut self, v: &[Element], d: [f32; 2]) -> Result<(), String> {
        for e in v {
            self.element(e, d)?;
        }
        Ok(())
    }

    fn background(&mut self, scroll: f32) {
        let b = &self.l.background;
        let width: u32 = self.a.bg.pieces.iter().map(|p| p.2).sum();
        let k = background_scale(self.l, width, self.a.bg.height);
        let x0 = -scroll * b.rate;
        let h = self.a.bg.height as f32;
        let (y0, y1) = ((self.l.design[1] - h * k) * 0.5, (self.l.design[1] + h * k) * 0.5);
        let pieces = self.a.bg.pieces.clone();
        for (t, tx, tw) in pieces {
            let (x, w) = (x0 + tx as f32 * k, tw as f32 * k);
            self.push(
                Quad2d {
                    pts: [[x, y0], [x + w, y0], [x, y1], [x + w, y1]],
                    uvs: [[0.0, 0.0], [tw as f32, 0.0], [0.0, h], [tw as f32, h]],
                    colors: [[128; 3]; 4],
                    texture: Some(t),
                    semi: None,
                }
                .smooth(),
            );
        }
    }

    /// The fill over a tile's picture (its `picture_fill`, else its own fill).
    fn picture_fill(&mut self, t: &crate::layout::Tile, own: &crate::layout::Fill, r: [f32; 4]) -> Result<(), String> {
        let pf = t
            .picture_fill
            .as_ref()
            .and_then(|n| self.l.fills.get(n))
            .unwrap_or(own)
            .clone();
        let d = pf.to.unwrap_or(pf.color);
        let cs = if pf.vertical {
            [pf.color, pf.color, d, d]
        } else {
            [pf.color, d, pf.color, d]
        };
        self.rect(r, cs, pf.blend, pf.opacity)
    }

    fn tile(&mut self, page: usize, i: usize, x0: f32, selected: bool) -> Result<(), String> {
        let l = self.l;
        let t = &l.pages[page].tiles[i];
        let r = [x0 + t.rect[0], l.strip.y + t.rect[1], t.rect[2], t.rect[3]];
        let f = l
            .fills
            .get(&t.fill)
            .ok_or_else(|| format!("no fill {}", t.fill))?
            .clone();
        let d = f.to.unwrap_or(f.color);
        let mid = [0, 1, 2].map(|k| ((u16::from(f.color[k]) + u16::from(d[k])) / 2) as u8);
        let colors = if f.diagonal {
            [f.color, mid, mid, d]
        } else if f.vertical {
            [f.color, f.color, d, d]
        } else {
            [f.color, d, f.color, d]
        };
        // a live turntable: drawn into its target now (only when the tile shows; `tick` turned it), read as a
        // texture
        let live = match self.a.turntables.get(&t.id) {
            Some(tt) if turntable::on_screen(r, l.strip.view) => {
                tt.draw(self.r, &l.car_view)?;
                Some(Picture {
                    texture: tt.texture,
                    w: tt.size.0,
                    h: tt.size.1,
                })
            }
            Some(_) => None,
            None => self.a.tile_pictures.get(&t.id).copied(),
        };
        match live {
            Some(p) if self.a.turntables.contains_key(&t.id) => {
                // the target as it is (opaque): its alpha is the frame's, not a see-through mask
                let (sr, _, _) = self.snapped(r);
                let [x, y, w, h] = sr;
                let (tw, th) = (p.w as f32, p.h as f32);
                self.push(Quad2d {
                    pts: [[x, y], [x + w, y], [x, y + h], [x + w, y + h]],
                    uvs: [[0.0, 0.0], [tw, 0.0], [0.0, th], [tw, th]],
                    colors: [[128; 3]; 4],
                    texture: Some(p.texture),
                    semi: None,
                });
                self.picture_fill(t, &f, r)?;
            }
            Some(p) => {
                // a tile with its own picture fill: its fill under the picture first (see-through art, such as
                // GT3's Machine Test bars, keeps a solid ground); then the picture (one texel per art pixel), then
                // the picture fill over it
                if t.picture_fill.is_some() {
                    self.rect(r, colors, f.blend, f.opacity)?;
                }
                let (sr, _, _) = self.snapped(r);
                self.art(sr, p.texture, p.w, p.h, [128; 3]);
                self.picture_fill(t, &f, r)?;
            }
            None => self.rect(r, colors, f.blend, f.opacity)?,
        }
        if let Some(b) = f.border {
            self.frame(r, b, 1.0);
        }
        let [pl, pt, pb] = l.tile_pad;
        let cap = self.cap(&t.title_style)?;
        for (k, line) in t.title.iter().enumerate() {
            let y = r[1] + pt + k as f32 * cap * l.title_step;
            self.text(&t.title_style, line, [r[0] + pl, y], Align::Left)?;
        }
        let ss = t.sub_style.clone().unwrap_or_else(|| l.sub_style.clone());
        for (k, line) in t.sub.iter().rev().enumerate() {
            let y = r[1] + r[3] - pb - k as f32 * l.sub_step;
            self.text(&ss, line, [r[0] + pl, y], Align::Left)?;
        }
        self.elements(&t.extras, [r[0], r[1]])?;
        if selected {
            let w = l.outline_width;
            let c = t.outline.unwrap_or(l.outline);
            let o = l.outline_gap + w * 0.5;
            self.frame([r[0] - o, r[1] - o, r[2] + 2.0 * o, r[3] + 2.0 * o], c, w);
        }
        Ok(())
    }
}

/// Turns the turntables to `now`: those whose tile shows turn (held while the strip slides, when the layout says
/// so); the others are held, so a car does not jump when its tile comes back. [`frame`] calls it; a headless run
/// calls it every simulated frame.
pub fn tick(a: &mut Assets, l: &Layout, m: &Menu, now: f64) {
    if a.turntables.is_empty() {
        return;
    }
    let scroll = m.scroll(now);
    let paused = l.car_view.pause_while_sliding && m.sliding(now);
    let rate = turntable::rate(&l.car_view);
    let mode = l.mode_of(m.page);
    for (k, p) in l.pages.iter().enumerate() {
        let x0 = l.page_x(k, scroll, 1.0);
        for t in &p.tiles {
            if let Some(tt) = a.turntables.get_mut(&t.id) {
                let r = [x0 + t.rect[0], l.strip.y + t.rect[1], t.rect[2], t.rect[3]];
                if l.in_mode(k, mode) && turntable::on_screen(r, l.strip.view) {
                    tt.spin.advance(now, rate, paused);
                } else {
                    tt.spin.hold();
                }
            }
        }
    }
}

/// The frame's quads in target pixels (live turntables drawn into their targets first).
pub fn frame(
    r: &mut dyn Renderer,
    a: &mut Assets,
    l: &Layout,
    m: &Menu,
    now: f64,
    view: &View,
) -> Result<Vec<Quad2d>, String> {
    tick(a, l, m, now);
    let scroll = m.scroll(now);
    let mut o = Out {
        r,
        a,
        l,
        view: *view,
        q: Vec::with_capacity(4096),
        ink: None,
        dim: Dim::default(),
    };
    o.background(scroll);
    // the current mode's pages only: each left column item owns its pages
    let mode = l.mode_of(m.page);
    // ghost words
    for (k, p) in l.pages.iter().enumerate() {
        let x = l.page_x(k, scroll, l.ghost.rate) + l.ghost.dx;
        if l.in_mode(k, mode) && x < l.design[0] && x > -l.design[0] {
            o.text(&l.ghost.style, &p.ghost, [x, l.ghost.y], Align::Left)?;
        }
    }
    // pages
    for k in 0..l.pages.len() {
        let x0 = l.page_x(k, scroll, 1.0);
        if !l.in_mode(k, mode) || x0 > l.design[0] || x0 + l.strip.page_w < l.strip.view[0] {
            continue;
        }
        let page = &l.pages[k];
        if page.tiles.is_empty()
            && page.view.is_none()
            && let Some(e) = &l.empty_page
        {
            // an item with no page content yet: its title and a note
            let title = page.title.as_deref().unwrap_or(&page.name);
            o.text(
                &e.title_style,
                title,
                [x0 + e.title_at[0], l.strip.y + e.title_at[1]],
                Align::Left,
            )?;
            o.text(
                &e.note_style,
                &e.note,
                [x0 + e.note_at[0], l.strip.y + e.note_at[1]],
                Align::Left,
            )?;
        }
        for i in 0..page.tiles.len() {
            let sel = k == m.page && m.selected[k] == i && m.panel.is_none() && m.side.is_none();
            o.tile(k, i, x0, sel)?;
        }
    }
    // the fixed chrome
    o.elements(&l.left_column, [0.0, 0.0])?;
    if let Some(on) = l.mode_on.get(l.mode_of(m.page)) {
        o.elements(on, [0.0, 0.0])?;
    }
    // the focus in the left column: an outline inside the row (the row meets the screen's edge), in the layout's
    // `side_outline` color (else the tiles' outline color)
    if m.panel.is_none()
        && let Some(r) = m.side.and_then(|k| l.focus_rows().get(k).copied())
    {
        let h = l.hotspots[r].rect;
        let c = l.side_outline.unwrap_or(l.outline);
        o.frame(h, c, l.outline_width);
        // on the lit item bar a dark line inside keeps the focus seen
        if l.hotspots[r].id == l.mode_of(m.page) {
            let w = l.outline_width;
            o.frame([h[0] + w, h[1] + w, h[2] - 2.0 * w, h[3] - 2.0 * w], [0, 0, 0], 2.0);
        }
    }
    o.elements(&l.top_bar, [0.0, 0.0])?;
    let mains = l.main_pages();
    for (j, &k) in mains.iter().enumerate() {
        let Some(pl) = &l.page_list else {
            break;
        };
        let p = &l.pages[k];
        let y = pl.y + j as f32 * pl.step;
        let on = k == l.main_of(m.page);
        let hover = m.cursor().is_some() && m.hover == Some(Hit::PageJump(k));
        o.flat([pl.x, y, 6.0, pl.h], if on || hover { pl.bar } else { pl.bar_off });
        let st = if on { &pl.style_on } else { &pl.style_off };
        o.text(st, &p.name, [pl.x + pl.text_dx, y + pl.text_dy], Align::Left)?;
    }
    // hotspot hover: a thin ring of the outline color
    if m.cursor().is_some()
        && let Some(Hit::Hotspot(i)) = m.hover
        && let Some(h) = l.hotspots.get(i)
    {
        o.frame(h.rect, l.outline, 2.0);
    }
    // a view page draws its own hints (Arcade Mode's)
    if l.view_of(m.page).is_none() {
        o.elements(&l.hints, [0.0, 0.0])?;
    }
    let d = &l.dots;
    // the dots of an item with more than one page
    let mains = l.main_pages_of(l.mode_of(m.page));
    for (j, &k) in mains.iter().enumerate().filter(|_| mains.len() > 1) {
        let c = if k == l.main_of(m.page) { d.on } else { d.off };
        o.ring([d.x + j as f32 * d.step, d.y], d.radius, 0.0, c, Some(c))?;
    }
    // notes, newest lowest (the rows of Options, Library, Saves and Music come down to them: there the newest alone)
    use crate::layout::{LIBRARY_VIEW, MUSIC_VIEW, OPTIONS_VIEW, SAVES_VIEW};
    let rows = l.view_of(m.page).is_some_and(|v| [OPTIONS_VIEW, LIBRARY_VIEW, SAVES_VIEW, MUSIC_VIEW].contains(&v));
    let room = if rows { 1 } else { usize::MAX };
    let notes: Vec<String> = m.notes_at(now).map(|n| n.text.clone()).collect();
    let step = o.cap(&l.note_style)? * 2.0;
    for (k, n) in notes.iter().rev().take(room).enumerate() {
        o.text(
            &l.note_style,
            n,
            [l.note_at[0], l.note_at[1] - k as f32 * step],
            Align::Left,
        )?;
    }
    // the panel
    if let Some(name) = &m.panel {
        let p = &l.panel;
        o.rect(
            [0.0, 0.0, l.design[0], l.design[1]],
            [[0, 0, 0]; 4],
            Blend::Opaque,
            Some(0.5),
        )?;
        o.flat(p.rect, p.color);
        o.frame(p.rect, p.border, 4.0);
        let cx = p.rect[0] + p.rect[2] * 0.5;
        let t = format!("Selected: {name}");
        let tc = o.cap(&p.title_style)?;
        let bc = o.cap(&p.body_style)?;
        o.text(&p.title_style, &t, [cx, p.rect[1] + 50.0 + tc], Align::Center)?;
        let tile = l.pages.get(m.page).and_then(|g| g.tiles.iter().find(|t| t.name == *name));
        let note = tile.and_then(|t| t.note.as_ref());
        o.text(
            &p.body_style,
            note.unwrap_or(&p.not_built),
            [cx, p.rect[1] + 90.0 + tc + bc],
            Align::Center,
        )?;
        o.text(
            &p.body_style,
            &p.hint,
            [cx, p.rect[1] + p.rect[3] - 40.0],
            Align::Center,
        )?;
    }
    // the letterbox bars and the cursor
    Ok(page::Page::over(o).finish(m.cursor()))
}

/// The top bar's height, design units: the lowest edge of its rectangles.
pub fn bar_height(l: &Layout) -> f32 {
    l.top_bar
        .iter()
        .filter_map(|e| match e {
            Element::Rect { rect, .. } | Element::Frame { rect, .. } => Some(rect[1] + rect[3]),
            _ => None,
        })
        .fold(0.0, f32::max)
}

/// The top bar alone, for a tool screen: placed by `view` (its origin's y is the window's top), over a
/// black strip the window's whole width, in target pixels.
pub fn top_bar(r: &mut dyn Renderer, a: &mut Assets, l: &Layout, view: &View) -> Result<Vec<Quad2d>, String> {
    let mut o = Out {
        r,
        a,
        l,
        view: *view,
        q: Vec::with_capacity(512),
        ink: None,
        dim: Dim::default(),
    };
    let h = (view.origin[1] + bar_height(l) * view.scale).round();
    let w = view.size[0];
    o.q.push((
        Quad2d::shaded([[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]], [[0, 0, 0]; 4]),
        true,
    ));
    o.elements(&l.top_bar, [0.0, 0.0])?;
    Ok(std::mem::take(&mut o.q)
        .into_iter()
        .map(|(mut q, placed)| {
            if !placed {
                view.place(&mut q);
            }
            q
        })
        .collect())
}

/// The scale that draws a `w` x `h` background over the design height and over the width the strip's travel needs
/// at the background's rate (the last page's rest times the rate, plus the design width).
pub fn background_scale(l: &Layout, w: u32, h: u32) -> f32 {
    let travel = l.strip.rest(l.pages.len().saturating_sub(1)) * l.background.rate;
    let need_w = l.design[0] + travel;
    (l.background.height.max(l.design[1]) / h.max(1) as f32).max(need_w / w.max(1) as f32)
}

/// The 4 x 4 Bayer matrix, 0..15.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// A gradient of four corner colors (0 top left, 1 top right, 2 bottom left, 3 bottom right) over `w` x `h` art
/// pixels, each channel stepped to multiples of 12 with ordered (Bayer) dithering between steps; alpha `alpha`.
pub fn dithered(c: [Rgb; 4], w: u32, h: u32, alpha: u8) -> Vec<u8> {
    const STEP: f32 = 12.0;
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let v = if h > 1 { y as f32 / (h - 1) as f32 } else { 0.0 };
        for x in 0..w {
            let u = if w > 1 { x as f32 / (w - 1) as f32 } else { 0.0 };
            let th = (f32::from(BAYER[(y % 4) as usize][(x % 4) as usize]) + 0.5) / 16.0;
            let mut px = [0u8, 0, 0, alpha];
            for k in 0..3 {
                let top = f32::from(c[0][k]) * (1.0 - u) + f32::from(c[1][k]) * u;
                let bot = f32::from(c[2][k]) * (1.0 - u) + f32::from(c[3][k]) * u;
                let val = top * (1.0 - v) + bot * v;
                let q = (val / STEP).floor();
                let frac = val / STEP - q;
                let s = if frac > th { q + 1.0 } else { q };
                px[k] = (s * STEP).clamp(0.0, 255.0) as u8;
            }
            out.extend_from_slice(&px);
        }
    }
    out
}

/// The style whose face buttons are drawn as shapes (the hint bars' buttons); every other text names them.
const FACES_IN: &str = "hint-key";
/// A shape's size, of the words' cap height.
const FACE_OF_CAP: f32 = 1.2;

/// A face button's shape, `n` x `n` art pixels, an outline of one `color`: the game's own drawing, plain lines.
fn face(f: Face, n: u32, color: Rgb) -> Vec<u8> {
    let t = (n as f32 / 6.0).round().max(1.0);
    if f == Face::Circle {
        return circle(n, t, color, None);
    }
    let last = n as f32 - 1.0;
    let mid = last * 0.5;
    // how far inside the triangle's slanted sides a place is
    let run = (last * last + mid * mid).sqrt();
    let on = |x: f32, y: f32| match f {
        Face::Cross => (x - y).abs() < t * 0.75 || (x + y - last).abs() < t * 0.75,
        Face::Square => x.min(y).min(last - x).min(last - y) < t,
        _ => {
            let side = (mid * y - last * (x - mid).abs()) / run;
            side > -0.6 && side.min(last - y) < t - 0.4
        }
    };
    let mut v = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let [r, g, b] = color;
            v.extend(if on(x as f32, y as f32) { [r, g, b, 255] } else { [0; 4] });
        }
    }
    v
}

/// A pixel circle `n` art pixels across: `ring` art pixels of `color` at the edge, `fill` inside (None: clear).
pub fn circle(n: u32, ring: f32, color: Rgb, fill: Option<Rgb>) -> Vec<u8> {
    let r = n as f32 * 0.5;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let d = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt();
            let px = if d > r {
                [0; 4]
            } else if d > r - ring {
                [color[0], color[1], color[2], 255]
            } else {
                match fill {
                    Some(f) => [f[0], f[1], f[2], 255],
                    None => [0; 4],
                }
            };
            out.extend_from_slice(&px);
        }
    }
    out
}

/// A convex four-cornered shape (art-pixel coordinates, corners in order) filled where an art pixel's center is
/// inside.
pub fn quad_fill(p: [[f32; 2]; 4], w: u32, h: u32, color: Rgb) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            let sides: Vec<f32> = (0..4)
                .map(|k| {
                    let (a, b) = (p[k], p[(k + 1) % 4]);
                    (b[0] - a[0]) * (cy - a[1]) - (b[1] - a[1]) * (cx - a[0])
                })
                .collect();
            let inside = sides.iter().all(|&s| s >= 0.0) || sides.iter().all(|&s| s <= 0.0);
            out.extend_from_slice(&if inside {
                [color[0], color[1], color[2], 255]
            } else {
                [0; 4]
            });
        }
    }
    out
}

#[cfg(test)]
mod tests;
