//! hud: the race HUD. A typed [`HudState`] (speed, rpm, gear, boost, laps, position, clocks, records, map dots) is
//! drawn from a title's 2D art (the OVol `Ui2d` record: images, fonts, pieces, dials; a course's map) by a
//! [`Layout`] read from a data file (JSON), as screen-space quads for engine-render's 2D overlay
//! ([`engine_render::Overlay`]).
//!
//! Title-neutral: the crate knows dials, needles, counters, labels with bars and clocks, not GT2. A title's layout is
//! data: GT2's classic HUD is `content/titles/gt2/hud/classic.json` (GT2's places, colors, blends and piece names).
//! The tach follows FORMULAS-HUD: the dial runs to
//! the rev limit rounded up to 1000 rpm (the dial image: the first whose full scale reaches it), a segment per
//! `segment_rpm` (250), white up to the redline and red above it, and the needle at `rpm x sweep / scale + start` (C
//! division; `turn` units a turn).
//!
//! Draw order: GT2 links its whole HUD into one ordering-table entry, so the GPU draws it in the reverse of the
//! order its code adds packets; the quads here come out in that drawn order (each element back to front).
//!
//! Every element is optional by its value: a line the state does not have (no position, no total time, no course
//! record) is not drawn, so one layout serves a field race and a free drive. [`draw_anchored`] tags each quad with
//! the screen corner its block keeps to, and [`fit`] places the layout on a window of any shape: GT2's 320 x 240
//! at a whole scale (texel blocks stay square), each block kept to its corner of the window's safe area, so a wide
//! window moves the blocks out to its edges and keeps GT2's proportions.

pub mod art;
pub mod map;
pub mod smooth;
pub mod text;

use std::fmt;

use engine_render::{BlendMode, Quad2d, Renderer, TextureId};
use ovol::models::records::ui2d::{Font, Ui2d};
use serde::Deserialize;

pub use art::Textures;
pub use map::{CourseMap, MapFrame};
pub use text::{Align, TextLayout};

/// A HUD failure: a piece, font or image the layout names is missing, or the renderer refused a texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudError(pub String);

impl fmt::Display for HudError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "hud: {}", self.0)
    }
}

impl std::error::Error for HudError {}

/// The gear shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gear {
    Reverse,
    #[default]
    Neutral,
    Forward(u8),
}

/// The speed units shown (the speedometer's unit sprite, the records' suffix).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Units {
    #[default]
    Mph,
    Kmh,
}

impl Units {
    /// A speed in mph x 100 (GT2's speedometer) in these units x 100.
    pub fn from_mph100(self, mph100: u32) -> u32 {
        match self {
            Units::Mph => mph100,
            // 1 mph = 1.609344 km/h
            Units::Kmh => ((u64::from(mph100) * 1_609_344 + 500_000) / 1_000_000) as u32,
        }
    }
}

/// A record line: a time and the top speed reached with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordShown {
    /// The time (None: no record).
    pub time_ms: Option<u32>,
    /// Top speed in the state's units, x 100.
    pub top_speed: u32,
}

/// A car on the course map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapDot {
    /// Position in the course (meters, the course's x and z: the map's frame).
    pub x_m: f64,
    pub z_m: f64,
    /// The viewer's own car.
    pub own: bool,
}

/// What the HUD shows, in plain units.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudState {
    /// Speed, whole units of `units`.
    pub speed: u32,
    pub units: Units,
    /// Engine speed, rpm.
    pub rpm: u32,
    /// The rev limit (the dial's scale is it rounded up to 1000).
    pub rev_limit_rpm: u32,
    /// The redline (red segments from it).
    pub redline_rpm: u32,
    pub gear: Gear,
    /// The clutch engaged (false: the gear drawn dim, while shifting).
    pub engaged: bool,
    /// The applied throttle and brake, 0..1 (the pedal bars).
    pub throttle: f32,
    pub brake: f32,
    /// Boost, bar (None: no turbo, no gauge).
    pub boost_bar: Option<f32>,
    /// The car's top boost, bar (picks the gauge's scale).
    pub boost_max_bar: f32,
    /// The lap being driven (1 and up; 0: no lap counter, a license test that counts none).
    pub lap: u32,
    /// Laps in the race (None: open, a time trial).
    pub laps: Option<u32>,
    /// Race position (None: not shown).
    pub position: Option<u32>,
    /// The total clock.
    pub total_ms: Option<u32>,
    /// A race by the clock: the time left, shown where the total clock stands.
    pub left_ms: Option<u32>,
    /// The current lap's clock.
    pub lap_ms: Option<u32>,
    /// Finished laps' times, in order.
    pub lap_list: Vec<u32>,
    /// The course record (None: no record panel).
    pub record: Option<RecordShown>,
    /// The session's best lap.
    pub best_lap: Option<RecordShown>,
    /// A license test's gold, silver and bronze times, ms, under the record (empty: none).
    pub targets: Vec<u32>,
    /// The cars on the map.
    pub map_dots: Vec<MapDot>,
    /// Each wheel's misalignment (0..255) and wear gauge (below 0 cold, up to 127 worn): FL, FR, RL, RR (None: no tire
    /// panel).
    pub tires: Option<[(u8, i8); 4]>,
}

