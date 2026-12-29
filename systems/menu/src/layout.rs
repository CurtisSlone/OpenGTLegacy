//! The menu's data file (JSON): the design space, text styles, the fixed top bar and left column, the page strip
//! and its pages and tiles, the parallax rates. Every place is in design units (1920 x 1080); a tile's rectangle is
//! relative to its page's left edge in the strip.

use std::collections::BTreeMap;

use serde::Deserialize;

/// An RGB color as it should look on screen.
pub type Rgb = [u8; 3];

/// How a shape mixes with what is under it (the PS1's modes; the overlay has no other alpha).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Opaque,
    /// Half and half.
    Average,
    Add,
    Subtract,
    /// Under + a quarter of the color.
    AddQuarter,
}

/// Where a text's x is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A text style. Pixel text (the default): `pixel_font` (else `font`) drawn texel for texel, each texel a block of
/// `pixel_scale` design units, a whole number (else the whole number nearest `cap` over the font's cap, at least 1).
/// Smooth text (`--smooth-text`, cfg `text = smooth`): the Ui2d font's glyphs traced and drawn antialiased with the
/// cap height `cap` in design units (sizes from the mockup). Both: the font's own advances and kerning (scaled),
/// nothing added between letters, the word space from the layout's `word_space` where it names the font.
#[derive(Clone, Debug, Deserialize)]
pub struct Style {
    /// The Ui2d font's name (`gtmode-menu`, `race-large`).
    pub font: String,
    /// The capital letters' height, design units.
    pub cap: f32,
    /// The color on screen.
    pub color: Rgb,
    /// Drawn this opaque (0..1) over what is under it; None: fully.
    #[serde(default)]
    pub opacity: Option<f32>,
    /// The font that draws a character `font` lacks (GT2's menu font has no middle dot), at the same cap height.
    #[serde(default)]
    pub fallback: Option<String>,
    /// Pixel text: the font and scale (see above).
    #[serde(default)]
    pub pixel_font: Option<String>,
    #[serde(default)]
    pub pixel_scale: Option<u32>,
    /// Pixel text: the PS1 blend of the glyphs' STP texels.
    #[serde(default)]
    pub blend: Blend,
    /// Pixel text: draw only the glyphs' light texels (their fill), not their dark edge: for dark text on a light
    /// ground.
    #[serde(default)]
    pub fill_only: bool,
}

impl Style {
    /// Every font the style draws with.
    pub fn fonts(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.font)
            .chain(self.fallback.iter())
            .chain(self.pixel_font.iter())
    }
}

/// One thing drawn.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Element {
    /// A filled rectangle; with `to`, a gradient from `color` to `to` (`vertical`: top to bottom, else left to
    /// right).
    Rect {
        rect: [f32; 4],
        color: Rgb,
        #[serde(default)]
        to: Option<Rgb>,
        #[serde(default)]
        vertical: bool,
        #[serde(default)]
        blend: Blend,
        /// Drawn this opaque (0..1); None: as `blend` says.
        #[serde(default)]
        opacity: Option<f32>,
    },
    /// A picture (the game's own art, a PNG found in the art folder) drawn into `rect`; `alt` drawn instead when the
    /// file is missing.
    Image {
        image: String,
        rect: [f32; 4],
        #[serde(default)]
        alt: Vec<Element>,
    },
    /// Disc menu art: the piece named `role` from the first installed title of `titles` (empty: GT4, GT3,
    /// GT2, GT1), placed in `rect` as `fit` says, then `with` drawn; no title installed has it: `alt` drawn instead.
    Art {
        role: String,
        rect: [f32; 4],
        #[serde(default)]
        titles: Vec<String>,
        #[serde(default)]
        fit: crate::art::Fit,
        #[serde(default)]
        with: Vec<Element>,
        #[serde(default)]
        alt: Vec<Element>,
    },
    /// A rectangle's outline, `width` thick, inside the rectangle.
    Frame { rect: [f32; 4], color: Rgb, width: f32 },
    /// A line of text, `at` its left (or center, right) end on the baseline.
    Text {
        at: [f32; 2],
        text: String,
        style: String,
        #[serde(default)]
        align: Align,
        /// A value the game fills in (GARAGE, C1: `car-name`, `car-line`, `credits`, `day` in the top bar); `text` is
        /// shown until it does.
        #[serde(default)]
        bind: Option<String>,
    },
    /// A ring (and its fill when `fill` is set).
    Ring {
        center: [f32; 2],
        radius: f32,
        width: f32,
        color: Rgb,
        #[serde(default)]
        fill: Option<Rgb>,
    },
    /// A four-cornered shape, corners in order around it.
    Poly { pts: [[f32; 2]; 4], color: Rgb },
}

