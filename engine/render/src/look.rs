//! A finished picture's look: what [`crate::Renderer::render_look`] adds around the mesh draw. Title-neutral: the
//! caller fills it from its own data.
//!
//! The order: the picture is drawn at [`PictureLook::scale`] x [`PictureLook::lines`] lines (an internal target,
//! in float); the horizon fills first, then the backdrop layer, the sky glow over it, then the scene; bloom and
//! the lens flare over the whole; dithered to 8 bits; then the CRT (the PVM tube, the last stage) at the output's
//! size, or, where the device has no compute, a box average down to it.

/// The tube's standard field: 240 beam lines (a 240p signal). The CRT pass counts a picture's scale and a
/// screen's lines against it; a caller that draws for the tube takes it as its picture's lines
/// ([`PictureLook::lines`]) or a multiple (a 480-line screen, [`crate::WgpuRenderer::set_screen_crt`]).
pub const STANDARD_LINES: u32 = 240;

/// The internal scale for a device: 4, 2 on a software adapter (headless checks:
/// lavapipe draws four times fewer pixels).
pub fn picture_scale(software: bool) -> u32 {
    if software { 2 } else { 4 }
}

/// The fills above and below the horizon (GT1 / GT2: two flat quads split at the horizon's line).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Horizon {
    pub above: [f32; 3],
    pub below: [f32; 3],
}

/// The glow toward the sky's light: a halo (`cos^160`) and a wide glow (`cos^6`) round the
/// light, a gradient toward the horizon on its side; screen-blended over the backdrop, above the horizon only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyGlow {
    /// Toward the light (world, unit).
    pub toward: [f32; 3],
    pub color: [f32; 3],
    pub halo: f32,
    pub glow: f32,
    pub horizon: f32,
}

/// Bloom: the bright part of each 4 x 4 block, at 1/4 and 1/8, blurred, added.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    /// The luma a pixel starts to glow at, and the knee's width.
    pub threshold: f32,
    pub knee: f32,
    /// The strengths of the 1/4 and 1/8 levels.
    pub near: f32,
    pub far: f32,
    /// The share of the sky's brightness that glows (its glow is the sky glow's).
    pub sky: f32,
}

impl Bloom {
    /// The day settings.
    pub const DAY: Bloom = Bloom {
        threshold: 0.86,
        knee: 0.10,
        near: 0.55,
        far: 0.45,
        sky: 0.25,
    };
    /// Night courses: their own lamp glows are drawn already (threshold 0.92, 0.6 of the strength).
    pub const NIGHT: Bloom = Bloom {
        threshold: 0.92,
        knee: 0.10,
        near: 0.55 * 0.6,
        far: 0.45 * 0.6,
        sky: 0.25,
    };
}

/// A lens flare from a bright spot of the sky (`post.wgsl`): only while the spot is seen (eased over about a
/// fifth of a second), never more than a fifth of white.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flare {
    /// Toward the spot (world, unit).
    pub toward: [f32; 3],
    pub color: [f32; 3],
    pub strength: f32,
}

/// A lamp over a night scene: light straight down from `at`, full within
/// `height` of it, falling with the square of the distance beyond, out by 2.6 x the height (8 to 30 m), in a soft
/// cone (full within 40 degrees of straight down, none past 80), nothing above the lamp.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lamp {
    pub at: [f32; 3],
    /// The lamp's height over the ground under it, meters.
    pub height: f32,
    pub color: [f32; 3],
    /// Its share (1: full; less while it leaves the frame's list, so it never pops).
    pub fade: f32,
}

/// The most lamps one picture lights with.
pub const MAX_LAMPS: usize = 32;

/// A picture's lamps (at most [`MAX_LAMPS`], the nearest).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lamps {
    pub count: u32,
    pub lamps: [Lamp; MAX_LAMPS],
}

impl Lamps {
    /// The lamps in use.
    pub fn used(&self) -> &[Lamp] {
        &self.lamps[..(self.count as usize).min(MAX_LAMPS)]
    }
}

/// What a picture adds around its mesh draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureLook {
    /// The internal picture is `scale` x `lines` lines high (and the output's aspect wide).
    pub scale: u32,
    /// The picture's lines at scale 1: the beam lines its CRT stage scans (the caller's; a 240p picture:
    /// [`STANDARD_LINES`]).
    pub lines: u32,
    /// The CRT as the last stage (falls back to a box average where the device has no compute; left out while the
    /// renderer's screen CRT is on, which scans the whole screen instead).
    pub crt: bool,
    pub horizon: Option<Horizon>,
    pub sky: Option<SkyGlow>,
    pub bloom: Option<Bloom>,
    pub flare: Option<Flare>,
    /// The 4 x 4 ordered dither at the 8-bit step.
    pub dither: bool,
    /// Night lamps: their light added on the items that take it (`DrawItem::lamp`).
    pub lamps: Lamps,
}

impl Default for PictureLook {
    /// 4x of the tube's standard lines, the CRT, day bloom, dither; no horizon, sky glow or flare (those come from
    /// the caller's scene).
    fn default() -> Self {
        PictureLook {
            scale: 4,
            lines: STANDARD_LINES,
            crt: true,
            horizon: None,
            sky: None,
            bloom: Some(Bloom::DAY),
            flare: None,
            dither: true,
            lamps: Lamps::default(),
        }
    }
}