impl HudState {
    /// A still frame to look at: third gear at 6,200 rpm on a 7,500 rpm car, lap 2 of 5, second place.
    pub fn sample() -> HudState {
        HudState {
            speed: 118,
            units: Units::Mph,
            rpm: 6200,
            rev_limit_rpm: 7400,
            redline_rpm: 6800,
            gear: Gear::Forward(3),
            engaged: true,
            throttle: 0.75,
            brake: 0.0,
            boost_bar: Some(0.8),
            boost_max_bar: 1.2,
            lap: 2,
            laps: Some(5),
            position: Some(2),
            total_ms: Some(152_317),
            left_ms: None,
            lap_ms: Some(61_204),
            lap_list: vec![91_113],
            record: Some(RecordShown {
                time_ms: Some(88_450),
                top_speed: 15_205,
            }),
            best_lap: Some(RecordShown {
                time_ms: Some(91_113),
                top_speed: 14_870,
            }),
            targets: Vec::new(),
            tires: None,
            map_dots: vec![
                MapDot {
                    x_m: -120.0,
                    z_m: 260.0,
                    own: false,
                },
                MapDot {
                    x_m: -40.0,
                    z_m: 300.0,
                    own: true,
                },
                MapDot {
                    x_m: 210.0,
                    z_m: -150.0,
                    own: false,
                },
            ],
        }
    }
}

/// A point in layout units.
pub type P = [i32; 2];
/// A color, 8 bits a channel (128 neutral on a textured sprite).
pub type Rgb = [u8; 3];

/// How a primitive combines with what is drawn (the PS1's semi-transparency modes, or opaque).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Opaque,
    Average,
    Add,
    Subtract,
    AddQuarter,
}

impl Blend {
    fn mode(self) -> Option<BlendMode> {
        match self {
            Blend::Opaque => None,
            Blend::Average => Some(BlendMode::Average),
            Blend::Add => Some(BlendMode::Add),
            Blend::Subtract => Some(BlendMode::Subtract),
            Blend::AddQuarter => Some(BlendMode::AddQuarter),
        }
    }
}

/// A color and its blend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Paint {
    pub color: Rgb,
    #[serde(default)]
    pub blend: Blend,
}

/// The texts the layout prints.
#[derive(Clone, Debug, Deserialize)]
pub struct Labels {
    pub total_time: String,
    /// The label of a race by the clock's time left.
    #[serde(default = "time_left")]
    pub time_left: String,
    pub lap_time: String,
    pub lap: String,
    pub record: String,
    pub best_lap: String,
    pub speed_unit: String,
    /// The suffix in km/h.
    #[serde(default = "kmh_label")]
    pub speed_unit_kmh: String,
}

fn kmh_label() -> String {
    "km/h".into()
}

/// Art the record holds in an image but not as a named piece: an image, a palette and a rectangle (x, y, w, h).
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct PieceRef {
    pub image: u32,
    pub palette: u16,
    pub rect: [u16; 4],
}

/// A label's underline bar: a Gouraud strip from `left` to `right`, `pad` wider than the label.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Bar {
    pub left: Rgb,
    pub right: Rgb,
    pub height: i32,
    pub pad: i32,
}

/// A needle: a quad in 1/`sub` pixel around the dial's center at angle 0 (+x), turned, two colors alternating
/// across it (corners 0 and 2 the first).
#[derive(Clone, Debug, Deserialize)]
pub struct Needle {
    pub pts: [[i32; 2]; 4],
    pub colors: [Rgb; 2],
}

/// The lap block: place badge, lap counter, total and lap clocks with labels, the lap list.
#[derive(Clone, Debug, Deserialize)]
pub struct LapBlock {
    pub origin: P,
    /// The badge's center and its pieces by place (1st first).
    pub badge: P,
    pub badge_pieces: Vec<String>,
    pub total_label: P,
    pub total_bar: P,
    pub total_time: P,
    pub lap_time_label: P,
    pub lap_time_bar: P,
    /// The first lap list line (right edge, baseline) and the step down.
    pub laps_from: P,
    pub lap_step: i32,
    pub counter_label: P,
    /// The counter's first digit center and the step right.
    pub counter: P,
    pub counter_step: i32,
    pub digit_pieces: Vec<String>,
    pub slash_piece: String,
    /// At most this many finished laps listed (the last ones; None: all).
    #[serde(default)]
    pub max_listed: Option<usize>,
}

/// The record panel: course record and best lap, each a clock and a top speed.
#[derive(Clone, Debug, Deserialize)]
pub struct RecordPanel {
    pub origin: P,
    pub record_label: P,
    pub record_bar: P,
    pub record_time: P,
    pub best_label: P,
    pub best_bar: P,
    pub best_time: P,
    /// The clock's right edge is `time_shift` right of the speed's.
    pub time_shift: i32,
    /// The speed line is `speed_down` below the clock.
    pub speed_down: i32,
    pub speed_layout: TextLayout,
}

/// The license tests' medals in the record panel as GT2 draws them: gold, silver, bronze.
const TARGET_COLORS: [Rgb; 3] = [[0xE0, 0xC0, 0x64], [0x70, 0xC0, 0xE0], [0xA0, 0x50, 0x10]];

/// The gear sprite and the box behind it.
#[derive(Clone, Debug, Deserialize)]
pub struct GearLayout {
    pub center: P,
    pub on: Rgb,
    pub off: Rgb,
    pub reverse: String,
    pub neutral: Option<String>,
    pub forward: Vec<String>,
    /// x, y, w, h from the dial's center.
    pub box_rect: [i32; 4],
    pub box_paint: Paint,
}