/// The background map.
#[derive(Clone, Debug, Deserialize)]
pub struct Background {
    /// The image's file name (next to the data file, or given on the command line).
    pub image: String,
    /// Moves at this part of the strip's speed.
    pub rate: f32,
    /// The image drawn at least this tall, scaled to cover it and the width the strip's travel needs at `rate`
    /// (centered up and down; its width follows).
    pub height: f32,
    /// A color laid over the image's lightness (a "Color" blend) by `tint_amount`, then darkened by `darken`
    /// (defaults: none; the map is drawn as it is).
    #[serde(default)]
    pub tint: Rgb,
    #[serde(default)]
    pub tint_amount: f32,
    #[serde(default)]
    pub darken: f32,
}

/// The page strip.
#[derive(Clone, Debug, Deserialize)]
pub struct Strip {
    /// The first page's left edge with the strip at rest on it.
    pub x: f32,
    /// The pages' top.
    pub y: f32,
    pub page_w: f32,
    pub gap: f32,
    /// A slide's time, seconds (ease out).
    pub slide_seconds: f32,
    /// The visible part of the strip (the left column and the top bar cover the rest): x0, y0, x1, y1.
    pub view: [f32; 4],
}

impl Strip {
    /// The strip's scroll with page `k` at rest.
    pub fn rest(&self, k: usize) -> f32 {
        k as f32 * (self.page_w + self.gap)
    }

    /// Page `k`'s left edge on screen at `scroll`, moving at `rate`.
    pub fn page_x(&self, k: usize, scroll: f32, rate: f32) -> f32 {
        self.x + self.rest(k) - scroll * rate
    }
}

/// The big faint word behind each page.
#[derive(Clone, Debug, Deserialize)]
pub struct Ghost {
    pub rate: f32,
    /// From the page's left edge, and the baseline.
    pub dx: f32,
    pub y: f32,
    pub style: String,
}

/// How a tile is filled.
#[derive(Clone, Debug, Deserialize)]
pub struct Fill {
    pub color: Rgb,
    #[serde(default)]
    pub to: Option<Rgb>,
    #[serde(default)]
    pub vertical: bool,
    #[serde(default)]
    pub blend: Blend,
    /// The gradient from the top left corner to the bottom right one (over `vertical`).
    #[serde(default)]
    pub diagonal: bool,
    /// Drawn this opaque (0..1); None: as `blend` says.
    #[serde(default)]
    pub opacity: Option<f32>,
    /// A 1-unit border.
    #[serde(default)]
    pub border: Option<Rgb>,
}

/// A selectable tile.
#[derive(Clone, Debug, Deserialize)]
pub struct Tile {
    pub id: String,
    /// The name the "Selected" panel shows.
    pub name: String,
    /// From the page's left edge and the strip's top: x, y, w, h.
    pub rect: [f32; 4],
    pub fill: String,
    /// Title lines from the top left.
    pub title: Vec<String>,
    pub title_style: String,
    /// Lines from the bottom left, last line lowest.
    #[serde(default)]
    pub sub: Vec<String>,
    #[serde(default)]
    pub sub_style: Option<String>,
    /// More drawing, relative to the tile's top left.
    #[serde(default)]
    pub extras: Vec<Element>,
    /// The selection outline's color (default: the layout's).
    #[serde(default)]
    pub outline: Option<Rgb>,
    /// The page (by name) this tile opens instead of the "not built" panel.
    #[serde(default)]
    pub opens: Option<String>,
    /// What the "not built" panel says under the name in place of the layout's line.
    #[serde(default)]
    pub note: Option<String>,
    /// The tool screen (`showroom`, `courserunner`, `ovol-explorer`) this tile opens inside the game instead of a page
    /// or the "not built" panel, `dealers` (the Dealerships screen, dealers/) or
    /// `used-cars` (the same page over the day's used-car lot).
    #[serde(default)]
    pub screen: Option<String>,
    /// The tile's picture: the first candidate whose record is installed (any title); none installed, none drawn.
    #[serde(default)]
    pub pictures: Vec<PictureSource>,
    /// The fill drawn over a picture (a scrim that keeps the text readable); default: the tile's `fill`.
    #[serde(default)]
    pub picture_fill: Option<String>,
    /// The picture is a live turntable (the first installed car of `pictures`, turning, drawn every frame while the
    /// tile shows), not a still.
    #[serde(default)]
    pub turntable: bool,
}