/// The speed digits: up to three, leading zeros not drawn.
#[derive(Clone, Debug, Deserialize)]
pub struct SpeedLayout {
    pub first: P,
    pub step: i32,
    pub pieces: Vec<String>,
    pub color: Rgb,
    pub unit_piece: String,
    pub unit_center: P,
    /// The km/h sprite (GT2's speed table entry 10, beside the lap digits' slash; not a named piece).
    #[serde(default)]
    pub unit_kmh: Option<PieceRef>,
}

/// The tachometer.
#[derive(Clone, Debug, Deserialize)]
pub struct Tacho {
    pub origin: P,
    pub face: Paint,
    pub turn: i32,
    pub start: i32,
    pub sweep: i32,
    pub segment_rpm: u32,
    /// Segment radii and the needles' unit: 1/`sub` pixel.
    pub sub: i32,
    pub outer: i32,
    pub inner: i32,
    pub segment_white: Paint,
    pub segment_red: Paint,
    /// Added to every turned point (the mean of the title's own rounding), pixels.
    pub bias: [f32; 2],
    /// Drawn in this order (the last over the others).
    pub needles: Vec<Needle>,
    pub gear: GearLayout,
    pub speed: SpeedLayout,
}

/// A pedal the bars show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pedal {
    Throttle,
    Brake,
}

impl Pedal {
    /// The pedal's value in `s`, 1/4096 (0..4096).
    pub fn q12(self, s: &HudState) -> i32 {
        let v = match self {
            Pedal::Throttle => s.throttle,
            Pedal::Brake => s.brake,
        };
        (v.clamp(0.0, 1.0) * 4096.0).round() as i32
    }
}

/// One pedal bar: `dx` from the frame's center, its color.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct PedalBar {
    pub pedal: Pedal,
    pub dx: i32,
    pub color: Rgb,
}

/// The pedal bars (GT2's replay pedals, ovl0 `8002D9E8`): each bar a tile `width` wide and `pedal x max_height >>
/// 12` high (1/4096 pedal) standing on `origin.y + base`, at `origin.x + dx`; the frame piece centered on the
/// origin under them (its labels name the bars).
#[derive(Clone, Debug, Deserialize)]
pub struct PedalLayout {
    pub origin: P,
    pub frame_piece: String,
    pub frame_color: Rgb,
    pub width: i32,
    pub max_height: i32,
    pub base: i32,
    pub bars: Vec<PedalBar>,
}

impl PedalLayout {
    /// Each bar's tile (x, y, w, h) and color, in draw order; a bar of no height is left out.
    pub fn tiles(&self, s: &HudState) -> Vec<([i32; 4], Rgb)> {
        let o = self.origin;
        self.bars
            .iter()
            .filter_map(|b| {
                let h = (b.pedal.q12(s) * self.max_height) >> 12;
                (h > 0).then_some(([o[0] + b.dx, o[1] + self.base - h, self.width, h], b.color))
            })
            .collect()
    }
}

/// The boost gauge.
#[derive(Clone, Debug, Deserialize)]
pub struct BoostLayout {
    pub origin: P,
    pub face_piece: String,
    pub face: Paint,
    pub cap_piece: String,
    pub cap: Paint,
    /// The needle at 0 bar, and its travel per `turn` for 1 bar below 0; above 0 the travel to `span` takes
    /// `bar_low` bar, or `bar_high` when the car's top boost reaches `high_from`.
    pub start: i32,
    pub span: i32,
    pub bar_low: f32,
    pub bar_high: f32,
    pub high_from: f32,
    /// Angle units a turn, needle unit (1/sub px) and the turned points' bias, as the tacho's.
    pub turn: i32,
    pub sub: i32,
    pub bias: [f32; 2],
    pub needles: Vec<Needle>,
}

/// The course map.
#[derive(Clone, Debug, Deserialize)]
pub struct MapLayout {
    pub origin: P,
    pub piece: String,
    pub color: Rgb,
    /// A meter is `scale[0] / 2^scale[1]` pixels (arithmetic shift), the map's center at `center`.
    pub scale: [i32; 2],
    pub center: P,
    pub dot: i32,
    pub outline: i32,
    pub own: Rgb,
    pub other: Rgb,
    pub outline_color: Rgb,
}

/// The tire panel: two rows (the axles) of four sprites on one center, the left wheel's wear and misalignment and the
/// right wheel's.
#[derive(Clone, Debug, Deserialize)]
pub struct TireLayout {
    pub origin: P,
    /// The front and the rear row, down from the origin.
    pub rows: [i32; 2],
    /// Left and right: the wear sprite, the misalignment sprite.
    pub wear: [String; 2],
    pub misalign: [String; 2],
    /// The misalignment's color at 0 and at 256.
    pub misalign_colors: [Rgb; 2],
}

/// The tire panel's color for a wear gauge (GT2's `80043028`): a cold tire blue, green when warm, then yellow to red
/// as it wears; -64 and below black.
pub fn wear_color(gauge: i8) -> Rgb {
    let w = i32::from(gauge);
    let c = match w {
        64.. => [126, 127 - w, 0],
        32..=63 => [126, (95 - w) << 1, 0],
        0..=31 => [w << 2, 126, 0],
        -63..=-1 => [0, 126 + (w << 1), -w << 1],
        _ => [0; 3],
    };
    c.map(|v| v.clamp(0, 255) as u8)
}