/// How the menus show a car (tile pictures and turntables): GT2's GT Mode car view
/// with a studio light for the lit titles.
#[derive(Clone, Debug, Deserialize)]
pub struct CarView {
    /// One turn of the turntable, seconds (GT2: 5.69).
    pub seconds_per_turn: f32,
    /// The yaw the turntable starts at, degrees (0: the car's front).
    #[serde(default)]
    pub start_yaw_deg: f32,
    /// Hold the turn while the page strip slides.
    #[serde(default)]
    pub pause_while_sliding: bool,
    /// The camera above the floor point, degrees (GT2: 9.67), and its distance, meters (GT2: 9.30).
    pub pitch_deg: f32,
    pub distance_m: f32,
    /// The lens: the picture's height in focal lengths (GT2: fy = 3.49 h, the framing set by the height alone).
    pub focal_per_height: f32,
    /// Where the floor point sits, a part of the height from the top (GT2: 0.78).
    pub floor_at: f32,
    /// A picture narrower than this (width / height) is framed on its width, so the car fits across.
    pub fit_aspect: f32,
    /// Still pictures' yaw by their `view` name (degrees; the camera at +z at 0, turning toward +x); a name not
    /// listed takes `three-quarter`.
    pub views: BTreeMap<String, f32>,
    /// The ground behind the car.
    pub clear: Rgb,
    /// The floor disc (None: none).
    #[serde(default)]
    pub floor: Option<FloorSpec>,
    /// GT2's menu reflection fade (64 of the race's 96). Not read since COAT: every car takes the one shared coat.
    pub reflection_fade: f32,
    pub light: LightSpec,
    /// The frame's exposure by title (`gt1`..`gt4`; missing: 1). GT4 draws its frames at x 2.
    #[serde(default)]
    pub exposure: BTreeMap<String, f32>,
}

/// GT2's menu floor disc.
#[derive(Clone, Debug, Deserialize)]
pub struct FloorSpec {
    pub radius_m: f32,
    pub center: Rgb,
    pub rim: Rgb,
}

/// A light fixed to the camera: `toward` in the camera's frame (x right, y up, z toward the viewer), colors 0..1.
#[derive(Clone, Debug, Deserialize)]
pub struct LightSpec {
    pub toward: [f32; 3],
    pub color: [f32; 3],
    pub ambient: [f32; 3],
}

/// Where a tile's picture comes from: an installed OVol item drawn offscreen at startup, or a title's disc menu
/// art.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PictureSource {
    /// `car`, `course` or `art`.
    pub kind: PictureKind,
    /// The content ID (`gt2-nr33n`, `gt2-laguna`); for `art` the role (`tile.events`).
    pub id: String,
    /// `art` only: the titles tried in order (empty: GT4, GT3, GT2, GT1).
    #[serde(default)]
    pub titles: Vec<String>,
    /// `art` only: how the picture fills the tile.
    #[serde(default)]
    pub fit: crate::art::Fit,
    /// `art` only: the part of the piece used, texels x, y, w, h (a slide's picture without its baked-in text).
    #[serde(default)]
    pub crop: Option<[u16; 4]>,
    /// The camera: for a car `three-quarter`, `front`, `side`, `low`; for a course `grid` (behind the pole slot,
    /// along the grid heading), `top` or `low`. Default: `three-quarter` / `grid`.
    #[serde(default)]
    pub view: Option<String>,
}