impl TireLayout {
    /// A wheel's misalignment as its color.
    fn bent_color(&self, v: u8) -> Rgb {
        let [a, b] = self.misalign_colors;
        std::array::from_fn(|k| {
            let (x, y) = (i32::from(a[k]), i32::from(b[k]));
            (x + (y - x) * i32::from(v) / 256) as u8
        })
    }
}

/// A HUD layout (a data file).
#[derive(Clone, Debug, Deserialize)]
pub struct Layout {
    pub name: String,
    /// The layout's own screen, units.
    pub units: [u32; 2],
    /// The Ui2d record's content ID the layout draws from.
    pub ui2d: String,
    pub font: String,
    pub ink: Rgb,
    pub labels: Labels,
    pub bar: Bar,
    pub clock: TextLayout,
    pub lap_block: Option<LapBlock>,
    pub record: Option<RecordPanel>,
    pub tacho: Option<Tacho>,
    /// The pedal bars beside the tach (None: not drawn).
    #[serde(default)]
    pub pedals: Option<PedalLayout>,
    pub boost: Option<BoostLayout>,
    pub map: Option<MapLayout>,
    /// The tire panel (None: not drawn).
    #[serde(default)]
    pub tires: Option<TireLayout>,
    /// The safe area's margin on a window wider or taller than the layout, a fraction of each side (the blocks
    /// keep to their corners of it; never past the layout's own place in a window of its shape).
    #[serde(default = "safe_margin")]
    pub safe: f32,
}

fn safe_margin() -> f32 {
    0.035
}

/// The window corner a HUD block keeps to ([`fit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Layout {
    /// A layout from its JSON text.
    pub fn from_json(s: &str) -> Result<Layout, HudError> {
        serde_json::from_str(s).map_err(|e| HudError(format!("layout: {e}")))
    }
}

/// The dial for a rev limit: the rev limit rounded up to 1000 rpm, and the first dial whose full scale reaches it
/// (the last one when none does).
pub fn dial_scale(rev_limit_rpm: u32) -> u32 {
    rev_limit_rpm.div_ceil(1000) * 1000
}

/// The needle angle (`turn` units a turn): `rpm x sweep / scale + start`, C division.
pub fn needle_angle(rpm: u32, scale: u32, t: &Tacho) -> i32 {
    let scale = scale.max(1) as i64;
    (rpm as i64 * t.sweep as i64 / scale) as i32 + t.start
}

struct Painter<'a> {
    r: &'a mut dyn Renderer,
    tex: &'a mut Textures,
    ui: &'a Ui2d,
    map: Option<&'a Ui2d>,
    quads: Vec<Quad2d>,
    /// Each quad's anchor (the block being drawn).
    anchors: Vec<Anchor>,
    anchor: Anchor,
}

fn add(p: P, q: P) -> P {
    [p[0] + q[0], p[1] + q[1]]
}

impl Painter<'_> {
    /// The quads since the last call take the current block's anchor.
    fn tag(&mut self) {
        let a = self.anchor;
        self.anchors.resize(self.quads.len(), a);
    }

    fn block(&mut self, a: Anchor) {
        self.tag();
        self.anchor = a;
    }

    /// Art by image, palette and rectangle, placed by its center.
    fn piece_ref(&mut self, p: &PieceRef, center: P, color: Rgb) -> Result<(), HudError> {
        let t = self.texture(false, p.image, p.palette)?;
        let [x, y, w, h] = p.rect.map(f32::from);
        let at = (
            (center[0] - (i32::from(p.rect[2]) >> 1)) as f32,
            (center[1] - (i32::from(p.rect[3]) >> 1)) as f32,
        );
        self.quads.push(Quad2d::sprite(t, at, (x, y, w, h), color));
        Ok(())
    }

    fn texture(&mut self, map: bool, image: u32, palette: u16) -> Result<TextureId, HudError> {
        let (src, rec) = if map {
            (1, self.map.ok_or_else(|| HudError("no map record".into()))?)
        } else {
            (0, self.ui)
        };
        self.tex.get(self.r, src, &rec.images, image, palette)
    }

    /// A piece drawn with its top left at `at`.
    fn piece_at(&mut self, map: bool, name: &str, at: P, color: Rgb, blend: Blend) -> Result<(), HudError> {
        let rec = if map { self.map } else { Some(self.ui) };
        let p = rec
            .and_then(|r| r.piece(name))
            .ok_or_else(|| HudError(format!("no piece {name}")))?
            .clone();
        let t = self.texture(map, p.image, p.palette)?;
        let r = p.rect;
        let mut q = Quad2d::sprite(
            t,
            (at[0] as f32, at[1] as f32),
            (f32::from(r.x), f32::from(r.y), f32::from(r.w), f32::from(r.h)),
            color,
        );
        q.semi = blend.mode();
        self.quads.push(q);
        Ok(())
    }

    /// A piece placed by its center (`x - w / 2`, as GT2 places its HUD sprites).
    fn piece(&mut self, name: &str, center: P, color: Rgb, blend: Blend) -> Result<(), HudError> {
        let p = self
            .ui
            .piece(name)
            .ok_or_else(|| HudError(format!("no piece {name}")))?;
        let (w, h) = (i32::from(p.rect.w), i32::from(p.rect.h));
        self.piece_at(false, name, [center[0] - (w >> 1), center[1] - (h >> 1)], color, blend)
    }

    fn font(&self, name: &str) -> Result<&Font, HudError> {
        self.ui.font(name).ok_or_else(|| HudError(format!("no font {name}")))
    }

    /// Text; returns its width.
    fn text(&mut self, font: &str, s: &str, l: TextLayout, a: Align, at: P, ink: Paint) -> Result<i32, HudError> {
        let f = self.font(font)?;
        let w = text::measure(f, s, l);
        let placed = text::layout(f, s, l, a, (at[0], at[1]));
        // GT2 links each glyph before the last one (`8007DC4C`): the first letter is drawn over the next
        for p in placed.into_iter().rev() {
            let t = self.texture(false, p.image.image, p.image.palette)?;
            let r = p.image.rect;
            let mut q = Quad2d::sprite(
                t,
                (p.x as f32, p.y as f32),
                (f32::from(r.x), f32::from(r.y), f32::from(r.w), f32::from(r.h)),
                ink.color,
            );
            q.semi = ink.blend.mode();
            self.quads.push(q);
        }
        Ok(w)
    }

    fn bar(&mut self, b: &Bar, at: P, w: i32) {
        let (x, y) = (at[0] as f32, at[1] as f32);
        let (x1, y1) = (x + w as f32, y + b.height as f32);
        self.quads.push(Quad2d::shaded(
            [[x, y], [x1, y], [x, y1], [x1, y1]],
            [b.left, b.right, b.left, b.right],
        ));
    }

    fn tile(&mut self, rect: [i32; 4], paint: Paint) {
        let [x, y, w, h] = rect.map(|v| v as f32);
        let mut q = Quad2d::shaded([[x, y], [x + w, y], [x, y + h], [x + w, y + h]], [paint.color; 4]);
        q.semi = paint.blend.mode();
        self.quads.push(q);
    }
}