/// What a picture draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PictureKind {
    Car,
    Course,
    Art,
}

/// A page of the strip. Each left column item (a mode, a hotspot id) owns its pages: the content area right of
/// the column shows the current mode's pages only, and choosing another item swaps them (no slide between modes).
#[derive(Clone, Debug, Deserialize)]
pub struct Page {
    /// Its name in the left column's list.
    pub name: String,
    /// The ghost word.
    pub ghost: String,
    /// Its tiles. None (and no `view`): an empty page that shows its `title` and the layout's `empty_page` note.
    #[serde(default)]
    pub tiles: Vec<Tile>,
    /// The page's content is drawn by a view instead of tiles: `arcade` (Arcade Mode's race card, ARCADE2; the game
    /// owns its flow).
    #[serde(default)]
    pub view: Option<String>,
    /// An empty page's title (default: its name).
    #[serde(default)]
    pub title: Option<String>,
    /// A sub-page (by its parent's name): opened from a tile, not in the page list, LB / RB pass it by, Back
    /// returns to the parent.
    #[serde(default)]
    pub parent: Option<String>,
    /// The left column mode (a hotspot's id) the page is in (default: the first hotspot's). A sub-page is in its
    /// parent's mode. LB / RB and the dots go through the main pages of the current mode only.
    #[serde(default)]
    pub mode: Option<String>,
}

/// A fixed clickable place (left column modes, shortcuts).
#[derive(Clone, Debug, Deserialize)]
pub struct Hotspot {
    pub id: String,
    pub name: String,
    pub rect: [f32; 4],
    /// The page (by name) it opens instead of the "not built" panel.
    #[serde(default)]
    pub opens: Option<String>,
    /// The screen it opens instead (`arcade`: Arcade Mode's page), as a tile's `screen`.
    #[serde(default)]
    pub screen: Option<String>,
}

/// The left column's page list.
#[derive(Clone, Debug, Deserialize)]
pub struct PageList {
    pub x: f32,
    pub y: f32,
    pub step: f32,
    pub w: f32,
    pub h: f32,
    pub bar: Rgb,
    pub bar_off: Rgb,
    pub style_on: String,
    pub style_off: String,
    /// The text's x from the list's x and its baseline from the entry's top.
    pub text_dx: f32,
    pub text_dy: f32,
}

/// The page dots.
#[derive(Clone, Debug, Deserialize)]
pub struct Dots {
    pub x: f32,
    pub y: f32,
    pub step: f32,
    pub radius: f32,
    pub on: Rgb,
    pub off: Rgb,
}

/// How a page without tiles or a view is drawn (relative to the page's top left): its title and a note.
#[derive(Clone, Debug, Deserialize)]
pub struct EmptyPage {
    pub title_style: String,
    pub title_at: [f32; 2],
    pub note: String,
    pub note_style: String,
    pub note_at: [f32; 2],
}

/// The page view of Arcade Mode.
pub const ARCADE_VIEW: &str = "arcade";
/// The page view of the Garage (GARAGE).
pub const GARAGE_VIEW: &str = "garage";
/// The page view of the Options.
pub const OPTIONS_VIEW: &str = "options";
/// The page view of the Library (the player's discs and what is installed).
pub const LIBRARY_VIEW: &str = "library";
/// The page view of the Saves (the careers).
pub const SAVES_VIEW: &str = "saves";
/// The page view of the Music (the installed songs).
pub const MUSIC_VIEW: &str = "music";
/// Every page view.
pub const VIEWS: [&str; 6] = [ARCADE_VIEW, GARAGE_VIEW, OPTIONS_VIEW, LIBRARY_VIEW, SAVES_VIEW, MUSIC_VIEW];

/// The "Selected" panel and the notes.
#[derive(Clone, Debug, Deserialize)]
pub struct Panel {
    pub rect: [f32; 4],
    pub color: Rgb,
    pub border: Rgb,
    pub title_style: String,
    pub body_style: String,
    pub not_built: String,
    pub hint: String,
}

/// The whole menu.
#[derive(Clone, Debug, Deserialize)]
pub struct Layout {
    /// Design units, width and height.
    pub design: [f32; 2],
    /// The chrome's pixel-art grid: one art pixel is this many design units; boxes, frames, rings, bars and
    /// gradients snap to it (gradients stepped and dithered per art pixel).
    pub pixel_grid: f32,
    /// The Ui2d record holding the fonts.
    pub ui2d: String,
    /// Under everything (and the letterbox bars).
    pub clear: Rgb,
    pub styles: BTreeMap<String, Style>,
    /// Smooth text: a font's word space (its space advance, in the font's texels) where GT2's own is too wide for
    /// smooth text at menu sizes (GT2's menu font spaces 10 texels on an 11-texel cap: nearly a letter).
    #[serde(default)]
    pub word_space: BTreeMap<String, i32>,
    pub fills: BTreeMap<String, Fill>,
    pub background: Background,
    pub strip: Strip,
    pub ghost: Ghost,
    pub outline: Rgb,
    /// The left column's focus outline (None: `outline`; G5b's orange-red was hard to see on the lit item bar).
    #[serde(default)]
    pub side_outline: Option<Rgb>,
    pub outline_width: f32,
    /// The selection outline's middle, this far outside the tile.
    pub outline_gap: f32,
    /// A tile's text inset: left, top (to the first title line's baseline), bottom (to the last sub line's
    /// baseline).
    pub tile_pad: [f32; 3],
    /// Baseline to baseline: title lines (times the title's cap height) and sub lines (design units).
    pub title_step: f32,
    pub sub_step: f32,
    /// A tile's default sub-line style.
    pub sub_style: String,
    pub pages: Vec<Page>,
    /// Fixed, over the pages.
    pub top_bar: Vec<Element>,
    pub left_column: Vec<Element>,
    /// Drawn over the left column for the current page's mode (by hotspot id): the lit mode bar.
    #[serde(default)]
    pub mode_on: BTreeMap<String, Vec<Element>>,
    pub hotspots: Vec<Hotspot>,
    /// The focus column (hotspot ids, top to bottom): the left column's rows a controller or the keyboard can reach,
    /// the left-most column of every page (empty: the mouse only). Each row shows its page ([`Layout::row_page`]).
    #[serde(default)]
    pub focus_column: Vec<String>,
    /// How an empty page is drawn (None: its ghost word only).
    #[serde(default)]
    pub empty_page: Option<EmptyPage>,
    /// The left column's list of pages (None: no list; the dots and LB / RB still move between pages).
    #[serde(default)]
    pub page_list: Option<PageList>,
    pub dots: Dots,
    /// Over everything but the panel.
    pub hints: Vec<Element>,
    pub panel: Panel,
    /// Where the notes ("Controller 1 connected") go: the baseline's left end, and the style.
    pub note_at: [f32; 2],
    pub note_style: String,
    /// How cars are shown (tile pictures, turntables).
    pub car_view: CarView,
    /// The named colors: any color in the file may be `"$name"` instead of `[r, g, b]`.
    #[serde(default)]
    pub palette: BTreeMap<String, Rgb>,
}