/// A point (1/`sub` px) turned by `angle` (`turn` a turn), placed at `o`, plus `bias`.
fn turn(angle: i32, turn_units: i32, sub: i32, (x, y): (i32, i32), o: P, bias: [f32; 2]) -> [f32; 2] {
    let th = angle as f64 * std::f64::consts::TAU / turn_units.max(1) as f64;
    let (s, c) = th.sin_cos();
    let (x, y, k) = (x as f64, y as f64, sub.max(1) as f64);
    [
        o[0] as f32 + ((x * c - y * s) / k) as f32 + bias[0],
        o[1] as f32 + ((y * c + x * s) / k) as f32 + bias[1],
    ]
}

fn needle(p: &mut Painter<'_>, n: &Needle, angle: i32, (t, sub): (i32, i32), o: P, bias: [f32; 2]) {
    let pt = |q: [i32; 2]| turn(angle, t, sub, (q[0], q[1]), o, bias);
    let pts = [pt(n.pts[0]), pt(n.pts[1]), pt(n.pts[2]), pt(n.pts[3])];
    let [a, b] = n.colors;
    p.quads.push(Quad2d::shaded(pts, [a, b, a, b]));
}

/// One frame's HUD as overlay quads in layout units, in draw order. `ui`: the title's art; `map`: the course's map
/// (None: no map drawn). Textures are made through `tex` on first use and kept there.
pub fn draw(
    r: &mut dyn Renderer,
    tex: &mut Textures,
    ui: &Ui2d,
    map: Option<&CourseMap>,
    layout: &Layout,
    s: &HudState,
) -> Result<Vec<Quad2d>, HudError> {
    Ok(draw_anchored(r, tex, ui, map, layout, s)?
        .into_iter()
        .map(|(_, q)| q)
        .collect())
}