/// Replaces every string `"$name"` in `v` with the palette's color `name` (an error for a name it lacks). Strings
/// that do not start with `$` are left alone (texts, names).
pub fn resolve_palette(v: &mut serde_json::Value, palette: &BTreeMap<String, Rgb>) -> Result<(), String> {
    use serde_json::Value;
    match v {
        Value::String(s) => {
            if let Some(name) = s.strip_prefix('$') {
                let c = palette
                    .get(name)
                    .ok_or_else(|| format!("menu layout: no palette color {name:?}"))?;
                *v = Value::Array(c.iter().map(|&x| Value::from(x)).collect());
            }
        }
        Value::Array(a) => {
            for x in a {
                resolve_palette(x, palette)?;
            }
        }
        Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                if k != "palette" {
                    resolve_palette(x, palette)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

impl Layout {
    /// The layout from its JSON text: the palette's names resolved first, then read and checked.
    pub fn from_json(text: &str) -> Result<Layout, String> {
        let mut v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("menu layout: {e}"))?;
        let palette: BTreeMap<String, Rgb> = match v.get("palette") {
            Some(p) => serde_json::from_value(p.clone()).map_err(|e| format!("menu layout: palette: {e}"))?,
            None => BTreeMap::new(),
        };
        resolve_palette(&mut v, &palette)?;
        let l: Layout = serde_json::from_value(v).map_err(|e| format!("menu layout: {e}"))?;
        l.check()?;
        Ok(l)
    }

    /// The page named `name`.
    /// The top bar's texts bound to `key` (an element's `bind`) now read `value`. False: no element has the key.
    pub fn bind(&mut self, key: &str, value: &str) -> bool {
        let mut found = false;
        for e in &mut self.top_bar {
            if let Element::Text { text, bind: Some(b), .. } = e
                && b == key
            {
                *text = value.to_string();
                found = true;
            }
        }
        found
    }

    pub fn page_index(&self, name: &str) -> Option<usize> {
        self.pages.iter().position(|p| p.name == name)
    }

    /// The main pages (not sub-pages) of the first mode, in strip order: the page list.
    pub fn main_pages(&self) -> Vec<usize> {
        self.main_pages_of(self.default_mode())
    }

    /// The main pages of mode `mode`, in strip order: LB / RB and the dots.
    pub fn main_pages_of(&self, mode: &str) -> Vec<usize> {
        (0..self.pages.len())
            .filter(|&k| self.pages[k].parent.is_none() && self.mode_of(k) == mode)
            .collect()
    }

    /// The mode a page is in when it names none: the first hotspot's ("" with no hotspots).
    pub fn default_mode(&self) -> &str {
        self.hotspots.first().map_or("", |h| h.id.as_str())
    }

    /// Page `k`'s mode (a sub-page's is its parent's).
    pub fn mode_of(&self, k: usize) -> &str {
        self.pages
            .get(self.main_of(k))
            .and_then(|p| p.mode.as_deref())
            .unwrap_or_else(|| self.default_mode())
    }

    /// Page `k`'s parent (None: a main page).
    pub fn parent(&self, k: usize) -> Option<usize> {
        self.pages
            .get(k)
            .and_then(|p| p.parent.as_deref())
            .and_then(|n| self.page_index(n))
    }

    /// The focus column's rows as hotspot indices, top to bottom.
    pub fn focus_rows(&self) -> Vec<usize> {
        self.focus_column
            .iter()
            .filter_map(|id| self.hotspots.iter().position(|h| &h.id == id))
            .collect()
    }

    /// The page focus row `row` shows: its hotspot's `opens` page, else the first main page of its mode.
    pub fn row_page(&self, row: usize) -> Option<usize> {
        let h = self.hotspots.get(*self.focus_rows().get(row)?)?;
        self.hotspot_page(h)
    }

    /// The page hotspot `h` shows: its `opens` page, else the first main page of the mode it names.
    pub fn hotspot_page(&self, h: &Hotspot) -> Option<usize> {
        match &h.opens {
            Some(n) => self.page_index(n),
            None => self.main_pages_of(&h.id).first().copied(),
        }
    }

    /// Page `k`'s view (`arcade`), when its content is not tiles.
    pub fn view_of(&self, k: usize) -> Option<&str> {
        self.pages.get(k).and_then(|p| p.view.as_deref())
    }

    /// Page `k`'s place on the strip: its position among the pages of its own mode (the modes' pages do not
    /// share the strip; another mode's pages are not drawn). The main pages stand side by side, so what shows at a page's
    /// right edge is the page LB / RB go to; the sub-pages come after them, an empty place before each.
    pub fn slot(&self, k: usize) -> usize {
        let mode = self.mode_of(k);
        let before = |sub: bool, end: usize| {
            (0..end).filter(|&j| self.mode_of(j) == mode && self.parent(j).is_some() == sub).count()
        };
        match self.parent(k) {
            None => before(false, k),
            Some(_) => before(false, self.pages.len()) + 1 + 2 * before(true, k),
        }
    }

    /// The strip's scroll with page `k` at rest.
    pub fn rest(&self, k: usize) -> f32 {
        self.strip.rest(self.slot(k))
    }

    /// Page `k`'s left edge on screen at `scroll`, moving at `rate`.
    pub fn page_x(&self, k: usize, scroll: f32, rate: f32) -> f32 {
        self.strip.page_x(self.slot(k), scroll, rate)
    }

    /// Page `k` is drawn and hit: it is in mode `mode`.
    pub fn in_mode(&self, k: usize, mode: &str) -> bool {
        self.mode_of(k) == mode
    }

    /// The largest strip slot of any mode (the background's travel).
    pub fn max_slot(&self) -> usize {
        (0..self.pages.len()).map(|k| self.slot(k)).max().unwrap_or(0)
    }

    /// The main page page `k` belongs to (itself, its parent, or the parent's).
    pub fn main_of(&self, k: usize) -> usize {
        // (no chain of parents is longer than the pages are many, unless it goes round)
        (0..self.pages.len()).try_fold(k, |k, _| self.parent(k).ok_or(k)).unwrap_or_else(|main| main)
    }

    /// Every style and fill named exists, and there is a page with a tile.
    fn check(&self) -> Result<(), String> {
        let style = |s: &str| {
            if self.styles.contains_key(s) {
                Ok(())
            } else {
                Err(format!("menu layout: no style {s:?}"))
            }
        };
        let elements = |v: &[Element]| -> Result<(), String> {
            for e in v {
                match e {
                    Element::Text { style: s, .. } => style(s)?,
                    Element::Image { alt, .. } => {
                        for a in alt {
                            if let Element::Text { style: s, .. } = a {
                                style(s)?;
                            }
                        }
                    }
                    Element::Art { alt, with, .. } => {
                        for a in alt.iter().chain(with) {
                            if let Element::Text { style: s, .. } = a {
                                style(s)?;
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        };
        if self.pages.first().is_none_or(|p| p.tiles.is_empty()) {
            return Err("menu layout: the first page needs a tile".into());
        }
        for p in &self.pages {
            if let Some(v) = &p.view {
                if !VIEWS.contains(&v.as_str()) {
                    return Err(format!(
                        "menu layout: page {}: no view {v:?} (views: {})",
                        p.name,
                        VIEWS.join(", ")
                    ));
                }
                if !p.tiles.is_empty() {
                    return Err(format!("menu layout: page {}: a view page has no tiles", p.name));
                }
            }
        }
        if let Some(e) = &self.empty_page {
            style(&e.title_style)?;
            style(&e.note_style)?;
        }
        let page = |name: &str| self.pages.iter().position(|p| p.name == name);
        for (k, p) in self.pages.iter().enumerate() {
            if let Some(par) = &p.parent
                && (page(par).is_none() || self.parent(self.main_of(k)).is_some())
            {
                return Err(format!("menu layout: page {}: parent {par:?} leads to no main page", p.name));
            }
            for t in &p.tiles {
                if let Some(o) = &t.opens
                    && page(o).is_none()
                {
                    return Err(format!("menu layout: tile {}: no page {o:?}", t.id));
                }
                if let Some(sc) = &t.screen {
                    if screens::ScreenKind::parse(sc).is_none()
                        && sc != crate::dealers::SCREEN
                        && sc != crate::dealers::used::SCREEN
                        && !crate::gtauto::opens(sc)
                        && crate::events::Hall::parse(sc).is_none()
                        && sc != crate::ARCADE_SCREEN
                        && sc != crate::garage::SCREEN
                    {
                        return Err(format!(
                            "menu layout: tile {}: no screen {sc:?} (screens: {}, {}, {}, {}, {}, {}, {})",
                            t.id,
                            screens::ScreenKind::ALL.map(|k| k.name()).join(", "),
                            crate::dealers::SCREEN,
                            crate::dealers::used::SCREEN,
                            crate::gtauto::SCREEN,
                            crate::events::Hall::ALL.map(|h| h.screen()).join(", "),
                            crate::ARCADE_SCREEN,
                            crate::garage::SCREEN
                        ));
                    }
                    if t.opens.is_some() {
                        return Err(format!(
                            "menu layout: tile {}: a tile opens a page or a screen, not both",
                            t.id
                        ));
                    }
                }
                if let Some(f) = &t.picture_fill
                    && !self.fills.contains_key(f)
                {
                    return Err(format!("menu layout: tile {}: no fill {f:?}", t.id));
                }
                if t.turntable && t.pictures.iter().any(|s| s.kind != PictureKind::Car) {
                    return Err(format!("menu layout: tile {}: a turntable shows cars only", t.id));
                }
            }
        }
        let hotspot = |id: &str| self.hotspots.iter().any(|h| h.id == id);
        for p in &self.pages {
            if let Some(m) = &p.mode
                && !hotspot(m)
            {
                return Err(format!("menu layout: page {}: mode {m:?} is no hotspot", p.name));
            }
        }
        for h in &self.hotspots {
            if let Some(o) = &h.opens
                && page(o).is_none()
            {
                return Err(format!("menu layout: hotspot {}: no page {o:?}", h.id));
            }
            if let Some(sc) = &h.screen {
                if sc != crate::ARCADE_SCREEN
                    && sc != crate::dealers::SCREEN
                    && sc != crate::dealers::used::SCREEN
                    && !crate::gtauto::opens(sc)
                    && crate::events::Hall::parse(sc).is_none()
                    && sc != crate::garage::SCREEN
                    && screens::ScreenKind::parse(sc).is_none()
                {
                    return Err(format!("menu layout: hotspot {}: no screen {sc:?}", h.id));
                }
                if h.opens.is_some() {
                    return Err(format!(
                        "menu layout: hotspot {}: a hotspot opens a page or a screen, not both",
                        h.id
                    ));
                }
            }
        }
        for id in &self.focus_column {
            if !hotspot(id) {
                return Err(format!("menu layout: focus_column {id:?} is no hotspot"));
            }
        }
        for row in 0..self.focus_rows().len() {
            let h = &self.hotspots[self.focus_rows()[row]];
            if self.row_page(row).is_none() && h.screen.is_none() {
                return Err(format!(
                    "menu layout: focus_column {:?} shows no page (give it a page in its mode, or `opens`)",
                    self.focus_column[row]
                ));
            }
        }
        for m in self.mode_on.keys() {
            if !hotspot(m) {
                return Err(format!("menu layout: mode_on {m:?} is no hotspot"));
            }
        }
        if self.pages[0].parent.is_some() {
            return Err("menu layout: the first page must be a main page".into());
        }
        if self.pixel_grid < 1.0 {
            return Err("menu layout: pixel_grid must be 1 or more".into());
        }
        for p in &self.pages {
            for t in &p.tiles {
                style(&t.title_style)?;
                if let Some(s) = &t.sub_style {
                    style(s)?;
                }
                if !self.fills.contains_key(&t.fill) {
                    return Err(format!("menu layout: tile {}: no fill {:?}", t.id, t.fill));
                }
                elements(&t.extras)?;
            }
        }
        elements(&self.top_bar)?;
        elements(&self.left_column)?;
        for v in self.mode_on.values() {
            elements(v)?;
        }
        elements(&self.hints)?;
        if let Some(pl) = &self.page_list {
            style(&pl.style_on)?;
            style(&pl.style_off)?;
        }
        for s in [
            &self.ghost.style,
            &self.panel.title_style,
            &self.panel.body_style,
            &self.note_style,
            &self.sub_style,
        ] {
            style(s)?;
        }
        let mut ids = std::collections::BTreeSet::new();
        let tiles = self.pages.iter().flat_map(|p| p.tiles.iter().map(|t| &t.id));
        for id in tiles.chain(self.hotspots.iter().map(|h| &h.id)) {
            if !ids.insert(id) {
                return Err(format!("menu layout: id {id:?} used twice"));
            }
        }
        if self.styles.values().any(|s| s.cap <= 0.0 || s.pixel_scale == Some(0)) {
            return Err("menu layout: a style's cap height and pixel scale must be positive".into());
        }
        if self.strip.page_w <= 0.0 || self.design[0] <= 0.0 || self.design[1] <= 0.0 {
            return Err("menu layout: sizes must be positive".into());
        }
        let c = &self.car_view;
        let positive = [c.seconds_per_turn, c.distance_m, c.focal_per_height, c.fit_aspect]
            .iter()
            .all(|v| *v > 0.0);
        if !positive || !(0.0..=1.0).contains(&c.floor_at) {
            return Err("menu layout: car_view: turn time, distance and lens must be positive, floor_at 0 to 1".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