/// [`draw`], each quad with the corner its block keeps to (for [`fit`]).
pub fn draw_anchored(
    r: &mut dyn Renderer,
    tex: &mut Textures,
    ui: &Ui2d,
    map: Option<&CourseMap>,
    layout: &Layout,
    s: &HudState,
) -> Result<Vec<(Anchor, Quad2d)>, HudError> {
    let mut p = Painter {
        r,
        tex,
        ui,
        map: map.map(|m| &m.art),
        quads: Vec::new(),
        anchors: Vec::new(),
        anchor: Anchor::TopLeft,
    };
    let ink = Paint {
        color: layout.ink,
        blend: Blend::Opaque,
    };
    let font = layout.font.as_str();
    let lab = &layout.labels;
    if let Some(l) = &layout.lap_block {
        p.block(Anchor::TopLeft);
        lap_block(&mut p, layout, l, s, ink)?;
    }
    if let (Some(m), Some(cm)) = (&layout.map, map) {
        p.block(Anchor::BottomLeft);
        let o = m.origin;
        p.piece_at(true, &m.piece, o, m.color, Blend::Opaque)?;
        let place = |d: &MapDot| match cm.frame {
            // GT2's map: the course's whole meters (the position's high halves) at 163 / 4096 pixel a meter
            None => {
                let f = |v: f64| ((v.floor() as i32).wrapping_mul(m.scale[0])) >> m.scale[1];
                [o[0] + f(d.x_m) + m.center[0], o[1] + f(d.z_m) + m.center[1]]
            }
            Some(fr) => {
                let f = |v: f64, c: f64| ((v - c) * fr.px_per_m).floor() as i32;
                [
                    o[0] + f(d.x_m, fr.center_m[0]) + m.center[0],
                    o[1] + f(d.z_m, fr.center_m[1]) + m.center[1],
                ]
            }
        };
        let shown: Vec<(P, bool)> = s
            .map_dots
            .iter()
            .map(|d| (place(d), d.own))
            .filter(|(q, _)| q[0] >= 0)
            .collect();
        let (h, k) = (m.outline >> 1, m.dot >> 1);
        for (q, _) in shown.iter().rev() {
            let paint = Paint {
                color: m.outline_color,
                blend: Blend::Opaque,
            };
            p.tile([q[0] - h, q[1] - h, m.outline, m.outline], paint);
        }
        for (q, own) in shown.iter().rev() {
            let paint = Paint {
                color: if *own { m.own } else { m.other },
                blend: Blend::Opaque,
            };
            p.tile([q[0] - k, q[1] - k, m.dot, m.dot], paint);
        }
    }
    if let (Some(t), Some(wheels)) = (&layout.tires, &s.tires) {
        p.block(Anchor::BottomRight);
        // (GT2 adds the front row first and in each the left wheel, misalignment before wear: its GPU draws them last)
        for k in (0..4).rev() {
            let at = [t.origin[0], t.origin[1] + t.rows[k / 2]];
            let (bent, wear) = wheels[k];
            let sprites = [
                (&t.wear[k % 2], wear_color(wear)),
                (&t.misalign[k % 2], t.bent_color(bent)),
            ];
            for (name, color) in sprites {
                p.piece(name, at, color, Blend::Opaque)?;
            }
        }
    }
    if let (Some(b), Some(bar)) = (&layout.boost, s.boost_bar) {
        p.block(Anchor::BottomRight);
        let o = b.origin;
        p.piece(&b.cap_piece, o, b.cap.color, b.cap.blend)?;
        p.piece(&b.face_piece, o, b.face.color, b.face.blend)?;
        let g = bar;
        let angle = if g < 0.0 {
            b.start + (g * b.span as f32).floor() as i32
        } else {
            let full = if s.boost_max_bar >= b.high_from {
                b.bar_high
            } else {
                b.bar_low
            };
            b.start + (g / full.max(1e-6) * b.span as f32) as i32
        };
        for n in &b.needles {
            needle(&mut p, n, angle, (b.turn, b.sub), o, b.bias);
        }
    }
    if let Some(pd) = &layout.pedals {
        p.block(Anchor::BottomRight);
        // the frame first, the bars over it (GT2 adds the bars' packets first: its GPU draws them last)
        p.piece(&pd.frame_piece, pd.origin, pd.frame_color, Blend::Opaque)?;
        for (rect, color) in pd.tiles(s) {
            p.tile(
                rect,
                Paint {
                    color,
                    blend: Blend::Opaque,
                },
            );
        }
    }
    if let Some(t) = &layout.tacho {
        p.block(Anchor::BottomRight);
        tacho(&mut p, t, s)?;
    }
    if let Some(rp) = &layout.record {
        p.block(Anchor::TopRight);
        let o = rp.origin;
        let unit = match s.units {
            Units::Mph => &lab.speed_unit,
            Units::Kmh => &lab.speed_unit_kmh,
        };
        // each line only when the state has it (a free drive: the best lap, no course record)
        let lines = [
            (s.best_lap, rp.best_time, &lab.best_lap, rp.best_label, rp.best_bar),
            (s.record, rp.record_time, &lab.record, rp.record_label, rp.record_bar),
        ];
        for (line, at, _, _, _) in lines.iter() {
            let Some(line) = line else { continue };
            let at = add(o, *at);
            if line.time_ms.is_some() {
                let v = line.top_speed.min(99_999);
                // GT2 prints the speed "%d.%d" of mph x 100: 152.05 shows as "152.5" (a bug kept)
                let speed = format!("{}.{}{}", v / 100, v % 100, unit);
                p.text(
                    font,
                    &speed,
                    rp.speed_layout,
                    Align::Right,
                    [at[0], at[1] + rp.speed_down],
                    ink,
                )?;
            }
            let clock = text::race_time(line.time_ms);
            p.text(
                font,
                &clock,
                layout.clock,
                Align::Right,
                [at[0] + rp.time_shift, at[1]],
                ink,
            )?;
        }
        // GT2's medal times: the clock at x + 3, 9 apart from y + 58, left of each its medal's color, 4 x 4 on black
        for (k, (ms, color)) in s.targets.iter().zip(TARGET_COLORS).enumerate() {
            let at = add(o, [3, 0x3A + 9 * k as i32]);
            p.text(font, &text::race_time(Some(*ms)), layout.clock, Align::Right, at, ink)?;
            let square = [o[0] - 54, at[1] - 6];
            for (grow, color) in [(1, [0, 0, 0]), (0, color)] {
                let rect = [square[0] - grow, square[1] - grow, 4 + 2 * grow, 4 + 2 * grow];
                p.tile(rect, Paint { color, blend: Blend::Opaque });
            }
        }
        for (line, _, label, at, bar) in lines.iter() {
            if line.is_none() {
                continue;
            }
            let w = text::measure(p.font(font)?, label, TextLayout::Proportional { spacing: 0 });
            let bar_at = add(o, [bar[0] - w, bar[1]]);
            p.bar(&layout.bar, bar_at, w + layout.bar.pad);
            p.text(
                font,
                label,
                TextLayout::Proportional { spacing: 0 },
                Align::Right,
                add(o, *at),
                ink,
            )?;
        }
    }
    p.tag();
    Ok(p.anchors.into_iter().zip(p.quads).collect())
}

/// Where [`fit`] puts the layout on a window: the whole scale and each corner's offset, pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub scale: f32,
    /// The layout's (0, 0) for each anchor's blocks, pixels: top left, top right, bottom left, bottom right.
    pub origins: [[f32; 2]; 4],
}

/// The placement of `layout` on a `w` x `h` window: the largest whole scale that fits the layout (at least 1), and
/// the blocks kept to their corners of the safe area (the window inset by `layout.safe` of each side, never past
/// where the layout centered at that scale would put them).
pub fn placement(layout: &Layout, w: f32, h: f32) -> Placement {
    placement_in(layout, [0.0, 0.0, w, h])
}

/// [`placement`] in the rectangle `[x, y, w, h]` of the window (a player's view in split screen).
pub fn placement_in(layout: &Layout, [x0, y0, w, h]: [f32; 4]) -> Placement {
    let (w, h) = (w.max(1.0), h.max(1.0));
    let (lw, lh) = (layout.units[0].max(1) as f32, layout.units[1].max(1) as f32);
    let s = (w / lw).min(h / lh).floor().max(1.0);
    let ix = (layout.safe * w).min(((w - lw * s) / 2.0).max(0.0)).floor();
    let iy = (layout.safe * h).min(((h - lh * s) / 2.0).max(0.0)).floor();
    let (right, bottom) = (x0 + w - ix - lw * s, y0 + h - iy - lh * s);
    let (left, top) = (x0 + ix, y0 + iy);
    Placement {
        scale: s,
        origins: [[left, top], [right, top], [left, bottom], [right, bottom]],
    }
}

/// Anchored quads in layout units to window pixels ([`placement`]).
pub fn fit(quads: Vec<(Anchor, Quad2d)>, layout: &Layout, w: f32, h: f32) -> Vec<Quad2d> {
    fit_in(quads, layout, [0.0, 0.0, w, h])
}

/// [`fit`] in the rectangle `[x, y, w, h]` of the window: each player's HUD in its own view in split screen.
pub fn fit_in(quads: Vec<(Anchor, Quad2d)>, layout: &Layout, rect: [f32; 4]) -> Vec<Quad2d> {
    let pl = placement_in(layout, rect);
    quads
        .into_iter()
        .map(|(a, mut q)| {
            let o = pl.origins[a as usize];
            for pt in q.pts.iter_mut() {
                *pt = [o[0] + pt[0] * pl.scale, o[1] + pt[1] * pl.scale];
            }
            q
        })
        .collect()
}

fn time_left() -> String {
    "Time Left".into()
}

/// The lap counter's characters from its first cell on (None: an empty cell): `lap/total`, the last digit of each in a place
/// of its own, or a lap alone (`total` None). Also how many cells left of the usual place it begins.
fn counter(lap: u32, total: Option<u32>) -> (String, i32) {
    match total {
        Some(total) if total >= 100 => (format!("{:>3}/{:>3}", lap.clamp(1, 999), total.min(999)), 2),
        Some(total) => (format!("{:>2}/{total}", lap.clamp(1, 99)), 0),
        None => (format!("{:>4}", lap.min(999)), 0),
    }
}

fn lap_block(p: &mut Painter<'_>, layout: &Layout, l: &LapBlock, s: &HudState, ink: Paint) -> Result<(), HudError> {
    let o = l.origin;
    let font = layout.font.as_str();
    let lab = &layout.labels;
    let prop = TextLayout::Proportional { spacing: 0 };
    // the counter: "Lap", then lap / laps as digit sprites (a lap under 10 one cell right)
    let (text, left) = counter(s.lap, s.laps);
    let x = o[0] + l.counter[0] - left * l.counter_step;
    let cells: Vec<(&str, i32)> = text
        .bytes()
        .enumerate()
        .filter_map(|(k, c)| {
            let piece = match c {
                b'/' => l.slash_piece.as_str(),
                b'0'..=b'9' => l.digit_pieces.get(usize::from(c - b'0'))?.as_str(),
                _ => return None,
            };
            Some((piece, x + k as i32 * l.counter_step))
        })
        .collect();
    for (name, x) in cells.iter().rev().filter(|_| s.lap > 0) {
        p.piece(name, [*x, o[1] + l.counter[1]], ink.color, Blend::Opaque)?;
    }
    if s.lap > 0 {
        p.text(font, &lab.lap, prop, Align::Left, add(o, l.counter_label), ink)?;
    }
    // the clocks: current lap under the list, the list (its last `max_listed`), the total
    let skip = l.max_listed.map_or(0, |m| s.lap_list.len().saturating_sub(m));
    let listed = &s.lap_list[skip..];
    let n = listed.len() as i32;
    if s.lap_ms.is_some() {
        let at = add(o, [l.laps_from[0], l.laps_from[1] + n * l.lap_step]);
        p.text(font, &text::race_time(s.lap_ms), layout.clock, Align::Right, at, ink)?;
    }
    for (k, t) in listed.iter().enumerate().rev() {
        let at = add(o, [l.laps_from[0], l.laps_from[1] + k as i32 * l.lap_step]);
        p.text(font, &text::race_time(Some(*t)), layout.clock, Align::Right, at, ink)?;
    }
    let (clock, clock_label) = match s.left_ms {
        Some(_) => (s.left_ms, &lab.time_left),
        None => (s.total_ms, &lab.total_time),
    };
    if clock.is_some() {
        p.text(
            font,
            &text::race_time(clock),
            layout.clock,
            Align::Right,
            add(o, l.total_time),
            ink,
        )?;
    }
    let f = p.font(font)?;
    let w = text::measure(f, clock_label, prop).max(text::measure(f, &lab.lap_time, prop)) + layout.bar.pad;
    p.bar(&layout.bar, add(o, l.lap_time_bar), w);
    if clock.is_some() {
        p.bar(&layout.bar, add(o, l.total_bar), w);
    }
    p.text(font, &lab.lap_time, prop, Align::Left, add(o, l.lap_time_label), ink)?;
    if clock.is_some() {
        p.text(font, clock_label, prop, Align::Left, add(o, l.total_label), ink)?;
    }
    if let Some(pos) = s.position {
        let k = (pos as usize).clamp(1, l.badge_pieces.len().max(1)) - 1;
        if pos as usize > l.badge_pieces.len() {
            // (GT2 has badges for its six cars: the counter's digits stand in for the others)
            let t = pos.min(99).to_string();
            let left = l.badge[0] - (t.len() as i32 - 1) * l.counter_step / 2;
            for (k, c) in t.bytes().enumerate() {
                if let Some(name) = l.digit_pieces.get(usize::from(c - b'0')) {
                    p.piece(name, [o[0] + left + k as i32 * l.counter_step, o[1] + l.badge[1]], ink.color, Blend::Opaque)?;
                }
            }
        } else if let Some(name) = l.badge_pieces.get(k) {
            p.piece(name, add(o, l.badge), ink.color, Blend::Opaque)?;
        }
    }
    Ok(())
}

fn tacho(p: &mut Painter<'_>, t: &Tacho, s: &HudState) -> Result<(), HudError> {
    let o = t.origin;
    let scale = dial_scale(s.rev_limit_rpm);
    let segs = (scale / t.segment_rpm.max(1)) as i32;
    let white = (s.redline_rpm / t.segment_rpm.max(1)) as i32;
    // the segments (the last first), then the dial face over them
    let a = |j: i32| j * t.sweep / segs.max(1) + t.start;
    for i in (0..segs).rev() {
        let pt = |j: i32, r: i32| turn(a(j), t.turn, t.sub, (r, 0), o, t.bias);
        let paint = if i < white { t.segment_white } else { t.segment_red };
        let mut q = Quad2d::shaded(
            [pt(i, t.outer), pt(i, t.inner), pt(i + 1, t.outer), pt(i + 1, t.inner)],
            [paint.color; 4],
        );
        q.semi = paint.blend.mode();
        p.quads.push(q);
    }
    let dial =
        p.ui.dials
            .iter()
            .find(|d| d.full_scale_rpm >= scale)
            .or(p.ui.dials.last())
            .copied();
    if let Some(d) = dial {
        let tx = p.texture(false, d.image, d.palette)?;
        let (w, h) = (i32::from(d.rect.w), i32::from(d.rect.h));
        let mut q = Quad2d::sprite(
            tx,
            ((o[0] - (w >> 1)) as f32, (o[1] - (h >> 1)) as f32),
            (f32::from(d.rect.x), f32::from(d.rect.y), w as f32, h as f32),
            t.face.color,
        );
        q.semi = t.face.blend.mode();
        p.quads.push(q);
    }
    // the speed digits (the last first; leading zeros not drawn), the unit, the gear box and the gear
    let sp = &t.speed;
    let v = s.speed.min(999);
    let ds = [v / 100, v / 10 % 10, v % 10];
    let first = ds.iter().position(|&d| d != 0).unwrap_or(2);
    for k in (first..3).rev() {
        if let Some(name) = sp.pieces.get(ds[k] as usize) {
            let c = add(o, [sp.first[0] + k as i32 * sp.step, sp.first[1]]);
            p.piece(name, c, sp.color, Blend::Opaque)?;
        }
    }
    match (s.units, &sp.unit_kmh) {
        (Units::Kmh, Some(k)) => p.piece_ref(k, add(o, sp.unit_center), sp.color)?,
        _ => p.piece(&sp.unit_piece, add(o, sp.unit_center), sp.color, Blend::Opaque)?,
    }
    let g = &t.gear;
    let b = g.box_rect;
    p.tile([o[0] + b[0], o[1] + b[1], b[2], b[3]], g.box_paint);
    let name = match s.gear {
        Gear::Reverse => Some(g.reverse.as_str()),
        Gear::Neutral => g.neutral.as_deref(),
        Gear::Forward(n) => g.forward.get(usize::from(n).saturating_sub(1)).map(String::as_str),
    };
    if let Some(name) = name {
        p.piece(
            name,
            add(o, g.center),
            if s.engaged { g.on } else { g.off },
            Blend::Opaque,
        )?;
    }
    let angle = needle_angle(s.rpm, scale, t);
    for n in &t.needles {
        needle(p, n, angle, (t.turn, t.sub), o, t.bias);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
